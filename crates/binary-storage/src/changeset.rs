//! The only way the world is ever modified.
//!
//! An AI never touches storage. Every semantic operation is compiled down
//! to a [`ChangeSet`] of these four graph primitives (plus symbol-index
//! bookkeeping, which is not part of the world), validated, and committed
//! atomically.

use binary_core::NodeId;

use crate::codec::{put_str, put_u32, put_u64, Reader};

/// Everything that can ever happen to the world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    CreateNode(NodeId),
    RemoveNode(NodeId),
    /// `B(a, b) := 1`
    Connect(NodeId, NodeId),
    /// `B(a, b) := 0`
    Disconnect(NodeId, NodeId),
    /// Index-only: bind a human label to a node. Not part of `(N, B)`.
    BindSymbol(String, NodeId),
    /// Index-only: drop a human label.
    UnbindSymbol(String),
}

impl Op {
    pub fn kind(&self) -> &'static str {
        match self {
            Op::CreateNode(_) => "create_node",
            Op::RemoveNode(_) => "remove_node",
            Op::Connect(_, _) => "connect",
            Op::Disconnect(_, _) => "disconnect",
            Op::BindSymbol(_, _) => "bind_symbol",
            Op::UnbindSymbol(_) => "unbind_symbol",
        }
    }

    /// True for ops that change `(N, B)` itself.
    pub fn is_world_op(&self) -> bool {
        !matches!(self, Op::BindSymbol(_, _) | Op::UnbindSymbol(_))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeSet {
    pub ops: Vec<Op>,
}

impl ChangeSet {
    pub fn new() -> Self {
        ChangeSet { ops: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn push(&mut self, op: Op) {
        self.ops.push(op);
    }

    pub fn created_nodes(&self) -> Vec<NodeId> {
        self.ops
            .iter()
            .filter_map(|op| match op {
                Op::CreateNode(n) => Some(*n),
                _ => None,
            })
            .collect()
    }

    pub fn created_links(&self) -> Vec<(NodeId, NodeId)> {
        self.ops
            .iter()
            .filter_map(|op| match op {
                Op::Connect(a, b) => Some((*a, *b)),
                _ => None,
            })
            .collect()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(self.ops.len() * 20);
        put_u32(&mut buf, self.ops.len() as u32);
        for op in &self.ops {
            match op {
                Op::CreateNode(n) => {
                    buf.push(1);
                    put_u64(&mut buf, n.0);
                }
                Op::RemoveNode(n) => {
                    buf.push(2);
                    put_u64(&mut buf, n.0);
                }
                Op::Connect(a, b) => {
                    buf.push(3);
                    put_u64(&mut buf, a.0);
                    put_u64(&mut buf, b.0);
                }
                Op::Disconnect(a, b) => {
                    buf.push(4);
                    put_u64(&mut buf, a.0);
                    put_u64(&mut buf, b.0);
                }
                Op::BindSymbol(label, n) => {
                    buf.push(5);
                    put_str(&mut buf, label);
                    put_u64(&mut buf, n.0);
                }
                Op::UnbindSymbol(label) => {
                    buf.push(6);
                    put_str(&mut buf, label);
                }
            }
        }
        buf
    }

    pub fn decode(bytes: &[u8]) -> std::io::Result<ChangeSet> {
        let mut r = Reader::new(bytes);
        let count = r.u32()? as usize;
        // Every operation consumes at least a tag and a four-byte length.
        // Reject impossible counts before allocating.
        if count > r.remaining()/5 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData,"impossible changeset count"));
        }
        let mut ops = Vec::with_capacity(count);
        for _ in 0..count {
            let tag = r.u8()?;
            let op = match tag {
                1 => Op::CreateNode(NodeId(r.u64()?)),
                2 => Op::RemoveNode(NodeId(r.u64()?)),
                3 => Op::Connect(NodeId(r.u64()?), NodeId(r.u64()?)),
                4 => Op::Disconnect(NodeId(r.u64()?), NodeId(r.u64()?)),
                5 => {
                    let label = r.string()?;
                    Op::BindSymbol(label, NodeId(r.u64()?))
                }
                6 => Op::UnbindSymbol(r.string()?),
                _ => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("unknown changeset op tag {tag}"),
                    ))
                }
            };
            ops.push(op);
        }
        if r.remaining()!=0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData,"trailing changeset bytes"));
        }
        Ok(ChangeSet { ops })
    }
}

/// Builds a [`ChangeSet`] while handing out node ids up-front.
///
/// Ids must be known before commit (a statement links to nodes it creates
/// in the same batch), so the builder reserves them from the store's
/// counter and the commit validates that they were still free.
#[derive(Debug, Clone)]
pub struct ChangeSetBuilder {
    next_id: u64,
    changes: ChangeSet,
}

impl ChangeSetBuilder {
    pub fn new(next_id: u64) -> Self {
        ChangeSetBuilder { next_id, changes: ChangeSet::new() }
    }

    /// Reserve an id and emit its `CreateNode`.
    pub fn create_node(&mut self) -> NodeId {
        let id = NodeId(self.next_id);
        self.next_id += 1;
        self.changes.push(Op::CreateNode(id));
        id
    }

    pub fn remove_node(&mut self, n: NodeId) -> &mut Self {
        self.changes.push(Op::RemoveNode(n));
        self
    }

    pub fn connect(&mut self, a: NodeId, b: NodeId) -> &mut Self {
        self.changes.push(Op::Connect(a, b));
        self
    }

    pub fn disconnect(&mut self, a: NodeId, b: NodeId) -> &mut Self {
        self.changes.push(Op::Disconnect(a, b));
        self
    }

    pub fn bind_symbol(&mut self, label: &str, n: NodeId) -> &mut Self {
        self.changes.push(Op::BindSymbol(label.to_string(), n));
        self
    }

    pub fn unbind_symbol(&mut self, label: &str) -> &mut Self {
        self.changes.push(Op::UnbindSymbol(label.to_string()));
        self
    }

    pub fn peek_next_id(&self) -> u64 {
        self.next_id
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.changes.len()
    }

    pub fn as_changeset(&self) -> &ChangeSet {
        &self.changes
    }

    pub fn build(self) -> ChangeSet {
        self.changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changeset_roundtrips() {
        let mut b = ChangeSetBuilder::new(10);
        let a = b.create_node();
        let c = b.create_node();
        b.connect(a, c).bind_symbol("WebClaw", a).disconnect(a, c).remove_node(c);
        b.unbind_symbol("gone");
        let cs = b.build();
        assert_eq!(ChangeSet::decode(&cs.encode()).unwrap(), cs);
        assert_eq!(cs.created_nodes(), vec![NodeId(10), NodeId(11)]);
    }

    #[test]
    fn symbol_ops_are_not_world_ops() {
        assert!(!Op::BindSymbol("x".into(), NodeId(1)).is_world_op());
        assert!(Op::Connect(NodeId(1), NodeId(2)).is_world_op());
    }
}
