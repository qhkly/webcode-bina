# Bina engineering guidance

Read and apply the [Bina North Star](docs/NORTH-STAR.md) ([中文](docs/NORTH-STAR.zh-CN.md)) before making language, storage, runtime, compiler or tooling design decisions. Keep the authoritative node/link semantics simple and stable, expose bounded semantic operations for agents, and preserve deterministic checks, transactional integrity and observable equivalence across execution modes.

Use [the roadmap](ROADMAP.md), [design rationale](docs/DESIGN.md), [bootstrap evidence](docs/BOOTSTRAP.md) and [mall acceptance](docs/MALL-ACCEPTANCE.md) for current priorities and evidence. Distinguish implemented behavior from future design targets. Validate changes against real scenarios and existing regression tests. Avoid unnecessary duplicate representations or migrations that provide no correctness or measurable engineering benefit.

## Compiler implementation boundary (2026-12-24)

Rust is a supported long-term host, not a dependency to eliminate for its own sake. Protect the unified object/class/property semantics and authoritative graph; compiler implementation language is independent of that model. Prefer the existing tested implementation. Preserve useful Bina compiler components and regressions, but pursue further self-hosting only for demonstrated language capability, simplicity, maintainability or end-to-end cost benefits. Rust-free rebuilding is an optional research gate, not a release blocker. Follow [the compiler boundary decision](docs/decision/compiler-boundary.md).

## Required implementation gate

Apply **simple, correct, easy to use, economical** to each engineering decision. Reuse sufficient existing mechanisms; preserve correctness as a hard constraint; prefer bounded intent-level operations; compare end-to-end AI and runtime costs. For nontrivial changes, record the problem, simpler alternative, rationale, tests and limitations in the relevant implementation document. Use existing decisions for routine fixes.

Follow [lifetime policy](docs/LIFETIME.md): explicit lifetime release first, durable data retained by default, logical deletion separate from physical reclamation. No automatic whole-store garbage collection based on reachability or access frequency. Require a concrete unmet need and evidence before adding a more complex collector. Test retained independent knowledge, live references, failed transactions and restart safety when changing lifetime behavior.

## Planned optimization and service architecture

Follow the [bilingual development objectives](docs/decision/bina-optimization-units.md) for new work. Use real workloads to justify Bina-defined specialization and optimization; preserve the authoritative relationship network, authorization, stable identities and transaction semantics. Register/version/withdraw optimization units; treat `.bopt` as a verified, discardable artifact, not business state. Keep load-only deployment independent of optional compilation. Default to modular same-process deployment; split only for required independent survival or isolation, or a measured resource/scaling benefit, and preserve atomic transaction boundaries.

Use the native Bina internal call contract as the sole semantic authority: stable service/method identity, ordered typed signatures, return/error types, explicit versions, compatibility and grants. Discover only authorized methods and invoke verified versions dynamically. Derive external gRPC/Protobuf/REST adapters on demonstrated interoperability demand, keep transport separate, and optimize encoding only with evidence; never invent a second hand-maintained interface language. Require bounded calls, explicit failure/cancellation/retry/transaction behavior, restart/permission/failure tests and honest implementation status. Do not treat these planned capabilities as already shipped.

Follow the [demand-driven structure evolution principle](docs/NORTH-STAR.md#demand-driven-evolution-of-efficient-structures-2026-12-25): common structures built in; unusual structures on demand; one authoritative binary semantics; AI proposes and deterministic checks verify. Prefer a small safe underlying storage substrate that permits Bina-defined structures without per-container host changes. Prove one mall evolution and measured benefit before expanding. Runtime loading of a new Bina-defined structure without rebuilding the host is an explicit acceptance goal; optional separate compilation must preserve behavior. Existing Rust implementations are permitted optimizations; user-defined layouts and automatic evolution are goals, not current guarantees.

Follow [the BOU and .bopt development targets](docs/decision/bina-optimization-units.md) for optimization identity, invalidation, artifact trust, atomic version switching, and later service/query boundaries. Do not present proposed capabilities as implemented; do not accept arbitrary native artifacts or add full-graph scans/whole database protocol families without a demonstrated need.

Follow the [native Bina internal call contract target](docs/decision/bina-optimization-units.md#native-bina-call-contract--bina-原生内部调用规范-development-target--开发目标): the network is authoritative for stable service/method identity, typed signatures, versions and scoped authorization; discover and invoke verified versions dynamically, derive any external `.proto`/REST schema, keep transport separate, and optimize encoding only with evidence. Do not invent a second hand-maintained interface language or claim future goals are implemented.

## First-contact agent guide

For writing Bina source, start with [the executable agent quickstart](docs/AGENT-QUICKSTART.md) and [the versioned teaching profile](docs/agent-profile.json). Do not infer unimplemented syntax or production capabilities. Run `node tools/agent-check.mjs` after building the documented CLI and three hosted examples; use `node --test tools/tests/agent-check.test.mjs` to verify the portable cold-start harness. These are public tasks under MITNC-1.0, not evidence of model training or out-of-sample generalization.
