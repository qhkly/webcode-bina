//! Additive declaration evolution: extend existing classes and install new
//! class/seed/collection subgraphs without rewriting existing values.
use super::*;
use binary_storage::Op;
use crate::typed_reference_io::APP_DEFAULT_RELATION;

const IDENTITY: &str = "bapp-app-identity";
const MAX_DEFAULTS: usize = 1024;
type Addition = (String, String, String, String);

fn plain_local(app: &App) -> bool {
    app.interface.is_none()
        && app.interface_versions.is_empty()
        && app.interface_command.is_none()
        && app.artifacts.is_empty()
        && app.value_uses.values().all(|usage|matches!(usage.mode,ValueUseMode::Exact|ValueUseMode::ExactRead|ValueUseMode::Read))
}

fn output_compatible(old: &Output, new: &Output) -> bool {
    match (old, new) {
        (Output::Int(a), Output::Int(b)) | (Output::Text(a), Output::Text(b)) | (Output::Record(a), Output::Record(b)) => a == b,
        (Output::Enum(a), Output::Enum(b)) => {
            a.iter().all(|(code, label)| b.get(code) == Some(label))
        }
        _ => false,
    }
}

/// Validate declarations before opening the graph. Existing data and grants
/// are never inferred from changed initialization values.
fn plan(old: &App, new: &App, shared_defaults:bool) -> R<Vec<Addition>> {
    if !plain_local(old) || !plain_local(new) {
        return Err("additive evolution supports plain local apps".into());
    }
    // Persisted dynamic identities are part of the same graph. Only the
    // ordinary schema and new independent domains may evolve here; existing
    // layouts and existing operation bindings stay equivalent in meaning.
    if old.value_domains.iter().any(|(name,domain)|new.value_domains.get(name)!=Some(domain)) {
        return Err("existing value domains must remain unchanged".into());
    }
    // An unused new nominal kind gets its canonical layout exactly as init.
    // Existing value kinds can share their established compatible layout;
    // never reinterpret an unrelated old kind as a value layout.
    for (name,domain) in &new.value_domains {
        if !old.value_domains.contains_key(name)
            && old.classes.contains_key(&domain.kind)
            && !old.value_domains.values().any(|d|d.kind==domain.kind && d.encoding==domain.encoding)
        {
            return Err("new value domain requires a new or established value kind".into());
        }
    }
    if old.operations.keys().any(|name|old.value_uses.get(name)!=new.value_uses.get(name)){
        return Err("existing operation value binding changed".into());
    }
    if old.relations.iter().any(|(name,types)|new.relations.get(name)!=Some(types)){
        return Err("existing standalone relation removed or changed type".into());
    }
    let mut additions = Vec::new();
    for (class, fields) in &old.classes {
        let next = new.classes.get(class).ok_or("existing class removed")?;
        if fields.iter().any(|(field, ty)| next.get(field) != Some(ty)) {
            return Err("existing field removed or changed type".into());
        }
        if next.len() > 32 {
            return Err("class field budget".into());
        }
        for (field, ty) in next {
            if fields.contains_key(field) {
                continue;
            }
            let default = new
                .defaults
                .get(&(class.clone(), field.clone()))
                .ok_or("new required field needs an explicit default")?;
            additions.push((class.clone(), field.clone(), ty.clone(), default.clone()));
        }
    }
    // Existing point grants cannot be silently widened to full collections.
    if !old.point_operations.is_subset(&new.point_operations) {
        return Err("existing point operation cannot be widened".into());
    }
    if additions.is_empty()
        && new.classes.len() == old.classes.len()
        && new.objects.len() == old.objects.len()
        && new.collections.len() == old.collections.len()
        && new.relations.len() == old.relations.len()
        && new.point_operations == old.point_operations
        && new.operations == old.operations
        && new.value_domains == old.value_domains
    {
        return Err("no additive schema or compatible operation changes".into());
    }
    if new.classes.values().any(|fields| fields.len() > 32) {
        return Err("class field budget".into());
    }
    for (key, value) in &old.defaults {
        if new.defaults.get(key) != Some(value) {
            return Err("existing default changed".into());
        }
    }
    for key in new.defaults.keys() {
        if old.classes.contains_key(&key.0)
            && !old.defaults.contains_key(key)
            && !additions
                .iter()
                .any(|(c, f, _, _)| c == &key.0 && f == &key.1)
        {
            return Err("default outside new field".into());
        }
    }
    let mut filled = 0usize;
    for (name, object) in &old.objects {
        let next = new.objects.get(name).ok_or("existing object removed")?;
        if object.class != next.class
            || object
                .values
                .iter()
                .any(|(field, value)| next.values.get(field) != Some(value))
        {
            return Err("existing seed identity or field value changed".into());
        }
        for (class, field, _, default) in &additions {
            if object.class == *class {
                if next.values.get(field) != Some(default) {
                    return Err("existing seed must declare the explicit default".into());
                }
                filled += 1;
            }
        }
    }
    if !shared_defaults && filled > MAX_DEFAULTS {
        return Err("evolution default budget".into());
    }
    // A nominal class defines a type, not a closed list of seed identities.
    // Existing roots retain their class and every declared member. Only names
    // introduced by this transition may gain membership; an old uncollected
    // seed must not acquire new scope authority as a side effect of evolution.
    for (name, collection) in &old.collections {
        let next = new.collections.get(name).ok_or("existing collection removed")?;
        if collection.class != next.class
            || collection.members.iter().any(|member| !next.members.contains(member))
        {
            return Err("existing collection identity or membership removed".into());
        }
    }
    for (name, collection) in &new.collections {
        let previous = old.collections.get(name);
        for member in &collection.members {
            if previous.is_some_and(|root| root.members.contains(member)) {
                continue;
            }
            if old.objects.contains_key(member) {
                return Err("new collection membership requires a new seed object".into());
            }
        }
    }
    for (name, operation) in &old.operations {
        let next = new
            .operations
            .get(name)
            .ok_or("existing operation removed")?;
        if operation.args != next.args
            || operation.scopes != next.scopes
            || operation.create != next.create
            || operation.create_limit != next.create_limit
            || operation.writes != next.writes
            || !output_compatible(&operation.output, &next.output)
            || !next.constants.starts_with(&operation.constants)
            // An existing object of an existing argument type was already
            // admissible for this operation; binding it as a constant adds
            // no new kind of access. Other old identities remain excluded.
            || next.constants[operation.constants.len()..]
                .iter()
                .any(|c| old.objects.get(c).is_some_and(|object|!operation.args.contains(&object.class)))
        {
            return Err("existing operation signature, scope, or budget changed".into());
        }
    }
    // New operations use explicitly declared grants under the existing model;
    // old grants and old collection membership remain unchanged.
    Ok(additions)
}

fn qualified(label: &str, id: NodeId) -> String {
    format!("{label}\u{1f}{}", id.0)
}

fn receipt(old: &App, new: &App, shared_defaults:bool) -> String {
    // Keep the historical materialized receipt stable. The experimental
    // mode cannot claim an already-completed transition of the other mode.
    let suffix=if shared_defaults{":shared-defaults-v1"}else{""};
    format!(
        "bapp-evo-{:x}",
        Sha256::digest(format!("{}:{}{suffix}", old.fingerprint, new.fingerprint).as_bytes())
    )
}

/// Census of *live graph instances*, including objects created after init.
fn live_instances(world:&mut World, instance:NodeId)->R<BTreeMap<NodeId,NodeId>>{
    use binary_pattern::kernel::{MARKER_STATEMENT,ROLE_PREDICATE};
    use crate::grammar::{decode_fact,is_experiment_kernel,is_statement};
    world.graph.prepare_incoming_tag(MARKER_STATEMENT,262144);
    let mut checked=BTreeSet::new();
    let mut instances=BTreeMap::new();
    for stmt in world.statements_with_role(instance,ROLE_PREDICATE){
        // Same plain-fact contract as the typed relation path: no shared or
        // qualified bindings, no incoming references to the statement.
        let children=world.graph.outgoing(stmt);
        if children.len()!=4||world.graph.in_degree(stmt)!=0
            ||children.iter().any(|&b|b!=MARKER_STATEMENT
                &&(is_experiment_kernel(b)||world.graph.in_degree(b)!=1)){
            return Err("invalid live instance statement shape".into());
        }
        let fact=decode_fact(&world.graph,stmt).map_err(|e|e.to_string())?;
        if fact.predicate!=instance||fact.is_negated()||fact.forgotten{
            return Err("invalid live nominal relation".into());
        }
        for n in [fact.subject,fact.object] {
            if !checked.insert(n){continue;}
            if !world.graph.node_exists(n)||is_experiment_kernel(n)||is_statement(&world.graph,n)
                ||world.graph.incoming_tagged(n,MARKER_STATEMENT)
                    .unwrap_or_else(||world.graph.incoming(n))
                    .into_iter().any(|owner|is_statement(&world.graph,owner)){
                return Err("invalid semantic live instance endpoint".into());
            }
        }
        if instances.insert(fact.subject,fact.object).is_some(){
            return Err("ambiguous live instance class".into());
        }
    }
    Ok(instances)
}

fn default_targets(old:&App,store:&Store,world:&mut World,instance:NodeId,
    additions:&[Addition],shared_defaults:bool)->R<BTreeMap<NodeId,Vec<NodeId>>>{
    // Membership-only or named-object-only evolution must validate the live
    // pre-upgrade graph too, even when no required field is being added.
    let instances=live_instances(world,instance)?;
    // Old source objects and actual durable membership must still mean the
    // same thing; newly created members are ordinary typed identities.
    for (name,object) in &old.objects{
        let id=App::id(store,name)?;
        if instances.get(&id)!=Some(&App::id(store,&object.class)?){
            return Err("existing object class binding mismatch".into());
        }
    }
    let mut seen=BTreeSet::new();
    for (name,collection) in &old.collections{
        let root=App::id(store,name)?;
        let class=App::id(store,&collection.class)?;
        for member in &collection.members{
            if !world.graph.exists(root,App::id(store,member)?){
                return Err("existing seed collection membership mismatch".into());
            }
        }
        for member in world.graph.outgoing(root){
            if !seen.insert(member)||instances.get(&member)!=Some(&class){
                return Err("invalid live collection membership".into());
            }
        }
    }
    // Shared defaults do not allocate per-instance relations. The live
    // census above still checks the actual pre-upgrade graph.
    if shared_defaults{return Ok(BTreeMap::new());}
    let classes=additions.iter().map(|(class,_,_,_)|App::id(store,class)).collect::<R<BTreeSet<_>>>()?;
    let mut targets:BTreeMap<NodeId,Vec<NodeId>>=BTreeMap::new();
    for (object,class) in instances{
        if classes.contains(&class){targets.entry(class).or_default().push(object);}
    }
    let mut filled=0usize;
    for (class,_,_,_) in additions{
        filled=filled.checked_add(targets.get(&App::id(store,class)?).map_or(0,Vec::len))
            .ok_or("evolution default budget")?;
        if filled>MAX_DEFAULTS{return Err("evolution live default budget".into());}
    }
    Ok(targets)
}

/// The reserved predicate is owned by the shared-default schema. Never
/// repurpose a preexisting unrelated symbol or silently accept drift.
fn validate_shared_defaults(old:&App,store:&Store,world:&World)->R<()>{
    use binary_pattern::kernel::{MARKER_STATEMENT,ROLE_PREDICATE};
    use crate::grammar::{decode_fact,is_experiment_kernel,is_statement};
    let Some(predicate)=store.symbols().resolve(APP_DEFAULT_RELATION)else{return Ok(());};
    if is_experiment_kernel(predicate)||is_statement(&world.graph,predicate)
        ||VOCAB.iter().any(|label|store.symbols().resolve(label)==Some(predicate))
        ||world.graph.incoming(predicate).into_iter().any(|n|is_statement(&world.graph,n)){
        return Err("invalid shared default predicate".into());
    }
    let expected=old.defaults.iter().map(|((_,field),value)|Ok((App::id(store,field)?,App::id(store,value)?)))
        .collect::<R<BTreeMap<_,_>>>()?;
    let statements=world.statements_with_role(predicate,ROLE_PREDICATE);
    if statements.is_empty(){return Err("shared default predicate collision".into());}
    let mut seen=BTreeSet::new();
    for stmt in statements{
        let children=world.graph.outgoing(stmt);
        if children.len()!=4||world.graph.in_degree(stmt)!=0
            ||children.iter().any(|&b|b!=MARKER_STATEMENT&&(is_experiment_kernel(b)||world.graph.in_degree(b)!=1)){
            return Err("invalid shared default relation shape".into());
        }
        let fact=decode_fact(&world.graph,stmt).map_err(|e|e.to_string())?;
        if fact.predicate!=predicate||fact.is_negated()||fact.forgotten||!seen.insert(fact.subject)
            ||expected.get(&fact.subject)!=Some(&fact.object){
            return Err("shared default relation disagrees with current declaration".into());
        }
    }
    Ok(())
}

pub fn evolve_cli(old_path:&Path,new_path:&Path,dir:&Path)->R<String>{
    evolve_cli_with_defaults(old_path,new_path,dir,false)
}

pub fn evolve_cli_with_defaults(old_path: &Path, new_path: &Path, dir: &Path,shared_defaults:bool) -> R<String> {
    let old = App::parse(&read_bounded(old_path, MAX_DECLARATION)?)?;
    let new = App::parse(&read_bounded(new_path, MAX_DECLARATION)?)?;
    let additions = plan(&old, &new,shared_defaults)?;
    let mut store = Store::open(dir).map_err(|e| e.to_string())?;
    let proof = receipt(&old, &new,shared_defaults);
    if let Some(current) = store.symbols().resolve(&new.fingerprint) {
        if store.symbols().resolve(IDENTITY) == Some(current)
            && store.symbols().resolve(&proof) == Some(current)
            && store.symbols().resolve(&old.fingerprint).is_none()
        {
            return Ok(r#"{"result":"already-evolved"}"#.into());
        }
        return Err("new declaration already bound without this transition".into());
    }
    let anchor =
        App::id(&store, &old.fingerprint).map_err(|_| "store is not bound to old declaration")?;
    if store
        .symbols()
        .resolve(IDENTITY)
        .is_some_and(|id| id != anchor)
        || store.symbols().resolve(&proof).is_some()
    {
        return Err("evolution identity or transition mismatch".into());
    }

    let mut world = persist::load(&store).map_err(|e| e.to_string())?;
    validate_shared_defaults(&old,&store,&world)?;
    let instance = App::id(&store, VOCAB[0])?;
    let has_field = App::id(&store, VOCAB[1])?;
    let value_type = App::id(&store, VOCAB[2])?;
    let targets=default_targets(&old,&store,&mut world,instance,&additions,shared_defaults)?;
    let default_relation=if shared_defaults&&!additions.is_empty(){
        let predicate=world.intern(APP_DEFAULT_RELATION);
        if [instance,has_field,value_type].contains(&predicate)
            ||crate::grammar::is_experiment_kernel(predicate)
            ||crate::grammar::is_statement(&world.graph,predicate)
            ||world.graph.incoming(predicate).into_iter().any(|n|crate::grammar::is_statement(&world.graph,n)){
            return Err("invalid shared default predicate".into());
        }
        Some(predicate)
    }else{None};
    // A colliding existing symbol cannot be interpreted as a new definition.
    for name in new
        .classes
        .keys()
        .filter(|c| !old.classes.contains_key(*c))
        .chain(new.objects.keys().filter(|o| !old.objects.contains_key(*o)))
        .chain(
            new.collections
                .keys()
                .filter(|r| !old.collections.contains_key(*r)),
        )
        .chain(
            new.classes
                .iter()
                .filter(|(c, _)| !old.classes.contains_key(*c))
                .flat_map(|(_, fields)| fields.keys()),
        )
        .chain(additions.iter().map(|(_, field, _, _)| field))
        .chain(new.relations.keys().filter(|r|!old.relations.contains_key(*r)))
        .chain(new.value_domains.keys().filter(|r|!old.value_domains.contains_key(*r)))
    {
        if store.symbols().resolve(name).is_some() {
            return Err("new schema symbol already present".into());
        }
        world.intern(name);
    }
    for (class, fields) in &new.classes {
        if !old.classes.contains_key(class) {
            let c = world.intern(class);
            for (field, ty) in fields {
                let f = world.intern(field);
                let t = world.intern(ty);
                world.assert_fact_raw(FactSpec::new(c, has_field, f));
                world.assert_fact_raw(FactSpec::new(f, value_type, t));
            }
        }
    }
    if new.relations.len()!=old.relations.len(){
        let source_label=crate::typed_reference_io::APP_RELATION_SOURCE;
        if old.relations.is_empty()&&store.symbols().resolve(source_label).is_some(){
            return Err("standalone relation vocabulary collision".into());
        }
        let source=world.intern(source_label);
        for (predicate,(owner,target)) in &new.relations {
            if old.relations.contains_key(predicate){continue;}
            let p=world.intern(predicate);
            let a=world.intern(owner);
            let b=world.intern(target);
            world.assert_fact_raw(FactSpec::new(p,source,a));
            world.assert_fact_raw(FactSpec::new(p,value_type,b));
        }
    }
    for (name, object) in &new.objects {
        if !old.objects.contains_key(name) {
            let o = world.intern(name);
            let class = world.intern(&object.class);
            world.assert_fact_raw(FactSpec::new(o, instance, class));
            for (field, value) in &object.values {
                let f = world.intern(field);
                let v = world.intern(value);
                world.assert_fact_raw(FactSpec::new(o, f, v));
            }
        }
    }
    for (name, collection) in &new.collections {
        let root = world.intern(name);
        let previous = old.collections.get(name);
        for member in &collection.members {
            if previous.is_some_and(|decl| decl.members.contains(member)) {
                continue;
            }
            let m = world.intern(member);
            world.graph.connect(root, m).map_err(|e| e.to_string())?;
        }
    }
    for (class, field, ty, default) in &additions {
        let c = App::id(&store, class)?;
        let f = world.intern(field);
        let t = world.intern(ty);
        let d = world.intern(default);
        world.assert_fact_raw(FactSpec::new(c, has_field, f));
        world.assert_fact_raw(FactSpec::new(f, value_type, t));
        if let Some(predicate)=default_relation{
            world.assert_fact_raw(FactSpec::new(f,predicate,d));
        }else if let Some(objects)=targets.get(&c){
            for &object in objects{
                world.assert_fact_raw(FactSpec::new(object,f,d));
            }
        }
    }
    let mut layouts: BTreeSet<_> = old.value_domains.values().map(|d|d.kind.as_str()).collect();
    for (name,domain) in &new.value_domains {
        if old.value_domains.contains_key(name){continue;}
        let members_label=value_members(name);
        if store.symbols().resolve(&members_label).is_some(){
            return Err("new value membership symbol already present".into());
        }
        let kind=world.intern(&domain.kind);
        let scope=world.intern(&domain.scope);
        let root=world.intern(name);
        let members=world.intern(&members_label);
        if layouts.insert(domain.kind.as_str()){install_layout(&mut world.graph,kind)?;}
        for child in [kind,scope,members] {
            world.graph.connect(root,child).map_err(|e|e.to_string())?;
        }
    }
    // Retire both the plain and qualified alias: leaving the qualified alias
    // would permit World reload/sync to resurrect the old current fingerprint.
    let mut ops = vec![
        Op::UnbindSymbol(old.fingerprint.clone()),
        Op::UnbindSymbol(qualified(&old.fingerprint, anchor)),
    ];
    for label in [IDENTITY, &new.fingerprint, &proof] {
        ops.push(Op::BindSymbol(label.to_owned(), anchor));
        ops.push(Op::BindSymbol(qualified(label, anchor), anchor));
    }
    persist::sync_with_symbol_ops(&mut store, &world, ops).map_err(|e| e.to_string())?;
    Ok(r#"{"result":"evolved"}"#.into())
}
