//! Graph-derived property contracts. Reuse the existing statement/role/binding
//! grammar, not another persisted object or schema format.
use crate::compiler::{Program, Val};
use crate::grammar::{is_experiment_kernel, is_statement};
use crate::reference_io::{
    run_prepared_with_constructor, Constructor, ReferenceRun, Slot, MAX_CALLS, MAX_HANDLES,
};
use binary_core::{Graph, NodeId};
use binary_pattern::kernel::{MARKER_STATEMENT, ROLE_OBJECT, ROLE_PREDICATE, ROLE_SUBJECT};
use binary_storage::{CommitInfo, Store};
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, String>;
const MAX_EDGES: usize = 262_144;

/// Ordinary vocabulary nodes, chosen by the trusted host. These are not
/// new kernel roles. Their declarations and values live in the same graph.
#[derive(Clone, Copy, Debug)]
pub struct Vocabulary {
    pub instance_of: NodeId,
    pub has_field: NodeId,
    pub value_type: NodeId,
}

#[derive(Clone, Copy, Debug)]
pub struct FieldGrant {
    pub owner: NodeId,
    pub field: NodeId,
    pub writable: bool,
}

/// Permission to create one instance of this class and retain it under
/// this existing durable root. Every declared field must be initialized.
#[derive(Clone, Copy, Debug)]
pub struct CreateGrant {
    pub class: NodeId,
    pub root: NodeId,
}

/// Semantic read result: the caller never needs the internal binding ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyView {
    pub owner: NodeId,
    pub class: NodeId,
    pub field: NodeId,
    pub value_type: NodeId,
    pub value: NodeId,
}

#[derive(Clone, Copy)]
struct Fact {
    predicate: NodeId,
    value: NodeId,
    binding: NodeId,
}

struct Reader<'a> {
    graph: &'a Graph,
    remaining: usize,
    cache: BTreeMap<NodeId, Vec<Fact>>,
}

impl Reader<'_> {
    fn charge(&mut self, n: usize) -> R<()> {
        self.remaining = self
            .remaining
            .checked_sub(n)
            .ok_or("property query edge budget")?;
        Ok(())
    }

    fn incoming(&mut self, node: NodeId) -> R<Vec<NodeId>> {
        self.charge(self.graph.in_degree(node))?;
        Ok(self.graph.incoming(node))
    }

    fn outgoing(&mut self, node: NodeId) -> R<Vec<NodeId>> {
        self.charge(self.graph.out_degree(node))?;
        Ok(self.graph.outgoing(node))
    }

    fn semantic_node(&mut self, node: NodeId) -> R<()> {
        if !self.graph.node_exists(node)
            || is_experiment_kernel(node)
            || is_statement(self.graph, node)
        {
            return Err("invalid semantic node".into());
        }
        if self
            .incoming(node)?
            .into_iter()
            .any(|owner| is_statement(self.graph, owner))
        {
            return Err("structural binding is not a semantic node".into());
        }
        Ok(())
    }

    /// This first slice admits plain, unshared statements only. No alias,
    /// inference, time, scope or historical statement rewriting.
    fn facts(&mut self, subject: NodeId) -> R<&[Fact]> {
        if !self.cache.contains_key(&subject) {
            let mut facts = Vec::new();
            let mut seen = BTreeSet::new();
            for b in self.incoming(subject)? {
                if !self.graph.exists(b, ROLE_SUBJECT) {
                    continue;
                }
                for stmt in self.incoming(b)? {
                    if !is_statement(self.graph, stmt) || !seen.insert(stmt) {
                        continue;
                    }
                    let children = self.outgoing(stmt)?;
                    if children.len() != 4
                        || !children.contains(&MARKER_STATEMENT)
                        || self.graph.in_degree(stmt) != 0
                    {
                        return Err("property query requires plain unreferenced statements".into());
                    }
                    let mut fields = BTreeMap::new();
                    for binder in children.into_iter().filter(|&n| n != MARKER_STATEMENT) {
                        if is_experiment_kernel(binder) || self.graph.in_degree(binder) != 1 {
                            return Err("shared or reserved fact binding".into());
                        }
                        let edges = self.outgoing(binder)?;
                        let roles = [ROLE_SUBJECT, ROLE_PREDICATE, ROLE_OBJECT];
                        if edges.len() != 2 {
                            return Err("malformed property binding".into());
                        }
                        let role = edges
                            .iter()
                            .find(|n| roles.contains(n))
                            .copied()
                            .ok_or("missing property role")?;
                        let value = edges
                            .iter()
                            .find(|&&n| n != role)
                            .copied()
                            .ok_or("missing property value")?;
                        if is_experiment_kernel(value)
                            || is_statement(self.graph, value)
                            || fields.insert(role, (binder, value)).is_some()
                        {
                            return Err("invalid property role or value".into());
                        }
                    }
                    if fields.len() != 3 || fields[&ROLE_SUBJECT].1 != subject {
                        return Err("invalid property subject".into());
                    }
                    facts.push(Fact {
                        predicate: fields[&ROLE_PREDICATE].1,
                        value: fields[&ROLE_OBJECT].1,
                        binding: fields[&ROLE_OBJECT].0,
                    });
                }
            }
            self.cache.insert(subject, facts);
        }
        Ok(&self.cache[&subject])
    }

    fn single(&mut self, subject: NodeId, predicate: NodeId) -> R<Option<Fact>> {
        let mut facts = self
            .facts(subject)?
            .iter()
            .filter(|f| f.predicate == predicate);
        let first = facts.next().copied();
        if facts.next().is_some() {
            return Err("ambiguous single-valued property".into());
        }
        Ok(first)
    }

    fn required(&mut self, subject: NodeId, predicate: NodeId) -> R<Fact> {
        self.single(subject, predicate)?
            .ok_or("missing graph property contract".into())
    }
    fn property(
        &mut self,
        vocab: Vocabulary,
        owner: NodeId,
        field: NodeId,
    ) -> R<(PropertyView, Fact)> {
        self.semantic_node(owner)?;
        self.semantic_node(field)?;
        if [vocab.instance_of, vocab.has_field, vocab.value_type].contains(&field) {
            return Err("schema predicates are not writable properties".into());
        }
        let class = self.required(owner, vocab.instance_of)?.value;
        self.semantic_node(class)?;
        let declarations = self
            .facts(class)?
            .iter()
            .filter(|f| f.predicate == vocab.has_field && f.value == field)
            .count();
        if declarations != 1 {
            return Err("field is absent or ambiguous in owner type".into());
        }
        let value_type = self.required(field, vocab.value_type)?.value;
        self.semantic_node(value_type)?;
        let actual = self.required(owner, field)?;
        self.semantic_node(actual.value)?;
        if self.required(actual.value, vocab.instance_of)?.value != value_type {
            return Err("current property value has wrong graph type".into());
        }
        Ok((
            PropertyView {
                owner,
                class,
                field,
                value_type,
                value: actual.value,
            },
            actual,
        ))
    }
}

/// Trusted, bounded read of one semantic field at a specified revision.
pub fn inspect_property(
    store: &Store,
    revision: u64,
    vocabulary: Vocabulary,
    owner: NodeId,
    field: NodeId,
    max_edges: usize,
) -> R<PropertyView> {
    if revision != store.commits() || max_edges > MAX_EDGES {
        return Err("stale revision or property query budget".into());
    }
    let mut reader = Reader {
        graph: store.graph(),
        remaining: max_edges,
        cache: BTreeMap::new(),
    };
    validate_vocabulary(&mut reader, vocabulary)?;
    reader
        .property(vocabulary, owner, field)
        .map(|(view, _)| view)
}

fn validate_vocabulary(reader: &mut Reader<'_>, vocab: Vocabulary) -> R<()> {
    let nodes = [vocab.instance_of, vocab.has_field, vocab.value_type];
    if nodes.iter().copied().collect::<BTreeSet<_>>().len() != 3 {
        return Err("invalid property vocabulary".into());
    }
    for node in nodes {
        reader.semantic_node(node)?;
    }
    Ok(())
}

/// Checked semantic property access. Guests select a field definition, not
/// the internal binding node. Permissions are explicit; target validity is
/// derived from exact graph types and the invocation's visible handles.
pub fn run_typed_references(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<(Val, Option<CommitInfo>)> {
    let result = run_typed_creation(
        program, store, revision, vocabulary, handles, grants, None, max_edges, max_calls,
        max_writes,
    )?;
    Ok((result.value, result.commit))
}

/// As above, optionally allow one durable instance creation. The guest
/// calls refs.create(Bytes)->Int with little-endian (field,value) u16
/// handle pairs. The new handle can be read or written within this run.
/// No new identity is returned if the invocation fails.
pub fn run_typed_creation(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    create: Option<CreateGrant>,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<ReferenceRun> {
    run_typed_creation_impl(
        program, store, revision, vocabulary, handles, grants, create, false, max_edges, max_calls,
        max_writes,
    )
}

/// Create one invocation-scoped object. It can cross internal function
/// boundaries; only refs.retain(handle) publishes it to the granted root.
/// Otherwise the allocation and its fields are discarded on return, and
/// the result's handle table contains no identity for the temporary object.
pub fn run_typed_scoped_creation(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    create: CreateGrant,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<ReferenceRun> {
    run_typed_creation_impl(
        program,
        store,
        revision,
        vocabulary,
        handles,
        grants,
        Some(create),
        true,
        max_edges,
        max_calls,
        max_writes,
    )
}

fn run_typed_creation_impl(
    program: &Program,
    store: &mut Store,
    revision: u64,
    vocabulary: Vocabulary,
    handles: &[NodeId],
    grants: &[FieldGrant],
    create: Option<CreateGrant>,
    scoped: bool,
    max_edges: usize,
    max_calls: usize,
    max_writes: usize,
) -> R<ReferenceRun> {
    if revision != store.commits()
        || handles.len() > MAX_HANDLES
        || grants.len() > MAX_HANDLES
        || max_edges > MAX_EDGES
        || max_calls > MAX_CALLS
        || max_writes > MAX_CALLS
    {
        return Err("stale revision or typed reference budget".into());
    }
    let graph = store.graph();
    let voc = [
        vocabulary.instance_of,
        vocabulary.has_field,
        vocabulary.value_type,
    ];
    if voc.iter().copied().collect::<BTreeSet<_>>().len() != 3
        || voc
            .iter()
            .any(|&n| !graph.node_exists(n) || is_experiment_kernel(n) || is_statement(graph, n))
    {
        return Err("invalid property vocabulary".into());
    }
    let ids: BTreeMap<_, _> = handles
        .iter()
        .enumerate()
        .map(|(i, &n)| (n, i as i64 + 1))
        .collect();
    if ids.len() != handles.len()
        || handles.iter().any(|&n| {
            !graph.node_exists(n)
                || is_experiment_kernel(n)
                || is_statement(graph, n)
                || voc.contains(&n)
        })
    {
        return Err("invalid typed reference handles".into());
    }
    let mut reader = Reader {
        graph,
        remaining: max_edges,
        cache: BTreeMap::new(),
    };
    validate_vocabulary(&mut reader, vocabulary)?;
    let mut types = BTreeMap::new();
    for &node in handles {
        reader.semantic_node(node)?;
        if let Some(f) = reader.single(node, vocabulary.instance_of)? {
            types.insert(node, f.value);
        }
    }
    let mut slots = BTreeMap::new();
    let mut bindings = BTreeSet::new();
    let mut field_ids: BTreeSet<_> = grants.iter().map(|g| g.field).collect();
    let declared = if let Some(g) = create {
        reader.semantic_node(g.class)?;
        reader.semantic_node(g.root)?;
        if voc.contains(&g.class)
            || voc.contains(&g.root)
            || g.root == g.class
            || ids.contains_key(&g.root)
        {
            return Err("constructor requires a separate host-owned root".into());
        }
        let mut declared = BTreeSet::new();
        for fact in reader.facts(g.class)? {
            if fact.predicate == vocabulary.has_field && !declared.insert(fact.value) {
                return Err("duplicate constructor field declaration".into());
            }
        }
        if declared.is_empty()
            || declared.len() > 32
            || declared
                .iter()
                .any(|f| !ids.contains_key(f) || voc.contains(f))
        {
            return Err("constructor requires 1..32 visible declared fields".into());
        }
        field_ids.extend(&declared);
        Some(declared)
    } else {
        None
    };
    let mut remaining_targets = MAX_HANDLES * 4;
    for g in grants {
        if !ids.contains_key(&g.owner)
            || !ids.contains_key(&g.field)
            || field_ids.contains(&g.owner)
        {
            return Err("invalid field grant".into());
        }
        let (view, actual) = reader.property(vocabulary, g.owner, g.field)?;
        let ty = view.value_type;
        let targets: BTreeSet<_> = types
            .iter()
            .filter(|(n, t)| **t == ty && !field_ids.contains(n))
            .map(|(&n, _)| n)
            .collect();
        remaining_targets = remaining_targets
            .checked_sub(targets.len())
            .ok_or("typed target budget")?;
        if !targets.contains(&actual.value)
            || !bindings.insert(actual.binding)
            || slots
                .insert(
                    (g.owner, g.field),
                    Slot {
                        binding: actual.binding,
                        initial: actual.value,
                        current: actual.value,
                        writable: g.writable,
                        targets,
                    },
                )
                .is_some()
        {
            return Err("invalid or duplicate typed property".into());
        }
    }
    let constructor = if let (Some(g), Some(declared)) = (create, declared) {
        let mut fields = BTreeMap::new();
        for field in declared {
            reader.semantic_node(field)?;
            let ty = reader.required(field, vocabulary.value_type)?.value;
            reader.semantic_node(ty)?;
            let targets: BTreeSet<_> = types
                .iter()
                .filter(|(n, t)| **t == ty && !field_ids.contains(n))
                .map(|(&n, _)| n)
                .collect();
            remaining_targets = remaining_targets
                .checked_sub(targets.len())
                .ok_or("typed target budget")?;
            if targets.is_empty() {
                return Err("constructor has no valid visible value".into());
            }
            fields.insert(field, targets);
        }
        Some(Constructor {
            class: g.class,
            instance_of: vocabulary.instance_of,
            root: g.root,
            scoped,
            fields,
        })
    } else {
        None
    };
    run_prepared_with_constructor(
        program,
        store,
        handles,
        ids,
        slots,
        field_ids,
        max_calls,
        max_writes,
        constructor,
    )
}
