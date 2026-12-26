//! # Round-17 adapter: the durable home of a compiled [`World`] is a real [`Store`].
//!
//! Frozen mapping: `docs/decision/wml-storage-mapping-r17.md`. **The Store is the only authority on
//! disk**; a `World` never outlives its process — every process rebuilds it from `graph + symbols`
//! ("图 + 符号索引；索引可丢，图自足"). There is no second storage format here and no private
//! serialization: this module only produces [`ChangeSet`]s and drives the public `Store` API
//! (`validate -> WAL fsync -> apply`, atomic per commit; snapshots stay `Store::snapshot`'s job).
//!
//! Two vocabulary facts the mapping must not paper over:
//! - structural ids (kernel `1–16` + experiment reserved `17–24`, roles included) ARE semantics and are
//!   reproduced by value into an otherwise-empty store; `KernelInfo.reserved_max` records the vocabulary;
//! - this directory is a **binary-grammar-exp vocabulary** store: `memory_mcp::Engine` bootstraps the
//!   16-id kernel and would misread the `17–24` bindings, so the two must not open the same directory.
//!
//! RoleScope persisted here is a retrieval discipline, NOT an ACL; authorization stays with the host.

use std::collections::BTreeSet;

use binary_core::NodeId;
use binary_storage::{ChangeSet, KernelInfo, Op, Store, StoreError, StoreResult};

use crate::grammar::{World, EXPERIMENT_RESERVED_MAX};

/// Separator for the homonym-carrying symbol bindings written by this adapter.
///
/// The `SymbolTable` resolves one label to exactly ONE node (`fwd: label -> node`); a rebind steals the
/// label from the previous node. Homonym multiplicity ("张三" as two entities, WML behaviour C) therefore
/// lives ONLY in `World::labels`, and would be silently lost across a restart. The adapter carries it in
/// the sanctioned symbol channel: for EVERY `(label, node)` binding it also writes
/// `format!("{display}{HOMONYM_SEP}{node_id}")` bound to that node; `World::from_parts` expands these back
/// into the multi-valued label index. Documented bound: a USER-chosen label containing this control
/// character would decode as a homonym binding — `\u{1f}` is reserved by the adapter (WML identifiers can
/// never contain it; free-form `label "…"` strings should not either).
pub const HOMONYM_SEP: char = '\u{1f}';

/// Decode `"<display>{SEP}<node-id>"`; `None` for ordinary labels.
pub fn split_homonym_binding(label: &str) -> Option<(String, NodeId)> {
    let (display, id) = label.rsplit_once(HOMONYM_SEP)?;
    let id = id.parse::<u64>().ok()?;
    Some((display.to_string(), NodeId(id)))
}

/// The full symbol encoding of a world: the plain binding for the display label (what single-valued
/// consumers see) PLUS a qualified binding for every `(label, node)` pair (what preserves homonyms).
fn symbol_encoding(world: &World) -> Vec<(String, NodeId)> {
    let mut out: Vec<(String, NodeId)> = Vec::new();
    for (key, node) in world.label_bindings() {
        let display = world.label_display(&key).unwrap_or_else(|| key.clone());
        out.push((display.clone(), node)); // plain: same pair the World's own SymbolTable keeps
        out.push((format!("{display}{HOMONYM_SEP}{}", node.0), node)); // qualified: multiplicity
    }
    out.sort();
    out.dedup();
    out
}

/// Dump a whole [`World`] into a **fresh** store as ONE atomic commit.
///
/// Nodes are created by explicit id (the ids carry the role semantics), then every link, then every
/// symbol binding; `validate` runs inside `Store::commit` before anything is logged, so a rejected
/// install writes nothing. A non-empty store is refused: this adapter never overwrites an authority.
pub fn install(store: &mut Store, world: &World) -> StoreResult<()> {
    // install is the only entry allowed to meet default metadata: a fully EMPTY store is fresh.
    check_vocabulary_for(store, true)?;
    if store.graph().node_count() != 0 || store.symbols().len() != 0 {
        return Err(StoreError::Invalid(
            "install targets a fresh store: refusing to merge a world into an existing authority".into(),
        ));
    }
    // Declare the vocabulary BEFORE any data lands. set_kernel_info and commit are NOT atomic, but
    // this ordering shrinks the crash gap to "vocabulary declared, graph still empty" — a state that
    // both sides refuse safely (the Engine sees foreign reserved_max, re-install sees a fresh store).
    // The R17 order (commit first) had the opposite gap: a crash between the two left a 24-vocabulary
    // graph with NO kernel.bin, which the Engine would silently adopt as its own.
    store.set_kernel_info(KernelInfo {
        version: binary_pattern::kernel::KERNEL_VERSION,
        reserved_max: EXPERIMENT_RESERVED_MAX,
    })?;
    let mut changes = ChangeSet::new();
    let mut ids: Vec<NodeId> = world.graph.nodes().collect();
    ids.sort();
    for id in ids {
        changes.push(Op::CreateNode(id));
    }
    let mut links: Vec<(NodeId, NodeId)> = world.graph.links().collect();
    links.sort();
    for (a, b) in links {
        changes.push(Op::Connect(a, b));
    }
    for (label, node) in symbol_encoding(world) {
        changes.push(Op::BindSymbol(label, node));
    }
    store.commit(&changes).map(|_| ())
}

/// Symmetric vocabulary gate (round 18, `docs/decision/wml-memory-mcp-vocab-r18.md`; tightened in
/// round 19, `docs/decision/wml-mcp-read-boundary-r19.md`): this adapter owns EXACTLY
/// `{version: KERNEL_VERSION, reserved_max: EXPERIMENT_RESERVED_MAX}` — BOTH fields must match, so a
/// foreign future dialect (`version=2, reserved_max=24`) is refused too. A directory whose metadata is
/// missing (`KernelInfo::default`) is of UNKNOWN provenance: `sync`/`load` refuse it outright unless
/// the graph is empty (nothing to misattribute), and `install` still requires a fully empty store.
fn check_vocabulary(store: &Store) -> StoreResult<()> {
    check_vocabulary_for(store, false)
}

/// `allow_default_empty`: default metadata on an EMPTY graph is a fresh store (install's case);
/// default metadata on a NON-EMPTY graph is unknown provenance and must never be served as WML.
fn check_vocabulary_for(store: &Store, allow_default_empty: bool) -> StoreResult<()> {
    let info = store.kernel_info();
    let foreign = |why: String| {
        Err(StoreError::Invalid(format!(
            "unsupported foreign kernel/vocabulary: {why} (the grammar adapter requires exactly \
             version {}, reserved_max {EXPERIMENT_RESERVED_MAX}); refusing to read or write a \
             foreign graph",
            binary_pattern::kernel::KERNEL_VERSION,
        )))
    };
    if info == KernelInfo::default() {
        if store.graph().node_count() == 0 {
            // fresh store: fine for install, a no-op world for load/sync
            if allow_default_empty {
                return Ok(());
            }
            return foreign("kernel metadata is missing and the store is empty (fresh, uninitialized)".into());
        }
        return foreign(format!(
            "kernel metadata is missing but the graph holds {} nodes — unknown provenance, \
             it must not be served as WML",
            store.graph().node_count()
        ));
    }
    if info.version != binary_pattern::kernel::KERNEL_VERSION || info.reserved_max != EXPERIMENT_RESERVED_MAX {
        return foreign(format!("kernel version {}, reserved_max {}", info.version, info.reserved_max));
    }
    Ok(())
}

/// Commit the DELTA between the store and an evolved [`World`].
///
/// Sound because every `World` mutation is monotone (nodes and links are only ever ADDED — `forget`,
/// `supersedes`, negation and aliases are all new edges; there is no `disconnect`/`remove` on this
/// World). A store edge that the world no longer has is structural divergence and is refused instead of
/// silently overwritten. An unchanged world commits nothing (`Ok(None)`).
pub fn sync(store: &mut Store, world: &World) -> StoreResult<Option<binary_storage::CommitInfo>> {
    sync_with_symbol_ops(store, world, Vec::new())
}

/// Apply graph additions and the application's checked symbol transition in
/// one commit. Callers must validate binding before supplying metadata edits.
pub(crate) fn sync_with_symbol_ops(
    store: &mut Store,
    world: &World,
    symbol_ops: Vec<Op>,
) -> StoreResult<Option<binary_storage::CommitInfo>> {
    if symbol_ops.iter().any(|op| !matches!(op, Op::BindSymbol(..) | Op::UnbindSymbol(..))) {
        return Err(StoreError::Invalid("expected symbol metadata only".into()));
    }
    check_vocabulary(store)?;
    let world_links: BTreeSet<(NodeId, NodeId)> = world.graph.links().collect();
    for (a, b) in store.graph().links() {
        if !world_links.contains(&(a, b)) {
            return Err(StoreError::Invalid(format!(
                "structural divergence: store holds link {a}->{b} that the world does not; \
                 refusing to guess which side is right"
            )));
        }
    }
    let mut changes = ChangeSet::new();
    let store_nodes: BTreeSet<u64> = store.graph().nodes().map(|n| n.0).collect();
    let mut new_ids: Vec<NodeId> =
        world.graph.nodes().filter(|n| !store_nodes.contains(&n.0)).collect();
    new_ids.sort();
    for id in new_ids {
        changes.push(Op::CreateNode(id));
    }
    let store_links: BTreeSet<(NodeId, NodeId)> = store.graph().links().collect();
    for (a, b) in &world_links {
        if !store_links.contains(&(*a, *b)) {
            changes.push(Op::Connect(*a, *b));
        }
    }
    let store_syms: BTreeSet<(String, u64)> =
        store.symbols().entries().into_iter().map(|(l, n)| (l, n.0)).collect();
    for (label, node) in symbol_encoding(world) {
        if !store_syms.contains(&(label.clone(), node.0)) {
            changes.push(Op::BindSymbol(label, node));
        }
    }
    for op in symbol_ops { changes.push(op); }
    if changes.is_empty() {
        return Ok(None);
    }
    store.commit(&changes).map(Some)
}

/// Rebuild a [`World`] from the store's recovered graph + symbols. Answers afterwards come from
/// `semantics::*` over `world.graph`, exactly as in any other process — nothing is cached across the
/// restart and nothing is invented.
pub fn load(store: &Store) -> StoreResult<World> {
    check_vocabulary(store)?;
    Ok(World::from_parts(store.graph().clone(), store.symbols().clone()))
}
