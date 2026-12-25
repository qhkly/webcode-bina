# Bina North Star — AI-native evolution

Approved direction, 2026-12-18. This document guides language, storage, runtime, compiler, standard library and tool design. It is a design target, not a declaration that the implementation already meets it.

## Purpose

Make it easy for AI to understand, query, create, execute, modify, verify and continuously evolve a software system. Humans retain readable interfaces, control and approval of consequential changes. Measure success by correctness, ease of change and lower total development cost, not by the number of nodes or amount of generated code.

## Conceptual foundation (2026-12-19)

**Relationships describe the world. Classification abstracts shared characteristics. Methods abstract recurring patterns. Events embody change.**

These four ideas guide the semantic model. Classes, properties, instances, methods and events are derived organizations of ordinary binary links. An event groups relevant nodes and a reusable rule; activation and execution state belong to that event, not to globally shared nodes. Preserve node identity, independent invocation state and explicit lifetime boundaries. Physical pointers are permitted implementation details, not language-level primitives. Define and validate deterministic event semantics before claiming full implementation. See [design rationale](DESIGN.md).

## First principles

1. **One authoritative semantic network.** The logical foundation is nodes with stable identities and unlabeled directed binary links. Express programs, types, data, dependencies and context through this foundation. Text, indexes, compiled artifacts and native memory layouts are derived representations, not independently maintained sources of truth.
2. **Identity is independent of location and names.** A reference identifies a node, not a physical address or a line of text. Rename and relocation preserve identity. Use explicit, deterministic relationships for meaning and resolution.
3. **Query meaning, not files.** AI should discover the relevant semantic neighborhood of a node, its contract, dependents and effects; expand that neighborhood only as necessary. Provide bounded, stable, machine-readable queries and actionable diagnostics. Avoid requiring the full graph or the full source tree in context.
4. **Simple semantics for references and calls.** Prefer stable node references for objects; distinguish changing a binding from changing the object's relationships. Derive lexical visibility from the program structure. Each invocation has independent bindings, including in recursion and concurrency. Immutable values remain immutable; a returned reference can outlive its invocation. Stack slots, registers and other optimized physical layouts may implement the same semantics without a graph allocation for every instruction.
5. **Safe evolution by default.** Prefer read-only access and explicit mutation authority. Changes are validated, transactional, versioned and atomic where applicable; failed changes leave the prior state intact. Use type checking, reference integrity, dependency analysis and transaction isolation to prevent errors. Learn from Rust's safety guarantees and database transactions without imposing unnecessary ownership or lifetime syntax on users or agents.
6. **Native persistence and lifetime.** Release temporary resources through explicit, predictable lifetimes first; retain shared temporary objects while valid references need them. Durable business data and knowledge are retained by default, regardless of incoming references or access frequency. Separate logical deletion from physical reclamation and protect valid references, snapshots and readers. Reclaim only nodes explicitly eligible for reclamation and proven safe to remove. The database and language share identity and semantics; avoid mandatory ORM, serialization round trips and duplicate schema definitions.
7. **A tiny core with powerful semantic operations.** Create/remove nodes and connect/disconnect links form the graph mutation foundation. Higher-level operations such as creating an order, calling a function, querying a dependency, or migrating a type should express intent and apply validated changes in batches. Neither AI nor people should have to manually manipulate every edge.
8. **Deterministic execution and verifiable optimization.** AI may propose changes; deterministic rules determine validity and execution. Source-graph and optimized native execution must agree observably on identity, effects, scope, results and persistence. Self-hosting, compatibility, performance and security claims require reproducible evidence.

## Four engineering criteria (2026-12-18)

Evaluate every design, implementation and optimization in this order:

- **Simple:** start with the actual problem; reuse existing mechanisms first. Choose the fewest semantics, dependencies and implementation steps sufficient to meet requirements.
- **Correct:** explicit, deterministic, verifiable semantics. Correctness, safety and data integrity are non-negotiable constraints.
- **Easy to use:** enable intent-level AI operations with stable identities, bounded context, actionable feedback and atomic batches; hide incidental implementation details while preserving human-readable and controllable interfaces.
- **Economical:** compare end-to-end context tokens, inference and tool calls, CPU, memory, storage, latency and maintenance costs. Minimize total cost within correctness constraints rather than optimizing one metric at the expense of the whole.

Record nontrivial design decisions in implementation documentation or a decision record: the actual problem, why existing mechanisms are insufficient, at least one simpler feasible alternative, the selection rationale, verification evidence and known limitations. When existing mechanisms suffice, use them. Label unmeasured performance or cost benefits as hypotheses. Routine fixes may reference existing decisions rather than duplicate documentation.

## Architecture evolution: native capabilities and one call contract (development goals)

The relationship network remains authoritative as specialized capabilities grow: transactional relational/document-style data and indexes, full-text search, caches, queues and log pipelines are progressively defined and executed by Bina, not merely external service wrappers. Reuse mature lower-level primitives where justified without giving up Bina's semantics. Default to modular single-process or embedded deployment; require independent survival/authority, a measured resource/scaling benefit, or necessary fault isolation to justify separation. Keep operations requiring atomicity in one transaction domain.

Optimization units (BOU) are stable, versioned network objects; derived `.bopt` artifacts are discardable, verified caches, never authoritative business data. Both runtime and future whole-application native deployments retain the ability to optimize locally while enforcing version/permission boundaries, atomic activation and safe fallback. Compilation is optional at deployment; load-only execution should not require a toolchain.

Bina's native internal call contract is the sole authority for service and method identity, typed signatures, result/error types, versions and scoped grants. Discover permitted methods and invoke compatible versions dynamically. Separate semantic contract, messages and transport; generate external gRPC/Protobuf/REST adapters only for actual interoperability, with no second manually maintained interface language. See the [bilingual architecture decision and acceptance gates](decision/bina-optimization-units.md). These are targets, not claims of availability in the current public preview.

Bina is developed as a free, independently usable language within its applicable license. AI Studio is its first independent commercial IDE, not a requirement or exclusive interface; other compliant IDEs are welcome. See the [repository's license and IDE boundary](../README.md#license).

## Engineering decision gate

Before introducing syntax, a subsystem, or an optimization, ask:

- Does it preserve a single authoritative graph and stable references?
- Can AI obtain the relevant context and make a focused semantic change with bounded queries?
- Is the semantics deterministic, explicit and testable? Are unsafe or ambiguous changes rejected?
- Can it be expressed using the existing core and derived views rather than another independently synchronized data model?
- Are lifetime, mutation authority, concurrency and persistence consistent across execution modes?
- Does the added complexity produce a measurable benefit?

Use concrete mall scenarios and multi-generation bootstrap tests as evidence. Keep implementation limitations visible. Where a prototype still relies on Rust, intermediate IR, or native memory, explain the boundary and migrate only when doing so improves the target semantics or removes a genuine dependency. Do not replace a working optimization merely because it is not physically a graph.

Surface syntax, mutation authority and root retention remain design decisions to validate. Resource release is the requirement, not a traditional GC. Follow the [lifetime decision](LIFETIME.md) and introduce more complex reclamation only when simpler mechanisms demonstrably fail to meet requirements.
