# Bina engineering guidance

Read and apply the [Bina North Star](docs/NORTH-STAR.md) ([中文](docs/NORTH-STAR.zh-CN.md)) before making language, storage, runtime, compiler or tooling design decisions. Keep the authoritative node/link semantics simple and stable, expose bounded semantic operations for agents, and preserve deterministic checks, transactional integrity and observable equivalence across execution modes.

Use [the roadmap](ROADMAP.md), [design rationale](docs/DESIGN.md), [bootstrap evidence](docs/BOOTSTRAP.md) and [mall acceptance](docs/MALL-ACCEPTANCE.md) for current priorities and evidence. Distinguish implemented behavior from future design targets. Validate changes against real scenarios and existing regression tests. Avoid unnecessary duplicate representations or migrations that provide no correctness or measurable engineering benefit.

## Required implementation gate

Apply **simple, correct, easy to use, economical** to each engineering decision. Reuse sufficient existing mechanisms; preserve correctness as a hard constraint; prefer bounded intent-level operations; compare end-to-end AI and runtime costs. For nontrivial changes, record the problem, simpler alternative, rationale, tests and limitations in the relevant implementation document. Use existing decisions for routine fixes.

Follow [lifetime policy](docs/LIFETIME.md): explicit lifetime release first, durable data retained by default, logical deletion separate from physical reclamation. No automatic whole-store garbage collection based on reachability or access frequency. Require a concrete unmet need and evidence before adding a more complex collector. Test retained independent knowledge, live references, failed transactions and restart safety when changing lifetime behavior.

## Planned optimization and service architecture

Follow the [bilingual development objectives](docs/decision/bina-optimization-units.md) for new work. Use real workloads to justify Bina-defined specialization and optimization; preserve the authoritative relationship network, authorization, stable identities and transaction semantics. Register/version/withdraw optimization units; treat `.bopt` as a verified, discardable artifact, not business state. Keep load-only deployment independent of optional compilation. Default to modular same-process deployment; split only for required independent survival or isolation, or a measured resource/scaling benefit, and preserve atomic transaction boundaries.

Use the native Bina internal call contract as the sole semantic authority: stable service/method identity, ordered typed signatures, return/error types, explicit versions, compatibility and grants. Discover only authorized methods and invoke verified versions dynamically. Derive external gRPC/Protobuf/REST adapters on demonstrated interoperability demand, keep transport separate, and optimize encoding only with evidence; never invent a second hand-maintained interface language. Require bounded calls, explicit failure/cancellation/retry/transaction behavior, restart/permission/failure tests and honest implementation status. Do not treat these planned capabilities as already shipped.
