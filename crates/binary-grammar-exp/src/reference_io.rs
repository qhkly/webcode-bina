//! Scoped node-reference operations. The graph owns identity and values;
//! an invocation carries only local handles and a bounded write overlay.
use crate::compiler::{HostImports, Import, Program, Ty, Val};
use binary_core::NodeId;
use binary_storage::{CommitInfo, Store};
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, String>;
pub(crate) const MAX_HANDLES: usize = 4096;
pub(crate) const MAX_CALLS: usize = 4096;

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

pub(crate) struct Slot {
    pub(crate) binding: NodeId,
    pub(crate) initial: NodeId,
    pub(crate) current: NodeId,
    pub(crate) writable: bool,
    pub(crate) targets: BTreeSet<NodeId>,
}

struct ReferenceEffects<'a> {
    handles: &'a [NodeId],
    ids: BTreeMap<NodeId, i64>,
    slots: BTreeMap<(NodeId, NodeId), Slot>,
    calls: usize,
    writes: usize,
    slot_ids: BTreeSet<NodeId>,
}

impl ReferenceEffects<'_> {
    fn node(&self, handle: i64) -> R<NodeId> {
        usize::try_from(handle)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| self.handles.get(n))
            .copied()
            .ok_or_else(|| "invalid reference handle".into())
    }
}

impl HostImports for ReferenceEffects<'_> {
    fn supports(&self, import: &Import) -> bool {
        import.alias == "refs"
            && match import.name.as_str() {
                "get" => import.parameters == [Ty::Int, Ty::Int] && import.returns == Ty::Int,
                "set" => {
                    import.parameters == [Ty::Int, Ty::Int, Ty::Int] && import.returns == Ty::Bool
                }
                _ => false,
            }
    }

    fn invoke(&mut self, import: &Import, args: &[Val]) -> R<Val> {
        if !self.supports(import) {
            return Err("ungranted reference capability".into());
        }
        self.calls = self.calls.checked_sub(1).ok_or("reference call budget")?;
        match (import.name.as_str(), args) {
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
                if !field.targets.contains(&value) {
                    return Err("reference value outside slot contract".into());
                }
                if !field.writable {
                    return Err("reference slot is read-only".into());
                }
                self.writes = self.writes.checked_sub(1).ok_or("reference write budget")?;
                field.current = value;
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
                binding: grant.slot,
                initial: value,
                current: value,
                writable: grant.writable,
                targets,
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
    let mut effects = ReferenceEffects {
        handles,
        ids,
        slots,
        calls: max_calls,
        writes: max_writes,
        slot_ids,
    };
    let value = program.run_with_host(&mut effects)?;
    let mut builder = store.builder();
    for field in effects.slots.into_values() {
        if field.initial != field.current {
            builder
                .disconnect(field.binding, field.initial)
                .connect(field.binding, field.current);
        }
    }
    let commit = if builder.is_empty() {
        None
    } else {
        Some(store.commit(&builder.build()).map_err(|e| e.to_string())?)
    };
    Ok((value, commit))
}
