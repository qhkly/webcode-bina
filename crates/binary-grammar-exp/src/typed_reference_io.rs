//! Graph-derived property contracts. Reuse the existing statement/role/binding
//! grammar, not another persisted object or schema format.
use crate::compiler::{Bytes, Program, Ty, Val};
use crate::value_domain::{ValueBinding,PreparedValues};
use crate::grammar::{is_experiment_kernel, is_statement};
use crate::reference_io::{
    run_prepared_with_values, SessionMemory, Constructor, ReferenceRun, ResultContract, Slot, SlotLocation, FactAddress, RelationSlots, RelationSlot, CategoryContext, ConditionContract,
    uses_categories, MAX_CATEGORY_TERMS, MAX_CALLS, MAX_HANDLES,
};
use binary_core::{Graph, NodeId};
use binary_pattern::{kernel::{MARKER_STATEMENT, ROLE_CONDITION, ROLE_OBJECT, ROLE_PREDICATE, ROLE_SUBJECT},
    statement::decode_binding, visit::VisitLog};
use binary_storage::{CommitInfo, Store};
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, String>;
const MAX_EDGES: usize = 262_144;
// Separate bounded lifecycle work, not an increase to any invocation budget.
const MAX_TAG_INDEX_LINKS: usize = 262_144;
/// Reserved app graph predicate: field -> declared default value.
pub(crate) const APP_DEFAULT_RELATION:&str="bapp-field-default-v1";
pub(crate) const APP_RELATION_SOURCE:&str="bapp-standalone-relation-source-v1";
pub(crate) struct RelationSpec {
    pub(crate) predicate:NodeId,
    pub(crate) subject:NodeId,
    pub(crate) target:NodeId,
}

/// Ordinary vocabulary nodes, chosen by the trusted host. These are not
/// new kernel roles. Their declarations and values live in the same graph.
#[derive(Clone, Copy, Debug)]
pub struct Vocabulary {
    pub instance_of: NodeId,
    pub has_field: NodeId,
    pub value_type: NodeId,
}

#[derive(Clone, Copy, Debug)]
pub struct FieldGrant {
    pub owner: NodeId,
    pub field: NodeId,
    pub writable: bool,
}

/// Permission to create one instance of this class and retain it under
/// this existing durable root. Every declared field must be initialized.
#[derive(Clone, Copy, Debug)]
pub struct CreateGrant {
    pub class: NodeId,
    pub root: NodeId,
}

/// Authority over a bounded, homogeneous durable collection. Its membership
/// is the root's direct outgoing edges, and its fields are the class's graph
/// declarations, not a second schema or list of object grants.
#[derive(Clone, Copy, Debug)]
pub struct CollectionGrant {
    pub root: NodeId,
    pub class: NodeId,
    pub writable: bool,
}

/// Semantic read result: the caller never needs the internal binding ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyView {
    pub owner: NodeId,
    pub class: NodeId,
    pub field: NodeId,
    pub value_type: NodeId,
    pub value: NodeId,
}

#[derive(Clone, Copy)]
struct Fact {
    predicate: NodeId,
    value: NodeId,
    binding: NodeId,
}

type BindingRow = [(NodeId, [NodeId; 2]); 3];
const FACT_ROLES: [NodeId; 3] = [ROLE_SUBJECT, ROLE_PREDICATE, ROLE_OBJECT];

// Only the bounded, already-read adjacency is given to the policy.
// Its result selects endpoints, never supplies new node identities.
fn decode_rows(
    graph: &Graph,
    subject: NodeId,
    rows: &[BindingRow],
    policy: &mut Option<&mut dyn TargetPolicy>,
) -> R<Vec<Fact>> {
    let decoded = if let Some(policy) = policy.as_deref_mut() {
        let roles: Vec<_> = FACT_ROLES.iter().flat_map(|n| n.0.to_le_bytes()).collect();
        let data: Vec<_> = rows
            .iter()
            .flat_map(|row| {
                row.iter()
                    .flat_map(|(_, edges)| edges.iter().flat_map(|n| n.0.to_le_bytes()))
            })
            .collect();
        let result = policy.decode_facts(Bytes::new(&roles)?, Bytes::new(&data)?)?;
        if result.as_slice().len() != rows.len() * 3 {
            return Err("invalid fact decoder result length".into());
        }
        Some(result)
    } else {
        None
    };
    let mut facts = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let mut selected = [(NodeId(0), NodeId(0)); 3];
        let mut used = [false; 3];
        for (role_index, role) in FACT_ROLES.iter().enumerate() {
            let value_index = if let Some(result) = decoded.as_ref() {
                result.as_slice()[index * 3 + role_index] as usize
            } else {
                row.iter()
                    .flat_map(|(_, edges)| edges.iter())
                    .position(|n| n == role)
                    .map(|n| n ^ 1)
                    .ok_or("missing property role")?
            };
            if value_index >= 6 || used[value_index / 2] {
                return Err("invalid or duplicate property role".into());
            }
            let (binding, edges) = row[value_index / 2];
            let value = edges[value_index % 2];
            if edges[(value_index % 2) ^ 1] != *role
                || is_experiment_kernel(value)
                || is_statement(graph, value)
            {
                return Err("invalid property role or value".into());
            }
            used[value_index / 2] = true;
            selected[role_index] = (binding, value);
        }
        if selected[0].1 != subject {
            return Err("invalid property subject".into());
        }
        facts.push(Fact {
            predicate: selected[1].1,
            value: selected[2].1,
            binding: selected[2].0,
        });
    }
    Ok(facts)
}

struct Reader<'a, 'p> {
    policy: Option<&'p mut dyn TargetPolicy>,
    graph: &'a Graph,
    default_predicate:Option<NodeId>,
    remaining: usize,
    cache: BTreeMap<NodeId, Vec<Fact>>,
    semantic_cache: BTreeSet<NodeId>,
    // Reuse the already-paid incoming adjacency when semantic validation
    // is followed by fact decoding on the same immutable graph.
    semantic_incoming: BTreeMap<NodeId, Vec<NodeId>>,
}

impl Reader<'_, '_> {
    fn charge(&mut self, n: usize) -> R<()> {
        self.remaining = self
            .remaining
            .checked_sub(n)
            .ok_or("property query edge budget")?;
        Ok(())
    }

    fn incoming(&mut self, node: NodeId) -> R<Vec<NodeId>> {
        self.charge(self.graph.in_degree(node))?;
        Ok(self.graph.incoming(node))
    }

    fn outgoing(&mut self, node: NodeId) -> R<Vec<NodeId>> {
        self.charge(self.graph.out_degree(node))?;
        Ok(self.graph.outgoing(node))
    }

    fn semantic_node(&mut self, node: NodeId) -> R<()> {
        if self.semantic_cache.contains(&node) {return Ok(());}
        if !self.graph.node_exists(node)
            || is_experiment_kernel(node)
            || is_statement(self.graph, node)
        {
            return Err("invalid semantic node".into());
        }
        if let Some(degree) = self.graph.incoming_tagged_degree(node, MARKER_STATEMENT) {
            self.charge(degree)?;
            let owners=self.graph.incoming_tagged(node,MARKER_STATEMENT).unwrap();
            if owners.into_iter().any(|owner|is_statement(self.graph,owner)) {
                return Err("structural binding is not a semantic node".into());
            }
            self.semantic_cache.insert(node);
            return Ok(());
        }
        let incident = self.incoming(node)?;
        if incident.iter().any(|&owner| is_statement(self.graph, owner)) {
            return Err("structural binding is not a semantic node".into());
        }
        // When facts were already decoded there is no second read to avoid.
        if !self.cache.contains_key(&node) {
            self.semantic_incoming.insert(node, incident);
        }
        self.semantic_cache.insert(node);
        Ok(())
    }

    /// This first slice admits plain, unshared statements only. No alias,
    /// inference, time, scope or historical statement rewriting.
    fn facts(&mut self, subject: NodeId) -> R<&[Fact]> {
        if !self.cache.contains_key(&subject) {
            let mut facts = Vec::new();
            let mut rows = Vec::new();
            let mut seen = BTreeSet::new();
            let incident = if let Some(degree)=self.graph.incoming_tagged_degree(subject,ROLE_SUBJECT){
                self.charge(degree)?;
                self.semantic_incoming.remove(&subject);
                self.graph.incoming_tagged(subject,ROLE_SUBJECT).unwrap()
            }else{
                match self.semantic_incoming.remove(&subject) {
                    Some(incident) => incident,
                    None => self.incoming(subject)?,
                }
            };
            for b in incident {
                if !self.graph.exists(b, ROLE_SUBJECT) {
                    continue;
                }
                for stmt in self.incoming(b)? {
                    if !is_statement(self.graph, stmt) || !seen.insert(stmt) {
                        continue;
                    }
                    let children = self.outgoing(stmt)?;
                    if children.len() != 4
                        || !children.contains(&MARKER_STATEMENT)
                        || self.graph.in_degree(stmt) != 0
                    {
                        return Err("property query requires plain unreferenced statements".into());
                    }
                    let mut bindings = Vec::new();
                    for binder in children.into_iter().filter(|&n| n != MARKER_STATEMENT) {
                        if is_experiment_kernel(binder) || self.graph.in_degree(binder) != 1 {
                            return Err("shared or reserved fact binding".into());
                        }
                        let edges: [NodeId; 2] = self
                            .outgoing(binder)?
                            .try_into()
                            .map_err(|_| "malformed property binding")?;
                        bindings.push((binder, edges));
                    }
                    rows.push(bindings.try_into().map_err(|_| "invalid fact arity")?);
                    if rows.len() == 64 {
                        facts.extend(decode_rows(self.graph, subject, &rows, &mut self.policy)?);
                        rows.clear();
                    }
                }
            }
            if !rows.is_empty() {
                facts.extend(decode_rows(self.graph, subject, &rows, &mut self.policy)?);
            }
            self.cache.insert(subject, facts);
        }
        Ok(&self.cache[&subject])
    }

    fn single(&mut self, subject: NodeId, predicate: NodeId) -> R<Option<Fact>> {
        let mut facts = self
            .facts(subject)?
            .iter()
            .filter(|f| f.predicate == predicate);
        let first = facts.next().copied();
        if facts.next().is_some() {
            return Err("ambiguous single-valued property".into());
        }
        Ok(first)
    }

    fn required(&mut self, subject: NodeId, predicate: NodeId) -> R<Fact> {
        self.single(subject, predicate)?
            .ok_or("missing graph property contract".into())
    }
    fn declared_default(&mut self,vocab:Vocabulary,field:NodeId,value_type:NodeId)->R<Option<NodeId>>{
        let Some(predicate)=self.default_predicate else{return Ok(None);};
        let Some(fact)=self.single(field,predicate)? else{return Ok(None);};
        self.semantic_node(fact.value)?;
        if self.required(fact.value,vocab.instance_of)?.value!=value_type{
            return Err("declared default has wrong graph type".into());
        }
        Ok(Some(fact.value))
    }

    fn override_address(&mut self,binding:NodeId)->R<FactAddress>{
        let owners=self.incoming(binding)?;
        if owners.len()!=1||!is_statement(self.graph,owners[0]){
            return Err("invalid override statement owner".into());
        }
        let statement=owners[0];
        let children=self.outgoing(statement)?;
        if children.len()!=4||self.graph.in_degree(statement)!=0{
            return Err("invalid override statement shape".into());
        }
        let binders:[NodeId;3]=children.into_iter().filter(|&n|n!=MARKER_STATEMENT)
            .collect::<Vec<_>>().try_into().map_err(|_|"invalid override bindings")?;
        if !binders.contains(&binding)||binders.iter().any(|&n|self.graph.in_degree(n)!=1){
            return Err("shared override binding".into());
        }
        Ok(FactAddress{statement,binders,value_binding:binding})
    }

    fn property(
        &mut self,
        vocab: Vocabulary,
        owner: NodeId,
        field: NodeId,
    ) -> R<(PropertyView, Option<Fact>)> {
        self.semantic_node(owner)?;
        self.semantic_node(field)?;
        if [vocab.instance_of, vocab.has_field, vocab.value_type].contains(&field)||self.default_predicate==Some(field) {
            return Err("schema predicates are not writable properties".into());
        }
        let class = self.required(owner, vocab.instance_of)?.value;
        self.semantic_node(class)?;
        let declarations = self
            .facts(class)?
            .iter()
            .filter(|f| f.predicate == vocab.has_field && f.value == field)
            .count();
        if declarations != 1 {
            return Err("field is absent or ambiguous in owner type".into());
        }
        let value_type = self.required(field, vocab.value_type)?.value;
        self.semantic_node(value_type)?;
        // Missing is not an error only when this exact declared field has
        // an explicit typed default relation. Duplicate/malformed explicit
        // properties still fail; an override always wins.
        let actual=self.single(owner,field)?;
        let value=if let Some(f)=actual{f.value}
        else{self.declared_default(vocab,field,value_type)?.ok_or("missing graph property contract")?};
        self.semantic_node(value)?;
        if self.required(value, vocab.instance_of)?.value != value_type {
            return Err("current property value has wrong graph type".into());
        }
        Ok((
            PropertyView {
                owner,
                class,
                field,
                value_type,
                value,
            },
            actual,
        ))
    }
}

/// Trusted, bounded read of one semantic field at a specified revision.
pub fn inspect_property(
    store: &Store,
    revision: u64,
    vocabulary: Vocabulary,
    owner: NodeId,
    field: NodeId,
    max_edges: usize,
) -> R<PropertyView> {
    inspect_property_impl(store, revision, vocabulary, owner, field, max_edges, None)
}

/// Read the same semantic property with Bina's bounded fact decoder.
pub fn inspect_property_with_policy(
    store: &Store,
    revision: u64,
    vocabulary: Vocabulary,
    owner: NodeId,
    field: NodeId,
    max_edges: usize,
    policy: &mut dyn TargetPolicy,
) -> R<PropertyView> {
    inspect_property_impl(
        store,
        revision,
        vocabulary,
        owner,
        field,
        max_edges,
        Some(policy),
    )
}

fn inspect_property_impl(
    store: &Store,
    revision: u64,
    vocabulary: Vocabulary,
    owner: NodeId,
    field: NodeId,
    max_edges: usize,
    policy: Option<&mut dyn TargetPolicy>,
) -> R<PropertyView> {
    if revision != store.commits() || max_edges > MAX_EDGES {
        return Err("stale revision or property query budget".into());
    }
    let mut reader = Reader {
        policy,
        graph: store.graph(),
        default_predicate:store.symbols().resolve(APP_DEFAULT_RELATION),
        remaining: max_edges,
        cache: BTreeMap::new(),
        semantic_cache:BTreeSet::new(),
        semantic_incoming:BTreeMap::new(),
    };
    validate_vocabulary(&mut reader, vocabulary)?;
    reader
        .property(vocabulary, owner, field)
        .map(|(view, _)| view)
}

fn validate_vocabulary(reader: &mut Reader<'_, '_>, vocab: Vocabulary) -> R<()> {
    let nodes = [vocab.instance_of, vocab.has_field, vocab.value_type];
    if nodes.iter().copied().collect::<BTreeSet<_>>().len() != 3 {
        return Err("invalid property vocabulary".into());
    }
    for node in nodes {
        reader.semantic_node(node)?;
    }
    if let Some(predicate)=reader.default_predicate{
        if nodes.contains(&predicate){return Err("invalid default relation predicate".into());}
        reader.semantic_node(predicate)?;
    }
    Ok(())
}

/// Checked semantic property access. Guests select a field definition, not
/// the internal binding node. Permissions are explicit; target validity is
/// derived from exact graph types and the invocation's visible handles.
pub fn run_typed_references(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<(Val, Option<CommitInfo>)> {
    let result = run_typed_creation(
        program, store, revision, vocabulary, handles, grants, None, max_edges, max_calls,
        max_writes,
    )?;
    Ok((result.value, result.commit))
}

/// Derive object and field access from one explicit collection capability.
/// Additional handles are supplied by the trusted host (e.g. assignment
/// values); collection members, declared fields and their current values are
/// visible by virtue of the grant. No unrelated root or graph is searched.
/// Both discovery and execution consume the same bounded edge budget.
pub fn run_typed_collection_references(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    extra_handles: &[NodeId],
    grant: CollectionGrant,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<(Val, Option<CommitInfo>)> {
    run_typed_collections_references(
        program, store, revision, vocabulary, extra_handles, &[grant],
        max_edges, max_calls, max_writes,
    )
}

/// Run against explicitly granted collections in one transaction. A relationship
/// is an ordinary reference value; it never implicitly grants access to the
/// referenced object's fields. Duplicate roots/members are rejected so that
/// overlapping read-only and writable grants have no ordering ambiguity.
pub fn run_typed_collections_references(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    extra_handles: &[NodeId],
    scopes: &[CollectionGrant],
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<(Val, Option<CommitInfo>)> {
    let result = run_typed_collection_impl(
        program, store, revision, vocabulary, extra_handles, scopes, None, 0,
        max_edges, max_calls, max_writes, None, None, false,ResultContract::Legacy,
    )?;
    Ok((result.value, result.commit))
}

/// Derive field authority from explicitly scoped collections and optionally create
/// one durable object in the same atomic commit as property updates. The
/// constructor has its own explicit grant and must target one of these scopes.
/// Existing objects retain their scope's write flag; the creation grant permits
/// initialization of all declared fields on the new object, not edits to other
/// members. A failed invocation publishes neither the new object nor any writes.
pub fn run_typed_collection_creation(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    extra_handles: &[NodeId],
    scopes: &[CollectionGrant],
    create: CreateGrant,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<ReferenceRun> {
    if !scopes.iter().any(|scope| scope.root == create.root && scope.class == create.class) {
        return Err("constructor target is outside the collection scope".into());
    }
    run_typed_collection_impl(
        program, store, revision, vocabulary, extra_handles, scopes, Some(create), 1,
        max_edges, max_calls, max_writes, None, None, false,ResultContract::Legacy,
    )
}

/// Exact validated authority, only retained by a single exclusive application
/// session. No cross-revision reuse, no broadened scope, bounded entry count.
#[derive(Clone,PartialEq,Eq)]
struct AuthorityKey {
    revision:u64, vocabulary:[NodeId;3], extra:Vec<NodeId>,
    scopes:Vec<(NodeId,NodeId,bool)>, create:Option<(NodeId,NodeId,usize)>,
    budgets:[usize;3],
}
#[derive(Clone)]
struct PreparedAuthority {
    handles:Vec<NodeId>, ids:BTreeMap<NodeId,i64>,
    slots:BTreeMap<(NodeId,NodeId),Slot>, fields:BTreeSet<NodeId>,
    constructor:Option<Constructor>,
}
#[derive(Default)]
pub(crate) struct AuthorityCache {
    entries:Vec<(AuthorityKey,PreparedAuthority)>,
    count:Option<(CountKey,std::sync::Arc<CountIndex>)>,
}
impl AuthorityCache {
    pub(crate) fn clear(&mut self){self.entries.clear();self.count=None;}
    fn find(&mut self,key:&AuthorityKey)->Option<PreparedAuthority>{
        self.entries.retain(|(k,_)|k.revision==key.revision);
        self.entries.iter().find(|(k,_)|k==key).map(|(_,p)|p.clone())
    }
    fn remember(&mut self,key:AuthorityKey,prepared:PreparedAuthority){
        if self.entries.len()>=8 {self.entries.remove(0);}
        self.entries.push((key,prepared));
    }
}
/// A scalar aggregate is not an object projection. Its read-only host exposes
/// only explicit input references and counts, not the identities of matches.
#[derive(PartialEq,Eq)]
struct CountKey {
    revision:u64,
    vocabulary:[NodeId;3],
    scopes:Vec<(NodeId,NodeId)>,
}
struct CountIndex {
    names:BTreeMap<String,BTreeSet<NodeId>>,
    counts:BTreeMap<(NodeId,NodeId),usize>,
}
const MAX_COUNT_INDEX_ROWS:usize=16_384;

pub(crate) fn scalar_count_program(program:&Program)->bool{
    let imports=program.imports();
    imports.iter().any(|i|i.alias=="refs"&&i.name=="count")
        && imports.iter().all(|i|i.alias=="refs"&&matches!(
            (i.name.as_str(),i.parameters.as_slice(),i.returns),
            ("input",[Ty::Int],Ty::Ref)|("count",[Ty::Bytes,Ty::Ref],Ty::Int)))
}

fn build_count_index(store:&Store,vocab:Vocabulary,scopes:&[CollectionGrant])->R<CountIndex>{
    let mut reader=Reader{policy:None,graph:store.graph(),default_predicate:store.symbols().resolve(APP_DEFAULT_RELATION),remaining:MAX_EDGES,
        cache:BTreeMap::new(),semantic_cache:BTreeSet::new(),semantic_incoming:BTreeMap::new()};
    validate_vocabulary(&mut reader,vocab)?;
    let reserved=[vocab.instance_of,vocab.has_field,vocab.value_type];
    let mut roots=BTreeSet::new();
    let mut owners=BTreeSet::new();
    let mut fields_all=BTreeSet::new();
    let mut named_fields=BTreeSet::new();
    let mut counts=BTreeMap::new();
    let mut rows=0usize;
    for &scope in scopes {
        if scope.writable||scope.root==scope.class||!roots.insert(scope.root){
            return Err("invalid or duplicate collection root".into());
        }
        reader.semantic_node(scope.root)?;
        reader.semantic_node(scope.class)?;
        let mut fields=BTreeSet::new();
        for fact in reader.facts(scope.class)?{
            if fact.predicate==vocab.has_field&&!fields.insert(fact.value){
                return Err("ambiguous collection field declaration".into());
            }
        }
        // Membership is meaningful even without any property slots.
        if fields.len()>32{return Err("collection supports at most 32 declared fields".into());}
        let mut defaults=BTreeMap::new();
        for &field in &fields{
            reader.semantic_node(field)?;
            if reserved.contains(&field)||reader.default_predicate==Some(field){return Err("collection field is a schema predicate".into());}
            let ty=reader.required(field,vocab.value_type)?.value;
            reader.single(field,vocab.instance_of)?;
            if let Some(default)=reader.declared_default(vocab,field,ty)?{
                if reserved.contains(&default){return Err("invalid typed reference handles".into());}
                defaults.insert(field,default);
            }
            fields_all.insert(field);
        }
        // The budget covers actual materialized property rows plus one
        // shared default per field, not fictitious copies of that relation.
        // Owner cardinality is separately bounded by the same existing limit;
        // field count is already capped at 32. No per-owner grants are made.
        let members=reader.outgoing(scope.root)?;
        if owners.len().checked_add(members.len()).is_none_or(|n|n>MAX_COUNT_INDEX_ROWS){
            return Err("count index member budget".into());
        }
        rows=rows.checked_add(defaults.len()).ok_or("count index row budget")?;
        if rows>MAX_COUNT_INDEX_ROWS{return Err("count index row budget".into());}
        if !members.is_empty(){
            named_fields.extend(fields.iter().copied());
            for (&field,&value) in &defaults{
                *counts.entry((field,value)).or_insert(0)+=members.len();
            }
        }
        for owner in members{
            if !owners.insert(owner){return Err("overlapping collection membership".into());}
            if reserved.contains(&owner){return Err("invalid typed reference handles".into());}
            reader.semantic_node(owner)?;
            if reader.required(owner,vocab.instance_of)?.value!=scope.class{
                return Err("collection contains a member of the wrong class".into());
            }
            for &field in &fields{
                if let Some(&default)=defaults.get(&field){
                    // Owner's decoded facts already validate the actual
                    // statement shapes; absent override inherits the one
                    // validated field relation. Duplicate explicit facts fail.
                    if reader.single(owner,field)?.is_none(){continue;}
                    *counts.get_mut(&(field,default)).ok_or("missing count default")?-=1;
                }
                rows=rows.checked_add(1).ok_or("count index row budget")?;
                if rows>MAX_COUNT_INDEX_ROWS{return Err("count index row budget".into());}
                let (view,_)=reader.property(vocab,owner,field)?;
                if reserved.contains(&view.value){return Err("invalid typed reference handles".into());}
                *counts.entry((field,view.value)).or_insert(0)+=1;
            }
        }
    }
    // A schema field is never an ordinary owner or admissible value.
    if owners.iter().any(|n|fields_all.contains(n))
        ||counts.keys().any(|(_,v)|fields_all.contains(v)){
        return Err("invalid typed property in count scope".into());
    }
    let names=crate::reference_io::visible_names(store,&named_fields.into_iter().collect::<Vec<_>>())?;
    Ok(CountIndex{names,counts})
}

struct ScalarCountHost<'a>{
    input:&'a[NodeId],
    input_set:BTreeSet<NodeId>,
    index:&'a CountIndex,
    calls:usize,
    implicit_input:bool,
}
impl crate::compiler::HostImports for ScalarCountHost<'_>{
    fn supports(&self,i:&crate::compiler::Import)->bool{
        i.alias=="refs"&&matches!((i.name.as_str(),i.parameters.as_slice(),i.returns),
            ("input",[Ty::Int],Ty::Ref)|("count",[Ty::Bytes,Ty::Ref],Ty::Int))
    }
    fn invoke(&mut self,i:&crate::compiler::Import,args:&[Val])->R<Val>{
        if !self.supports(i){return Err("ungranted reference capability".into());}
        self.calls=self.calls.checked_sub(1).ok_or("reference call budget")?;
        match(i.name.as_str(),args){
            ("input",[Val::Int(n)])=>{
                let pos=usize::try_from(*n).ok().and_then(|n|n.checked_sub(1));
                if let Some(value)=pos.and_then(|p|self.input.get(p)){Ok(Val::Ref(*value))}
                else{
                    // Older programs can use input(Int) as an implicit full
                    // projection ordinal. Do not change that old meaning.
                    self.implicit_input=true;
                    Err("implicit reference input requires ordinary projection".into())
                }
            }
            ("count",[Val::Bytes(name),Val::Ref(value)])=>{
                if !self.input_set.contains(value){return Err("reference outside invocation authority".into());}
                let field=crate::reference_io::resolve_visible_name(&self.index.names,name.as_slice(),|_|true)?;
                Ok(Val::Int(self.index.counts.get(&(field,*value)).copied().unwrap_or(0) as i64))
            }
            _=>Err("invalid reference query".into()),
        }
    }
}

/// Try the scalar-only execution path. A read-only program using an implicit
/// legacy handle ordinal returns None so the normal projection runs unchanged.
/// Validation/budget errors are errors, not fallback permission.
pub(crate) fn run_scalar_count(
    program:&Program,store:&mut Store,revision:u64,vocab:Vocabulary,extra:&[NodeId],
    scopes:&[CollectionGrant],max_calls:usize,mut cache:Option<&mut AuthorityCache>,
)->R<Option<Val>>{
    if revision!=store.commits()||extra.len()>MAX_HANDLES||scopes.is_empty()||scopes.len()>32
        ||max_calls>MAX_CALLS||scopes.iter().any(|s|s.writable)||!scalar_count_program(program){
        return Err("stale revision or count scope budget".into());
    }
    let input_set=extra.iter().copied().collect::<BTreeSet<_>>();
    // Scalar app inputs are positional; the authority set is unique.
    store.prepare_incoming_tag(MARKER_STATEMENT,MAX_TAG_INDEX_LINKS);
    store.prepare_incoming_tag(ROLE_SUBJECT,MAX_TAG_INDEX_LINKS);
    // Explicit inputs have their own ordinary bounded validation, even when
    // reusing an index of exactly the same revision and collection scopes.
    let mut reader=Reader{policy:None,graph:store.graph(),default_predicate:store.symbols().resolve(APP_DEFAULT_RELATION),remaining:16_384,
        cache:BTreeMap::new(),semantic_cache:BTreeSet::new(),semantic_incoming:BTreeMap::new()};
    let reserved=[vocab.instance_of,vocab.has_field,vocab.value_type];
    validate_vocabulary(&mut reader,vocab)?;
    for &n in extra {
        if reserved.contains(&n){return Err("invalid typed reference handles".into());}
        reader.semantic_node(n)?;
        reader.single(n,vocab.instance_of)?;
    }
    drop(reader);
    let key=CountKey{revision,vocabulary:reserved,scopes:scopes.iter().map(|s|(s.root,s.class)).collect()};
    let cached=cache.as_deref_mut().and_then(|a|{
        if a.count.as_ref().is_some_and(|(k,_)|k.revision!=revision){a.count=None;}
        a.count.as_ref().filter(|(k,_)|k==&key).map(|(_,index)|index.clone())
    });
    let index=if let Some(index)=cached{index}else{
        let index=std::sync::Arc::new(build_count_index(store,vocab,scopes)?);
        if let Some(a)=cache{a.count=Some((key,index.clone()));}
        index
    };
    let mut host=ScalarCountHost{input:extra,input_set,index:&index,calls:max_calls,implicit_input:false};
    let result=program.run_with_host(&mut host);
    if host.implicit_input{Ok(None)}else{result.map(Some)}
}

// App roots may explicitly pass a bounded durable creation quota. Public
// typed/scoped/policy wrappers above retain their historical 0/1 grants.
pub(crate) fn run_typed_collection_impl(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    extra_handles: &[NodeId],
    scopes: &[CollectionGrant],
    create: Option<CreateGrant>,
    create_limit:usize,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
    session: Option<&mut SessionMemory>,
    authority: Option<&mut AuthorityCache>,
    app_aliases:bool,
    result_contract:ResultContract,
) -> R<ReferenceRun> {
    run_typed_collection_with_values(program,store,revision,vocabulary,extra_handles,scopes,create,create_limit,
        max_edges,max_calls,max_writes,session,authority,None,false,app_aliases,result_contract)
}

/// Point operations explicitly limit property owners to supplied references.
/// Full-scope queries keep the existing collection projection and semantics.
pub(crate) fn run_typed_point_collection(
    program: &Program, store: &mut Store, revision: u64, vocabulary: Vocabulary,
    extra_handles: &[NodeId], scopes: &[CollectionGrant],
    create: Option<CreateGrant>, create_limit: usize,
    max_edges: usize, max_calls: usize, max_writes: usize,
    result_contract:ResultContract,
) -> R<ReferenceRun> {
    if program.imports().iter().any(|i| i.alias != "refs" || !(matches!(
        (i.name.as_str(), i.parameters.as_slice(), i.returns),
        ("input", [Ty::Int], Ty::Ref)
            | ("named", [Ty::Bytes], Ty::Ref)
            | ("get", [Ty::Ref, Ty::Ref | Ty::Bytes], Ty::Ref)
            | ("set", [Ty::Ref, Ty::Ref | Ty::Bytes, Ty::Ref], Ty::Bool)
    ) || (create.is_some() && i.name == "create" && i.returns == Ty::Ref
        && i.parameters.len() <= 32
        && i.parameters.len() % 2 == 0
        && i.parameters.chunks_exact(2).all(|p|matches!(p[0],Ty::Bytes|Ty::Ref)&&p[1]==Ty::Ref))
    )) {
        return Err("point operation requires direct typed reference imports".into());
    }
    run_typed_collection_with_values(program, store, revision, vocabulary, extra_handles, scopes,
        create, create_limit, max_edges, max_calls, max_writes, None, None, None, true,true,result_contract)
}

pub(crate) fn run_typed_collection_with_values(
    program:&Program,store:&mut Store,revision:u64,vocabulary:Vocabulary,extra_handles:&[NodeId],
    scopes:&[CollectionGrant],create:Option<CreateGrant>,create_limit:usize,
    max_edges:usize,max_calls:usize,max_writes:usize,session:Option<&mut SessionMemory>,
    authority:Option<&mut AuthorityCache>,binding:Option<ValueBinding>,point:bool,app_aliases:bool,result_contract:ResultContract,
)->R<ReferenceRun>{
    run_typed_collection_with_relations(program,store,revision,vocabulary,extra_handles,scopes,create,
        create_limit,max_edges,max_calls,max_writes,session,authority,binding,point,app_aliases,&[],result_contract)
}
pub(crate) fn run_typed_collection_with_relations(
    program:&Program,store:&mut Store,revision:u64,vocabulary:Vocabulary,extra_handles:&[NodeId],
    scopes:&[CollectionGrant],create:Option<CreateGrant>,create_limit:usize,
    max_edges:usize,max_calls:usize,max_writes:usize,session:Option<&mut SessionMemory>,
    mut authority:Option<&mut AuthorityCache>,binding:Option<ValueBinding>,point:bool,app_aliases:bool,
    specs:&[RelationSpec],
    result_contract:ResultContract,
)->R<ReferenceRun>{
    let wants_categories=uses_categories(program);
    if wants_categories&&(point||session.is_some()||
        binding.as_ref().is_some_and(|b|b.readback||b.sequence.is_some()||b.slice_input.is_some())){
        return Err("category operations require ordinary collection scope".into());
    }
    // Derived category definitions and relation grants are revision-bound and
    // not part of the existing field-only cached projection.
    if wants_categories||!specs.is_empty(){authority=None;}
    if revision != store.commits()
        || extra_handles.len() > MAX_HANDLES
        || max_edges > MAX_EDGES
        || max_calls > MAX_CALLS
        || max_writes > MAX_CALLS
        || scopes.is_empty()
        || scopes.len() > 32
    {
        return Err("stale revision or collection budget".into());
    }
    if create.is_some()!=(create_limit>0)||create_limit>MAX_HANDLES||create_limit>1&&create_limit>max_calls||create.is_some_and(|g|!scopes.iter().any(|s|s.root==g.root&&s.class==g.class)){return Err("invalid collection creation grant or budget".into());}
    if point && (binding.is_some() || session.is_some() || authority.is_some()) {
        return Err("point operation cannot reuse full-scope authority".into());
    }
    if binding.is_some()&&(session.is_some()||authority.is_some()){
        return Err("value binding cannot reuse existing session authority".into());
    }
    // Optional exact joins over the graph's existing edges. The Store
    // maintains them across commits; oversized indexes remain unavailable.
    // Never broaden scope or skip the original structural/type checks.
    if binding.is_none() {
        store.prepare_incoming_tag(MARKER_STATEMENT,MAX_TAG_INDEX_LINKS);
        store.prepare_incoming_tag(ROLE_SUBJECT,MAX_TAG_INDEX_LINKS);
    }
    let values=binding.map(|b|PreparedValues::prepare(store,b,vocabulary.instance_of)).transpose()?;
    if values.as_ref().is_some_and(|v| v.quota()>0&&create.is_none()) {
        return Err("value creation requires designated durable constructor".into());
    }
    let max_edges=max_edges.checked_sub(values.as_ref().map_or(0,PreparedValues::graph_cost)).ok_or("value graph budget")?;
    let key=AuthorityKey{revision,vocabulary:[vocabulary.instance_of,vocabulary.has_field,vocabulary.value_type],
        extra:extra_handles.to_vec(),scopes:scopes.iter().map(|s|(s.root,s.class,s.writable)).collect(),
        create:create.map(|g|(g.root,g.class,create_limit)),budgets:[max_edges,max_calls,max_writes]};
    let mut seen=BTreeSet::new();
    let mut handles:Vec<_>=extra_handles.iter().copied().filter(|n|seen.insert(*n)).collect();
    let input_prefix=if handles.len()!=extra_handles.len(){
        if !app_aliases{return Err("duplicate collection handles".into());}
        Some(extra_handles.to_vec())
    }else{None};
    if let Some(prepared)=authority.as_deref_mut().and_then(|cache|cache.find(&key)){
        return run_prepared_with_values(program,store,&prepared.handles,prepared.ids,prepared.slots,
            prepared.fields,max_calls,max_writes,prepared.constructor,None,session,None,input_prefix,RelationSlots::new(),None,result_contract);
    }
    let mut include = |node| -> R<()> {
        if seen.insert(node) {
            if handles.len() >= MAX_HANDLES {
                return Err("collection handle budget".into());
            }
            handles.push(node);
        }
        Ok(())
    };
    let mut reader = Reader {
        policy: None,
        graph: store.graph(),
        default_predicate:store.symbols().resolve(APP_DEFAULT_RELATION),
        remaining: max_edges,
        cache: BTreeMap::new(),
        semantic_cache:BTreeSet::new(),
        semantic_incoming:BTreeMap::new(),
    };
    validate_vocabulary(&mut reader, vocabulary)?;
    let mut roots = BTreeSet::new();
    let mut owners = BTreeSet::new();
    let mut grants = Vec::new();
    let mut relation_owners=BTreeMap::new();
    let mut categories=wants_categories.then(CategoryContext::default);
    let mut scoped_classes=BTreeSet::new();
    let mut constructor_defaults=BTreeSet::new();
    for &grant in scopes {
        if grant.class == grant.root || !roots.insert(grant.root) {
            return Err("invalid or duplicate collection root".into());
        }
        reader.semantic_node(grant.root)?;
        reader.semantic_node(grant.class)?;
        if wants_categories{scoped_classes.insert(grant.class);}
        let mut fields = BTreeSet::new();
        for fact in reader.facts(grant.class)? {
            if fact.predicate == vocabulary.has_field && !fields.insert(fact.value) {
                return Err("ambiguous collection field declaration".into());
            }
        }
        // An empty field list still grants only the members, never a property.
        if fields.len() > 32 {
            return Err("collection supports at most 32 declared fields".into());
        }
        for &field in &fields {
            reader.semantic_node(field)?;
            if [
                vocabulary.instance_of,
                vocabulary.has_field,
                vocabulary.value_type,
            ]
            .contains(&field)
            {
                return Err("collection field is a schema predicate".into());
            }
            let ty=reader.required(field, vocabulary.value_type)?.value;
            if let Some(context)=categories.as_mut(){
                let contract=ConditionContract{subject:grant.class,target:ty,relation:false};
                if context.contracts.insert(field,contract).is_some_and(|old|old!=contract){
                    return Err("ambiguous category field contract".into());
                }
            }
            include(field)?;
            if create.is_some_and(|g|g.root==grant.root&&g.class==grant.class){
                if let Some(default)=reader.declared_default(vocabulary,field,ty)?{
                    constructor_defaults.insert(default);
                }
            }
        }
        let members = if point {
            // The graph's existing adjacency set answers each membership
            // directly; an absent edge grants no property slots.
            reader.charge(extra_handles.len())?;
            let mut selected: Vec<_> = extra_handles.iter().copied()
                .filter(|owner| reader.graph.exists(grant.root, *owner)).collect();
            selected.sort_unstable();
            selected.dedup();
            selected
        } else {
            reader.outgoing(grant.root)?
        };
        if members
            .len()
            .checked_mul(fields.len())
            .and_then(|n| n.checked_add(grants.len()))
            .is_none_or(|n| n > MAX_HANDLES)
        {
            return Err("collection grant budget".into());
        }
        for owner in members {
            if !owners.insert(owner) {
                return Err("overlapping collection membership".into());
            }
            reader.semantic_node(owner)?;
            if reader.required(owner, vocabulary.instance_of)?.value != grant.class {
                return Err("collection contains a member of the wrong class".into());
            }
            include(owner)?;
            if let Some(context)=categories.as_mut(){context.owners.insert(owner,grant.class);}
            if !specs.is_empty() && relation_owners.insert(owner,(grant.class,grant.writable)).is_some(){
                return Err("overlapping standalone relation scope".into());
            }
            for &field in &fields {
                let (view, _) = reader.property(vocabulary, owner, field)?;
                include(view.value)?;
                // Exact value lookups never confer authority to replace the
                // record identity; normal typed fields retain their scope.
                let immutable_identity=if let Some(v)=&values{
                    v.kind()==reader.required(field,vocabulary.value_type)?.value
                }else{false};
                grants.push(FieldGrant {
                    owner,
                    field,
                    writable: grant.writable&&!immutable_identity,
                });
            }
        }
    }
    // Typed defaults of a granted constructor are visible as values of
    // the new objects, never as newly granted property owners. Append after
    // ordinary discovery so existing explicit argument ordinals are stable.
    for default in constructor_defaults{include(default)?;}
    let relations=if specs.is_empty(){RelationSlots::new()}else{
        let source=store.symbols().resolve(APP_RELATION_SOURCE).ok_or("missing standalone relation vocabulary")?;
        prepare_relations(&mut reader,vocabulary,source,specs,&handles,&relation_owners)?
    };
    if let Some(context)=categories.as_mut(){
        for spec in specs{
            if !scoped_classes.contains(&spec.subject){continue;}
            let contract=ConditionContract{subject:spec.subject,target:spec.target,relation:true};
            if context.contracts.insert(spec.predicate,contract).is_some(){
                return Err("ambiguous category relation contract".into());
            }
        }
        prepare_categories(&mut reader,vocabulary,&handles,context)?;
    }
    let remaining = reader.remaining;
    // The graph has not changed; transfer facts and semantic checks already
    // paid for during collection discovery instead of querying them twice.
    let prepared=(std::mem::take(&mut reader.cache),std::mem::take(&mut reader.semantic_cache));
    drop(reader);
    run_typed_creation_impl(
        program, store, revision, vocabulary, &handles, &grants, create, false, create_limit,
        remaining, max_calls, max_writes, None, session, Some(prepared), authority.map(|a|(a,key)), values,input_prefix,relations,categories,result_contract,
    )
}

// Decode only the scoped objects' condition descriptors. The same graph
// role-binding primitive is used here as for ordinary statement internals,
// but these descriptors have no statement marker or member/subject link.
// The existing Reader budget accounts for every traversed adjacency.
fn prepare_categories(reader:&mut Reader<'_, '_>,vocab:Vocabulary,handles:&[NodeId],
    context:&mut CategoryContext,
)->R<()>{
    reader.charge(handles.len())?;
    for &node in handles{
        reader.semantic_node(node)?;
        if let Some(fact)=reader.single(node,vocab.instance_of)?{context.types.insert(node,fact.value);}
    }
    let mut visit=VisitLog::new();
    for &owner in context.owners.keys(){
        let mut terms=Vec::new();
        for binding in reader.outgoing(owner)?{
            if !reader.graph.exists(binding,ROLE_CONDITION){continue;}
            if terms.len()>=MAX_CATEGORY_TERMS{return Err("category condition budget".into());}
            reader.charge(reader.graph.out_degree(binding))?;
            let condition=decode_binding(reader.graph,binding,&mut visit).ok_or("invalid category condition binding")?;
            if condition.role!=ROLE_CONDITION||reader.graph.in_degree(binding)!=1
                ||is_experiment_kernel(condition.value)||is_statement(reader.graph,condition.value)
                ||reader.graph.in_degree(condition.value)!=1{
                return Err("invalid category condition descriptor".into());
            }
            let children=reader.outgoing(condition.value)?;
            if children.len()!=2{return Err("invalid category condition shape".into());}
            let mut predicate=None;
            let mut target=None;
            for child in children{
                reader.charge(reader.graph.out_degree(child))?;
                let part=decode_binding(reader.graph,child,&mut visit).ok_or("invalid category condition term")?;
                if reader.graph.in_degree(child)!=1||is_experiment_kernel(part.value)||is_statement(reader.graph,part.value){
                    return Err("invalid category condition endpoint".into());
                }
                match part.role{
                    ROLE_PREDICATE if predicate.is_none()=>predicate=Some(part.value),
                    ROLE_OBJECT if target.is_none()=>target=Some(part.value),
                    _=>return Err("ambiguous category condition".into()),
                }
            }
            terms.push((predicate.ok_or("missing category predicate")?,target.ok_or("missing category target")?));
        }
        if !terms.is_empty(){
            terms.sort_unstable();
            context.definitions.insert(owner,terms);
        }
    }
    Ok(())
}

// Ordinary semantic facts are selected by the exact declared endpoints and
// existing owner collection scope; no relation is inferred from an absent field.
fn prepare_relations(reader:&mut Reader<'_, '_>,vocab:Vocabulary,source_predicate:NodeId,
    specs:&[RelationSpec],handles:&[NodeId],owners:&BTreeMap<NodeId,(NodeId,bool)>,
)->R<RelationSlots>{
    let mut slots=RelationSlots::new();
    let mut seen=BTreeSet::new();
    reader.semantic_node(source_predicate)?;
    for spec in specs{
        for node in [spec.predicate,spec.subject,spec.target]{reader.semantic_node(node)?;}
        if !seen.insert(spec.predicate)||!handles.contains(&spec.predicate)
            ||reader.required(spec.predicate,source_predicate)?.value!=spec.subject
            ||reader.required(spec.predicate,vocab.value_type)?.value!=spec.target{
            return Err("invalid standalone relation contract".into());
        }
        let mut targets=BTreeSet::new();
        for &node in handles{
            if reader.single(node,vocab.instance_of)?.is_some_and(|f|f.value==spec.target){
                targets.insert(node);
            }
        }
        for (&owner,&(class,writable)) in owners{
            if class!=spec.subject{continue;}
            reader.charge(targets.len())?;
            if slots.len().saturating_add(targets.len())>MAX_HANDLES{return Err("standalone relation scope budget".into());}
            let facts:Vec<_>=reader.facts(owner)?.iter().filter(|f|f.predicate==spec.predicate).copied().collect();
            let mut existing=BTreeMap::new();
            for fact in facts{
                reader.semantic_node(fact.value)?;
                if reader.required(fact.value,vocab.instance_of)?.value!=spec.target{
                    return Err("standalone relation target type mismatch".into());
                }
                if existing.insert(fact.value,reader.override_address(fact.binding)?).is_some(){
                    return Err("duplicate standalone relation fact".into());
                }
            }
            for &target in &targets{
                let initial=existing.get(&target).copied();
                slots.insert((owner,spec.predicate,target),RelationSlot{initial,current:initial.is_some(),writable});
            }
        }
    }
    Ok(slots)
}

/// As above, optionally allow one durable instance creation. The guest
/// calls refs.create(Bytes)->Int with little-endian (field,value) u16
/// handle pairs. The new handle can be read or written within this run.
/// No new identity is returned if the invocation fails.
pub fn run_typed_creation(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    create: Option<CreateGrant>,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<ReferenceRun> {
    run_typed_creation_impl(
        program, store, revision, vocabulary, handles, grants, create, false, usize::from(create.is_some()), max_edges, max_calls,
        max_writes, None, None, None, None, None,None,RelationSlots::new(),None,ResultContract::Legacy,
    )
}

/// Create one invocation-scoped object. It can cross internal function
/// boundaries; only refs.retain(handle) publishes it to the granted root.
/// Otherwise the allocation and its fields are discarded on return, and
/// the result's handle table contains no identity for the temporary object.
pub fn run_typed_scoped_creation(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    create: CreateGrant,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<ReferenceRun> {
    run_typed_creation_impl(
        program,
        store,
        revision,
        vocabulary,
        handles,
        grants,
        Some(create),
        true,
        1,
        max_edges,
        max_calls,
        max_writes,
        None,
        None,
        None,
        None,
        None,
        None,
        RelationSlots::new(),
        None,
        ResultContract::Legacy,
    )
}

/// Trusted, deterministic selection policy. Each row is an eight-byte
/// little-endian nominal type identity. Return one 0/1 byte per row.
/// The host still enforces visible identity, exact type, and write authority.
pub trait TargetPolicy {
    fn matching_targets(&mut self, expected: Bytes, types: Bytes) -> R<Bytes>;
    /// Return three value endpoint indices per six-endpoint fact row.
    fn decode_operations(&mut self, _data: Bytes) -> R<Bytes> {
        Err("operation decoder unavailable".into())
    }
    fn encode_operations(&mut self, _rows: Bytes) -> R<Bytes> {
        Err("operation encoder unavailable".into())
    }
    fn decode_facts(&mut self, _roles: Bytes, _rows: Bytes) -> R<Bytes> {
        Err("fact decoder unavailable".into())
    }
    /// Generate the bounded allocation/edge layout for an authorized constructor.
    fn construction_plan(&mut self, _fields: usize, _durable: bool) -> R<Bytes> {
        Err("construction plan unavailable".into())
    }
    /// Produce ordered [disconnect, row, connect, row] records for changed rows.
    fn replacement_plan(&mut self, _rows: Bytes) -> R<Bytes> {
        Err("replacement plan unavailable".into())
    }
}

impl TargetPolicy for Program {
    fn matching_targets(&mut self, expected: Bytes, types: Bytes) -> R<Bytes> {
        match self.call_export(
            "matching_targets",
            &[Val::Bytes(expected), Val::Bytes(types)],
        )? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid target policy result type".into()),
        }
    }
    fn decode_operations(&mut self, data: Bytes) -> R<Bytes> {
        match self.call_export("decode_operations", &[Val::Bytes(data)])? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid operation decoder type".into()),
        }
    }
    fn encode_operations(&mut self, rows: Bytes) -> R<Bytes> {
        match self.call_export("encode_operations", &[Val::Bytes(rows)])? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid operation encoding type".into()),
        }
    }
    fn decode_facts(&mut self, roles: Bytes, rows: Bytes) -> R<Bytes> {
        match self.call_export("decode_facts", &[Val::Bytes(roles), Val::Bytes(rows)])? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid fact decoder type".into()),
        }
    }
    fn construction_plan(&mut self, fields: usize, durable: bool) -> R<Bytes> {
        match self.call_export(
            "construction_plan",
            &[Val::Int(fields as i64), Val::Bool(durable)],
        )? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid construction plan type".into()),
        }
    }
    fn replacement_plan(&mut self, rows: Bytes) -> R<Bytes> {
        match self.call_export("replacement_plan", &[Val::Bytes(rows)])? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid replacement plan type".into()),
        }
    }
}

/// Opt-in self-hosted contract selection. The ordinary graph reader and
/// transaction adapter remain authoritative for storage and permissions.
/// No fallback to Rust selection on a policy failure.
pub fn run_typed_creation_with_policy(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    create: Option<CreateGrant>,
    scoped: bool,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
    policy: &mut dyn TargetPolicy,
) -> R<ReferenceRun> {
    run_typed_creation_impl(
        program,
        store,
        revision,
        vocabulary,
        handles,
        grants,
        create,
        scoped,
        usize::from(create.is_some()),
        max_edges,
        max_calls,
        max_writes,
        Some(policy),
        None,
        None,
        None,
        None,
        None,
        RelationSlots::new(),
        None,
        ResultContract::Legacy,
    )
}

const POLICY_CHUNK: usize = 256;
const POLICY_ROWS: usize = 65_536;

// The index is invocation-local and contains only graph-derived type facts.
// Reuse one target set per nominal type rather than scanning for each field.
struct Targets<'a> {
    types: &'a BTreeMap<NodeId, NodeId>,
    fields: &'a BTreeSet<NodeId>,
    cache: BTreeMap<NodeId, BTreeSet<NodeId>>,
    remaining_rows: usize,
}
impl Targets<'_> {
    fn select(
        &mut self,
        ty: NodeId,
        policy: &mut Option<&mut dyn TargetPolicy>,
    ) -> R<BTreeSet<NodeId>> {
        if let Some(cached) = self.cache.get(&ty) {
            return Ok(cached.clone());
        }
        let mut targets = BTreeSet::new();
        if let Some(policy) = policy.as_deref_mut() {
            let rows: Vec<_> = self
                .types
                .iter()
                .filter(|(n, _)| !self.fields.contains(n))
                .collect();
            self.remaining_rows = self
                .remaining_rows
                .checked_sub(rows.len())
                .ok_or("target policy row budget")?;
            let expected = Bytes::new(&ty.0.to_le_bytes())?;
            for chunk in rows.chunks(POLICY_CHUNK) {
                let data: Vec<_> = chunk.iter().flat_map(|(_, t)| t.0.to_le_bytes()).collect();
                let mask = policy.matching_targets(expected.clone(), Bytes::new(&data)?)?;
                if mask.as_slice().len() != chunk.len() {
                    return Err("invalid target policy mask length".into());
                }
                for ((node, actual), flag) in chunk.iter().zip(mask.as_slice()) {
                    match flag {
                        0 => {}
                        1 if **actual == ty => {
                            targets.insert(**node);
                        }
                        _ => return Err("invalid or unauthorized target policy selection".into()),
                    }
                }
            }
        } else {
            targets.extend(
                self.types
                    .iter()
                    .filter(|(n, t)| **t == ty && !self.fields.contains(n))
                    .map(|(&n, _)| n),
            );
        }
        self.cache.insert(ty, targets.clone());
        Ok(targets)
    }
}

fn run_typed_creation_impl(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    create: Option<CreateGrant>,
    scoped: bool,
    create_limit:usize,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
    policy: Option<&mut dyn TargetPolicy>,
    session: Option<&mut SessionMemory>,
    prepared: Option<(BTreeMap<NodeId,Vec<Fact>>,BTreeSet<NodeId>)>,
    authority: Option<(&mut AuthorityCache,AuthorityKey)>,
    values:Option<PreparedValues>,
    input_prefix:Option<Vec<NodeId>>,
    relations:RelationSlots,
    categories:Option<CategoryContext>,
    result_contract:ResultContract,
) -> R<ReferenceRun> {
    if revision != store.commits()
        || handles.len() > MAX_HANDLES
        || grants.len() > MAX_HANDLES
        || max_edges > MAX_EDGES
        || max_calls > MAX_CALLS
        || max_writes > MAX_CALLS
    {
        return Err("stale revision or typed reference budget".into());
    }
    if create.is_some()!=(create_limit>0)||create_limit>1&&(scoped||policy.is_some()||create_limit>max_calls||create_limit>MAX_HANDLES.saturating_sub(handles.len())){return Err("invalid durable creation budget".into());}
    let graph = store.graph();
    let voc = [
        vocabulary.instance_of,
        vocabulary.has_field,
        vocabulary.value_type,
    ];
    if voc.iter().copied().collect::<BTreeSet<_>>().len() != 3
        || voc
            .iter()
            .any(|&n| !graph.node_exists(n) || is_experiment_kernel(n) || is_statement(graph, n))
    {
        return Err("invalid property vocabulary".into());
    }
    let ids: BTreeMap<_, _> = handles
        .iter()
        .enumerate()
        .map(|(i, &n)| (n, i as i64 + 1))
        .collect();
    if ids.len() != handles.len()
        || handles.iter().any(|&n| {
            !graph.node_exists(n)
                || is_experiment_kernel(n)
                || is_statement(graph, n)
                || voc.contains(&n)
        })
    {
        return Err("invalid typed reference handles".into());
    }
    let (cache,semantic_cache)=prepared.unwrap_or_default();
    let mut reader = Reader {
        policy,
        graph,
        default_predicate:store.symbols().resolve(APP_DEFAULT_RELATION),
        remaining: max_edges,
        cache,
        semantic_cache,
        semantic_incoming:BTreeMap::new(),
    };
    validate_vocabulary(&mut reader, vocabulary)?;
    let mut types = BTreeMap::new();
    for &node in handles {
        reader.semantic_node(node)?;
        if let Some(f) = reader.single(node, vocabulary.instance_of)? {
            types.insert(node, f.value);
        }
    }
    if let Some(v)=&values{
        reader.semantic_node(v.kind())?;
        for node in v.existing_inputs(){
            reader.semantic_node(node)?;
            if reader.single(node,vocabulary.instance_of)?.map(|f|f.value)!=Some(v.kind()){
                return Err("value domain nominal identity mismatch".into());
            }
        }
    }
    let mut slots = BTreeMap::new();
    let mut bindings = BTreeSet::new();
    let mut field_ids: BTreeSet<_> = grants.iter().map(|g| g.field).collect();
    let declared = if let Some(g) = create {
        reader.semantic_node(g.class)?;
        reader.semantic_node(g.root)?;
        if voc.contains(&g.class)
            || voc.contains(&g.root)
            || g.root == g.class
            || ids.contains_key(&g.root)
        {
            return Err("constructor requires a separate host-owned root".into());
        }
        let mut declared = BTreeSet::new();
        for fact in reader.facts(g.class)? {
            if fact.predicate == vocabulary.has_field && !declared.insert(fact.value) {
                return Err("duplicate constructor field declaration".into());
            }
        }
        if declared.is_empty()
            || declared.len() > 32
            || declared
                .iter()
                .any(|f| !ids.contains_key(f) || voc.contains(f))
        {
            return Err("constructor requires 1..32 visible declared fields".into());
        }
        field_ids.extend(&declared);
        Some(declared)
    } else {
        None
    };
    let mut remaining_targets = MAX_HANDLES * 4;
    let mut selector = Targets {
        types: &types,
        fields: &field_ids,
        cache: BTreeMap::new(),
        remaining_rows: POLICY_ROWS,
    };
    for g in grants {
        if !ids.contains_key(&g.owner)
            || !ids.contains_key(&g.field)
            || field_ids.contains(&g.owner)
        {
            return Err("invalid field grant".into());
        }
        let (view, actual) = reader.property(vocabulary, g.owner, g.field)?;
        let ty = view.value_type;
        if g.writable&&values.as_ref().is_some_and(|v|v.kind()==ty){
            return Err("value identity field is immutable".into());
        }
        let targets = selector.select(ty, &mut reader.policy)?;
        remaining_targets = remaining_targets
            .checked_sub(targets.len())
            .ok_or("typed target budget")?;
        let location=if let Some(fact)=actual{
            if !bindings.insert(fact.binding){return Err("duplicate typed property binding".into());}
            if g.writable {
                if let Some(default)=reader.declared_default(vocabulary,g.field,ty)? {
                    if reader.policy.is_some(){return Err("typed policy cannot reset shared default".into());}
                    let address=reader.override_address(fact.binding)?;
                    if [address.statement,address.binders[0],address.binders[1],address.binders[2]]
                        .iter().any(|&n|!store.symbols().labels_of(n).is_empty()){
                        return Err("named structural override cannot be removed".into());
                    }
                    SlotLocation::Override{address,default}
                }else{SlotLocation::Stored(fact.binding)}
            }else{SlotLocation::Stored(fact.binding)}
        }else{
            if reader.policy.is_some(){return Err("typed policy cannot materialize deferred field".into());}
            SlotLocation::Deferred{owner:g.owner,field:g.field}
        };
        if !targets.contains(&view.value)
            || slots
                .insert(
                    (g.owner, g.field),
                    Slot {
                        location,
                        initial: view.value,
                        current: view.value,
                        writable: g.writable,
                        targets,
                        target_class:reader.policy.is_none().then_some(ty),
                    },
                )
                .is_some()
        {
            return Err("invalid or duplicate typed property".into());
        }
    }
    let constructor = if let (Some(g), Some(declared)) = (create, declared) {
        let mut fields = BTreeMap::new();
        let mut defaults=BTreeMap::new();
        for field in declared {
            reader.semantic_node(field)?;
            let ty = reader.required(field, vocabulary.value_type)?.value;
            reader.semantic_node(ty)?;
            let dynamic=values.as_ref().is_some_and(|v|v.fields.contains(&field));
            if values.as_ref().is_some_and(|v| (v.kind()==ty)!=dynamic) {
                return Err("value constructor field type or grant mismatch".into());
            }
            let targets = if dynamic{BTreeSet::new()}else{selector.select(ty,&mut reader.policy)?};
            let target_count=if dynamic{4}else{targets.len()};
            remaining_targets = remaining_targets
                .checked_sub(target_count.checked_mul(create_limit).ok_or("typed target budget")?)
                .ok_or("typed target budget")?;
            if targets.is_empty()&&!dynamic {
                return Err("constructor has no valid visible value".into());
            }
            if reader.policy.is_none()&&!dynamic{
                if let Some(default)=reader.declared_default(vocabulary,field,ty)?{
                    if targets.contains(&default){defaults.insert(field,default);}
                }
            }
            fields.insert(field, targets);
        }
        if values.as_ref().is_some_and(|v|v.fields.iter().any(|f|!fields.contains_key(f))){
            return Err("value field outside constructor".into());
        }
        Some(Constructor {
            class: g.class,
            instance_of: vocabulary.instance_of,
            root: g.root,
            scoped,
            remaining:create_limit,
            fields,
            defaults,
        })
    } else {
        None
    };
    let policy = reader.policy.take();
    drop(reader);
    drop(selector);
    if let Some((cache,key))=authority {
        cache.remember(key,PreparedAuthority{handles:handles.to_vec(),ids:ids.clone(),slots:slots.clone(),
            fields:field_ids.clone(),constructor:constructor.clone()});
    }
    run_prepared_with_values(
        program,store,handles,ids,slots,field_ids,max_calls,max_writes,constructor,policy,session,values,input_prefix,relations,categories,result_contract,
    )
}

#[cfg(test)]
mod target_tests {
    use super::*;

    #[test]
    fn policy_chunks_cache_and_excludes_structural_fields() -> R<()> {
        struct Counted {
            program: Program,
            calls: usize,
        }
        impl TargetPolicy for Counted {
            fn matching_targets(&mut self, expected: Bytes, types: Bytes) -> R<Bytes> {
                self.calls += 1;
                self.program.matching_targets(expected, types)
            }
        }
        let ty = NodeId(u64::MAX);
        let other = NodeId(42);
        let types: BTreeMap<_, _> = (1..=600)
            .map(|n| (NodeId(n), if n % 2 == 0 { ty } else { other }))
            .collect();
        let fields = [NodeId(2), NodeId(4)].into_iter().collect();
        let mut policy = Counted {
            program: crate::compiler::check_source(include_str!(
                "../../../examples/bootstrap/reference_contract.bina"
            ))?,
            calls: 0,
        };
        {
            let mut active: Option<&mut dyn TargetPolicy> = Some(&mut policy);
            let mut selector = Targets {
                types: &types,
                fields: &fields,
                cache: BTreeMap::new(),
                remaining_rows: 598,
            };
            let expected: BTreeSet<_> = (6..=600).step_by(2).map(NodeId).collect();
            assert_eq!(selector.select(ty, &mut active)?, expected);
            assert_eq!(selector.select(ty, &mut active)?, expected);
            assert_eq!(selector.remaining_rows, 0);
            assert!(selector.select(other, &mut active).is_err());
        }
        assert_eq!(policy.calls, 3);
        Ok(())
    }
}
