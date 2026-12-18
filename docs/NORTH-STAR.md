# Bina North Star — AI-native evolution

Approved direction, 2026-12-18. This document guides language, storage, runtime, compiler, standard library and tool design. It is a design target, not a declaration that the implementation already meets it.

## Purpose

Make it easy for AI to understand, query, create, execute, modify, verify and continuously evolve a software system. Humans retain readable interfaces, control and approval of consequential changes. Measure success by correctness, ease of change and lower total development cost, not by the number of nodes or amount of generated code.

## First principles

1. **One authoritative semantic network.** The logical foundation is nodes with stable identities and unlabeled directed binary links. Express programs, types, data, dependencies and context through this foundation. Text, indexes, compiled artifacts and native memory layouts are derived representations, not independently maintained sources of truth.
2. **Identity is independent of location and names.** A reference identifies a node, not a physical address or a line of text. Rename and relocation preserve identity. Use explicit, deterministic relationships for meaning and resolution.
3. **Query meaning, not files.** AI should discover the relevant semantic neighborhood of a node, its contract, dependents and effects; expand that neighborhood only as necessary. Provide bounded, stable, machine-readable queries and actionable diagnostics. Avoid requiring the full graph or the full source tree in context.
4. **Simple semantics for references and calls.** Prefer stable node references for objects; distinguish changing a binding from changing the object's relationships. Derive lexical visibility from the program structure. Each invocation has independent bindings, including in recursion and concurrency. Immutable values remain immutable; a returned reference can outlive its invocation. Stack slots, registers and other optimized physical layouts may implement the same semantics without a graph allocation for every instruction.
5. **Safe evolution by default.** Prefer read-only access and explicit mutation authority. Changes are validated, transactional, versioned and atomic where applicable; failed changes leave the prior state intact. Use type checking, reference integrity, dependency analysis and transaction isolation to prevent errors. Learn from Rust's safety guarantees and database transactions without imposing unnecessary ownership or lifetime syntax on users or agents.
6. **Native persistence and lifetime.** A live execution root and an explicit durable root express different lifetime requirements. Preserve nodes reachable from retained roots, snapshots and live readers; reclaim unreachable temporary nodes, including cycles, only when safe. Do not accidentally persist temporary invocation state or reclaim durable business data. The database and language share identity and semantics; avoid mandatory ORM, serialization round trips and duplicate schema definitions.
7. **A tiny core with powerful semantic operations.** Create/remove nodes and connect/disconnect links form the graph mutation foundation. Higher-level operations such as creating an order, calling a function, querying a dependency, or migrating a type should express intent and apply validated changes in batches. Neither AI nor people should have to manually manipulate every edge.
8. **Deterministic execution and verifiable optimization.** AI may propose changes; deterministic rules determine validity and execution. Source-graph and optimized native execution must agree observably on identity, effects, scope, results and persistence. Self-hosting, compatibility, performance and security claims require reproducible evidence.

## Engineering decision gate

Before introducing syntax, a subsystem, or an optimization, ask:

- Does it preserve a single authoritative graph and stable references?
- Can AI obtain the relevant context and make a focused semantic change with bounded queries?
- Is the semantics deterministic, explicit and testable? Are unsafe or ambiguous changes rejected?
- Can it be expressed using the existing core and derived views rather than another independently synchronized data model?
- Are lifetime, mutation authority, concurrency and persistence consistent across execution modes?
- Does the added complexity produce a measurable benefit?

Use concrete mall scenarios and multi-generation bootstrap tests as evidence. Keep implementation limitations visible. Where a prototype still relies on Rust, intermediate IR, or native memory, explain the boundary and migrate only when doing so improves the target semantics or removes a genuine dependency. Do not replace a working optimization merely because it is not physically a graph.

The detailed surface syntax, mutation/capability mechanism, root retention policy, and garbage collector remain design and implementation decisions to validate; these principles constrain them without prematurely fixing their mechanics.
