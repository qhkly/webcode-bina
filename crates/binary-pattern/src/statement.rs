//! The statement pattern — how "WebClaw uses Docker" is *not* stored.
//!
//! There is no triple anywhere. What exists is this shape:
//!
//! ```text
//! Statement-X ──→ MARKER_STATEMENT
//!   │
//!   ├──→ BS ──→ ROLE_SUBJECT      BO ──→ ROLE_OBJECT
//!   │    BS ──→ WebClaw           BO ──→ Docker
//!   ├──→ BP ──→ ROLE_PREDICATE
//!   │    BP ──→ uses
//!   └──→ BT ──→ ROLE_TIME     (optional)
//!        BT ──→ Time-X
//! ```
//!
//! Every arrow above is a plain `B(a, b) = 1`. Subject, predicate, object,
//! time and source are not fields — they are the shape of a small local
//! neighbourhood, and this module is the interpreter that recognises it.
//!
//! [`StatementView`] exists only at runtime. It is a lens, never a record.

use binary_core::{Graph, NodeId};
use binary_storage::ChangeSetBuilder;

use crate::kernel::*;
use crate::visit::VisitLog;

/// One `role + value` pair hanging off a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub node: NodeId,
    pub role: NodeId,
    pub value: NodeId,
}

/// A runtime reading of a statement-shaped subgraph. Not a storage type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementView {
    pub node: NodeId,
    pub subject: NodeId,
    pub predicate: NodeId,
    pub object: NodeId,
    pub time: Option<NodeId>,
    pub source: Option<NodeId>,
    /// Statements this one replaces.
    pub supersedes: Vec<NodeId>,
    pub forgotten: bool,
    /// True when a rule produced this statement rather than a person.
    pub derived: bool,
    pub bindings: Vec<Binding>,
}

impl StatementView {
    pub fn triple(&self) -> (NodeId, NodeId, NodeId) {
        (self.subject, self.predicate, self.object)
    }

    /// Every node in this statement's own subgraph, bindings included.
    pub fn nodes(&self) -> Vec<NodeId> {
        let mut v = vec![self.node];
        for b in &self.bindings {
            v.push(b.node);
            v.push(b.role);
            v.push(b.value);
        }
        v
    }
}

/// What to write. Anything `None` simply produces no binding.
#[derive(Debug, Clone, Default)]
pub struct StatementSpec {
    pub subject: NodeId,
    pub predicate: NodeId,
    pub object: NodeId,
    pub time: Option<NodeId>,
    pub source: Option<NodeId>,
    pub supersedes: Vec<NodeId>,
    /// Mark the statement as produced by a rule.
    pub derived: bool,
}

impl StatementSpec {
    pub fn new(subject: NodeId, predicate: NodeId, object: NodeId) -> Self {
        StatementSpec { subject, predicate, object, ..Default::default() }
    }

    pub fn at_time(mut self, time: NodeId) -> Self {
        self.time = Some(time);
        self
    }

    pub fn from_source(mut self, source: NodeId) -> Self {
        self.source = Some(source);
        self
    }

    pub fn superseding(mut self, old: NodeId) -> Self {
        self.supersedes.push(old);
        self
    }
}

/// Create the kernel nodes if this world has never been booted.
///
/// Idempotent: booting an existing world checks the kernel is intact
/// instead of rewriting it.
pub fn bootstrap_kernel(builder: &mut ChangeSetBuilder, graph: &Graph) {
    if graph.node_exists(KERNEL_ROOT) {
        return;
    }
    for (id, _) in KERNEL_NODES {
        let made = builder.create_node();
        debug_assert_eq!(made, *id, "kernel ids must be allocated into a fresh world");
    }
    for (id, _) in KERNEL_NODES.iter().skip(1) {
        builder.connect(KERNEL_ROOT, *id);
    }
}

/// True when the world already has a kernel.
pub fn kernel_ready(graph: &Graph) -> bool {
    KERNEL_NODES.iter().all(|(id, _)| graph.node_exists(*id))
}

/// Compile a statement into `CreateNode` / `Connect` operations.
///
/// This function is the *only* place statement shape is written. Everything
/// downstream reads it back with [`decode_statement`].
pub fn build_statement(builder: &mut ChangeSetBuilder, spec: &StatementSpec) -> NodeId {
    let stmt = builder.create_node();
    builder.connect(stmt, MARKER_STATEMENT);
    if spec.derived {
        builder.connect(stmt, MARKER_DERIVED);
    }
    bind(builder, stmt, ROLE_SUBJECT, spec.subject);
    bind(builder, stmt, ROLE_PREDICATE, spec.predicate);
    bind(builder, stmt, ROLE_OBJECT, spec.object);
    if let Some(t) = spec.time {
        bind(builder, stmt, ROLE_TIME, t);
    }
    if let Some(s) = spec.source {
        bind(builder, stmt, ROLE_SOURCE, s);
    }
    for old in &spec.supersedes {
        bind(builder, stmt, ROLE_SUPERSEDES, *old);
    }
    stmt
}

/// `owner → B`, `B → role`, `B → value`. Three links, no fields.
pub fn bind(builder: &mut ChangeSetBuilder, owner: NodeId, role: NodeId, value: NodeId) -> NodeId {
    let b = builder.create_node();
    builder.connect(owner, b);
    builder.connect(b, role);
    builder.connect(b, value);
    b
}

/// Read a binding node: exactly one kernel role out, exactly one value out.
pub fn decode_binding(graph: &Graph, node: NodeId, visit: &mut VisitLog) -> Option<Binding> {
    let mut role = None;
    let mut value = None;
    for target in graph.outgoing(node) {
        visit.link(node, target);
        if is_role(target) {
            if role.is_some() {
                return None;
            }
            role = Some(target);
        } else {
            if value.is_some() {
                return None;
            }
            value = Some(target);
        }
    }
    Some(Binding { node, role: role?, value: value? })
}

/// The structural definition of a binding, used by the reverse lookups:
/// `b` is not a kernel node and `outs(b) = {role, value}` with exactly one
/// role and exactly one non-role. Same acceptance as [`decode_binding`]
/// (which additionally records what it reads), plus the kernel exclusion —
/// `KERNEL_ROOT` points at every role and must never pass for a binding.
fn strict_binding(graph: &Graph, b: NodeId) -> Option<(NodeId, NodeId)> {
    if is_kernel(b) {
        return None;
    }
    let outs = graph.outgoing(b);
    let [x, y] = outs.as_slice() else { return None };
    match (is_role(*x), is_role(*y)) {
        (true, false) => Some((*x, *y)),
        (false, true) => Some((*y, *x)),
        _ => None,
    }
}

/// Does this node sit at the centre of a statement-shaped neighbourhood?
///
/// Kernel nodes are excluded: `KERNEL_ROOT` links to every kernel node so
/// the kernel stays discoverable by walking, and that includes
/// `MARKER_STATEMENT` — which must not make the root itself a statement.
pub fn is_statement(graph: &Graph, node: NodeId) -> bool {
    !is_kernel(node) && graph.exists(node, MARKER_STATEMENT)
}

/// Recognise the statement pattern around `node`, recording every node and
/// link the recognition actually looked at.
pub fn decode_statement(graph: &Graph, node: NodeId, visit: &mut VisitLog) -> Option<StatementView> {
    visit.node(node);
    if !is_statement(graph, node) {
        return None;
    }
    visit.link(node, MARKER_STATEMENT);

    let mut view = StatementView {
        node,
        subject: NodeId(0),
        predicate: NodeId(0),
        object: NodeId(0),
        time: None,
        source: None,
        supersedes: Vec::new(),
        forgotten: graph.exists(node, MARKER_FORGOTTEN),
        derived: graph.exists(node, MARKER_DERIVED),
        bindings: Vec::new(),
    };
    if view.forgotten {
        visit.link(node, MARKER_FORGOTTEN);
    }
    if view.derived {
        visit.link(node, MARKER_DERIVED);
    }

    let (mut has_s, mut has_p, mut has_o) = (false, false, false);
    for candidate in graph.outgoing(node) {
        if is_kernel(candidate) {
            continue; // markers, already handled
        }
        visit.link(node, candidate);
        let Some(binding) = decode_binding(graph, candidate, visit) else { continue };
        match binding.role {
            r if r == ROLE_SUBJECT => {
                view.subject = binding.value;
                has_s = true;
            }
            r if r == ROLE_PREDICATE => {
                view.predicate = binding.value;
                has_p = true;
            }
            r if r == ROLE_OBJECT => {
                view.object = binding.value;
                has_o = true;
            }
            r if r == ROLE_TIME => view.time = Some(binding.value),
            r if r == ROLE_SOURCE => view.source = Some(binding.value),
            r if r == ROLE_SUPERSEDES => view.supersedes.push(binding.value),
            _ => {}
        }
        view.bindings.push(binding);
    }

    if has_s && has_p && has_o {
        Some(view)
    } else {
        None // shaped like a statement, but incomplete: not one
    }
}

/// Every statement in which `node` appears in any role.
///
/// Walks backwards: `node ← binding ← statement`. This is why the incoming
/// index exists.
///
/// Only *strict* bindings count (see [`strict_binding`]): a role node is never
/// a value, so asking about `ROLE_SUBJECT` itself finds nothing rather than
/// every statement that has a subject.
pub fn statements_touching(graph: &Graph, node: NodeId, visit: &mut VisitLog) -> Vec<NodeId> {
    let mut out = Vec::new();
    visit.node(node);
    for binding in graph.incoming(node) {
        visit.link(binding, node);
        if !matches!(strict_binding(graph, binding), Some((_, v)) if v == node) {
            continue;
        }
        for owner in graph.incoming(binding) {
            visit.link(owner, binding);
            if is_statement(graph, owner) && !out.contains(&owner) {
                out.push(owner);
            }
        }
    }
    out.sort();
    out
}

/// Statements where `node` fills exactly `role`.
///
/// This is a *candidate* list at binding level: every hit owns a strict
/// binding `(role, node)`. It does not promise that the statement decodes, or
/// that its decoded view reports `node` for `role` (a malformed statement may
/// carry two bindings for one role). Callers that answer "facts whose subject
/// is X" must still check the decoded view — see [`find_statement`].
pub fn statements_with_role(
    graph: &Graph,
    node: NodeId,
    role: NodeId,
    visit: &mut VisitLog,
) -> Vec<NodeId> {
    let mut out = Vec::new();
    visit.node(node);
    for binding in graph.incoming(node) {
        if strict_binding(graph, binding) != Some((role, node)) {
            continue;
        }
        visit.link(binding, node);
        visit.link(binding, role);
        for owner in graph.incoming(binding) {
            visit.link(owner, binding);
            if is_statement(graph, owner) && !out.contains(&owner) {
                out.push(owner);
            }
        }
    }
    out.sort();
    out
}

/// Statements that declare they replace `stmt`.
pub fn superseders(graph: &Graph, stmt: NodeId, visit: &mut VisitLog) -> Vec<NodeId> {
    statements_with_role(graph, stmt, ROLE_SUPERSEDES, visit)
}

/// A statement is current when nothing living replaces it and it has not
/// been forgotten. "Current" is therefore also a pattern, not a flag.
pub fn is_current(graph: &Graph, stmt: NodeId, visit: &mut VisitLog) -> bool {
    if graph.exists(stmt, MARKER_FORGOTTEN) {
        visit.link(stmt, MARKER_FORGOTTEN);
        return false;
    }
    superseders(graph, stmt, visit)
        .into_iter()
        .all(|newer| graph.exists(newer, MARKER_FORGOTTEN))
}

/// Find an existing statement with exactly this subject/predicate/object,
/// so that writing the same thing twice does not duplicate it.
pub fn find_statement(
    graph: &Graph,
    subject: NodeId,
    predicate: NodeId,
    object: NodeId,
    visit: &mut VisitLog,
) -> Option<NodeId> {
    for stmt in statements_with_role(graph, subject, ROLE_SUBJECT, visit) {
        if let Some(view) = decode_statement(graph, stmt, visit) {
            // The candidate came from a binding; the answer must agree with
            // the decoded view, or a statement carrying a second subject
            // binding would be reported as `subject`'s fact.
            if view.subject == subject
                && view.predicate == predicate
                && view.object == object
                && !view.forgotten
            {
                return Some(stmt);
            }
        }
    }
    None
}

/// Every statement in the world. Linear in `|N|`; used by the rule engine's
/// fallback path and by `memory_inspect`, not by ordinary queries.
pub fn all_statements(graph: &Graph) -> Vec<NodeId> {
    let mut out: Vec<NodeId> =
        graph.incoming(MARKER_STATEMENT).into_iter().filter(|n| is_statement(graph, *n)).collect();
    out.sort();
    out
}

/// True when this statement is part of a rule rather than a claim about the
/// world: some binding with `ROLE_CONDITION` or `ROLE_CONSEQUENCE`, owned by
/// a rule node, points at it.
///
/// `?X uses ?Y` has exactly the shape of a fact, and that is the point — but
/// queries must not answer with it, so they filter on this.
pub fn is_rule_pattern(graph: &Graph, stmt: NodeId) -> bool {
    graph.incoming(stmt).iter().any(|binding| {
        (graph.exists(*binding, ROLE_CONDITION) || graph.exists(*binding, ROLE_CONSEQUENCE))
            && graph
                .incoming(*binding)
                .iter()
                .any(|owner| !is_kernel(*owner) && graph.exists(*owner, MARKER_RULE))
    })
}

/// True when this statement is *about another statement* rather than about
/// the world: its subject is itself a statement node.
///
/// This is how status, evidence and recording time attach to a claim without
/// a new kernel id or a column — the same move time already makes, where
/// `Time-X year 2026` is an ordinary statement about a moment node. Queries
/// skip annotations for the same reason they skip rule patterns: the world
/// did not claim them, a bookkeeper did.
pub fn is_annotation(graph: &Graph, view: &StatementView) -> bool {
    is_statement(graph, view.subject)
}
