//! Shared checked editing primitives for local Bina programs.
use crate::{
    compiler,
    grammar::{FactView, Resolution, World},
    persist, semantics,
};
use binary_core::NodeId;
use binary_pattern::kernel::ROLE_OBJECT;
use binary_storage::{ChangeSet, Op, Store};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
};
type R<T> = Result<T, String>;

pub fn plain(f: &FactView) -> bool {
    !f.forgotten
        && !f.is_negated()
        && f.scopes.is_empty()
        && f.conditions.is_empty()
        && f.time.is_none()
        && f.place.is_none()
}

pub fn prepare_integer(
    world: &mut World,
    statement: NodeId,
    expected: NodeId,
    value: i64,
) -> R<(FactView, NodeId)> {
    if !semantics::is_current(&world, statement) {
        return Err("not a current fact".into());
    }
    let f = world.cached_fact(statement).map_err(|e| format!("{e:?}"))?;
    let resolve = |label: &str| match world.resolve(label) {
        Resolution::Unique(n) => Ok(n),
        _ => Err(format!("unknown or ambiguous {label}")),
    };
    if !plain(&f) || f.object != expected || f.predicate != resolve("value")? {
        return Err("stale or nonliteral fact".into());
    }
    let op = resolve("op")?;
    let int = resolve("int")?;
    let kinds: Vec<_> = world
        .all_statements()
        .into_iter()
        .filter(|id| semantics::is_current(&world, *id))
        .filter_map(|id| world.cached_fact(id).ok())
        .filter(|x| x.subject == f.subject && x.base_predicate() == op)
        .collect();
    if kinds.len() != 1 || !plain(&kinds[0]) || kinds[0].object != int {
        return Err("only integer literal values may be proposed".into());
    }
    if matches!(world.resolve(&value.to_string()), Resolution::Ambiguous(_)) {
        return Err("ambiguous literal value".into());
    }
    let new = world.intern(&value.to_string());
    if new == expected {
        return Err("no change".into());
    }
    Ok((f, new))
}

/// Only collect the old, locally interned integer value if the replaced
/// binding is its sole graph reference and its only semantic name is that
/// integer. Other names, reserved nodes, shared values, and graph links
/// prevent collection. This is not a general-purpose graph sweep.
fn collectible_literal(world: &World, old: NodeId, binding: NodeId) -> bool {
    if old.0 <= crate::grammar::EXPERIMENT_RESERVED_MAX
        || world.graph.incoming(old) != vec![binding]
        || world.graph.out_degree(old) != 0
    {
        return false;
    }
    let names: Vec<_> = world
        .label_bindings()
        .into_iter()
        .filter(|(_, id)| *id == old)
        .map(|(name, _)| name)
        .collect();
    if names.len() != 1 {
        return false;
    }
    let name = &names[0];
    let Ok(number) = name.parse::<i64>() else {
        return false;
    };
    if number.to_string() != *name
        || !matches!(world.resolve(name), Resolution::Unique(id) if id == old)
    {
        return false;
    }
    // Also preserve unexpected physical symbol aliases (including malformed
    // qualified bindings) that the World label projection might hide.
    let qualified = format!("{}{}{}", name, persist::HOMONYM_SEP, old.0);
    world
        .symbols
        .labels_of(old)
        .iter()
        .all(|label| label == name || label == &qualified)
}

/// Build a checked candidate without touching the source store or disk.
pub fn replace_integer(base: &[u8], statement: NodeId, expected: NodeId, value: i64) -> R<Store> {
    let mut store = Store::from_checkpoint(base).map_err(|e| e.to_string())?;
    let mut world = persist::load(&store).map_err(|e| e.to_string())?;
    compiler::check_world(&world)?;
    let (_, new) = prepare_integer(&mut world, statement, expected, value)?;
    let bindings: Vec<_> = world
        .graph
        .outgoing(statement)
        .into_iter()
        .filter(|b| world.graph.exists(*b, ROLE_OBJECT) && world.graph.exists(*b, expected))
        .collect();
    if bindings.len() != 1 {
        return Err("ambiguous object binding".into());
    }
    let binding = bindings[0];
    if world.graph.incoming(binding) != vec![statement] || world.graph.outgoing(binding).len() != 2
    {
        return Err("shared or malformed object binding".into());
    }
    // Import only the newly interned value; edit the existing link in memory.
    persist::sync(&mut store, &world).map_err(|e| e.to_string())?;
    let mut changes = ChangeSet::new();
    changes.push(Op::Disconnect(binding, expected));
    changes.push(Op::Connect(binding, new));
    if collectible_literal(&world, expected, binding) {
        changes.push(Op::RemoveNode(expected));
    }
    store.commit(&changes).map_err(|e| e.to_string())?;
    let checked = persist::load(&store).map_err(|e| e.to_string())?;
    compiler::check_world(&checked)?;
    let actual = checked
        .cached_fact(statement)
        .map_err(|e| format!("{e:?}"))?;
    if actual.object != new {
        return Err("replacement verification failed".into());
    }
    Ok(store)
}

const MAX_CHECKPOINT: usize = 64 * 1024 * 1024;
const MAX_UNDO: usize = 8;

/// A single local editor owns an in-memory store. Disk is read on open and
/// checked on save, not reloaded on each edit. Undo covers unsaved edits only.
pub struct EditSession {
    path: PathBuf,
    baseline: Vec<u8>,
    store: Store,
    undo: VecDeque<Vec<u8>>,
}
impl EditSession {
    pub fn open(path: &Path) -> R<Self> {
        if path.extension().and_then(|x| x.to_str()) != Some("bnet") {
            return Err("expected .bnet".into());
        }
        let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
        let baseline = fs::read(&path).map_err(|e| e.to_string())?;
        if baseline.len() > MAX_CHECKPOINT {
            return Err("checkpoint too large".into());
        }
        let store = Store::from_checkpoint(&baseline).map_err(|e| e.to_string())?;
        compiler::check_world(&persist::load(&store).map_err(|e| e.to_string())?)?;
        Ok(Self {
            path,
            baseline,
            store,
            undo: VecDeque::new(),
        })
    }
    fn bytes(&self) -> R<Vec<u8>> {
        self.store.export_checkpoint().map_err(|e| e.to_string())
    }
    pub fn dirty(&self) -> R<bool> {
        Ok(self.bytes()? != self.baseline)
    }
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }
    pub fn run(&self) -> R<String> {
        let world = persist::load(&self.store).map_err(|e| e.to_string())?;
        Ok(compiler::check_world(&world)?.run()?.to_string())
    }
    pub fn object(&self, statement: NodeId) -> R<NodeId> {
        let world = persist::load(&self.store).map_err(|e| e.to_string())?;
        if !semantics::is_current(&world, statement) {
            return Err("not a current fact".into());
        }
        Ok(world
            .cached_fact(statement)
            .map_err(|e| format!("{e:?}"))?
            .object)
    }
    pub fn replace(&mut self, statement: NodeId, expected: NodeId, value: i64) -> R<()> {
        let old = self.bytes()?;
        let candidate = replace_integer(&old, statement, expected, value)?;
        if candidate
            .export_checkpoint()
            .map_err(|e| e.to_string())?
            .len()
            > MAX_CHECKPOINT
        {
            return Err("checkpoint too large".into());
        }
        while self.undo.len() >= MAX_UNDO
            || self.undo.iter().map(Vec::len).sum::<usize>() + old.len() > MAX_CHECKPOINT
        {
            if self.undo.pop_front().is_none() {
                break;
            }
        }
        self.undo.push_back(old);
        self.store = candidate;
        Ok(())
    }
    pub fn undo(&mut self) -> R<()> {
        let bytes = self.undo.back().ok_or("no unsaved edit to undo")?;
        let restored = Store::from_checkpoint(bytes).map_err(|e| e.to_string())?;
        self.undo.pop_back();
        self.store = restored;
        Ok(())
    }
    pub fn save(&mut self) -> R<()> {
        let bytes = self.bytes()?;
        // Never overwrite if any cooperating external writer changed the base.
        self.store
            .save_final_state_if_unchanged(&self.path, Some(&self.baseline))
            .map_err(|e| e.to_string())?;
        self.baseline = bytes;
        self.undo.clear();
        Ok(())
    }
}
