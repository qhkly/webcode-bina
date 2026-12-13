# Bina roadmap / 路线图

Milestones are goals, not delivery dates. Features become supported only after reproducible acceptance tests.

| Milestone | Scope | Acceptance |
|---|---|---|
| 0.1 alpha | Typed graph, lexical variables, CLI, interpreter, native build | Persist graph, remove source, compile and execute; negative type/scope/overflow tests. Current limited preview. |
| 0.2 | Functions, arguments, closure captures, classes, properties, collections, control flow, modules, errors | Explicit identities and scopes; interpreter/native parity; test suite and documented semantics. |
| 0.3 | Standard library, versioned packages, HTTP, FFI, file and network capabilities | Typed interfaces, dependency locks, deny-by-default effects, explicit native trust boundary, local service tests. |
| 0.4 | MCP, LSP, AI Studio integration | Search/inspect/propose/check through MCP, approval gates, graph visualizer, editor completion, diagnostics, run/build in real IDE. |
| 0.5 | Incremental checks, cache, native and WASM builds, multi-platform packaging | Measured benchmarks against Node/Rust, dependency invalidation, reproducible installation and builds. |
| 1.0 | Stable specification, complete language and self-hosted compiler | Independent bootstrap stage comparison, security and compatibility gates, published specification, documentation, release artifacts. |

Open language and tooling; separate closed-source AI Studio. No proprietary account required for the open CLI. Roadmap is open to discussion. The current alpha is not a complete general-purpose language.

## Bootstrap implementation strategy

See [progressive self-hosting](docs/BOOTSTRAP.md). Rust hosts the first compiler; replace independently testable components with Bina gradually, rather than requiring self-hosting from day one.

## Human and AI co-development

See [product plan and acceptance gates](docs/PRODUCT-PLAN.md). Deliver an early read-only graph inspection and IDE/MCP vertical slice rather than postponing AI-facing capabilities until the full language is complete.

## First usable release — mall acceptance

[Order-to-mall acceptance](docs/MALL-ACCEPTANCE.md) is the primary application-driven development target. Full self-hosting follows the first usable release, not before.

## Open architecture and MCP

See [architecture and release boundaries](docs/ARCHITECTURE.md) and [local MCP preview](docs/MCP.md). The graph is authoritative; runtime and compiler are independent consumers.
