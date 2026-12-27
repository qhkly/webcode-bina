//! Scoped node-reference operations. The graph owns identity and values;
//! an invocation carries only local handles and a bounded write overlay.
use crate::compiler::{Bytes, HostImports, Import, Program, Ty, Val};
use crate::typed_reference_io::TargetPolicy;
use binary_core::NodeId;
use binary_pattern::{kernel::{MARKER_STATEMENT, ROLE_CONDITION, ROLE_OBJECT, ROLE_PREDICATE, ROLE_SUBJECT}, statement::bind};
use binary_storage::{ChangeSet, ChangeSetBuilder, CommitInfo, Op, Store};
use binary_symbol::normalize;
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, String>;
pub(crate) const MAX_HANDLES: usize = 4096;
pub(crate) const MAX_CALLS: usize = 4096;
const MAX_NAME_BYTES: usize = 256;
const MAX_NAME_BINDINGS: usize = 16_384;

/// A dedicated value slot: owner -> slot -> value.
/// The host grants access to this exact pair; writable is not guest-controlled.
#[derive(Clone, Copy, Debug)]
pub struct SlotGrant<'a> {
    pub owner: NodeId,
    pub slot: NodeId,
    pub writable: bool,
    /// Trusted host-selected values satisfying this slot's contract.
    pub targets: &'a [NodeId],
}

#[derive(Clone,Copy)]
pub(crate) struct FactAddress {
    pub(crate) statement:NodeId,
    pub(crate) binders:[NodeId;3],
    pub(crate) value_binding:NodeId,
}
// Bounded invocation overlay for ordinary multi-valued graph facts.
// No membership index or extra storage format is persisted.
pub(crate) type RelationSlots=BTreeMap<(NodeId,NodeId,NodeId),RelationSlot>;
pub(crate) struct RelationSlot {
    pub(crate) initial:Option<FactAddress>,
    pub(crate) current:bool,
    pub(crate) writable:bool,
}

// The category is an ordinary durable object. Its condition descriptor nodes
// are not statements and have no subject/member edges. Only these bounded
// invocation views are copied out of the graph; membership is never stored.
pub(crate) const MAX_CATEGORY_TERMS:usize=32;
pub(crate) type CategoryTerms=Vec<(NodeId,NodeId)>;
#[derive(Clone,Copy,PartialEq,Eq)]
pub(crate) struct ConditionContract {
    pub(crate) subject:NodeId,
    pub(crate) target:NodeId,
    pub(crate) relation:bool,
}
#[derive(Default)]
pub(crate) struct CategoryContext {
    pub(crate) owners:BTreeMap<NodeId,NodeId>,
    pub(crate) types:BTreeMap<NodeId,NodeId>,
    pub(crate) contracts:BTreeMap<NodeId,ConditionContract>,
    pub(crate) definitions:BTreeMap<NodeId,CategoryTerms>,
}
impl CategoryContext {
    fn subject_type(&self,terms:&[(NodeId,NodeId)])->R<NodeId>{
        if terms.is_empty()||terms.len()>MAX_CATEGORY_TERMS{return Err("invalid category condition count".into());}
        let mut subject=None;
        let mut seen=BTreeSet::new();
        for &(predicate,target) in terms{
            let contract=self.contracts.get(&predicate).ok_or("category condition predicate outside granted scope")?;
            if self.types.get(&target)!=Some(&contract.target){return Err("category condition target outside granted type".into());}
            if subject.is_some_and(|s|s!=contract.subject)||!seen.insert((predicate,target)){
                return Err("incompatible or duplicate category condition".into());
            }
            subject=Some(contract.subject);
        }
        subject.ok_or("empty category".into())
    }
}
pub(crate) fn uses_categories(program:&Program)->bool{
    program.imports().iter().any(|i|i.alias=="refs"&&matches!(i.name.as_str(),"define_category"|"category_matches"))
}
#[derive(Clone,Copy)]
pub(crate) enum SlotLocation {
    Stored(NodeId),
    Override{address:FactAddress,default:NodeId},
    // A checked class default is a logical value, not an existing edge.
    Deferred { owner: NodeId, field: NodeId },
}

#[derive(Clone)]
pub(crate) struct Slot {
    pub(crate) location: SlotLocation,
    pub(crate) initial: NodeId,
    pub(crate) current: NodeId,
    pub(crate) writable: bool,
    pub(crate) targets: BTreeSet<NodeId>,
    // Only typed authority can admit an exact-class node created durably
    // by this invocation; raw authority remains a closed target set.
    pub(crate) target_class:Option<NodeId>,
}

/// The constructor is derived from the authoritative class declarations.
#[derive(Clone)]
pub(crate) struct Constructor {
    pub(crate) class: NodeId,
    pub(crate) instance_of: NodeId,
    pub(crate) root: NodeId,
    pub(crate) scoped: bool,
    pub(crate) remaining:usize,
    pub(crate) fields: BTreeMap<NodeId, BTreeSet<NodeId>>,
    pub(crate) defaults:BTreeMap<NodeId,NodeId>,
}

/// An explicit application result contract, checked before graph/session commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResultContract { Legacy, Utf8Text, Record }

/// Only a successful invocation returns new, committed object identities.
#[derive(Debug)]
pub struct ReferenceRun {
    pub value: Val,
    pub(crate) record: Option<Vec<(String,Val)>>,
    pub commit: Option<CommitInfo>,
    /// Index 0 is handle 1; handles are local to this invocation.
    pub handles: Vec<NodeId>,
}

// An ephemeral view of only the granted identities. The existing symbol
// codec is authoritative for display-name lookup, never for type checking.
pub(crate) fn visible_names(store: &Store, handles: &[NodeId]) -> R<BTreeMap<String, BTreeSet<NodeId>>> {
    let mut remaining = MAX_NAME_BINDINGS;
    let mut names: BTreeMap<String, BTreeSet<NodeId>> = BTreeMap::new();
    for &id in handles {
        let labels = store.symbols().labels_of(id);
        remaining = remaining
            .checked_sub(labels.len())
            .ok_or("name lookup binding budget")?;
        for label in labels {
            // Grammar persistence preserves homonyms as qualified labels.
            // Recover their display name only when the encoded identity agrees.
            if label.len() > MAX_NAME_BYTES + 21 {
                continue;
            }
            let display = match crate::persist::split_homonym_binding(label) {
                Some((display, encoded)) if encoded == id => display,
                Some(_) => continue,
                None => label.clone(),
            };
            if display.len() > MAX_NAME_BYTES || display.chars().any(char::is_control) {
                continue;
            }
            let key = normalize(&display);
            if !key.is_empty() {
                names.entry(key).or_default().insert(id);
            }
        }
    }
    Ok(names)
}

pub(crate) fn resolve_visible_name(names:&BTreeMap<String,BTreeSet<NodeId>>,bytes:&[u8],allowed:impl Fn(NodeId)->bool)->R<NodeId>{
    if bytes.is_empty() || bytes.len()>MAX_NAME_BYTES{return Err("invalid semantic name length".into());}
    let label=std::str::from_utf8(bytes).map_err(|_|"invalid UTF-8 semantic name")?;
    if label.chars().any(char::is_control){return Err("invalid semantic name".into());}
    let key=normalize(label);
    let mut candidates=names.get(&key).into_iter().flatten().copied().filter(|id|allowed(*id));
    let first=candidates.next().ok_or("unknown or ungranted semantic name")?;
    if candidates.next().is_some(){return Err("ambiguous semantic name in granted scope".into());}
    Ok(first)
}

/// Volatile memory owned by one trusted, exclusive-store session. Bina chooses
/// layout and update rules. Host only provides bounds and commit staging.
pub(crate) struct SessionMemory {
    cells: Option<Box<[i64]>>,
    generation:u64,
    tokens: Vec<NodeId>,
    ids: BTreeMap<NodeId, i64>,
}
fn next_cache_generation()->u64{
    static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_update(std::sync::atomic::Ordering::Relaxed,std::sync::atomic::Ordering::Relaxed,|n|n.checked_add(1)).unwrap_or(0)
}
impl Default for SessionMemory{
    fn default()->Self{Self{cells:None,generation:next_cache_generation(),tokens:Vec::new(),ids:BTreeMap::new()}}
}
impl SessionMemory {
    pub(crate) fn clear(&mut self) { *self = Self::default(); }
}
struct MemoryTxn<'a> {
    base: &'a mut SessionMemory,
    allocated: Option<Box<[i64]>>,
    writes: BTreeMap<usize, i64>,
    tokens: Vec<NodeId>,
    ids: BTreeMap<NodeId, i64>,
    invalidated: bool,
}
impl<'a> MemoryTxn<'a> {
    fn new(base: &'a mut SessionMemory) -> Self {
        Self { base, allocated: None, writes: BTreeMap::new(), tokens: Vec::new(), ids: BTreeMap::new(), invalidated: false }
    }
    fn len(&self) -> Option<usize> { self.allocated.as_ref().or(self.base.cells.as_ref()).map(|a|a.len()) }
    fn get(&self, i: usize) -> R<i64> {
        let v=self.allocated.as_ref().or(self.base.cells.as_ref()).and_then(|a|a.get(i)).ok_or("cache index outside allocation")?;
        Ok(*self.writes.get(&i).unwrap_or(v))
    }
    fn token(&mut self,n:NodeId) -> R<i64> {
        if let Some(i)=self.base.ids.get(&n).or(self.ids.get(&n)) { return Ok(*i); }
        let len=self.base.tokens.len()+self.tokens.len();
        if len>=65_536 {return Err("cache token limit".into());}
        let id=len as i64+1;
        self.tokens.push(n);
        self.ids.insert(n,id);
        Ok(id)
    }
    fn node(&self,id:i64)->R<NodeId>{
        let i=usize::try_from(id).ok().and_then(|n|n.checked_sub(1)).ok_or("invalid cache token")?;
        if i<self.base.tokens.len(){Ok(self.base.tokens[i])}
        else{self.tokens.get(i-self.base.tokens.len()).copied().ok_or("invalid cache token".into())}
    }
    fn commit(mut self){
        if self.invalidated {self.base.clear();return;}
        if self.allocated.is_some()||!self.writes.is_empty()||!self.tokens.is_empty(){self.base.generation=next_cache_generation();}
        if let Some(cells)=self.allocated.take(){self.base.cells=Some(cells);}
        if let Some(cells)=self.base.cells.as_mut(){
            for (i,v) in self.writes {cells[i]=v;}
        }
        self.base.tokens.append(&mut self.tokens);
        self.base.ids.append(&mut self.ids);
    }
}

struct ReferenceEffects<'a,'m> {
    values:Option<crate::value_domain::PreparedValues>,
    policy: Option<&'a mut dyn TargetPolicy>,
    handles: Vec<NodeId>,
    // App argument positions can alias one canonical identity.
    input_prefix: Option<(Vec<NodeId>, usize)>,
    names: BTreeMap<String, BTreeSet<NodeId>>,
    builder: ChangeSetBuilder,
    constructor: Option<Constructor>,
    pending: Option<(NodeId, NodeId)>,
    created_durable:BTreeMap<NodeId,NodeId>,
    allow_retain: bool,
    ids: BTreeMap<NodeId, i64>,
    slots: BTreeMap<(NodeId, NodeId), Slot>,
    relations:RelationSlots,
    categories:Option<CategoryContext>,
    // Derived only from validated invocation slots, never persisted.
    query_index: Option<BTreeMap<NodeId, BTreeMap<NodeId, BTreeSet<NodeId>>>>,
    calls: usize,
    writes: usize,
    native_read_only:bool,
    slot_ids: BTreeSet<NodeId>,
    scratch: Option<Box<[i64]>>,
    memory: Option<MemoryTxn<'m>>,
    original_handle_count: usize,
    result_contract: ResultContract,
    record: Option<Vec<(String,Val)>>,
}

impl ReferenceEffects<'_,'_> {
    fn node(&self, handle: i64) -> R<NodeId> {
        usize::try_from(handle)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| self.handles.get(n))
            .copied()
            .ok_or_else(|| "invalid reference handle".into())
    }
    fn input_node(&self, index: i64) -> R<NodeId> {
        if let Some((positions, duplicates)) = &self.input_prefix {
            if let Some(node) = usize::try_from(index).ok().and_then(|n|n.checked_sub(1)).and_then(|n|positions.get(n)) {
                return Ok(*node);
            }
            if index <= 0 { return Err("invalid reference handle".into()); }
            return self.node(index - *duplicates as i64);
        }
        self.node(index)
    }
    fn reference_index(&self, n: NodeId) -> R<i64> {
        self.ids
            .get(&n)
            .copied()
            .ok_or("reference outside invocation authority".into())
    }
    fn named(&self, bytes: &[u8], owner: Option<NodeId>) -> R<NodeId> {
        self.resolve_name(bytes, |id| {
            owner.is_none_or(|n| self.slots.contains_key(&(n, id)))
        })
    }
    fn resolve_name(&self, bytes: &[u8], allowed: impl Fn(NodeId) -> bool) -> R<NodeId> {
        resolve_visible_name(&self.names,bytes,allowed)
    }
    fn create(&mut self, bytes: &[u8]) -> R<Val> {
        let plan = self
            .constructor
            .as_ref()
            .ok_or("constructor absent or already used")?;
        if bytes.len() != plan.fields.len() * 4 {
            return Err("constructor requires every declared field exactly once".into());
        }
        let pairs = bytes
            .chunks_exact(4)
            .map(|pair| {
                Ok((
                    self.node(u16::from_le_bytes([pair[0], pair[1]]) as i64)?,
                    self.node(u16::from_le_bytes([pair[2], pair[3]]) as i64)?,
                ))
            })
            .collect::<R<Vec<_>>>()?;
        self.create_pairs(pairs)
    }
    fn create_named(&mut self, args: &[Val]) -> R<Val> {
        let plan = self
            .constructor
            .as_ref()
            .ok_or("constructor absent or already used")?;
        if args.len()%2!=0||args.len()>plan.fields.len()*2
            ||args.len()/2<plan.fields.len()-plan.defaults.len(){
            return Err("constructor requires each non-default field exactly once".into());
        }
        let pairs = args
            .chunks_exact(2)
            .map(|pair| {
                let field = match &pair[0] {
                    Val::Bytes(name) => {
                        self.resolve_name(name.as_slice(), |id| plan.fields.contains_key(&id))?
                    }
                    Val::Ref(id) => *id,
                    _ => return Err("invalid constructor field selector".into()),
                };
                let Val::Ref(value) = pair[1] else {
                    return Err("constructor requires reference values".into());
                };
                self.reference_index(field)?;
                self.reference_index(value)?;
                Ok((field, value))
            })
            .collect::<R<Vec<_>>>()?;
        let Val::Int(index) = self.create_pairs(pairs)? else {
            return Err("invalid constructor result".into());
        };
        Ok(Val::Ref(self.node(index)?))
    }
    fn create_pairs(&mut self, pairs: Vec<(NodeId, NodeId)>) -> R<Val> {
        let mut plan = self
            .constructor
            .take()
            .ok_or("constructor absent or already used")?;
        if plan.remaining>1&&(plan.scoped||self.policy.is_some()){return Err("multi-creation requires ordinary durable grant".into());}
        if plan.remaining==0||pairs.len()>plan.fields.len()||self.handles.len()>=MAX_HANDLES{
            return Err("constructor requires each non-default field exactly once".into());
        }
        let mut values = BTreeMap::new();
        for (field, value) in pairs {
            if !plan
                .fields
                .get(&field)
                .is_some_and(|targets| targets.contains(&value))
                || values.insert(field, value).is_some()
            {
                return Err("invalid constructor field or value type".into());
            }
        }
        for (&field,&default) in &plan.defaults{
            values.entry(field).or_insert(default);
        }
        if values.len()!=plan.fields.len(){return Err("constructor requires each non-default field exactly once".into());}
        if let Some(v)=self.values.as_mut(){v.check_sequence_constructor(&values)?;}
        let needed = 1 + 4 * (1 + plan.fields.len()) as u64;
        if self.builder.peek_next_id().checked_add(needed).is_none() {
            return Err("node identity exhausted".into());
        }
        let (owner, locations) = if let Some(policy) = self.policy.as_deref_mut() {
            let layout = policy.construction_plan(plan.fields.len(), !plan.scoped)?;
            let (owner,bindings)=stage_construction(&mut self.builder,&plan,&values,layout.as_slice())?;
            (owner,bindings.into_iter().map(SlotLocation::Stored).collect::<Vec<_>>())
        } else {
            let owner = self.builder.create_node();
            stage_plain_fact(&mut self.builder, owner, plan.instance_of, plan.class);
            if !plan.scoped {
                self.builder.connect(plan.root, owner);
            }
            let locations=plan.fields.keys().map(|&field|{
                let value=values[&field];
                match plan.defaults.get(&field).copied(){
                    Some(default) if value==default=>SlotLocation::Deferred{owner,field},
                    Some(default)=>SlotLocation::Override{
                        address:stage_plain_fact_address(&mut self.builder,owner,field,value),default,
                    },
                    None=>SlotLocation::Stored(stage_plain_fact(&mut self.builder,owner,field,value)),
                }
            }).collect::<Vec<_>>();
            (owner,locations)
        };
        if plan.scoped {
            self.pending = Some((owner, plan.root));
        } else { self.created_durable.insert(owner,plan.class); }
        plan.remaining-=1;
        // Retain the exact original constructor contract only when another
        // bounded durable creation is explicitly granted. The final use
        // moves the target sets, preserving the old single-create path.
        let fields=if plan.remaining>0{plan.fields.clone()}else{std::mem::take(&mut plan.fields)};
        for ((field, targets), location) in fields.into_iter().zip(locations) {
            let value = values[&field];
            if let Some(index) = &mut self.query_index {
                index.entry(field).or_default().entry(value).or_default().insert(owner);
            }
            self.slots.insert(
                (owner, field),
                Slot {
                    location,
                    initial: value,
                    current: value,
                    writable: !self.values.as_ref().is_some_and(|v|v.fields.contains(&field)),
                    targets,
                    target_class:None,
                },
            );
        }
        self.handles.push(owner);
        let handle = self.handles.len() as i64;
        self.ids.insert(owner, handle);
        if plan.remaining>0{self.constructor=Some(plan);}
        Ok(Val::Int(handle))
    }
}

// The Bina constructor supplies ordered allocation and link instructions.
// Validate the grammar using the exact granted role/value endpoints before
// mapping local slots to real IDs. No raw node ID comes from the policy.
fn stage_construction(
    builder: &mut ChangeSetBuilder,
    plan: &Constructor,
    values: &BTreeMap<NodeId, NodeId>,
    bytes: &[u8],
) -> R<(NodeId, Vec<NodeId>)> {
    let mut records = bytes.chunks_exact(3);
    if !records.remainder().is_empty() {
        return Err("malformed construction plan".into());
    }
    let mut check = |record: [u8; 3]| -> R<()> {
        if records.next() == Some(record.as_slice()) {
            Ok(())
        } else {
            Err("invalid constructor layout".into())
        }
    };
    check([0, 0, 0])?;
    for index in 0..=plan.fields.len() as u8 {
        let stmt = 1 + 4 * index;
        let pred = if index == 0 { 137 } else { 138 + 2 * index };
        check([0, stmt, 0])?;
        check([1, stmt, 133])?;
        for (offset, role, value) in [(1, 134, 0), (2, 135, pred), (3, 136, pred + 1)] {
            let binding = stmt + offset;
            check([0, binding, 0])?;
            check([1, stmt, binding])?;
            check([1, binding, role])?;
            check([1, binding, value])?;
        }
        if index == 0 && !plan.scoped {
            check([1, 139, 0])?;
        }
    }
    if records.next().is_some() {
        return Err("extra constructor operation".into());
    }
    // Only execute the validated plan, retaining deterministic allocator order.
    let mut ids = [NodeId(0); 204];
    ids[133] = MARKER_STATEMENT;
    ids[134] = ROLE_SUBJECT;
    ids[135] = ROLE_PREDICATE;
    ids[136] = ROLE_OBJECT;
    ids[137] = plan.instance_of;
    ids[138] = plan.class;
    ids[139] = plan.root;
    for (index, (&field, &value)) in values.iter().enumerate() {
        ids[140 + index * 2] = field;
        ids[141 + index * 2] = value;
    }
    for record in bytes.chunks_exact(3) {
        let a = record[1] as usize;
        let b = record[2] as usize;
        match record[0] {
            0 => ids[a] = builder.create_node(),
            1 => {
                builder.connect(ids[a], ids[b]);
            }
            _ => return Err("unknown constructor operation".into()),
        }
    }
    Ok((
        ids[0],
        (1..=plan.fields.len()).map(|i| ids[4 + 4 * i]).collect(),
    ))
}

// Same ordinary statement and binding shape as grammar::World::assert_fact_raw.
fn stage_plain_fact(
    builder: &mut ChangeSetBuilder,
    subject: NodeId,
    predicate: NodeId,
    object: NodeId,
) -> NodeId {
    stage_plain_fact_address(builder,subject,predicate,object).value_binding
}

fn stage_plain_fact_address(builder:&mut ChangeSetBuilder,subject:NodeId,predicate:NodeId,object:NodeId)->FactAddress{
    let statement=builder.create_node();
    builder.connect(statement,MARKER_STATEMENT);
    let mut binders=[statement;3];
    for (i,(role,value)) in [(ROLE_SUBJECT,subject),(ROLE_PREDICATE,predicate),(ROLE_OBJECT,object)].into_iter().enumerate(){
        let binding=builder.create_node();
        binders[i]=binding;
        builder.connect(statement,binding).connect(binding,role).connect(binding,value);
    }
    FactAddress{statement,binders,value_binding:binders[2]}
}

impl ReferenceEffects<'_,'_>{
    fn invoke_key(&mut self,import:&Import,args:&[Val])->R<Val>{
        let v=self.values.as_mut().ok_or("ungranted key capability")?;
        v.charge()?;
        let (key,intern)=match(import.name.as_str(),args){
            ("input",[Val::Int(index)])=>return Ok(Val::Bytes(v.input(*index)?)),
            ("bytes",[Val::Ref(node)])=>{
                if !self.ids.contains_key(node){return Err("value reference not visible".into());}
                return Ok(Val::Bytes(v.bytes_for(*node)?));
            },
            ("exists",[Val::Bytes(bytes)])=>return Ok(Val::Bool(v.lookup(&v.key(bytes)?).is_some())),
            ("lookup",[Val::Bytes(bytes)])=>(v.key(bytes)?,false),
            ("intern",[Val::Bytes(bytes)])=>(v.key(bytes)?,true),
            ("slice_exists",[Val::Int(start),Val::Int(end)])=>{
                let key=v.slice_key(*start,*end)?;
                return Ok(Val::Bool(v.lookup(&key).is_some()));
            },
            ("slice_lookup",[Val::Int(start),Val::Int(end)])=>(v.slice_key(*start,*end)?,false),
            ("slice_intern",[Val::Int(start),Val::Int(end)])=>(v.slice_key(*start,*end)?,true),
            _=>return Err("invalid key invocation".into()),
        };
        let node=if intern{
            let existed=v.lookup(&key).is_some();
            if !existed && self.builder.peek_next_id().checked_add(5).is_none(){
                return Err("node identity exhausted".into());
            }
            let node=v.intern(&mut self.builder,key)?;
            if !existed {stage_plain_fact(&mut self.builder,node,v.instance_of,v.kind());}
            node
        }else{
            v.lookup(&key).ok_or("unknown key")?
        };
        if !self.ids.contains_key(&node){
            if self.handles.len()>=MAX_HANDLES {return Err("reference handle budget".into());}
            self.handles.push(node);
            self.ids.insert(node,self.handles.len() as i64);
        }
        // Only designated constructor fields receive an exact domain-validated
        // invocation-input key. Unrelated targets are untouched.
        if let Some(constructor)=self.constructor.as_mut(){
            for field in &v.fields {
                constructor.fields.get_mut(field).ok_or("missing value target field")?.insert(node);
            }
        }
        Ok(Val::Ref(node))
    }
}
impl HostImports for ReferenceEffects<'_,'_> {
    fn native_cache_view(&self)->Option<(u64,&[i64])>{
        if !self.native_read_only{return None;}
        let m=self.memory.as_ref()?;
        if m.invalidated||m.allocated.is_some()||!m.writes.is_empty()||!m.tokens.is_empty()||m.base.generation==0{return None;}
        Some((m.base.generation,m.base.cells.as_deref()?))
    }
    fn native_cache_charge(&mut self,count:usize)->bool{
        if self.native_cache_view().is_none(){return false;}
        if let Some(left)=self.calls.checked_sub(count){self.calls=left;true}else{false}
    }

    fn supports(&self, import: &Import) -> bool {
        if import.alias=="result" {
            return self.result_contract==ResultContract::Record && import.name=="record"
                && import.returns==Ty::Bool && !import.parameters.is_empty()
                && import.parameters.len()<=64 && import.parameters.len()%2==0
                && import.parameters.chunks_exact(2).all(|p|p[0]==Ty::Bytes
                    && matches!(p[1],Ty::Int|Ty::Bool|Ty::Bytes));
        }
        if import.alias=="keys" {return self.values.as_ref().is_some_and(|v|v.supports(import));}
        if import.alias == "cache" {
            return self.memory.is_some() && matches!((import.name.as_str(), import.parameters.as_slice(), import.returns),
                ("invalidate", [], Ty::Bool) | ("size", [], Ty::Int) | ("alloc", [Ty::Int], Ty::Bool) |
                ("read", [Ty::Int], Ty::Int) | ("write", [Ty::Int, Ty::Int], Ty::Bool) |
                ("token", [Ty::Ref], Ty::Int) | ("resolve", [Ty::Int], Ty::Ref));
        }
        if import.alias == "scratch" {
            return matches!((import.name.as_str(), import.parameters.as_slice(), import.returns),
                ("alloc", [Ty::Int], Ty::Bool) |
                ("read", [Ty::Int], Ty::Int) |
                ("write", [Ty::Int, Ty::Int], Ty::Bool));
        }
        if import.alias != "refs" {
            return false;
        }
        match (
            import.name.as_str(),
            import.parameters.as_slice(),
            import.returns,
        ) {
            ("input", [Ty::Int], Ty::Ref) | ("named", [Ty::Bytes], Ty::Ref)
            | ("ordinal", [Ty::Ref], Ty::Int) => true,
            ("rows", [Ty::Ref], Ty::Int) | ("snapshot", [Ty::Ref, Ty::Int, Ty::Int], Ty::Int) => true,
            ("create", [Ty::Bytes], Ty::Int | Ty::Ref) => self.constructor.is_some(),
            ("create", parameters, Ty::Ref) => self.constructor.as_ref().is_some_and(|plan| {
                parameters.len()%2==0&&parameters.len()/2>=plan.fields.len()-plan.defaults.len()
                    && parameters.len()<=plan.fields.len()*2&&parameters.len()<=32
                    && parameters
                        .chunks_exact(2)
                        .all(|pair| matches!(pair[0], Ty::Bytes | Ty::Ref) && pair[1] == Ty::Ref)
            }),
            ("retain", [Ty::Int | Ty::Ref], Ty::Bool) => self.allow_retain,
            ("find", [Ty::Ref | Ty::Bytes, Ty::Ref], Ty::Ref)
            | ("count", [Ty::Ref | Ty::Bytes, Ty::Ref], Ty::Int)
            | ("select", [Ty::Ref | Ty::Bytes, Ty::Ref, Ty::Int], Ty::Ref) => true,
            ("get", [Ty::Int, Ty::Int], Ty::Int)
            | ("get", [Ty::Ref, Ty::Ref | Ty::Bytes], Ty::Ref) => true,
            ("related"|"link"|"unlink",[Ty::Ref,Ty::Ref,Ty::Ref],Ty::Bool)=>!self.relations.is_empty(),
            ("define_category",parameters,Ty::Bool)=>self.categories.is_some()
                && parameters.len()>=3&&parameters.len()%2==1
                && (parameters.len()-1)/2<=MAX_CATEGORY_TERMS&&parameters.iter().all(|p|*p==Ty::Ref),
            ("category_matches",[Ty::Ref,Ty::Ref],Ty::Bool)=>self.categories.is_some(),
            ("set", [Ty::Int, Ty::Int, Ty::Int], Ty::Bool)
            | ("set", [Ty::Ref, Ty::Ref | Ty::Bytes, Ty::Ref], Ty::Bool) => true,
            _ => false,
        }
    }

    fn invoke(&mut self, import: &Import, args: &[Val]) -> R<Val> {
        if !self.supports(import) {
            return Err("ungranted reference capability".into());
        }
        self.calls = self.calls.checked_sub(1).ok_or("reference call budget")?;
        if import.alias=="result" {
            if self.record.is_some(){return Err("record already returned".into());}
            let mut result=Vec::new();
            let mut seen=BTreeSet::new();
            for pair in args.chunks_exact(2){
                let Val::Bytes(key)=&pair[0] else{return Err("record key requires Bytes".into());};
                let key=std::str::from_utf8(key.as_slice()).map_err(|_|"record key must be valid UTF-8")?;
                if key.is_empty()||key.len()>256||!seen.insert(key){return Err("invalid or duplicate record key".into());}
                match &pair[1] {
                    Val::Bytes(value)=>{std::str::from_utf8(value.as_slice()).map_err(|_|"record text must be valid UTF-8")?;},
                    Val::Int(_)|Val::Bool(_)=>{},
                    _=>return Err("unsupported record value".into()),
                }
                result.push((key.to_owned(),pair[1].clone()));
            }
            self.record=Some(result);
            return Ok(Val::Bool(true));
        }
        if import.alias=="refs" && matches!(import.name.as_str(),"related"|"link"|"unlink"){
            let [Val::Ref(owner),Val::Ref(predicate),Val::Ref(target)]=args else{return Err("invalid standalone relation arguments".into());};
            let relation=self.relations.get_mut(&(*owner,*predicate,*target)).ok_or("ungranted or wrong-type standalone relation")?;
            if import.name=="related"{return Ok(Val::Bool(relation.current));}
            if !relation.writable{return Err("standalone relation is read-only".into());}
            let next=import.name=="link";
            self.writes=self.writes.checked_sub(1).ok_or("reference write budget")?;
            relation.current=next;
            return Ok(Val::Bool(true));
        }
        if import.alias=="refs"&&matches!(import.name.as_str(),"define_category"|"category_matches"){
            return self.invoke_category(import,args);
        }
        if import.alias=="keys" {return self.invoke_key(import,args);}
        if import.alias == "cache" {
            if self.memory.as_ref().unwrap().invalidated { return Err("cache invalidated".into()); }
            let index=|n:i64|usize::try_from(n).map_err(|_|"invalid cache index".to_string());
            return match (import.name.as_str(),args) {
                ("token",[Val::Ref(n)]) => {
                    let ordinal=self.reference_index(*n)?;
                    if ordinal as usize>self.original_handle_count {return Err("new invocation reference cannot be cached".into());}
                    Ok(Val::Int(self.memory.as_mut().unwrap().token(*n)?))
                }
                ("resolve",[Val::Int(id)]) => {
                    let n=self.memory.as_ref().unwrap().node(*id)?;
                    self.reference_index(n)?;
                    Ok(Val::Ref(n))
                }
                ("invalidate",[])=>{self.memory.as_mut().unwrap().invalidated=true;Ok(Val::Bool(true))}
                ("size",[]) => Ok(Val::Int(self.memory.as_ref().unwrap().len().map_or(-1,|n|n as i64))),
                ("alloc",[Val::Int(n)]) => {
                    let n=index(*n)?;
                    let m=self.memory.as_mut().unwrap();
                    if n>65_536 || m.len().is_some(){return Err("cache allocation limit".into());}
                    self.calls=self.calls.checked_sub(n).ok_or("reference call budget")?;
                    m.allocated=Some(vec![0;n].into_boxed_slice()); Ok(Val::Bool(true))
                }
                ("read",[Val::Int(i)])=>Ok(Val::Int(self.memory.as_ref().unwrap().get(index(*i)?)?)),
                ("write",[Val::Int(i),Val::Int(v)])=>{
                    let m=self.memory.as_mut().unwrap();
                    let i=index(*i)?;
                    m.get(i)?;
                    m.writes.insert(i,*v);
                    Ok(Val::Bool(true))
                }
                _=>Err("invalid cache operation".into()),
            };
        }
        // Bounded, invocation-local contiguous cells; no container algorithm
        // or physical graph identity is exposed. Allocation is charged per cell.
        if import.alias == "scratch" {
            let index = |n: i64| usize::try_from(n).map_err(|_| "invalid scratch index".to_string());
            return match (import.name.as_str(), args) {
                ("alloc", [Val::Int(n)]) => {
                    let n = index(*n)?;
                    if self.scratch.is_some() || n > 65_536 {
                        return Err("scratch allocation limit".into());
                    }
                    self.calls = self.calls.checked_sub(n).ok_or("reference call budget")?;
                    self.scratch = Some(vec![0; n].into_boxed_slice());
                    Ok(Val::Bool(true))
                }
                ("read", [Val::Int(i)]) => {
                    let v = self.scratch.as_ref().and_then(|a| a.get(index(*i).ok()?))
                        .ok_or("scratch index outside allocation")?;
                    Ok(Val::Int(*v))
                }
                ("write", [Val::Int(i), Val::Int(v)]) => {
                    let cell = self.scratch.as_mut().and_then(|a| a.get_mut(index(*i).ok()?))
                        .ok_or("scratch index outside allocation")?;
                    *cell = *v;
                    Ok(Val::Bool(true))
                }
                _ => Err("invalid scratch operation".into()),
            };
        }
        // An ordinal is only an invocation-local capability table position,
        // not a durable NodeId. Re-entry still uses checked refs.input.
        if import.name == "ordinal" {
            let [Val::Ref(n)] = args else { return Err("invalid reference ordinal".into()); };
            return Ok(Val::Int(self.reference_index(*n)?));
        }
        // Generic authorized field projection: owner/value ordinal pairs in
        // canonical slot order. Layout, indexing and lookup policy are Bina's.
        if matches!(import.name.as_str(), "rows" | "snapshot") {
            let (field, output) = match args {
                [Val::Ref(field)] if import.name == "rows" => (*field, None),
                [Val::Ref(field), Val::Int(start), Val::Int(capacity)] if import.name == "snapshot" => {
                    (*field, Some((usize::try_from(*start).map_err(|_| "invalid snapshot offset")?,
                        usize::try_from(*capacity).map_err(|_| "invalid snapshot capacity")?)))
                }
                _ => return Err("invalid field projection".into()),
            };
            self.reference_index(field)?;
            self.calls = self.calls.checked_sub(self.slots.len()).ok_or("reference query budget")?;
            let rows = self.slots.iter().filter(|((_, key), _)| *key == field);
            if let Some((start, capacity)) = output {
                let count = rows.clone().count();
                let end = capacity.checked_mul(2).and_then(|n| start.checked_add(n))
                    .ok_or("snapshot range overflow")?;
                if count > capacity || self.scratch.as_ref().is_none_or(|a| end > a.len()) {
                    return Err("snapshot exceeds scratch allocation".into());
                }
                self.calls = self.calls.checked_sub(count).ok_or("reference query budget")?;
                // Validate every ordinal before modifying local scratch cells.
                for ((owner, _), slot) in rows.clone() {
                    self.reference_index(*owner)?;
                    self.reference_index(slot.current)?;
                }
                let cells = self.scratch.as_mut().unwrap();
                for (i, ((owner, _), slot)) in rows.enumerate() {
                    cells[start + i*2] = self.ids[owner];
                    cells[start + i*2 + 1] = self.ids[&slot.current];
                }
                return Ok(Val::Int(count as i64));
            }
            return Ok(Val::Int(rows.count() as i64));
        }
        if import.name == "input" {
            let [Val::Int(index)] = args else {
                return Err("invalid input selector".into());
            };
            return Ok(Val::Ref(self.input_node(*index)?));
        }
        if import.name == "named" {
            let [Val::Bytes(name)] = args else {
                return Err("invalid name selector".into());
            };
            return Ok(Val::Ref(self.named(name.as_slice(), None)?));
        }
        if matches!(import.name.as_str(), "find" | "count" | "select") {
            let (selector, value, ordinal) = match args {
                [selector, Val::Ref(value)] => (selector, value, None),
                [selector, Val::Ref(value), Val::Int(ordinal)] => (
                    selector, value,
                    Some(usize::try_from(*ordinal).map_err(|_| "invalid query ordinal")?),
                ),
                _ => return Err("invalid reference query".into()),
            };
            self.reference_index(*value)?;
            // The first query pays for one bounded traversal of the
            // already-authorized slots. Repeated queries use the same
            // relation index, including this invocation's staged writes.
            let built = self.query_index.is_none();
            if built {
                self.calls = self.calls.checked_sub(self.slots.len())
                    .ok_or("reference query budget")?;
                let mut index: BTreeMap<NodeId, BTreeMap<NodeId, BTreeSet<NodeId>>> = BTreeMap::new();
                for (&(owner, field), slot) in &self.slots {
                    index.entry(field).or_default().entry(slot.current).or_default().insert(owner);
                }
                self.query_index = Some(index);
            }
            let index = self.query_index.as_ref().unwrap();
            let field = match selector {
                Val::Ref(field) => {
                    self.reference_index(*field)?;
                    *field
                }
                Val::Bytes(name) => self.resolve_name(name.as_slice(), |id| index.contains_key(&id))?,
                _ => return Err("invalid reference query field".into()),
            };
            let matches = index.get(&field).and_then(|values| values.get(value));
            let len = matches.map_or(0, BTreeSet::len);
            if import.name == "count" {
                return Ok(Val::Int(len as i64));
            }
            if let Some(ordinal) = ordinal {
                if ordinal >= len { return Err("query ordinal out of range".into()); }
                // BTreeSet iteration is ascending owner ID, just like the
                // old slot scan. Charge actual traversal after the first
                // build (which already paid for every slot).
                if !built {
                    self.calls = self.calls.checked_sub(ordinal + 1)
                        .ok_or("reference query budget")?;
                }
                let owner = *matches.unwrap().iter().nth(ordinal).unwrap();
                self.reference_index(owner)?;
                return Ok(Val::Ref(owner));
            }
            if len == 0 { return Err("no matching object in granted scope".into()); }
            if len > 1 { return Err("ambiguous object query in granted scope".into()); }
            let owner = *matches.unwrap().first().unwrap();
            self.reference_index(owner)?;
            return Ok(Val::Ref(owner));
        }
        if import.name == "create" && import.parameters.len() != 1 {
            return self.create_named(args);
        }
        // Resolve a field name only in the granted slots of this object.
        // Never turn a label into a write grant.
        let resolved;
        let args = match (import.name.as_str(), args) {
            ("get", [Val::Ref(owner), Val::Bytes(field)]) => {
                self.reference_index(*owner)?;
                resolved = vec![
                    Val::Ref(*owner),
                    Val::Ref(self.named(field.as_slice(), Some(*owner))?),
                ];
                &resolved[..]
            }
            ("set", [Val::Ref(owner), Val::Bytes(field), value]) => {
                self.reference_index(*owner)?;
                resolved = vec![
                    Val::Ref(*owner),
                    Val::Ref(self.named(field.as_slice(), Some(*owner))?),
                    value.clone(),
                ];
                &resolved[..]
            }
            _ => args,
        };
        // Normalize opaque references to already authorized local selectors.
        // The underlying capability/contract/transaction checks remain shared.
        let normalized: Vec<Val> = args
            .iter()
            .map(|v| match v {
                Val::Ref(n) => self.reference_index(*n).map(Val::Int),
                v => Ok(v.clone()),
            })
            .collect::<R<_>>()?;
        let result = self.invoke_checked(import, &normalized)?;
        if import.returns == Ty::Ref {
            let Val::Int(index) = result else {
                return Err("invalid reference result".into());
            };
            Ok(Val::Ref(self.node(index)?))
        } else {
            Ok(result)
        }
    }
}

impl ReferenceEffects<'_,'_> {
    fn invoke_category(&mut self,import:&Import,args:&[Val])->R<Val>{
        if import.name=="define_category"{
            let [Val::Ref(category),pairs @ ..]=args else{return Err("invalid category definition arguments".into());};
            // A constructor explicitly grants the new ordinary identity. An
            // existing object cannot be converted or overwritten by this API.
            if !self.created_durable.contains_key(category){return Err("category definition requires a newly created durable object".into());}
            let categories=self.categories.as_mut().ok_or("category outside invocation")?;
            if categories.definitions.contains_key(category){return Err("category already defined".into());}
            let mut terms=CategoryTerms::new();
            for pair in pairs.chunks_exact(2){
                let [Val::Ref(predicate),Val::Ref(target)]=pair else{return Err("invalid category condition".into());};
                terms.push((*predicate,*target));
            }
            categories.subject_type(&terms)?;
            self.writes=self.writes.checked_sub(terms.len()).ok_or("reference write budget")?;
            self.calls=self.calls.checked_sub(terms.len()).ok_or("reference call budget")?;
            terms.sort_unstable();
            if self.builder.peek_next_id().checked_add((terms.len()*4) as u64).is_none(){
                return Err("node identity exhausted".into());
            }
            // Each condition is a pair of roles; it has no MARKER_STATEMENT
            // and cannot be confused with a fact about any current member.
            for &(predicate,target) in &terms{
                let condition=self.builder.create_node();
                bind(&mut self.builder,*category,ROLE_CONDITION,condition);
                bind(&mut self.builder,condition,ROLE_PREDICATE,predicate);
                bind(&mut self.builder,condition,ROLE_OBJECT,target);
            }
            categories.definitions.insert(*category,terms);
            return Ok(Val::Bool(true));
        }
        let [Val::Ref(category),Val::Ref(subject)]=args else{return Err("invalid category match arguments".into());};
        let categories=self.categories.as_ref().ok_or("category outside invocation")?;
        if !categories.owners.contains_key(category)&&!self.created_durable.contains_key(category){
            return Err("category outside granted collection".into());
        }
        let terms=categories.definitions.get(category).ok_or("object has no category definition")?;
        if categories.owners.get(subject)!=Some(&categories.subject_type(terms)?){
            return Err("category subject outside granted type or collection".into());
        }
        self.calls=self.calls.checked_sub(terms.len()).ok_or("reference call budget")?;
        let mut matches=true;
        // Validate even a later term after an earlier false result; the
        // definition cannot become a side channel for an ungranted property.
        for &(predicate,target) in terms{
            let contract=categories.contracts.get(&predicate).ok_or("category predicate outside scope")?;
            let condition=if contract.relation{
                self.relations.get(&(*subject,predicate,target)).ok_or("category relation outside scope")?.current
            }else{
                self.slots.get(&(*subject,predicate)).ok_or("category property outside scope")?.current==target
            };
            matches &= condition;
        }
        Ok(Val::Bool(matches))
    }

    fn invoke_checked(&mut self, import: &Import, args: &[Val]) -> R<Val> {
        match (import.name.as_str(), args) {
            ("create", [Val::Bytes(fields)]) => self.create(fields.as_slice()),
            ("retain", [Val::Int(handle)]) => {
                let node = self.node(*handle)?;
                let (owner, root) = self.pending.ok_or("no temporary object to retain")?;
                if node != owner {
                    return Err("retention is only granted for the new object".into());
                }
                self.builder.connect(root, owner);
                self.pending = None;
                Ok(Val::Bool(true))
            }
            ("get", [Val::Int(owner), Val::Int(slot)]) => {
                let key = (self.node(*owner)?, self.node(*slot)?);
                let field = self.slots.get(&key).ok_or("ungranted reference slot")?;
                Ok(Val::Int(self.ids[&field.current]))
            }
            ("set", [Val::Int(owner), Val::Int(slot), Val::Int(value)]) => {
                let key = (self.node(*owner)?, self.node(*slot)?);
                let value = self.node(*value)?;
                if self.slot_ids.contains(&value) {
                    return Err("cannot assign a structural slot as a value".into());
                }
                let field = self.slots.get_mut(&key).ok_or("ungranted reference slot")?;
                let created_matches=self.created_durable.get(&value).is_some_and(|class|field.target_class==Some(*class));
                if !field.targets.contains(&value)&&!created_matches {
                    return Err("reference value outside slot contract".into());
                }
                if !field.writable {
                    return Err("reference slot is read-only".into());
                }
                self.writes = self.writes.checked_sub(1).ok_or("reference write budget")?;
                let previous = field.current;
                field.current = value;
                if previous != value {
                    if let Some(index) = &mut self.query_index {
                        let values = index.get_mut(&key.1).expect("indexed field");
                        let owners = values.get_mut(&previous).expect("indexed value");
                        owners.remove(&key.0);
                        if owners.is_empty() { values.remove(&previous); }
                        values.entry(value).or_default().insert(key.0);
                    }
                }
                Ok(Val::Bool(true))
            }
            _ => Err("invalid reference operation".into()),
        }
    }
}

/// Run a checked function against explicit graph capabilities, with one atomic
/// commit on success. Handles are 1-based indexes for this invocation only,
/// never physical addresses or durable IDs. A host must not reuse them in
/// another invocation without translating through the supplied handle table.
///
/// A slot must be exclusively owned and have exactly one outgoing edge.
/// Multiple lexical aliases of the same owner see the same staged update.
/// Slot IDs cannot themselves be assigned as values, avoiding shape corruption.
pub fn run_references(
    program: &Program,
    store: &mut Store,
    revision: u64,
    handles: &[NodeId],
    grants: &[SlotGrant<'_>],
    max_calls: usize,
    max_writes: usize,
) -> R<(Val, Option<CommitInfo>)> {
    if revision != store.commits()
        || handles.len() > MAX_HANDLES
        || grants.len() > MAX_HANDLES
        || max_calls > MAX_CALLS
        || max_writes > MAX_CALLS
    {
        return Err("stale revision or reference budget".into());
    }
    let graph = store.graph();
    let ids: BTreeMap<_, _> = handles
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i as i64 + 1))
        .collect();
    if ids.len() != handles.len() || handles.iter().any(|&id| !graph.node_exists(id)) {
        return Err("duplicate or absent reference handle".into());
    }
    let slot_ids: BTreeSet<_> = grants.iter().map(|g| g.slot).collect();
    if slot_ids.len() != grants.len() {
        return Err("duplicate reference slot".into());
    }
    let mut slots = BTreeMap::new();
    let mut remaining_targets = MAX_HANDLES * 4;
    for grant in grants {
        remaining_targets = remaining_targets
            .checked_sub(grant.targets.len())
            .ok_or("reference target budget")?;
        let targets: BTreeSet<_> = grant.targets.iter().copied().collect();
        if targets.len() != grant.targets.len()
            || targets
                .iter()
                .any(|id| !ids.contains_key(id) || slot_ids.contains(id))
        {
            return Err("invalid reference target contract".into());
        }
        if !ids.contains_key(&grant.owner)
            || !ids.contains_key(&grant.slot)
            || slot_ids.contains(&grant.owner)
            || graph.in_degree(grant.slot) != 1
            || !graph.exists(grant.owner, grant.slot)
            || graph.out_degree(grant.slot) != 1
        {
            return Err("invalid dedicated reference slot".into());
        }
        let value = graph.outgoing(grant.slot)[0];
        if !targets.contains(&value) {
            return Err("ungranted or structural reference value".into());
        }
        slots.insert(
            (grant.owner, grant.slot),
            Slot {
                location:SlotLocation::Stored(grant.slot),
                initial: value,
                current: value,
                writable: grant.writable,
                targets,
                target_class:None,
            },
        );
    }
    run_prepared(
        program, store, handles, ids, slots, slot_ids, max_calls, max_writes,
    )
}

/// Execute both the original dedicated-slot and graph-derived property paths
/// with exactly the same aliasing, authorization and atomic commit rules.
pub(crate) fn run_prepared(
    program: &Program,
    store: &mut Store,
    handles: &[NodeId],
    ids: BTreeMap<NodeId, i64>,
    slots: BTreeMap<(NodeId, NodeId), Slot>,
    slot_ids: BTreeSet<NodeId>,
    max_calls: usize,
    max_writes: usize,
) -> R<(Val, Option<CommitInfo>)> {
    let result = run_prepared_with_constructor(
        program, store, handles, ids, slots, slot_ids, max_calls, max_writes, None, None,
    )?;
    Ok((result.value, result.commit))
}

pub(crate) fn run_prepared_with_constructor(
    program: &Program,
    store: &mut Store,
    handles: &[NodeId],
    ids: BTreeMap<NodeId, i64>,
    slots: BTreeMap<(NodeId, NodeId), Slot>,
    slot_ids: BTreeSet<NodeId>,
    max_calls: usize,
    max_writes: usize,
    constructor: Option<Constructor>,
    policy: Option<&mut dyn TargetPolicy>,
) -> R<ReferenceRun> {
    run_prepared_with_session(program, store, handles, ids, slots, slot_ids, max_calls, max_writes, constructor, policy, None)
}

pub(crate) fn run_prepared_with_session(
    program: &Program,
    store: &mut Store,
    handles: &[NodeId],
    ids: BTreeMap<NodeId, i64>,
    slots: BTreeMap<(NodeId, NodeId), Slot>,
    slot_ids: BTreeSet<NodeId>,
    max_calls: usize,
    max_writes: usize,
    constructor: Option<Constructor>,
    policy: Option<&mut dyn TargetPolicy>,
    session: Option<&mut SessionMemory>,
) -> R<ReferenceRun> {
    run_prepared_with_values(program,store,handles,ids,slots,slot_ids,max_calls,max_writes,constructor,policy,session,None,None,RelationSlots::new(),None,ResultContract::Legacy)
}
pub(crate) fn run_prepared_with_values(
    program:&Program,store:&mut Store,handles:&[NodeId],ids:BTreeMap<NodeId,i64>,
    slots:BTreeMap<(NodeId,NodeId),Slot>,slot_ids:BTreeSet<NodeId>,
    max_calls:usize,max_writes:usize,constructor:Option<Constructor>,
    policy:Option<&mut dyn TargetPolicy>,session:Option<&mut SessionMemory>,
    values:Option<crate::value_domain::PreparedValues>,
    input_prefix:Option<Vec<NodeId>>,
    relations:RelationSlots,
    categories:Option<CategoryContext>,
    result_contract:ResultContract,
)->R<ReferenceRun>{
    if values.is_some()&&(policy.is_some()||session.is_some()||constructor.as_ref().is_some_and(|c|c.scoped)){
        return Err("value binding requires ordinary root invocation".into());
    }
    let names = if program.imports().iter().any(|i| {
        i.alias == "refs"
            && (i.name == "named"
                || (matches!(i.name.as_str(), "find" | "count" | "select")
                    && i.parameters.first() == Some(&Ty::Bytes))
                || (i.name == "create"
                    && i.parameters.len() > 1
                    && i.parameters.contains(&Ty::Bytes))
                || (matches!(i.name.as_str(), "get" | "set")
                    && i.parameters.get(1) == Some(&Ty::Bytes)))
    }) {
        visible_names(store, handles)?
    } else {
        BTreeMap::new()
    };
    let native_read_only=max_writes==0&&constructor.is_none();
    let input_prefix=input_prefix.map(|positions|{
        let duplicates=positions.len()-positions.iter().copied().collect::<BTreeSet<_>>().len();
        (positions,duplicates)
    });
    let mut effects = ReferenceEffects {
        input_prefix,
        values,
        policy,
        handles: handles.to_vec(),
        names,
        builder: store.builder(),
        allow_retain: constructor.as_ref().is_some_and(|c| c.scoped),
        pending: None,
        created_durable:BTreeMap::new(),
        constructor,
        ids,
        slots,
        relations,
        categories,
        query_index: None,
        calls: max_calls,
        writes: max_writes,
        native_read_only,
        slot_ids,
        scratch: None,
        memory: session.map(MemoryTxn::new),
        original_handle_count: handles.len(),
        result_contract,record:None,
    };
    let value = program.run_with_host(&mut effects)?;
    if result_contract==ResultContract::Utf8Text {
        let Val::Bytes(bytes)=&value else{return Err("text output requires Bytes".into());};
        std::str::from_utf8(bytes.as_slice()).map_err(|_|"text output must be valid UTF-8")?;
    }else if result_contract==ResultContract::Record {
        if value!=Val::Bool(true)||effects.record.is_none(){return Err("record operation requires one complete successful result".into());}
    }else if effects.values.is_some()&&!matches!(value,Val::Int(_)|Val::Bool(_)){
        return Err("value-bound invocation cannot return reference or Bytes".into());
    }
    if let Some(v)=&effects.values{v.finish_sequence(effects.builder.len())?;}
    // Creation operations live in the private builder. A temporary object
    // that never escaped to the durable root has no committed identity.
    let temporary = effects.pending.map(|(owner, _)| owner);
    if matches!(&value, Val::Ref(n) if Some(*n)==temporary) {
        return Err("temporary reference cannot escape invocation; retain explicitly".into());
    }
    let mut builder = if temporary.is_some() {
        effects.handles.pop();
        store.builder()
    } else {
        effects.builder
    };
    let fields: Vec<_> = effects
        .slots
        .into_iter()
        .filter(|((owner, _), _)| Some(*owner) != temporary)
        .map(|(_, field)| field)
        .collect();
    for ((owner,predicate,target),slot) in effects.relations {
        match (slot.initial,slot.current){
            (None,true)=>{stage_plain_fact(&mut builder,owner,predicate,target);},
            (Some(address),false)=>{
                builder.remove_node(address.statement);
                for binding in address.binders{builder.remove_node(binding);}
            }
            _=>{}
        }
    }
    let mut policy = effects.policy.take();
    match policy.as_mut() {
        Some(p) => stage_replacements(&mut builder, &fields, Some(&mut **p))?,
        None => stage_replacements(&mut builder, &fields, None)?,
    }
    if let Some(v)=&effects.values{v.finish_sequence(builder.len())?;}
    let commit = if builder.is_empty() {
        None
    } else {
        let changes = builder.build();
        let info = if let Some(policy) = policy {
            let payload = encode_changes(&changes, policy)?;
            store.commit_encoded(&changes, &payload)
        } else {
            store.commit(&changes)
        };
        Some(info.map_err(|e| e.to_string())?)
    };
    if let Some(memory)=effects.memory.take(){memory.commit();}
    Ok(ReferenceRun {
        value,
        record:effects.record,
        commit,
        handles: effects.handles,
    })
}

// A transient fixed-width transport, not a second persisted log format.
fn encode_changes(changes: &ChangeSet, policy: &mut dyn TargetPolicy) -> R<Vec<u8>> {
    let count = u32::try_from(changes.len()).map_err(|_| "too many operations")?;
    let mut payload = count.to_le_bytes().to_vec();
    for chunk in changes.ops.chunks(128) {
        let mut rows = Vec::with_capacity(chunk.len() * 17);
        let mut expected = 0;
        for op in chunk {
            let (tag, a, b) = match *op {
                Op::CreateNode(a) => (1, a, NodeId(0)),
                Op::RemoveNode(a) => (2, a, NodeId(0)),
                Op::Connect(a, b) => (3, a, b),
                Op::Disconnect(a, b) => (4, a, b),
                _ => return Err("reference encoder supports graph operations only".into()),
            };
            rows.push(tag);
            rows.extend_from_slice(&a.0.to_le_bytes());
            rows.extend_from_slice(&b.0.to_le_bytes());
            expected += if tag <= 2 { 9 } else { 17 };
        }
        let output = policy.encode_operations(Bytes::new(&rows)?)?;
        if policy.decode_operations(output.clone())?.as_slice() != rows {
            return Err("operation roundtrip mismatch".into());
        }
        if output.as_slice().len() != expected {
            return Err("invalid encoded operation length".into());
        }
        payload.extend_from_slice(output.as_slice());
    }
    Ok(payload)
}

// The policy sees only ordered initial/final value pairs. It cannot name
// an edge, allocate a node, change permissions, or commit anything.
fn stage_replacements(
    builder: &mut ChangeSetBuilder,
    fields: &[Slot],
    policy: Option<&mut dyn TargetPolicy>,
) -> R<()> {
    if let Some(policy) = policy {
        for chunk in fields.chunks(256) {
            let rows: Vec<u8> = chunk
                .iter()
                .flat_map(|f| [f.initial.0.to_le_bytes(), f.current.0.to_le_bytes()].concat())
                .collect();
            let plan = policy.replacement_plan(Bytes::new(&rows)?)?;
            let mut records = plan.as_slice().chunks_exact(4);
            if !records.remainder().is_empty() {
                return Err("malformed replacement plan".into());
            }
            for (index, field) in chunk.iter().enumerate() {
                if field.initial != field.current {
                    if records.next() != Some(&[2, index as u8, 1, index as u8][..])
                        || !field.writable
                        || !field.targets.contains(&field.current)
                    {
                        return Err("missing or unauthorized replacement plan operation".into());
                    }
                    let SlotLocation::Stored(binding)=field.location else{
                        return Err("replacement policy cannot materialize deferred field".into());
                    };
                    builder.disconnect(binding,field.initial).connect(binding,field.current);
                }
            }
            if records.next().is_some() {
                return Err("unexpected replacement plan operation".into());
            }
        }
    } else {
        for field in fields {
            if field.initial != field.current {
                match field.location {
                    SlotLocation::Stored(binding)=>{
                        builder.disconnect(binding,field.initial).connect(binding,field.current);
                    }
                    SlotLocation::Deferred{owner,field:predicate}=>{
                        stage_plain_fact(builder,owner,predicate,field.current);
                    }
                    SlotLocation::Override{address,default}=>{
                        if field.current==default{
                            // Plain fact was checked exclusive and unreferenced.
                            // Removing its statement/bindings restores the class default.
                            builder.remove_node(address.statement);
                            for binding in address.binders{builder.remove_node(binding);}
                        }else{
                            builder.disconnect(address.value_binding,field.initial)
                                .connect(address.value_binding,field.current);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod construction_tests {
    use super::*;

    #[test]
    fn construction_layout_preserves_exact_operations_and_rejects_corruption() -> R<()> {
        let mut policy = crate::compiler::check_source(include_str!(
            "../../../examples/bootstrap/reference_contract.bina"
        ))?;
        for count in 1..=32 {
            for scoped in [true, false] {
                let fields: BTreeMap<_, _> = (0..count)
                    .map(|i| {
                        (
                            NodeId(1000 + i as u64),
                            [NodeId(2000 + i as u64)].into_iter().collect(),
                        )
                    })
                    .collect();
                let values: BTreeMap<_, _> = fields
                    .keys()
                    .enumerate()
                    .map(|(i, &id)| (id, NodeId(2000 + i as u64)))
                    .collect();
                let plan = Constructor {
                    class: NodeId(3000),
                    instance_of: NodeId(3001),
                    root: NodeId(3002),
                    scoped,
                    remaining:1,
                    fields,
                    defaults:BTreeMap::new(),
                };
                let mut expected = ChangeSetBuilder::new(4000);
                let owner = expected.create_node();
                stage_plain_fact(&mut expected, owner, plan.instance_of, plan.class);
                if !scoped {
                    expected.connect(plan.root, owner);
                }
                let bindings: Vec<_> = values
                    .iter()
                    .map(|(&k, &v)| stage_plain_fact(&mut expected, owner, k, v))
                    .collect();
                let data = policy.construction_plan(count, !scoped)?;
                let mut actual = ChangeSetBuilder::new(4000);
                assert_eq!(
                    stage_construction(&mut actual, &plan, &values, data.as_slice())?,
                    (owner, bindings)
                );
                assert_eq!(
                    format!("{:?}", actual.as_changeset()),
                    format!("{:?}", expected.as_changeset())
                );
                for offset in [0, 1, 2, 3, 4, data.as_slice().len() - 1] {
                    let mut broken = data.as_slice().to_vec();
                    broken[offset] ^= 1;
                    let mut builder = ChangeSetBuilder::new(4000);
                    assert!(stage_construction(&mut builder, &plan, &values, &broken).is_err());
                    assert!(builder.is_empty());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod encoding_tests {
    use super::*;

    #[test]
    fn bina_encoder_preserves_canonical_operations_across_batches() -> R<()> {
        let mut policy = crate::compiler::check_source(include_str!(
            "../../../examples/bootstrap/reference_contract.bina"
        ))?;
        let mut changes = ChangeSet::new();
        for i in 1..=300 {
            changes.push(match i % 4 {
                0 => Op::CreateNode(NodeId(i)),
                1 => Op::RemoveNode(NodeId(i)),
                2 => Op::Connect(NodeId(i), NodeId(u64::MAX)),
                _ => Op::Disconnect(NodeId(u64::MAX), NodeId(i)),
            });
        }
        assert_eq!(encode_changes(&changes, &mut policy)?, changes.encode());
        assert_eq!(encode_changes(&ChangeSet::new(), &mut policy)?, [0; 4]);
        Ok(())
    }
}

#[cfg(test)]
mod memory_transaction_tests {
    use super::*;
    #[test]
    fn native_cache_generation_changes_only_on_publish_or_clear() {
        let mut base=SessionMemory::default();let initial=base.generation;
        assert_ne!(initial,SessionMemory::default().generation);
        {let mut txn=MemoryTxn::new(&mut base);txn.allocated=Some(vec![0;1].into_boxed_slice());txn.writes.insert(0,7);}
        assert_eq!(base.generation,initial);
        {let mut txn=MemoryTxn::new(&mut base);txn.allocated=Some(vec![0;1].into_boxed_slice());txn.commit();}
        let allocated=base.generation;assert_ne!(allocated,initial);
        MemoryTxn::new(&mut base).commit();assert_eq!(base.generation,allocated);
        {let mut txn=MemoryTxn::new(&mut base);txn.writes.insert(0,3);}
        assert_eq!(base.generation,allocated);
        {let mut txn=MemoryTxn::new(&mut base);txn.writes.insert(0,3);txn.commit();}
        let updated=base.generation;assert_ne!(updated,allocated);
        base.clear();assert_ne!(base.generation,updated);
    }
    #[test]
    fn dropped_transaction_does_not_publish_cells_or_tokens() {
        let mut base=SessionMemory::default();
        {
            let mut txn=MemoryTxn::new(&mut base);
            txn.allocated=Some(vec![0;2].into_boxed_slice());
            txn.writes.insert(0,7);
            assert_eq!(txn.token(NodeId(12)).unwrap(),1);
        }
        assert!(base.cells.is_none());
        assert!(base.tokens.is_empty());
        {
            let mut txn=MemoryTxn::new(&mut base);
            txn.allocated=Some(vec![0;2].into_boxed_slice());
            txn.writes.insert(0,7);
            txn.token(NodeId(12)).unwrap();
            txn.commit();
        }
        {
            let mut txn=MemoryTxn::new(&mut base);
            assert_eq!(txn.get(0).unwrap(),7);
            txn.writes.insert(0,9);
            assert_eq!(txn.token(NodeId(13)).unwrap(),2);
        }
        assert_eq!(base.cells.as_ref().unwrap()[0],7);
        assert_eq!(base.tokens,vec![NodeId(12)]);
        let mut txn=MemoryTxn::new(&mut base);
        txn.invalidated=true;
        txn.commit();
        assert!(base.cells.is_none());
        assert!(base.tokens.is_empty());
    }
}
