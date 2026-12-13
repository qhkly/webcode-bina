//! # Kernel v1 — the bootstrap agreement
//!
//! A pure binary world still needs a place to stand. The kernel is that
//! place, and it is deliberately tiny: a fixed set of low node ids that
//! every layer above agrees to interpret in a fixed way.
//!
//! The kernel adds **no new data structure**. `ROLE_SUBJECT` is not a field,
//! not an enum variant, not a column. It is node `#2`. The storage engine
//! cannot tell it apart from `#183`.
//!
//! Rules for changing this file:
//!
//! * ids are append-only and never reused or renumbered;
//! * bump [`KERNEL_VERSION`] on any change and write a migration note in
//!   `docs/kernel.md`;
//! * business concepts do **not** belong here. "Docker", "uses", "payment"
//!   are ordinary nodes. If a proposed kernel node names a thing in the
//!   world rather than a structural role, it is not a kernel node.

use binary_core::NodeId;

/// Bumped whenever the reserved id table below changes.
pub const KERNEL_VERSION: u32 = 1;

/// Everything below hangs off this node, so the kernel is discoverable by
/// walking the graph rather than by reading this source file.
pub const KERNEL_ROOT: NodeId = NodeId(1);

/// Roles — what a binding node means inside a pattern.
pub const ROLE_SUBJECT: NodeId = NodeId(2);
pub const ROLE_PREDICATE: NodeId = NodeId(3);
pub const ROLE_OBJECT: NodeId = NodeId(4);
pub const ROLE_TIME: NodeId = NodeId(5);
pub const ROLE_SOURCE: NodeId = NodeId(6);
pub const ROLE_CONDITION: NodeId = NodeId(7);
pub const ROLE_CONSEQUENCE: NodeId = NodeId(8);
/// Reserved for value-carrying patterns (v1 does not emit it).
pub const ROLE_VALUE: NodeId = NodeId(9);
/// Reserved for ordered sequences (v1 does not emit it).
pub const ROLE_NEXT: NodeId = NodeId(10);
/// A newer statement replaces an older one.
pub const ROLE_SUPERSEDES: NodeId = NodeId(11);

/// Markers — what a node participates in.
pub const MARKER_STATEMENT: NodeId = NodeId(12);
pub const MARKER_RULE: NodeId = NodeId(13);
pub const MARKER_VARIABLE: NodeId = NodeId(14);
pub const MARKER_FORGOTTEN: NodeId = NodeId(15);
pub const MARKER_DERIVED: NodeId = NodeId(16);

/// Highest id the kernel claims. Ordinary nodes start above this.
pub const RESERVED_MAX: u64 = 16;

/// The whole kernel, in id order.
pub const KERNEL_NODES: &[(NodeId, &str)] = &[
    (KERNEL_ROOT, "KERNEL_ROOT"),
    (ROLE_SUBJECT, "ROLE_SUBJECT"),
    (ROLE_PREDICATE, "ROLE_PREDICATE"),
    (ROLE_OBJECT, "ROLE_OBJECT"),
    (ROLE_TIME, "ROLE_TIME"),
    (ROLE_SOURCE, "ROLE_SOURCE"),
    (ROLE_CONDITION, "ROLE_CONDITION"),
    (ROLE_CONSEQUENCE, "ROLE_CONSEQUENCE"),
    (ROLE_VALUE, "ROLE_VALUE"),
    (ROLE_NEXT, "ROLE_NEXT"),
    (ROLE_SUPERSEDES, "ROLE_SUPERSEDES"),
    (MARKER_STATEMENT, "MARKER_STATEMENT"),
    (MARKER_RULE, "MARKER_RULE"),
    (MARKER_VARIABLE, "MARKER_VARIABLE"),
    (MARKER_FORGOTTEN, "MARKER_FORGOTTEN"),
    (MARKER_DERIVED, "MARKER_DERIVED"),
];

/// Roles that may appear as the role side of a binding.
pub const ROLES: &[NodeId] = &[
    ROLE_SUBJECT,
    ROLE_PREDICATE,
    ROLE_OBJECT,
    ROLE_TIME,
    ROLE_SOURCE,
    ROLE_CONDITION,
    ROLE_CONSEQUENCE,
    ROLE_VALUE,
    ROLE_NEXT,
    ROLE_SUPERSEDES,
];

pub fn is_kernel(node: NodeId) -> bool {
    node.0 >= 1 && node.0 <= RESERVED_MAX
}

pub fn is_role(node: NodeId) -> bool {
    ROLES.contains(&node)
}

/// A name for a kernel node — for humans and the viewer only. Deliberately
/// *not* in the symbol table: kernel names are structure, not vocabulary.
pub fn kernel_label(node: NodeId) -> Option<&'static str> {
    KERNEL_NODES.iter().find(|(n, _)| *n == node).map(|(_, l)| *l)
}
