//! What was actually touched.
//!
//! Every pattern decode and every walk records the nodes and links it read,
//! in order. This is what makes `memory_query` explainable and what the
//! viewer replays in slow motion: not a summary of the answer, but the
//! literal path through the binary world that produced it.

use std::collections::HashSet;

use binary_core::NodeId;

/// Order is the point — the viewer replays it — so the vectors keep first-
/// touch order while the sets keep deduplication off the hot path. A query
/// over a high-degree node can visit tens of thousands of links, which is
/// far too many for a linear `contains` on every step.
#[derive(Debug, Clone, Default)]
pub struct VisitLog {
    pub nodes: Vec<NodeId>,
    pub links: Vec<(NodeId, NodeId)>,
    seen_nodes: HashSet<NodeId>,
    seen_links: HashSet<(NodeId, NodeId)>,
}

impl PartialEq for VisitLog {
    fn eq(&self, other: &Self) -> bool {
        self.nodes == other.nodes && self.links == other.links
    }
}

impl Eq for VisitLog {}

impl VisitLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn node(&mut self, n: NodeId) {
        if self.seen_nodes.insert(n) {
            self.nodes.push(n);
        }
    }

    pub fn link(&mut self, a: NodeId, b: NodeId) {
        self.node(a);
        self.node(b);
        if self.seen_links.insert((a, b)) {
            self.links.push((a, b));
        }
    }

    pub fn merge(&mut self, other: &VisitLog) {
        for n in &other.nodes {
            self.node(*n);
        }
        for (a, b) in &other.links {
            self.link(*a, *b);
        }
    }

    pub fn contains_node(&self, n: NodeId) -> bool {
        self.seen_nodes.contains(&n)
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.links.is_empty()
    }
}
