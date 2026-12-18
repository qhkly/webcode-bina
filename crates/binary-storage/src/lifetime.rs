//! Conservative, bounded reclamation over an explicitly supplied candidate
//! domain. No ownership flags or parallel object store: protection is
//! derived from the graph and the host's live roots.
use crate::{CommitInfo, Store, StoreError, StoreResult};
use binary_core::NodeId;
use std::collections::BTreeSet;

const MAX_CANDIDATES: usize = 4096;
const MAX_EDGES: usize = 262_144;

impl Store {
    /// Preview a deterministic removal list at this revision. All nodes outside
    /// the candidate domain are treated as retained. Kernel nodes, named
    /// nodes and explicit live/durable roots are also retained. Their forward
    /// reachability protects candidates even through cycles.
    ///
    /// The trusted caller supplies the entire live root set relevant to
    /// the candidates (including returned references/readers). This is not
    /// a global or concurrent collector. Snapshot files are independent.
    pub fn preview_reclaim(
        &self,
        revision: u64,
        candidates: &[NodeId],
        roots: &[NodeId],
        max_edges: usize,
    ) -> StoreResult<Vec<NodeId>> {
        let invalid = |s: &str| StoreError::Invalid(s.into());
        if revision != self.commits()
            || candidates.len() > MAX_CANDIDATES
            || roots.len() > MAX_CANDIDATES
            || max_edges > MAX_EDGES
        {
            return Err(invalid("stale revision or reclamation budget"));
        }
        let graph = self.graph();
        let domain: BTreeSet<_> = candidates.iter().copied().collect();
        let roots: BTreeSet<_> = roots.iter().copied().collect();
        if domain.len() != candidates.len()
            || domain.iter().chain(&roots).any(|&n| !graph.node_exists(n))
        {
            return Err(invalid("duplicate or absent reclamation candidate/root"));
        }
        let mut remaining = max_edges;
        let mut retained = BTreeSet::new();
        let mut pending = Vec::new();
        for &node in &domain {
            remaining = remaining
                .checked_sub(graph.in_degree(node))
                .ok_or_else(|| invalid("reclamation edge budget"))?;
            if node.0 <= self.kernel_info().reserved_max
                || roots.contains(&node)
                || !self.symbols().labels_of(node).is_empty()
                || graph.incoming(node).iter().any(|n| !domain.contains(n))
            {
                retained.insert(node);
                pending.push(node);
            }
        }
        while let Some(node) = pending.pop() {
            remaining = remaining
                .checked_sub(graph.out_degree(node))
                .ok_or_else(|| invalid("reclamation edge budget"))?;
            for target in graph.outgoing(node) {
                if domain.contains(&target) && retained.insert(target) {
                    pending.push(target);
                }
            }
        }
        let garbage: Vec<_> = domain.difference(&retained).copied().collect();
        // Removing a node also removes incident edges. Account for the
        // outgoing work of garbage nodes before making a destructive plan.
        for &node in &garbage {
            remaining = remaining
                .checked_sub(graph.out_degree(node))
                .ok_or_else(|| invalid("reclamation edge budget"))?;
        }
        Ok(garbage)
    }

    /// Recompute and apply the plan under exclusive store access. A stale
    /// revision or exceeded budget leaves the graph and log unchanged.
    pub fn reclaim(
        &mut self,
        revision: u64,
        candidates: &[NodeId],
        roots: &[NodeId],
        max_edges: usize,
    ) -> StoreResult<Option<CommitInfo>> {
        let garbage = self.preview_reclaim(revision, candidates, roots, max_edges)?;
        if garbage.is_empty() {
            return Ok(None);
        }
        let mut builder = self.builder();
        for node in garbage {
            builder.remove_node(node);
        }
        self.commit(&builder.build()).map(Some)
    }
}
