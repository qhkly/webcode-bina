# Bina engineering guidance

Read and apply the [Bina North Star](docs/NORTH-STAR.md) ([中文](docs/NORTH-STAR.zh-CN.md)) before making language, storage, runtime, compiler or tooling design decisions. Keep the authoritative node/link semantics simple and stable, expose bounded semantic operations for agents, and preserve deterministic checks, transactional integrity and observable equivalence across execution modes.

Use [the roadmap](ROADMAP.md), [design rationale](docs/DESIGN.md), [bootstrap evidence](docs/BOOTSTRAP.md) and [mall acceptance](docs/MALL-ACCEPTANCE.md) for current priorities and evidence. Distinguish implemented behavior from future design targets. Validate changes against real scenarios and existing regression tests. Avoid unnecessary duplicate representations or migrations that provide no correctness or measurable engineering benefit.
