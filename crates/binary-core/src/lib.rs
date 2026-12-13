//! # binary-core
//!
//! The whole world model. Nothing else.
//!
//! ```text
//! N            = the set of all nodes
//! B : N x N -> {0, 1}
//! World        = (N, B)
//! ```
//!
//! `B(a, b) = 1` means the directed link `a -> b` is present.
//! `B(a, b) = 0` means it is absent. There is no third state, no weight,
//! no label, no type, no payload.
//!
//! This crate is forbidden from knowing about entities, relations, facts,
//! time, sources, rules, statements, symbols, LLMs or MCP. It knows two
//! things: a node exists, and a directed link between two nodes is present
//! or absent.
//!
//! Physically the matrix `B` is stored as a sparse directed graph (sorted
//! adjacency sets in both directions), because a dense `|N| x |N|` bit
//! matrix would be absurd for a million nodes. The logical model is
//! unchanged: present in the edge set = 1, absent = 0.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;

/// The only identity a node has.
///
/// A node does not know what it "is". `#183` is not an entity, not a
/// relation, not a fact. Whatever it means is decided entirely by the shape
/// of the links around it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct NodeId(pub u64);

impl NodeId {
    pub const fn new(raw: u64) -> Self {
        NodeId(raw)
    }
    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

impl From<u64> for NodeId {
    fn from(v: u64) -> Self {
        NodeId(v)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    /// A node id was referenced that does not exist in `N`.
    NoSuchNode(NodeId),
    /// A node id was explicitly created twice.
    NodeExists(NodeId),
    /// Node id 0 is reserved as "nothing" and can never exist.
    ReservedId,
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::NoSuchNode(n) => write!(f, "no such node {n}"),
            CoreError::NodeExists(n) => write!(f, "node {n} already exists"),
            CoreError::ReservedId => write!(f, "node id #0 is reserved"),
        }
    }
}

impl std::error::Error for CoreError {}

pub type CoreResult<T> = Result<T, CoreError>;

/// Direction of travel across `B`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Follow `a -> b`, from `a`.
    Outgoing,
    /// Follow `a -> b`, from `b`.
    Incoming,
    /// Ignore direction while traversing (direction is still stored).
    Both,
}

/// One step recorded by a traversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkStep {
    pub node: NodeId,
    pub depth: u32,
    /// The link that led here, as it is actually stored: `from -> to`.
    pub via: Option<(NodeId, NodeId)>,
}

/// `World = (N, B)`.
#[derive(Debug, Clone, Default)]
pub struct Graph {
    nodes: HashSet<u64>,
    out: HashMap<u64, BTreeSet<u64>>,
    inc: HashMap<u64, BTreeSet<u64>>,
    next_id: u64,
    link_count: u64,
}

const EMPTY: &BTreeSet<u64> = &BTreeSet::new();

impl Graph {
    pub fn new() -> Self {
        Graph {
            nodes: HashSet::new(),
            out: HashMap::new(),
            inc: HashMap::new(),
            next_id: 1,
            link_count: 0,
        }
    }

    // ---------------------------------------------------------------- N

    /// Add a new node to `N` with the next free id.
    pub fn create_node(&mut self) -> NodeId {
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.insert(id);
        NodeId(id)
    }

    /// Add a node with a caller-chosen id (used by the kernel bootstrap and
    /// by log replay, where ids must be reproduced exactly).
    pub fn create_node_with_id(&mut self, id: NodeId) -> CoreResult<NodeId> {
        if id.0 == 0 {
            return Err(CoreError::ReservedId);
        }
        if !self.nodes.insert(id.0) {
            return Err(CoreError::NodeExists(id));
        }
        if id.0 >= self.next_id {
            self.next_id = id.0 + 1;
        }
        Ok(id)
    }

    /// Remove a node from `N`, and with it every link incident to it.
    pub fn remove_node(&mut self, node: NodeId) -> CoreResult<()> {
        if !self.nodes.remove(&node.0) {
            return Err(CoreError::NoSuchNode(node));
        }
        if let Some(targets) = self.out.remove(&node.0) {
            for t in targets {
                if let Some(set) = self.inc.get_mut(&t) {
                    set.remove(&node.0);
                }
                self.link_count -= 1;
            }
        }
        if let Some(sources) = self.inc.remove(&node.0) {
            for s in sources {
                if let Some(set) = self.out.get_mut(&s) {
                    set.remove(&node.0);
                }
                self.link_count -= 1;
            }
        }
        Ok(())
    }

    pub fn node_exists(&self, node: NodeId) -> bool {
        self.nodes.contains(&node.0)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The id that `create_node` would hand out next. Persisted so ids are
    /// never reused across restarts.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn set_next_id(&mut self, next: u64) {
        if next > self.next_id {
            self.next_id = next;
        }
    }

    pub fn nodes(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes.iter().copied().map(NodeId)
    }

    // ---------------------------------------------------------------- B

    /// `B(a, b) := 1`. Returns true if this actually changed the world.
    pub fn connect(&mut self, a: NodeId, b: NodeId) -> CoreResult<bool> {
        if !self.nodes.contains(&a.0) {
            return Err(CoreError::NoSuchNode(a));
        }
        if !self.nodes.contains(&b.0) {
            return Err(CoreError::NoSuchNode(b));
        }
        let added = self.out.entry(a.0).or_default().insert(b.0);
        if added {
            self.inc.entry(b.0).or_default().insert(a.0);
            self.link_count += 1;
        }
        Ok(added)
    }

    /// `B(a, b) := 0`. Returns true if this actually changed the world.
    pub fn disconnect(&mut self, a: NodeId, b: NodeId) -> CoreResult<bool> {
        if !self.nodes.contains(&a.0) {
            return Err(CoreError::NoSuchNode(a));
        }
        if !self.nodes.contains(&b.0) {
            return Err(CoreError::NoSuchNode(b));
        }
        let removed = self.out.get_mut(&a.0).map(|s| s.remove(&b.0)).unwrap_or(false);
        if removed {
            if let Some(s) = self.inc.get_mut(&b.0) {
                s.remove(&a.0);
            }
            self.link_count -= 1;
        }
        Ok(removed)
    }

    /// `B(a, b)`.
    pub fn exists(&self, a: NodeId, b: NodeId) -> bool {
        self.out.get(&a.0).map(|s| s.contains(&b.0)).unwrap_or(false)
    }

    /// `{ b : B(a, b) = 1 }`, ascending.
    pub fn outgoing(&self, a: NodeId) -> Vec<NodeId> {
        self.out.get(&a.0).unwrap_or(EMPTY).iter().copied().map(NodeId).collect()
    }

    /// `{ a : B(a, b) = 1 }`, ascending.
    pub fn incoming(&self, b: NodeId) -> Vec<NodeId> {
        self.inc.get(&b.0).unwrap_or(EMPTY).iter().copied().map(NodeId).collect()
    }

    /// Outgoing and incoming merged, deduplicated, ascending.
    pub fn neighbors(&self, n: NodeId) -> Vec<NodeId> {
        let mut set: BTreeSet<u64> = BTreeSet::new();
        set.extend(self.out.get(&n.0).unwrap_or(EMPTY).iter().copied());
        set.extend(self.inc.get(&n.0).unwrap_or(EMPTY).iter().copied());
        set.into_iter().map(NodeId).collect()
    }

    /// `(out_degree, in_degree)`.
    pub fn degree(&self, n: NodeId) -> (usize, usize) {
        (
            self.out.get(&n.0).map(|s| s.len()).unwrap_or(0),
            self.inc.get(&n.0).map(|s| s.len()).unwrap_or(0),
        )
    }

    pub fn out_degree(&self, n: NodeId) -> usize {
        self.degree(n).0
    }

    pub fn in_degree(&self, n: NodeId) -> usize {
        self.degree(n).1
    }

    pub fn link_count(&self) -> u64 {
        self.link_count
    }

    /// Every stored link, ascending by source then target.
    pub fn links(&self) -> impl Iterator<Item = (NodeId, NodeId)> + '_ {
        let mut sources: Vec<u64> = self.out.keys().copied().collect();
        sources.sort_unstable();
        sources.into_iter().flat_map(move |a| {
            self.out
                .get(&a)
                .unwrap_or(EMPTY)
                .iter()
                .copied()
                .map(move |b| (NodeId(a), NodeId(b)))
        })
    }

    // ------------------------------------------------------------- walk

    /// Breadth-first traversal following `->`, bounded by `depth`.
    /// The start node is depth 0.
    pub fn walk(&self, start: NodeId, depth: u32) -> Vec<WalkStep> {
        self.walk_dir(start, depth, Direction::Outgoing)
    }

    pub fn walk_dir(&self, start: NodeId, depth: u32, dir: Direction) -> Vec<WalkStep> {
        let mut out = Vec::new();
        if !self.node_exists(start) {
            return out;
        }
        let mut seen: HashSet<u64> = HashSet::new();
        let mut queue: VecDeque<WalkStep> = VecDeque::new();
        seen.insert(start.0);
        queue.push_back(WalkStep { node: start, depth: 0, via: None });
        while let Some(step) = queue.pop_front() {
            out.push(step);
            if step.depth >= depth {
                continue;
            }
            let here = step.node;
            if matches!(dir, Direction::Outgoing | Direction::Both) {
                for n in self.out.get(&here.0).unwrap_or(EMPTY) {
                    if seen.insert(*n) {
                        queue.push_back(WalkStep {
                            node: NodeId(*n),
                            depth: step.depth + 1,
                            via: Some((here, NodeId(*n))),
                        });
                    }
                }
            }
            if matches!(dir, Direction::Incoming | Direction::Both) {
                for n in self.inc.get(&here.0).unwrap_or(EMPTY) {
                    if seen.insert(*n) {
                        queue.push_back(WalkStep {
                            node: NodeId(*n),
                            depth: step.depth + 1,
                            via: Some((NodeId(*n), here)),
                        });
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_is_preserved() {
        let mut g = Graph::new();
        let a = g.create_node();
        let b = g.create_node();
        g.connect(a, b).unwrap();
        assert!(g.exists(a, b));
        assert!(!g.exists(b, a), "connect(a,b) and connect(b,a) are independent states");
        g.connect(b, a).unwrap();
        assert!(g.exists(a, b) && g.exists(b, a));
        g.disconnect(a, b).unwrap();
        assert!(!g.exists(a, b) && g.exists(b, a));
    }

    #[test]
    fn link_is_binary_not_a_counter() {
        let mut g = Graph::new();
        let a = g.create_node();
        let b = g.create_node();
        assert!(g.connect(a, b).unwrap());
        assert!(!g.connect(a, b).unwrap(), "1 + 1 is still 1");
        assert_eq!(g.link_count(), 1);
        assert!(g.disconnect(a, b).unwrap());
        assert!(!g.disconnect(a, b).unwrap());
        assert_eq!(g.link_count(), 0);
    }

    #[test]
    fn removing_a_node_removes_its_links() {
        let mut g = Graph::new();
        let a = g.create_node();
        let b = g.create_node();
        let c = g.create_node();
        g.connect(a, b).unwrap();
        g.connect(b, c).unwrap();
        g.remove_node(b).unwrap();
        assert_eq!(g.link_count(), 0);
        assert!(g.outgoing(a).is_empty());
        assert!(g.incoming(c).is_empty());
        assert_eq!(g.connect(a, b), Err(CoreError::NoSuchNode(b)));
    }

    #[test]
    fn walk_is_bounded_and_directed() {
        let mut g = Graph::new();
        let a = g.create_node();
        let b = g.create_node();
        let c = g.create_node();
        let d = g.create_node();
        g.connect(a, b).unwrap();
        g.connect(b, c).unwrap();
        g.connect(c, d).unwrap();
        assert_eq!(g.walk(a, 0).len(), 1);
        assert_eq!(g.walk(a, 2).len(), 3);
        assert_eq!(g.walk(a, 9).len(), 4);
        assert_eq!(g.walk(d, 9).len(), 1, "no backwards travel on an outgoing walk");
        assert_eq!(g.walk_dir(d, 9, Direction::Incoming).len(), 4);
    }

    #[test]
    fn ids_are_never_reused() {
        let mut g = Graph::new();
        let a = g.create_node();
        g.remove_node(a).unwrap();
        let b = g.create_node();
        assert_ne!(a, b);
    }
}
