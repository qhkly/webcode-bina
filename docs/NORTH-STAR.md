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

## Demand-driven evolution of efficient structures (2026-12-25)

- **One semantics, demand-driven optimization.** The authoritative binary network and stable identities remain primary. Arrays, hash maps, trees, sets, queues, classes and methods can be useful abstractions; contiguous memory, indexes and blocks are replaceable physical layouts, not independent authoritative semantics.
- **Common structures built in; unusual structures on demand.** Implement what real applications use; do not exhaust the universe of containers. Developers or AI should eventually be able to define new structures, constraints, layouts and operations in Bina using a small, safe storage substrate, without modifying the Rust host for every new structure. Existing Rust containers may remain as proven optimizations or interim implementations, not the source of user-defined structure semantics. This extensibility is a development target, not a claim of current implementation.
- **Dynamic extension without rebuilding the host.** Bina should describe and implement layouts and operations; the same built Rust runtime should load, validate and execute a new Bina structure definition instead of rebuilding for each new container. Hot paths may be compiled separately with equivalent observable behavior and a fallback. Acceptance requires an unchanged host binary hash, runtime loading of a previously absent structure definition, correct execution and restart recovery. Full compiler self-hosting is not required.
- **AI discovers patterns; deterministic mechanisms verify them.** Data and operations may generalize from individual cases to structures and methods in either order. AI proposes optimizations from observed shapes, access patterns and costs. Adopt only when constraints, identity, references, observable behavior, permissions and transaction equivalence are verified and the benefit justifies complexity; support safe reorganization or withdrawal. Never silently generalize an incidental example into a business rule.
- **Prove one end-to-end case first.** Reuse the mall example to validate evolution from ordinary relations to one efficient layout, semantic equivalence after restart, and measured benefit before broadening. AI Studio's readable code and relationship views must correspond to the same authoritative representation. Do not claim automatic evolution, user-defined layouts or bidirectional editing before verification.

## Identifiable optimization units (development goal, 2026-12-25)

Treat each optimization as a stable, versioned relation-owned Bina Optimization Unit (BOU), with explicit activation, dependency, validation and cost. Treat the proposed .bopt compiled artifact as disposable derived work, reusable across restart only after exact manifest/provenance validation. Keep one authoritative binary semantics and avoid whole-network scans. See [BOU and artifact/service roadmap](decision/bina-optimization-units.md) for the phased gates and future query/remote service boundary; these are development targets, not present capabilities. Apply the [three deployment gates](decision/bina-optimization-units.md#5-demand-driven-deployment-three-hard-decision-gates--按需部署拆分三条硬判据) before creating a separate service: independent survival/authority, measured resource benefit, and preserved atomic transactions.

**Bina-defined specialized capabilities are a required direction:** transaction data, full-text search, cache, queues and logs must be definable and executable through Bina's own binary semantics and extensible structures, not merely external database wrappers. Reuse proven substrate; implement on demand and prove characteristic behavior, permissions, recovery and measurable benefit. Deployment (embedded or separate process) does not change the user-level contract or promise identical guarantees across these capabilities. **One public name:** Bina + capability description (Bina persistence, transactions, query, cache, search, message queues, log streams; document/relational capabilities when needed). Do not create a separate brand per specialization. Internal technical names such as Store need not be renamed. See [specialized capability requirement](decision/bina-optimization-units.md#4-later-service-and-query-architecture--后续服务与查询方向).

One Bina capability contract, deployment-specific adapters: standard Rust library/local calls when embedded; one standard remote interface first (e.g. gRPC) when independently deployed. Extend protocols only on demand. Serialize stable identities, enforce explicit authorization and timeout/failure semantics, and never transfer local pointers or temporary handles over the network or equate remote and local transactions. See the [interface principle](decision/bina-optimization-units.md#4-later-service-and-query-architecture--后续服务与查询方向).

**Native Bina internal call contract (development goal):** the binary semantic network is the sole authority for services, stable operation identity, typed signatures, return/error types, versions and scoped authorization. Discover permitted methods and invoke a verified compatible version dynamically; derive external interfaces from that same definition, never manually maintain a competing schema. Keep logical contract and transport separate so services can be embedded or independently deployed; start with proven mechanisms and choose encoding optimizations only after measured benefit. See the [native call contract](decision/bina-optimization-units.md#native-bina-call-contract--bina-原生内部调用规范-development-target--开发目标) for compatibility, security and acceptance boundaries.

## Free Bina ecosystem, independent commercial IDE (development goal)

The Bina language, compiler, runtime, native data capabilities, standard library and public extension interfaces are intended to be entirely free and openly available. Keep these capabilities independent of AI Studio; AI Studio is only the first IDE implementation, an independent closed-source commercial product with its own pricing. Welcome other IDEs and tools, and do not design the public protocols or interfaces to lock users into one IDE. Track the source, license and obligations of any reused mature third-party technology. The current repository is source-available under [MITNC-1.0](../LICENSE), which is not the standard MIT license and excludes Anthropic and other defined excluded parties. The stated goal does not alter the current license. Formal re-licensing requires an explicit separate license decision and a review of contribution and third-party rights.

## Engineering decision gate

Before introducing syntax, a subsystem, or an optimization, ask:

- Does it preserve a single authoritative graph and stable references?
- Can AI obtain the relevant context and make a focused semantic change with bounded queries?
- Is the semantics deterministic, explicit and testable? Are unsafe or ambiguous changes rejected?
- Can it be expressed using the existing core and derived views rather than another independently synchronized data model?
- Are lifetime, mutation authority, concurrency and persistence consistent across execution modes?
- Does the added complexity produce a measurable benefit?

Use concrete mall scenarios, semantic parity, persistence/evolution and bounded AI workflows as primary evidence. Multi-generation bootstrap tests remain valuable evidence for the optional self-hosting experiment, not a release gate. Keep implementation limitations visible. Where a prototype still relies on Rust, intermediate IR, or native memory, explain the boundary and migrate only when doing so improves the target semantics or removes a genuine dependency. Do not replace a working optimization merely because it is not physically a graph.

**Compiler implementation boundary (2026-12-24):** Rust is a viable long-term implementation for the generic compiler, runtime and storage. Bina's class, property and instance semantics must share the authoritative binary network; no independent semantic model in Rust may silently override it. Replace compiler components only when a concrete capability or measurable total-cost improvement justifies the change; complete self-hosting is optional. See [decision](decision/compiler-boundary.md).

Surface syntax, mutation authority and root retention remain design decisions to validate. Resource release is the requirement, not a traditional GC. Follow the [lifetime decision](LIFETIME.md) and introduce more complex reclamation only when simpler mechanisms demonstrably fail to meet requirements.
