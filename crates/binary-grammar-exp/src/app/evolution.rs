//! Additive declaration evolution: extend existing classes and install new
//! class/seed/collection subgraphs without rewriting existing values.
use super::*;
use binary_storage::Op;

const IDENTITY: &str = "bapp-app-identity";
const MAX_DEFAULTS: usize = 1024;
type Addition = (String, String, String, String);

fn plain_local(app: &App) -> bool {
    app.interface.is_none()
        && app.interface_versions.is_empty()
        && app.interface_command.is_none()
        && app.value_domains.is_empty()
        && app.value_uses.is_empty()
        && app.artifacts.is_empty()
        && app.operations.values().all(|op| op.create.is_none())
}

fn output_compatible(old: &Output, new: &Output) -> bool {
    match (old, new) {
        (Output::Int(a), Output::Int(b)) => a == b,
        (Output::Enum(a), Output::Enum(b)) => {
            a.iter().all(|(code, label)| b.get(code) == Some(label))
        }
        _ => false,
    }
}

/// Validate declarations before opening the graph. Existing data and grants
/// are never inferred from changed initialization values.
fn plan(old: &App, new: &App) -> R<Vec<Addition>> {
    if !plain_local(old) || !plain_local(new) {
        return Err("additive evolution supports plain local apps without constructors".into());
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
        && new.point_operations == old.point_operations
    {
        return Err("no additive schema changes".into());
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
    if filled > MAX_DEFAULTS {
        return Err("evolution default budget".into());
    }
    for (name, object) in &new.objects {
        if !old.objects.contains_key(name) && old.classes.contains_key(&object.class) {
            return Err("new seed objects must belong to a new class".into());
        }
    }
    if old.collections.iter().any(|(name, collection)| {
        new.collections
            .get(name)
            .is_none_or(|next| collection.class != next.class || collection.members != next.members)
    }) {
        return Err("existing collection identity or membership changed".into());
    }
    if new.collections.iter().any(|(name, collection)| {
        !old.collections.contains_key(name) && old.classes.contains_key(&collection.class)
    }) {
        return Err("new collections must belong to a new class".into());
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
            || next.constants[operation.constants.len()..]
                .iter()
                .any(|c| old.objects.contains_key(c))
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

fn receipt(old: &App, new: &App) -> String {
    format!(
        "bapp-evo-{:x}",
        Sha256::digest(format!("{}:{}", old.fingerprint, new.fingerprint).as_bytes())
    )
}

pub fn evolve_cli(old_path: &Path, new_path: &Path, dir: &Path) -> R<String> {
    let old = App::parse(&read_bounded(old_path, MAX_DECLARATION)?)?;
    let new = App::parse(&read_bounded(new_path, MAX_DECLARATION)?)?;
    let additions = plan(&old, &new)?;
    let mut store = Store::open(dir).map_err(|e| e.to_string())?;
    let proof = receipt(&old, &new);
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
    let instance = App::id(&store, VOCAB[0])?;
    let has_field = App::id(&store, VOCAB[1])?;
    let value_type = App::id(&store, VOCAB[2])?;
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
        if !old.collections.contains_key(name) {
            let root = world.intern(name);
            for member in &collection.members {
                let m = world.intern(member);
                world.graph.connect(root, m).map_err(|e| e.to_string())?;
            }
        }
    }
    for (class, field, ty, default) in &additions {
        let c = App::id(&store, class)?;
        let f = world.intern(field);
        let t = world.intern(ty);
        let d = world.intern(default);
        world.assert_fact_raw(FactSpec::new(c, has_field, f));
        world.assert_fact_raw(FactSpec::new(f, value_type, t));
        for (name, object) in &old.objects {
            if object.class == *class {
                let o = App::id(&store, name)?;
                if crate::semantics::related(&world, instance, o, c) != Some(1) {
                    return Err("existing object class binding mismatch".into());
                }
                world.assert_fact_raw(FactSpec::new(o, f, d));
            }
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
