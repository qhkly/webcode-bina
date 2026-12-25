//! Experimental, bounded immutable 128-bit value domain. The graph itself is
//! authoritative: a type's directed 512-atom chain defines nibble positions,
//! and each value has exactly 32 nibble edges plus its type and domain root.
//! No symbol table key, hidden payload or cross-domain name is authoritative.
//! The opt-in local BApp typed bridge uses the same overlay; no network capability is added.
#![allow(dead_code)]

use crate::compiler::{Bytes, HostImports, Import, Program, Ty, Val};
use binary_core::{Graph, NodeId};
use binary_storage::{ChangeSetBuilder, CommitInfo, Store};
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, String>;
const NIBBLES: usize = 32;
const ALPHABET: usize = 16;
const ATOMS: usize = NIBBLES * ALPHABET;
// Pilot bounds: explicitly scoped members, no whole-graph scan. At most
// 256*34 value edges plus 512 layout edges. A later index can be derived
// from this representation if real use warrants it.
const MAX_MEMBERS: usize = 256;
const MAX_NEW: usize = 4;
const MAX_INPUTS: usize = 4;
const MAX_CALLS: usize = 64;
const MAX_SLICE_BYTES: usize = 256;
const MAX_SLICE_RANGES: usize = 4;
// Separate whole-sequence grant only: a nonfinal greedy UTF-8 chunk is
// at least 12 bytes (the next scalar can be at most four).
pub(crate) const MAX_SEQUENCE_RANGES: usize = 22;
// Each value: one node, 35 value links, plus nominal fact
// (4 nodes and 10 links). One record: owner+membership and
// 24 facts (instance_of + 22 chunks + extent). Includes reused
// values conservatively in the maximum; actual operations checked.
const MAX_SEQUENCE_GRAPH_OPS: usize = MAX_SEQUENCE_RANGES*50 + 2 + (MAX_SEQUENCE_RANGES+2)*14;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Key128([u8; 16]);
impl Key128 {
    pub(crate) fn parse(raw: &str) -> R<Self> {
        if raw.len() != 32
            || !raw
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("key must contain exactly 32 lowercase hexadecimal digits".into());
        }
        let bytes = Bytes::from_hex(raw)?;
        Self::from_bytes(bytes.as_slice())
    }
    pub(crate) fn from_bytes(raw: &[u8]) -> R<Self> {
        Ok(Self(
            raw.try_into().map_err(|_| "key must be exactly 128 bits")?,
        ))
    }
    fn nibbles(self) -> impl Iterator<Item = usize> {
        self.0
            .into_iter()
            .flat_map(|byte| [(byte >> 4) as usize, (byte & 15) as usize])
    }
}

/// Opt-in bounded text interpretation of the existing exact 128-bit layout.
/// The first byte is the UTF-8 byte length, followed by text and zero padding.
/// No hash or extra authoritative data is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueEncoding {
    Key128,
    Text15,
}
impl ValueEncoding {
    pub(crate) fn parse_input(self, raw: &str) -> R<Key128> {
        match self {
            Self::Key128 => Key128::parse(raw),
            Self::Text15 => self.encode(parse_text_wire(raw,15)?.as_slice()),
        }
    }
    pub(crate) fn parse_slice_input(self, raw: &str) -> R<Bytes> {
        if self != Self::Text15 {return Err("slice input requires text domain".into());}
        parse_text_wire(raw,MAX_SLICE_BYTES)
    }
    fn encode(self, raw: &[u8]) -> R<Key128> {
        match self {
            Self::Key128 => Key128::from_bytes(raw),
            Self::Text15 => {
                if raw.is_empty() || raw.len() > 15 || raw.contains(&0) || std::str::from_utf8(raw).is_err() {
                    return Err("text value must be 1..15 valid non-NUL UTF-8 bytes".into());
                }
                let mut data = [0; 16];
                data[0] = raw.len() as u8;
                data[1..=raw.len()].copy_from_slice(raw);
                Ok(Key128(data))
            }
        }
    }
    fn decode(self, key: &Key128) -> R<&[u8]> {
        match self {
            Self::Key128 => Ok(&key.0),
            Self::Text15 => {
                let n = key.0[0] as usize;
                if !(1..=15).contains(&n) {
                    return Err("invalid stored text length".into());
                }
                let raw = &key.0[1..=n];
                if self.encode(raw)? != *key {
                    return Err("noncanonical stored text padding".into());
                }
                Ok(raw)
            }
        }
    }
}

fn parse_text_wire(raw: &str, max: usize) -> R<Bytes> {
    let hex = raw.strip_prefix("text:").ok_or("text input needs text: followed by lowercase UTF-8 hex")?;
    if hex.is_empty() || hex.len() > max*2 || hex.len()%2 != 0
        || !hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err(format!("text input must have 1..{max} UTF-8 bytes in lowercase hex"));
    }
    let bytes=Bytes::from_hex(hex)?;
    if bytes.as_slice().contains(&0) || std::str::from_utf8(bytes.as_slice()).is_err(){
        return Err("text value must be valid non-NUL UTF-8 bytes".into());
    }
    Ok(bytes)
}

/// Trusted bootstrap only. The chain order defines every position and value,
/// rather than a mutable label -> byte dictionary. It is shared by domains.
pub(crate) fn stage_key_kind(builder: &mut ChangeSetBuilder) -> NodeId {
    let kind = builder.create_node();
    let mut previous = kind;
    for _ in 0..ATOMS {
        let next = builder.create_node();
        builder.connect(previous, next);
        previous = next;
    }
    kind
}

/// Bootstrap into the App's single installation graph. The nominal kind is
/// declared and empty; the same canonical chain is represented before install.
pub(crate) fn install_layout(graph: &mut Graph, kind: NodeId) -> R<()> {
    if !graph.node_exists(kind) || graph.out_degree(kind) != 0 {
        return Err("value kind must be an unused layout root".into());
    }
    let mut previous = kind;
    for _ in 0..ATOMS {
        let next = graph.create_node();
        graph.connect(previous, next).map_err(|e| e.to_string())?;
        previous = next;
    }
    Ok(())
}

/// Trusted bootstrap only. Existing declaration owns kind and scope, and
/// persists the resulting root association. No guest selects these identities.
pub(crate) fn stage_domain(
    builder: &mut ChangeSetBuilder,
    kind: NodeId,
    scope: NodeId,
) -> R<(NodeId, NodeId)> {
    if kind == scope {
        return Err("value kind and scope must differ".into());
    }
    let root = builder.create_node();
    let members = builder.create_node();
    builder
        .connect(root, kind)
        .connect(root, scope)
        .connect(root, members);
    Ok((root, members))
}

/// The host constructs this only from an explicitly authorized declaration.
/// quota=0 is read-only. The guest never receives kind/root/scope IDs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ValueGrant {
    pub(crate) root: NodeId,
    pub(crate) kind: NodeId,
    pub(crate) scope: NodeId,
    pub(crate) members: NodeId,
    pub(crate) quota: usize,
}

struct DomainView {
    grant: ValueGrant,
    members: NodeId,
    atoms: [NodeId; ATOMS],
    values: BTreeMap<Key128, NodeId>,
}

fn bounded_edges(graph: &Graph, node: NodeId, bound: usize) -> R<Vec<NodeId>> {
    if !graph.node_exists(node) || graph.out_degree(node) > bound {
        return Err("value domain graph budget or identity".into());
    }
    Ok(graph.outgoing(node))
}

impl DomainView {
    fn prepare(store: &Store, grant: ValueGrant, max_new: usize) -> R<Self> {
        if grant.quota > max_new
            || grant.root == grant.kind
            || grant.root == grant.scope
            || grant.kind == grant.scope
            || [grant.root, grant.kind, grant.scope].contains(&grant.members)
        {
            return Err("invalid value grant".into());
        }
        let g = store.graph();
        let root_edges = bounded_edges(g, grant.root, 3)?;
        if root_edges.len() != 3
            || !root_edges.contains(&grant.kind)
            || !root_edges.contains(&grant.scope)
            || !root_edges.contains(&grant.members)
        {
            return Err("value domain type or scope denied".into());
        }
        let members = grant.members;
        if members == grant.root || !g.node_exists(grant.scope) {
            return Err("invalid value domain root".into());
        }
        // Read the canonical order from the directed chain, not symbols or
        // allocator numbers. Abnormal degree, cycle, or overlap fails closed.
        let mut visited = BTreeSet::from([grant.root, grant.kind, grant.scope, members]);
        let mut atoms = [NodeId(0); ATOMS];
        let mut previous = grant.kind;
        for token in &mut atoms {
            let edges = bounded_edges(g, previous, 1)?;
            if edges.len() != 1 || !visited.insert(edges[0]) {
                return Err("invalid value layout chain".into());
            }
            *token = edges[0];
            previous = *token;
        }
        if !bounded_edges(g, previous, 0)?.is_empty() {
            return Err("invalid value layout tail".into());
        }
        let positions = atoms
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, i))
            .collect::<BTreeMap<_, _>>();
        let mut values = BTreeMap::new();
        for value in bounded_edges(g, members, MAX_MEMBERS)? {
            if !visited.insert(value) {
                return Err("value identity overlaps domain metadata".into());
            }
            let edges = bounded_edges(g, value, NIBBLES + 2)?;
            if edges.len() != NIBBLES + 2
                || !edges.contains(&grant.kind)
                || !edges.contains(&grant.root)
            {
                return Err("invalid value identity type or domain".into());
            }
            let mut nibbles = [None; NIBBLES];
            for node in edges
                .into_iter()
                .filter(|n| *n != grant.kind && *n != grant.root)
            {
                let offset = *positions.get(&node).ok_or("unknown value atom")?;
                if nibbles[offset / ALPHABET]
                    .replace((offset % ALPHABET) as u8)
                    .is_some()
                {
                    return Err("duplicate value nibble position".into());
                }
            }
            let mut raw = [0u8; 16];
            for (i, pair) in nibbles.chunks_exact(2).enumerate() {
                raw[i] = (pair[0].ok_or("missing value nibble")? << 4)
                    | pair[1].ok_or("missing value nibble")?;
            }
            if values.insert(Key128(raw), value).is_some() {
                return Err("duplicate immutable value identity".into());
            }
        }
        Ok(Self {
            grant,
            members,
            atoms,
            values,
        })
    }
}

/// Root-local overlay. Does not own or commit a Store; a future typed
/// reference host can stage these immutable values into its existing builder.
/// Only a trusted host may prepare it with a graph-validated domain grant.
pub(crate) struct ValueOverlay {
    view: DomainView,
    remaining: usize,
}
impl ValueOverlay {
    pub(crate) fn prepare(store: &Store, grant: ValueGrant) -> R<Self> {
        Ok(Self {
            view: DomainView::prepare(store, grant,MAX_NEW)?,
            remaining: grant.quota,
        })
    }
    pub(crate) fn lookup(&self, key: Key128) -> Option<NodeId> {
        self.view.values.get(&key).copied()
    }
    pub(crate) fn intern(&mut self, builder: &mut ChangeSetBuilder, key: Key128) -> R<NodeId> {
        if self.view.grant.quota == 0 {
            return Err("value intern denied by read-only grant".into());
        }
        if let Some(value) = self.lookup(key) {
            return Ok(value);
        }
        if self.remaining == 0 || self.view.values.len() >= MAX_MEMBERS {
            return Err("value intern quota or domain capacity".into());
        }
        if builder.peek_next_id().checked_add(1).is_none() {
            return Err("value node identity exhausted".into());
        }
        self.remaining -= 1;
        let value = builder.create_node();
        builder
            .connect(self.view.members, value)
            .connect(value, self.view.grant.kind)
            .connect(value, self.view.grant.root);
        for (position, nibble) in key.nibbles().enumerate() {
            builder.connect(value, self.view.atoms[position * ALPHABET + nibble]);
        }
        self.view.values.insert(key, value);
        Ok(value)
    }
}

/// Trusted typed-application binding: one fixed domain and exactly the
/// constructor fields permitted to receive its input values.
pub(crate) struct SequenceBinding {
    pub(crate) ordered_fields: Vec<NodeId>,
    pub(crate) extent_field: NodeId,
    pub(crate) extents: Vec<NodeId>,
}
struct SequenceState{
    binding:SequenceBinding,
    ranges:Vec<(usize,usize,Key128)>,
    sealed:bool,
}
pub(crate) struct ValueBinding {
    pub(crate) grant: ValueGrant,
    pub(crate) encoding: ValueEncoding,
    pub(crate) inputs: Vec<Key128>,
    pub(crate) slice_input: Option<Bytes>,
    pub(crate) readback: bool,
    pub(crate) sequence: Option<SequenceBinding>,
    pub(crate) fields: BTreeSet<NodeId>,
}
pub(crate) struct PreparedValues {
    overlay: ValueOverlay,
    encoding: ValueEncoding,
    inputs: Vec<Key128>,
    slice_input: Option<Bytes>,
    ranges: BTreeSet<(usize,usize)>,
    readback: bool,
    sequence:Option<SequenceState>,
    pub(crate) fields: BTreeSet<NodeId>,
    pub(crate) instance_of: NodeId,
    calls: usize,
}
impl PreparedValues {
    pub(crate) fn prepare(store: &Store, binding: ValueBinding, instance_of: NodeId) -> R<Self> {
        let is_slice=binding.slice_input.is_some();
        if (is_slice || binding.readback) && (!binding.inputs.is_empty() || binding.encoding!=ValueEncoding::Text15)
            || binding.readback && binding.grant.quota!=0
            || !is_slice && !binding.readback && binding.inputs.is_empty()
            || binding.inputs.len() > MAX_INPUTS
            || (binding.grant.quota == 0 && !binding.fields.is_empty())
            || (binding.grant.quota > 0 && binding.fields.is_empty())
        {
            return Err("invalid typed value binding".into());
        }
        if let Some(input)=&binding.slice_input {
            let raw=input.as_slice();
            if raw.is_empty() || raw.len()>MAX_SLICE_BYTES || raw.contains(&0) || std::str::from_utf8(raw).is_err(){
                return Err("invalid bounded slice input".into());
            }
        }
        let sequence=binding.sequence.map(|plan|SequenceState{binding:plan,ranges:Vec::new(),sealed:false});
        let overlay=if let Some(state)=&sequence {
            let plan=&state.binding;
            if !is_slice || binding.readback || plan.ordered_fields.len()!=MAX_SEQUENCE_RANGES
                || plan.extents.len()!=MAX_SEQUENCE_RANGES || binding.grant.quota!=MAX_SEQUENCE_RANGES
                || plan.ordered_fields.iter().copied().collect::<BTreeSet<_>>()!=binding.fields
                || binding.fields.contains(&plan.extent_field)
                || plan.extents.iter().copied().collect::<BTreeSet<_>>().len()!=MAX_SEQUENCE_RANGES {
                return Err("invalid whole sequence grant".into());
            }
            ValueOverlay{view:DomainView::prepare(store,binding.grant,MAX_SEQUENCE_RANGES)?,remaining:binding.grant.quota}
        } else {ValueOverlay::prepare(store,binding.grant)?};
        for key in overlay.view.values.keys().chain(binding.inputs.iter()) {
            binding.encoding.decode(key)?;
        }
        Ok(Self {
            overlay,
            encoding: binding.encoding,
            inputs: binding.inputs,
            slice_input: binding.slice_input,
            ranges: BTreeSet::new(),
            readback: binding.readback,
            sequence,
            fields: binding.fields,
            instance_of,
            calls: MAX_CALLS,
        })
    }
    pub(crate) fn kind(&self) -> NodeId {
        self.overlay.view.grant.kind
    }
    pub(crate) fn quota(&self) -> usize {
        self.overlay.view.grant.quota
    }
    pub(crate) fn graph_cost(&self) -> usize {
        3 + ATOMS + (NIBBLES + 3) * self.overlay.view.values.len()
    }
    pub(crate) fn existing_inputs(&self) -> Vec<NodeId> {
        // Validation only: these domain identities are not automatically added
        // to the guest's reference handle table. Each slice lookup or read
        // still requires its own range or visible-reference authorization.
        if self.readback {
            return self.overlay.view.values.values().copied().collect();
        }
        if let Some(raw)=&self.slice_input {
            return self.overlay.view.values.iter().filter_map(|(key,node)|{
                let chunk=self.encoding.decode(key).ok()?;
                raw.as_slice().windows(chunk.len()).any(|window|window==chunk).then_some(*node)
            }).collect();
        }
        self.inputs.iter().filter_map(|k|self.overlay.lookup(*k)).collect()
    }
    pub(crate) fn supports(&self, i: &Import) -> bool {
        if i.alias!="keys" {return false;}
        if self.readback {
            return matches!((i.name.as_str(),i.parameters.as_slice(),i.returns),("bytes",[Ty::Ref],Ty::Bytes))
                || self.slice_input.is_some() && matches!((i.name.as_str(),i.parameters.as_slice(),i.returns),("input",[Ty::Int],Ty::Bytes));
        }
        if self.slice_input.is_some(){
            return match (i.name.as_str(),i.parameters.as_slice(),i.returns){
                ("input",[Ty::Int],Ty::Bytes)|("slice_exists",[Ty::Int,Ty::Int],Ty::Bool)
                |("slice_lookup",[Ty::Int,Ty::Int],Ty::Ref)=>true,
                ("slice_intern",[Ty::Int,Ty::Int],Ty::Ref)=>self.quota()>0,
                _=>false,
            };
        }
        match (i.name.as_str(), i.parameters.as_slice(), i.returns) {
            ("input", [Ty::Int], Ty::Bytes)
            | ("exists", [Ty::Bytes], Ty::Bool)
            | ("lookup", [Ty::Bytes], Ty::Ref) => true,
            ("intern", [Ty::Bytes], Ty::Ref) => self.quota() > 0,
            _ => false,
        }
    }
    pub(crate) fn charge(&mut self) -> R<()> {
        self.calls = self.calls.checked_sub(1).ok_or("key call budget")?;
        Ok(())
    }
    pub(crate) fn input(&self, index: i64) -> R<Bytes> {
        let i = usize::try_from(index)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .ok_or("invalid key input index")?;
        if let Some(raw)=&self.slice_input{
            return if i==0 {Ok(raw.clone())} else {Err("invalid slice input index".into())};
        }
        Bytes::new(self.encoding.decode(self.inputs.get(i).ok_or("invalid key input index")?)?)
    }
    pub(crate) fn key(&self, b: &Bytes) -> R<Key128> {
        let key = self.encoding.encode(b.as_slice())?;
        if !self.inputs.contains(&key) {
            return Err("key not granted as an input".into());
        }
        Ok(key)
    }
    pub(crate) fn slice_key(&mut self,start:i64,end:i64)->R<Key128>{
        if self.readback{return Err("read-only value query cannot authorize slices".into());}
        let raw=self.slice_input.as_ref().ok_or("ungranted slice input")?;
        let start=usize::try_from(start).map_err(|_|"invalid slice range")?;
        let end=usize::try_from(end).map_err(|_|"invalid slice range")?;
        let bytes=raw.as_slice().get(start..end).ok_or("invalid slice range")?;
        let key=self.encoding.encode(bytes)?;
        if let Some(sequence)=&mut self.sequence{
            if sequence.sealed{return Err("whole sequence already sealed".into());}
            if sequence.ranges.iter().any(|(a,b,_)|*a==start&&*b==end){return Ok(key);}
            let expected=sequence.ranges.last().map_or(0,|(_,b,_)|*b);
            if start!=expected || sequence.ranges.len()>=MAX_SEQUENCE_RANGES{
                return Err("whole sequence range order or budget".into());
            }
            if end<raw.as_slice().len(){
                let first=raw.as_slice()[end];
                let width=if first<128{1}else if first<224{2}else if first<240{3}else{4};
                if end-start+width<=15{return Err("whole sequence noncanonical range".into());}
            }
            sequence.ranges.push((start,end,key));
            return Ok(key);
        }
        if !self.ranges.contains(&(start,end)) && self.ranges.len()>=MAX_SLICE_RANGES{
            return Err("slice range budget".into());
        }
        self.ranges.insert((start,end));
        Ok(key)
    }
    pub(crate) fn check_sequence_constructor(&mut self,values:&BTreeMap<NodeId,NodeId>)->R<()>{
        let Some(sequence)=&mut self.sequence else{return Ok(());};
        let plan=&sequence.binding;
        if sequence.sealed || sequence.ranges.is_empty()
            || sequence.ranges.last().map(|(_,end,_)|*end)!=self.slice_input.as_ref().map(|b|b.as_slice().len())
            || values.len()!=plan.ordered_fields.len()+1
            || values.get(&plan.extent_field)!=plan.extents.get(sequence.ranges.len()-1){
            return Err("whole sequence incomplete coverage or extent".into());
        }
        for (i,field) in plan.ordered_fields.iter().enumerate(){
            let key=sequence.ranges.get(i).unwrap_or(&sequence.ranges[0]).2;
            let node=self.overlay.lookup(key).ok_or("whole sequence missing range identity")?;
            if values.get(field)!=Some(&node){
                return Err("whole sequence field order or padding".into());
            }
        }
        sequence.sealed=true;
        Ok(())
    }
    pub(crate) fn finish_sequence(&self,graph_ops:usize)->R<()>{
        if let Some(sequence)=&self.sequence{
            if graph_ops>MAX_SEQUENCE_GRAPH_OPS{return Err("whole sequence graph write budget".into());}
            if graph_ops>0&&!sequence.sealed{return Err("whole sequence incomplete at commit".into());}
        }
        Ok(())
    }
    pub(crate) fn bytes_for(&self,node:NodeId)->R<Bytes>{
        if !self.readback {return Err("ungranted value readback".into());}
        let key=self.overlay.view.values.iter().find_map(|(key,id)|(*id==node).then_some(key))
            .ok_or("value not in granted domain")?;
        Bytes::new(self.encoding.decode(key)?)
    }
    pub(crate) fn lookup(&self, key: Key128) -> Option<NodeId> {
        self.overlay.lookup(key)
    }
    pub(crate) fn intern(&mut self, builder: &mut ChangeSetBuilder, key: Key128) -> R<NodeId> {
        self.overlay.intern(builder, key)
    }
}

/// The isolated harness owns one exclusive Store root transaction. It uses
/// the same builder for the overlay and other trusted staged graph effects.
/// Dropping it, including a failed checked program, commits nothing.
struct ValueTransaction<'a> {
    store: &'a mut Store,
    overlay: ValueOverlay,
    builder: ChangeSetBuilder,
}
impl<'a> ValueTransaction<'a> {
    fn begin(store: &'a mut Store, grant: ValueGrant) -> R<Self> {
        let overlay = ValueOverlay::prepare(store, grant)?;
        let builder = store.builder();
        Ok(Self {
            store,
            overlay,
            builder,
        })
    }
    fn lookup(&self, key: Key128) -> Option<NodeId> {
        self.overlay.lookup(key)
    }
    fn intern(&mut self, key: Key128) -> R<NodeId> {
        self.overlay.intern(&mut self.builder, key)
    }
    fn commit(self) -> R<Option<CommitInfo>> {
        if self.builder.is_empty() {
            return Ok(None);
        }
        self.store
            .commit(&self.builder.build())
            .map(Some)
            .map_err(|e| e.to_string())
    }
}

/// Separate experimental Bina host: accepts only the originally supplied
/// bounded input values, no global lookup or caller-chosen domain, and only
/// these complete checked signatures. Existing refs/native/API hosts are unchanged.
struct ValueHost<'a> {
    transaction: ValueTransaction<'a>,
    inputs: Vec<Key128>,
    calls: usize,
}
impl ValueHost<'_> {
    fn granted_key(&self, value: &Bytes) -> R<Key128> {
        let key = Key128::from_bytes(value.as_slice())?;
        if !self.inputs.contains(&key) {
            return Err("key not granted as an input".into());
        }
        Ok(key)
    }
}
impl HostImports for ValueHost<'_> {
    fn supports(&self, import: &Import) -> bool {
        if import.alias != "keys" {
            return false;
        }
        match (
            import.name.as_str(),
            import.parameters.as_slice(),
            import.returns,
        ) {
            ("input", [Ty::Int], Ty::Bytes)
            | ("exists", [Ty::Bytes], Ty::Bool)
            | ("lookup", [Ty::Bytes], Ty::Ref) => true,
            ("intern", [Ty::Bytes], Ty::Ref) => self.transaction.overlay.view.grant.quota > 0,
            _ => false,
        }
    }
    fn invoke(&mut self, import: &Import, args: &[Val]) -> R<Val> {
        if !self.supports(import) {
            return Err("ungranted key capability".into());
        }
        self.calls = self.calls.checked_sub(1).ok_or("key call budget")?;
        match (import.name.as_str(), args) {
            ("input", [Val::Int(index)]) => {
                let i = usize::try_from(*index)
                    .ok()
                    .and_then(|i| i.checked_sub(1))
                    .ok_or("invalid key input index")?;
                let key = self.inputs.get(i).ok_or("invalid key input index")?;
                Ok(Val::Bytes(Bytes::new(&key.0)?))
            }
            ("exists", [Val::Bytes(bytes)]) => Ok(Val::Bool(
                self.transaction.lookup(self.granted_key(bytes)?).is_some(),
            )),
            ("lookup", [Val::Bytes(bytes)]) => Ok(Val::Ref(
                self.transaction
                    .lookup(self.granted_key(bytes)?)
                    .ok_or("unknown key")?,
            )),
            ("intern", [Val::Bytes(bytes)]) => {
                let key = self.granted_key(bytes)?;
                Ok(Val::Ref(self.transaction.intern(key)?))
            }
            _ => Err("invalid key invocation".into()),
        }
    }
}
pub(crate) struct ValueRun {
    pub(crate) value: Val,
    pub(crate) commit: Option<CommitInfo>,
}
pub(crate) fn run_value_program(
    program: &Program,
    store: &mut Store,
    grant: ValueGrant,
    inputs: &[Key128],
) -> R<ValueRun> {
    if inputs.is_empty() || inputs.len() > MAX_INPUTS {
        return Err("key input budget".into());
    }
    let mut host = ValueHost {
        transaction: ValueTransaction::begin(store, grant)?,
        inputs: inputs.to_vec(),
        calls: MAX_CALLS,
    };
    let value = program.run_with_host(&mut host)?;
    // Ref is opaque in Bina and never returned from this host. A rejected
    // result shape also drops all staged effects.
    if !matches!(value, Val::Int(_) | Val::Bool(_)) {
        return Err("key program must return Int or Bool".into());
    }
    let commit = host.transaction.commit()?;
    Ok(ValueRun { value, commit })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        process::{Command, Stdio},
        time::{SystemTime, UNIX_EPOCH},
    };
    const KEY_A: &str = "9f17e2d4e8a54d3fb23f72eea5b6107c";
    const KEY_B: &str = "9f17e2d4e8a54d3fb23f72eea5b6107d";
    const KEY_C: &str = "00000000000000000000000000000000";
    const READ: &str = r#"
import keys.input(index:Int)->Bytes;
import keys.exists(value:Bytes)->Bool;
fn main()->Int { if keys.exists(keys.input(1)) {1} else {0} }
"#;
    const WRITE: &str = r#"
import keys.input(index:Int)->Bytes;
import keys.exists(value:Bytes)->Bool;
import keys.lookup(value:Bytes)->Ref;
import keys.intern(value:Bytes)->Ref;
fn main()->Int {
    let k:Bytes=keys.input(1);
    let a:Ref=keys.intern(k);
    let b:Ref=keys.intern(k);
    let same:Bool=assert(a==b,"different key identity");
    let readback:Bool=assert(keys.exists(k) && keys.lookup(k)==a,"staged lookup failed");
    1
}
"#;
    const WRITE_TWO: &str = r#"
import keys.input(index:Int)->Bytes;
import keys.intern(value:Bytes)->Ref;
fn main()->Int {
    let a:Ref=keys.intern(keys.input(1));
    let b:Ref=keys.intern(keys.input(2));
    let distinct:Bool=assert(a!=b,"different keys merged");
    2
}
"#;
    const FAIL: &str = r#"
import keys.input(index:Int)->Bytes;
import keys.intern(value:Bytes)->Ref;
fn main()->Int {
    let a:Ref=keys.intern(keys.input(1));
    let b:Ref=keys.intern(keys.input(2));
    let fail:Bool=assert(a==b,"abort after two staged keys");
    0
}
"#;
    struct Fixture {
        path: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "bina-value-domain-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let mut store = Store::open(&path).unwrap();
            let mut b = store.builder();
            let kind = stage_key_kind(&mut b);
            let scope_a = b.create_node();
            let scope_b = b.create_node();
            let (a, members_a) = stage_domain(&mut b, kind, scope_a).unwrap();
            let (c, members_b) = stage_domain(&mut b, kind, scope_b).unwrap();
            for (label, node) in [
                ("fixture-kind", kind),
                ("fixture-scope-a", scope_a),
                ("fixture-scope-b", scope_b),
                ("fixture-a", a),
                ("fixture-b", c),
                ("fixture-members-a", members_a),
                ("fixture-members-b", members_b),
            ] {
                b.bind_symbol(label, node);
            }
            store.commit(&b.build()).unwrap();
            Self { path }
        }
        fn open(&self) -> Store {
            Store::open(&self.path).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
    fn grant(s: &Store, b: bool, quota: usize) -> ValueGrant {
        let id = |n: &str| s.symbols().resolve(n).unwrap();
        ValueGrant {
            root: id(if b { "fixture-b" } else { "fixture-a" }),
            kind: id("fixture-kind"),
            scope: id(if b {
                "fixture-scope-b"
            } else {
                "fixture-scope-a"
            }),
            members: id(if b {
                "fixture-members-b"
            } else {
                "fixture-members-a"
            }),
            quota,
        }
    }
    fn prog(source: &str) -> Program {
        crate::compiler::check_host_source(source, "key-test.bina")
            .unwrap_or_else(|e| panic!("{}", e.message))
    }
    fn key(raw: &str) -> Key128 {
        Key128::parse(raw).unwrap()
    }
    #[derive(Debug, PartialEq, Eq)]
    struct Snapshot {
        revision: u64,
        allocator: u64,
        nodes: Vec<NodeId>,
        edges: Vec<(NodeId, NodeId)>,
        symbols: Vec<(String, NodeId)>,
    }
    fn snapshot(s: &Store) -> Snapshot {
        let mut nodes = s.graph().nodes().collect::<Vec<_>>();
        let mut edges = s.graph().links().collect::<Vec<_>>();
        nodes.sort();
        edges.sort();
        // No dynamically created labels are permitted: record aliases of all graph nodes.
        let mut symbols = nodes
            .iter()
            .flat_map(|node| {
                s.symbols()
                    .labels_of(*node)
                    .iter()
                    .map(|label| (label.clone(), *node))
            })
            .collect::<Vec<_>>();
        symbols.sort();
        Snapshot {
            revision: s.commits(),
            allocator: s.graph().next_id(),
            nodes,
            edges,
            symbols,
        }
    }
    #[test]
    fn text15_identity_roundtrips_exact_bytes_and_rejects_noncanonical_input() {
        let e = ValueEncoding::Text15;
        for raw in ["a", "tea cup", "茶", "🙂", "é", "e\u{301}", "123456789012345"] {
            let key = e.encode(raw.as_bytes()).unwrap();
            assert_eq!(e.decode(&key).unwrap(), raw.as_bytes());
            let wire = format!("text:{}", raw.as_bytes().iter().map(|b|format!("{b:02x}")).collect::<String>());
            assert_eq!(e.parse_input(&wire).unwrap(), key);
        }
        assert_ne!(e.encode("é".as_bytes()).unwrap(),e.encode("e\u{301}".as_bytes()).unwrap());
        for bad in ["text:", "text:0", "text:FF", "text:ff", "text:00", "text:61zz", "text:31323334353637383930313233343536", KEY_A] {
            assert!(e.parse_input(bad).is_err(), "{bad}");
        }
        let mut noncanonical=e.encode(b"a").unwrap();
        noncanonical.0[15]=1;
        assert!(e.decode(&noncanonical).is_err());
    }
    #[test]
    fn text15_typed_domain_rejects_noncanonical_graph_value_before_effects() {
        let f=Fixture::new();
        let mut s=f.open();
        let write=grant(&s,false,1);
        let read=grant(&s,false,0);
        let e=ValueEncoding::Text15;
        let good=e.encode("茶".as_bytes()).unwrap();
        let mut bad=e.encode(b"a").unwrap();
        bad.0[15]=1;
        // A structurally valid legacy key layout but invalid canonical text.
        run_value_program(&prog(WRITE), &mut s, write, &[bad]).unwrap();
        let before=snapshot(&s);
        let binding=ValueBinding{grant:read,encoding:e,inputs:vec![good],slice_input:None,readback:false,sequence:None,fields:BTreeSet::new()};
        let error=PreparedValues::prepare(&s,binding,read.kind).err().unwrap();
        assert!(error.contains("noncanonical stored text padding"),"{error}");
        assert_eq!(snapshot(&s),before);
        assert!(ValueOverlay::prepare(&s,read).unwrap().lookup(bad).is_some());
    }
    #[test]
    fn independent_bina_value_identity_is_exact_durable_and_scoped() {
        let f = Fixture::new();
        let mut s = f.open();
        let read = grant(&s, false, 0);
        let write = grant(&s, false, 2);
        let initial = snapshot(&s);
        let unknown = run_value_program(&prog(READ), &mut s, read, &[key(KEY_A)]).unwrap();
        assert_eq!(unknown.value, Val::Int(0));
        assert!(unknown.commit.is_none());
        assert_eq!(snapshot(&s), initial);
        let created =
            run_value_program(&prog(WRITE_TWO), &mut s, write, &[key(KEY_A), key(KEY_B)]).unwrap();
        assert_eq!(created.value, Val::Int(2));
        assert!(created.commit.is_some());
        let committed = snapshot(&s);
        assert_eq!(committed.revision, initial.revision + 1);
        assert_eq!(committed.nodes.len(), initial.nodes.len() + 2);
        assert_eq!(
            committed.edges.len(),
            initial.edges.len() + 2 * (NIBBLES + 3)
        );
        assert_eq!(committed.symbols, initial.symbols);
        let a = DomainView::prepare(&s, read,MAX_NEW).unwrap();
        let va = a.values[&key(KEY_A)];
        let vb = a.values[&key(KEY_B)];
        assert_ne!(va, vb);
        drop(s);
        let mut s = f.open();
        let a = DomainView::prepare(&s, read,MAX_NEW).unwrap();
        assert_eq!(a.values[&key(KEY_A)], va);
        assert_eq!(a.values[&key(KEY_B)], vb);
        assert_eq!(
            run_value_program(&prog(READ), &mut s, read, &[key(KEY_A)])
                .unwrap()
                .value,
            Val::Int(1)
        );
        assert!(
            run_value_program(&prog(WRITE), &mut s, write, &[key(KEY_A)])
                .unwrap()
                .commit
                .is_none()
        );
        assert_eq!(snapshot(&s), committed);
        let b = grant(&s, true, 1);
        assert_eq!(
            run_value_program(&prog(READ), &mut s, b, &[key(KEY_A)])
                .unwrap()
                .value,
            Val::Int(0)
        );
        run_value_program(&prog(WRITE), &mut s, b, &[key(KEY_A)]).unwrap();
        assert_ne!(DomainView::prepare(&s, b,MAX_NEW).unwrap().values[&key(KEY_A)], va);
        let wrong = ValueGrant {
            scope: b.scope,
            ..write
        };
        assert!(run_value_program(&prog(WRITE), &mut s, wrong, &[key(KEY_C)]).is_err());
    }
    #[test]
    fn value_quota_and_failed_program_leave_no_nodes_symbols_or_success() {
        let f = Fixture::new();
        let mut s = f.open();
        let write = grant(&s, false, 2);
        let read = grant(&s, false, 0);
        let initial = snapshot(&s);
        assert!(run_value_program(&prog(FAIL), &mut s, write, &[key(KEY_A), key(KEY_B)]).is_err());
        assert_eq!(snapshot(&s), initial);
        assert!(
            run_value_program(
                &prog(WRITE_TWO),
                &mut s,
                ValueGrant { quota: 1, ..write },
                &[key(KEY_A), key(KEY_B)]
            )
            .is_err()
        );
        assert_eq!(snapshot(&s), initial);
        assert!(run_value_program(&prog(WRITE), &mut s, read, &[key(KEY_A)]).is_err());
        assert!(
            run_value_program(
                &prog(WRITE),
                &mut s,
                ValueGrant {
                    quota: MAX_NEW + 1,
                    ..write
                },
                &[key(KEY_A)]
            )
            .is_err()
        );
        assert!(
            run_value_program(&prog(WRITE), &mut s, write, &[key(KEY_A); MAX_INPUTS + 1]).is_err()
        );
        let escape = prog(
            r#"import keys.input(index:Int)->Bytes; import keys.intern(value:Bytes)->Ref; fn main()->Ref {keys.intern(keys.input(1))}"#,
        );
        assert!(run_value_program(&escape, &mut s, write, &[key(KEY_A)]).is_err());
        assert_eq!(snapshot(&s), initial);
        let ungranted = prog(
            r#"import keys.intern(value:Bytes)->Ref; fn main()->Int {let v:Ref=keys.intern("0123456789abcdef"); 1}"#,
        );
        assert!(run_value_program(&ungranted, &mut s, write, &[key(KEY_A)]).is_err());
        assert_eq!(snapshot(&s), initial);
        assert!(Key128::parse("9F17e2d4e8a54d3fb23f72eea5b6107c").is_err());
        assert!(Key128::parse("1234").is_err());
        assert!(Key128::parse(&"a".repeat(33)).is_err());
    }
    #[test]
    fn value_and_other_trusted_graph_effect_share_one_builder_and_rollback() {
        let f = Fixture::new();
        let mut s = f.open();
        let g = grant(&s, false, 2);
        let initial = snapshot(&s);
        {
            let mut tx = ValueTransaction::begin(&mut s, g).unwrap();
            let value = tx.intern(key(KEY_A)).unwrap();
            let unrelated_business = tx.builder.create_node();
            tx.builder.connect(unrelated_business, value);
            // Simulate root failure after both kinds of staged effect.
        }
        assert_eq!(snapshot(&s), initial);
        let mut tx = ValueTransaction::begin(&mut s, g).unwrap();
        let value = tx.intern(key(KEY_A)).unwrap();
        let business = tx.builder.create_node();
        tx.builder.connect(business, value);
        tx.commit().unwrap();
        assert_eq!(s.commits(), initial.revision + 1);
        assert!(s.graph().exists(business, value));
        assert_eq!(
            DomainView::prepare(&s, g,MAX_NEW).unwrap().values[&key(KEY_A)],
            value
        );
    }
    #[test]
    fn malformed_or_duplicate_graph_value_fails_closed_without_symbol_index() {
        let f = Fixture::new();
        let mut s = f.open();
        let g = grant(&s, false, 1);
        run_value_program(&prog(WRITE), &mut s, g, &[key(KEY_C)]).unwrap();
        let view = DomainView::prepare(&s, g,MAX_NEW).unwrap();
        let original = view.values[&key(KEY_C)];
        assert!(s.symbols().labels_of(original).is_empty());
        let mut b = s.builder();
        let duplicate = b.create_node();
        b.connect(view.members, duplicate);
        for edge in s.graph().outgoing(original) {
            b.connect(duplicate, edge);
        }
        s.commit(&b.build()).unwrap();
        let corrupted = snapshot(&s);
        assert!(run_value_program(&prog(READ), &mut s, g, &[key(KEY_C)]).is_err());
        assert_eq!(snapshot(&s), corrupted);
    }
    #[test]
    fn value_domain_capacity_is_bounded() {
        let f = Fixture::new();
        let mut s = f.open();
        let g = grant(&s, false, 1);
        let view = DomainView::prepare(&s, g,MAX_NEW).unwrap();
        // Bootstrap exactly the valid capacity using the canonical graph shape.
        let mut b = s.builder();
        for i in 0..MAX_MEMBERS {
            let key = Key128((i as u128).to_be_bytes());
            let value = b.create_node();
            b.connect(view.members, value)
                .connect(value, g.kind)
                .connect(value, g.root);
            for (p, n) in key.nibbles().enumerate() {
                b.connect(value, view.atoms[p * ALPHABET + n]);
            }
        }
        s.commit(&b.build()).unwrap();
        let before = snapshot(&s);
        assert_eq!(
            run_value_program(&prog(READ), &mut s, g, &[key(KEY_C)])
                .unwrap()
                .value,
            Val::Int(1)
        );
        assert!(run_value_program(&prog(WRITE), &mut s, g, &[key(KEY_A)]).is_err());
        assert_eq!(snapshot(&s), before);
    }
    #[test]
    #[ignore = "private subprocess fixture worker; launched by concurrency test"]
    fn child_value_worker() {
        let path = std::env::var("BINA_TEST_VALUE_DOMAIN").expect("fixture path required");
        assert!(
            PathBuf::from(&path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("bina-value-domain-")
        );
        let mut s = match Store::open(&path) {
            Ok(s) => s,
            Err(e) if e.to_string().contains("writer.lock held") => {
                println!("lock-contended");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        let g = grant(&s, false, 1);
        let result = run_value_program(&prog(WRITE), &mut s, g, &[key(KEY_A)]).unwrap();
        assert_eq!(result.value, Val::Int(1));
        println!("key-complete");
    }
    #[test]
    fn independent_processes_intern_same_value_once_and_reopen() {
        let f = Fixture::new();
        let before = snapshot(&f.open());
        let launch = || {
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "value_domain::tests::child_value_worker",
                    "--ignored",
                    "--nocapture",
                ])
                .env("BINA_TEST_VALUE_DOMAIN", &f.path)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        };
        let a = launch();
        let b = launch();
        let mut complete = 0;
        for result in [a.wait_with_output().unwrap(), b.wait_with_output().unwrap()] {
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let stdout = String::from_utf8_lossy(&result.stdout);
            if stdout.contains("key-complete") {
                complete += 1;
            } else {
                assert!(stdout.contains("lock-contended"), "{stdout}");
            }
        }
        assert!(complete >= 1);
        let mut s = f.open();
        assert_eq!(s.commits(), before.revision + 1);
        let g = grant(&s, false, 1);
        let after = snapshot(&s);
        assert!(
            run_value_program(&prog(WRITE), &mut s, g, &[key(KEY_A)])
                .unwrap()
                .commit
                .is_none()
        );
        assert_eq!(snapshot(&s), after);
        assert_eq!(DomainView::prepare(&s, g,MAX_NEW).unwrap().values.len(), 1);
    }
    #[test]
    fn value_scope_member_anchor_and_layout_are_checked_before_lookup() {
        let f = Fixture::new();
        let mut s = f.open();
        let g = grant(&s, false, 1);
        let before = snapshot(&s);
        let other = grant(&s, true, 1);
        assert!(
            run_value_program(
                &prog(READ),
                &mut s,
                ValueGrant {
                    members: other.members,
                    ..g
                },
                &[key(KEY_A)]
            )
            .is_err()
        );
        assert_eq!(snapshot(&s), before);
        let view = DomainView::prepare(&s, g,MAX_NEW).unwrap();
        let mut b = s.builder();
        // Malformed chain may not be repaired by scanning arbitrary nodes.
        b.disconnect(view.atoms[0], view.atoms[1]);
        b.connect(view.atoms[0], g.kind);
        s.commit(&b.build()).unwrap();
        let broken = snapshot(&s);
        assert!(run_value_program(&prog(WRITE), &mut s, g, &[key(KEY_A)]).is_err());
        assert_eq!(snapshot(&s), broken);
    }
    #[test]
    fn value_host_call_budget_and_wrong_input_shape_fail_atomically() {
        let f = Fixture::new();
        let mut s = f.open();
        let g = grant(&s, false, 2);
        let before = snapshot(&s);
        let flood = prog(
            r#"
import keys.input(index:Int)->Bytes;
import keys.intern(value:Bytes)->Ref;
import keys.exists(value:Bytes)->Bool;
fn main()->Int {
    let k:Bytes=keys.input(1);
    let first:Ref=keys.intern(k);
    let n:Int=while i:Int=0;i<70 {let checked:Bool=keys.exists(k); i+1};
    n
}
"#,
        );
        let error = run_value_program(&flood, &mut s, g, &[key(KEY_A)])
            .err()
            .unwrap();
        assert!(error.contains("key call budget"), "{error}");
        assert_eq!(snapshot(&s), before);
        let invalid = prog(
            r#"import keys.intern(value:Bytes)->Ref; fn main()->Int {let v:Ref=keys.intern("x"); 1}"#,
        );
        let error = run_value_program(&invalid, &mut s, g, &[key(KEY_A)])
            .err()
            .unwrap();
        assert!(error.contains("128 bits"), "{error}");
        assert_eq!(snapshot(&s), before);
    }
}
