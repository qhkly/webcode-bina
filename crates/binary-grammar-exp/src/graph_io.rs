//! Trusted, scoped graph transaction adapter. Bina sees only local link slots.
//! The host grants concrete pairs and controls allocation and commit. No
//! labels, deletion, ambient node lookup or arbitrary store access.
use binary_core::NodeId;
use binary_storage::{ChangeSetBuilder, CommitInfo, Store};
use std::collections::BTreeSet;

type R<T> = Result<T, String>;
pub const MAX_LINK_SLOTS: usize = 256;
pub const MAX_GRAPH_OPS: usize = 4096;
pub const MAX_NEW_NODES: usize = 256;

pub struct GraphTransaction<'a> {
    store: &'a mut Store,
    revision: u64,
    builder: ChangeSetBuilder,
    created: BTreeSet<NodeId>,
    touched: BTreeSet<(NodeId, NodeId)>,
    max_new: usize,
    max_ops: usize,
    failed: bool,
}

impl<'a> GraphTransaction<'a> {
    pub fn begin(store: &'a mut Store, revision: u64, max_new: usize, max_ops: usize) -> R<Self> {
        if store.commits() != revision || max_new > MAX_NEW_NODES || max_ops > MAX_GRAPH_OPS {
            return Err("stale revision or invalid graph budget".into());
        }
        let builder = store.builder();
        Ok(Self {
            store,
            revision,
            builder,
            created: BTreeSet::new(),
            touched: BTreeSet::new(),
            max_new,
            max_ops,
            failed: false,
        })
    }
    fn fail<T>(&mut self, error: &str) -> R<T> {
        self.failed = true;
        Err(error.into())
    }
    /// Allocation is a host action, not a guest opcode.
    pub fn create_node(&mut self) -> R<NodeId> {
        if self.failed
            || self.created.len() >= self.max_new
            || self.builder.len() >= self.max_ops
            || self.builder.peek_next_id() == u64::MAX
        {
            return self.fail("graph allocation budget exceeded");
        }
        let id = self.builder.create_node();
        self.created.insert(id);
        Ok(id)
    }
    fn visible(&self, id: NodeId) -> bool {
        self.created.contains(&id) || self.store.graph().node_exists(id)
    }
    /// Scope is supplied by the trusted host, never by guest bytes.
    /// A slot refers only to one explicit directed pair. A pair may be
    /// edited once per transaction, so reads are unambiguous.
    pub fn read_links(&mut self, pairs: &[(NodeId, NodeId)]) -> R<Vec<u8>> {
        if self.failed || pairs.len() > MAX_LINK_SLOTS {
            return self.fail("graph read scope exceeds budget");
        }
        let mut seen = BTreeSet::new();
        for &(a, b) in pairs {
            if !self.visible(a)
                || !self.visible(b)
                || !seen.insert((a, b))
                || self.touched.contains(&(a, b))
            {
                return self.fail("invalid, duplicate or already edited link slot");
            }
        }
        Ok(pairs
            .iter()
            .map(|&(a, b)| u8::from(self.store.graph().exists(a, b)))
            .collect())
    }
    /// Guest plan: repeated [opcode, slot] bytes, 1=connect, 2=disconnect.
    /// Validate the whole plan before staging it; any failure poisons the
    /// transaction. Return the projected slot state for adapter validation.
    pub fn apply_links(&mut self, pairs: &[(NodeId, NodeId)], plan: &[u8]) -> R<Vec<u8>> {
        let mut state = self.read_links(pairs)?;
        if plan.len() % 2 != 0 || plan.len() / 2 > self.max_ops.saturating_sub(self.builder.len()) {
            return self.fail("invalid graph plan or operation budget exceeded");
        }
        let mut seen = BTreeSet::new();
        for op in plan.chunks_exact(2) {
            let i = op[1] as usize;
            if i >= pairs.len() || !seen.insert(i) || !matches!((op[0], state[i]), (1, 0) | (2, 1))
            {
                return self.fail("unauthorized, duplicate or inconsistent link operation");
            }
            state[i] = u8::from(op[0] == 1);
        }
        for op in plan.chunks_exact(2) {
            let (a, b) = pairs[op[1] as usize];
            self.touched.insert((a, b));
            if op[0] == 1 {
                self.builder.connect(a, b);
            } else {
                self.builder.disconnect(a, b);
            }
        }
        Ok(state)
    }
    pub fn commit(self) -> R<CommitInfo> {
        if self.failed || self.store.commits() != self.revision || self.builder.is_empty() {
            return Err("failed, stale or empty graph transaction".into());
        }
        self.store
            .commit(&self.builder.build())
            .map_err(|e| e.to_string())
    }
}

/// Language-level capability for one scoped link plan per execution.
/// Reads return the projected state; only a successful guest return may commit.
struct GraphEffects<'a, 'b, 'c> {
    tx: &'a mut GraphTransaction<'b>,
    pairs: &'a [(NodeId, NodeId)],
    state: Vec<u8>,
    streams: Option<&'a mut crate::host_io::StreamEffects<'c>>,
    calls: usize,
    applied: bool,
    changed: bool,
}

impl crate::compiler::HostImports for GraphEffects<'_, '_, '_> {
    fn supports(&self, import: &crate::compiler::Import) -> bool {
        use crate::compiler::Ty;
        if import.alias == "io" {
            return self
                .streams
                .as_deref()
                .is_some_and(|streams| streams.supports(import));
        }
        import.alias == "graph"
            && match import.name.as_str() {
                "read" => import.parameters.is_empty() && import.returns == Ty::Bytes,
                "apply" => import.parameters == [Ty::Bytes] && import.returns == Ty::Bytes,
                _ => false,
            }
    }

    fn invoke(
        &mut self,
        import: &crate::compiler::Import,
        args: &[crate::compiler::Val],
    ) -> R<crate::compiler::Val> {
        use crate::compiler::{Bytes, Val};
        if !self.supports(import) {
            return Err("ungranted execution capability".into());
        }
        self.calls = self
            .calls
            .checked_sub(1)
            .ok_or("shared host call budget exceeded")?;
        if import.alias == "io" {
            return self
                .streams
                .as_deref_mut()
                .ok_or("stream capability absent")?
                .invoke(import, args);
        }
        match (import.name.as_str(), args) {
            ("read", []) => {}
            ("apply", [Val::Bytes(plan)]) if !self.applied => {
                self.state = self.tx.apply_links(self.pairs, plan.as_slice())?;
                self.applied = true;
                self.changed = !plan.as_slice().is_empty();
            }
            _ => return Err("invalid or repeated graph invocation".into()),
        }
        Ok(Val::Bytes(Bytes::new(&self.state)?))
    }
}

/// The host supplies the scope, revision and budgets. No guest-visible
/// node IDs or commit authority. Any guest error drops all staged changes.
pub fn run_graph(
    program: &crate::compiler::Program,
    store: &mut Store,
    revision: u64,
    pairs: &[(NodeId, NodeId)],
    max_ops: usize,
    max_calls: usize,
) -> R<(crate::compiler::Val, Option<CommitInfo>)> {
    run_graph_with_streams(program, store, revision, pairs, max_ops, max_calls, None)
}

/// One execution may use graph and explicitly granted file or network streams.
/// All imports are checked before execution. The shared call budget covers
/// both namespaces, in addition to their individual operation/byte limits.
/// Graph changes commit only on success. External stream effects are not
/// transactional: bytes already read or written cannot be rolled back.
pub fn run_graph_with_streams(
    program: &crate::compiler::Program,
    store: &mut Store,
    revision: u64,
    pairs: &[(NodeId, NodeId)],
    max_ops: usize,
    max_calls: usize,
    streams: Option<&mut crate::host_io::StreamEffects<'_>>,
) -> R<(crate::compiler::Val, Option<CommitInfo>)> {
    let mut tx = GraphTransaction::begin(store, revision, 0, max_ops)?;
    let state = tx.read_links(pairs)?;
    let mut effects = GraphEffects {
        tx: &mut tx,
        pairs,
        state,
        streams,
        calls: max_calls,
        applied: false,
        changed: false,
    };
    let value = program.run_with_host(&mut effects)?;
    let changed = effects.changed;
    let commit = if changed { Some(tx.commit()?) } else { None };
    Ok((value, commit))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_plan_commits_and_rejects_other_slots() -> R<()> {
        let mut store = Store::in_memory();
        let mut b = store.builder();
        let a = b.create_node();
        let b1 = b.create_node();
        let c = b.create_node();
        b.connect(a, b1);
        store.commit(&b.build()).map_err(|e| e.to_string())?;
        let rev = store.commits();
        let before = store.export_checkpoint().map_err(|e| e.to_string())?;
        assert!(GraphTransaction::begin(&mut store, rev - 1, 0, 5).is_err());
        for plan in [
            &[1, 1][..],
            &[2, 0, 2, 0],
            &[1, 0],
            &[3, 0],
            &[2],
            &[2, 0, 1, 0],
        ] {
            let mut tx = GraphTransaction::begin(&mut store, rev, 0, 5)?;
            assert!(tx.apply_links(&[(a, b1)], plan).is_err());
            assert!(tx.commit().is_err());
            assert_eq!(
                store.export_checkpoint().map_err(|e| e.to_string())?,
                before
            );
        }
        let mut tx = GraphTransaction::begin(&mut store, rev, 1, 4)?;
        assert_eq!(tx.read_links(&[(a, b1), (a, c)])?, vec![1, 0]);
        let n = tx.create_node()?;
        assert_eq!(
            tx.apply_links(&[(a, b1), (a, c)], &[2, 0, 1, 1])?,
            vec![0, 1]
        );
        tx.apply_links(&[(n, b1)], &[1, 0])?;
        tx.commit()?;
        assert!(!store.graph().exists(a, b1));
        assert!(store.graph().exists(a, c) && store.graph().exists(n, b1));
        assert_eq!(store.commits(), rev + 1);
        Ok(())
    }
    #[test]
    fn budget_or_late_failure_aborts_all_staged_work() -> R<()> {
        let mut store = Store::in_memory();
        let mut b = store.builder();
        let a = b.create_node();
        let c = b.create_node();
        store.commit(&b.build()).map_err(|e| e.to_string())?;
        let rev = store.commits();
        let before = store.export_checkpoint().map_err(|e| e.to_string())?;
        let mut tx = GraphTransaction::begin(&mut store, rev, 1, 2)?;
        let n = tx.create_node()?;
        tx.apply_links(&[(n, a)], &[1, 0])?;
        assert!(tx.apply_links(&[(a, c)], &[1, 0]).is_err());
        assert!(tx.commit().is_err());
        assert_eq!(
            store.export_checkpoint().map_err(|e| e.to_string())?,
            before
        );
        let mut tx = GraphTransaction::begin(&mut store, rev, 0, 1)?;
        assert!(tx.create_node().is_err());
        assert!(tx.commit().is_err());
        let mut tx = GraphTransaction::begin(&mut store, rev, 0, 1)?;
        assert!(tx.read_links(&[(a, NodeId(u64::MAX))]).is_err());
        assert!(tx.commit().is_err());
        assert_eq!(
            store.export_checkpoint().map_err(|e| e.to_string())?,
            before
        );
        Ok(())
    }
}
