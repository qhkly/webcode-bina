# Bina roadmap / 路线图

Design gate: [Bina North Star](docs/NORTH-STAR.md) · [中文](docs/NORTH-STAR.zh-CN.md). Apply this direction to every milestone.

Milestones are goals, not delivery dates. Features become supported only after reproducible acceptance tests.

| Milestone | Scope | Acceptance |
|---|---|---|
| 0.1 alpha | Typed graph, lexical variables, CLI, interpreter, native build | Persist graph, remove source, compile and execute; negative type/scope/overflow tests. Current limited preview. |
| 0.2 | Functions, arguments, closure captures, classes, properties, collections, control flow, modules, errors | Explicit identities and scopes; interpreter/native parity; test suite and documented semantics. |
| 0.3 | Standard library, versioned packages, HTTP, FFI, file and network capabilities | Typed interfaces, dependency locks, deny-by-default effects, explicit native trust boundary, local service tests. |
| 0.4 | MCP, LSP, AI Studio integration | Search/inspect/propose/check through MCP, approval gates, graph visualizer, editor completion, diagnostics, run/build in real IDE. |
| 0.5 | Incremental checks, cache, native and WASM builds, multi-platform packaging | Measured benchmarks against Node/Rust, dependency invalidation, reproducible installation and builds. |
| 1.0 | Stable specification and usable mall-backed language | Mall acceptance, interpreter/native parity, security, compatibility, published specification, documentation and release artifacts. Full self-hosting is not a release condition. |

Open language and tooling; separate closed-source AI Studio. No proprietary account required for the open CLI. Roadmap is open to discussion. The current alpha is not a complete general-purpose language.


## Native persistence and software evolution / 原生持久化与软件演化

**Bina is the language and the native persistence platform.** No mandatory traditional ORM or separately maintained relational schema; one binary representation for types, properties, instances, relationships and logic. The same engine supports embedded persistence and a planned standalone Docker service.

| Gate | Target and acceptance |
|---|---|
| P1 | Typed persistent objects, stable graph identity, direct property access; no opaque object serialization. |
| P2 | Compatible property additions, defaults, versioned incompatible migrations, validation and rollback on existing data. |
| P3 | Indexed queries, atomic inventory reservation, concurrent updates, idempotency, crash recovery, backup/restore. |
| P4 | Order-to-mall demo, composed project networks, simulated payments, storefront and administration. |
| P5 | Runtime-loaded graph and standalone native deployment, each with native application-data persistence; Docker service and benchmark verification. |
| P6 (optional) | Evaluate Bina compiler components against the supported Rust-hosted toolchain; adopt only when they deliver concrete capability or measured engineering benefits. Preserve existing regressions. |

[Full design and acceptance criteria](docs/PERSISTENCE.md). These are planned capabilities, not claims about the current alpha.
## Optimization units and artifacts / 优化单元与编译产物

Next design gates: BOU-1 stable network identity/CRUD/dependencies; BOU-2 verified compiled artifact cache across restart; BOU-3 atomic, checked, version-pinned activation without rebuilding the host. The later separate data/host service and authenticated read-only remote interface are demand-driven, not a current feature. See [bilingual decision and acceptance gates](docs/decision/bina-optimization-units.md). / 近期先登记查询增改撤回、跨重启产物验证和失效测试；后续热加载及数据/宿主服务独立生命周期按需推进。 Deployment follows the [three decision gates](docs/decision/bina-optimization-units.md#5-demand-driven-deployment-three-hard-decision-gates--按需部署拆分三条硬判据), with modular embedded execution as the default. / 默认模块化嵌入，依据独立生存、实测资源收益、原子事务三项硬判据决定服务拆分。 Use one public Bina name with capability descriptions, not separate storage/search/cache/queue/log products. / 对外统一 Bina + 能力描述，不为持久化、搜索、缓存、队列、日志流另造品牌。

Independent service next gate (planned): [native Bina internal call contract](docs/decision/bina-optimization-units.md#native-bina-call-contract--bina-原生内部调用规范-development-target--开发目标), with network-authoritative stable service/method identities, typed signatures and authorized dynamic discovery, compatible version-pinned invocations across processes, and actual restart/failure tests. Derive external adapters only on demand; no duplicate hand-maintained interface schema or premature encoding optimization. / 独立服务下一开发关口：Bina 原生内部调用规范，网络权威定义签名、身份、版本与权限，动态发现、版本绑定调用和真实恢复测试；外部适配按需派生，不另造第二事实来源。

## Compiler implementation strategy

See [compiler boundary decision](docs/decision/compiler-boundary.md) and [historical bootstrap evidence](docs/BOOTSTRAP.md). Rust is a supported long-term implementation for the compiler and runtime. Preserve existing tested Bina components and select future migrations by demonstrated utility, not by a requirement to eliminate Rust.

## Human and AI co-development

See [product plan and acceptance gates](docs/PRODUCT-PLAN.md). Deliver an early read-only graph inspection and IDE/MCP vertical slice rather than postponing AI-facing capabilities until the full language is complete.

## First usable release — mall acceptance

[Order-to-mall acceptance](docs/MALL-ACCEPTANCE.md) is the primary application-driven development target. Prioritize the language and native-persistence capabilities needed by the storefront. Use it to compare independently implemented compiler paths where worthwhile; track implementation boundaries without requiring Rust elimination.

## Open architecture and MCP

See [architecture and release boundaries](docs/ARCHITECTURE.md) and [local MCP preview](docs/MCP.md). The graph is authoritative; runtime and compiler are independent consumers.

## Event and memory engineering

Follow the [event-oriented memory plan](docs/MEMORY-PLAN.md) for capacity, event-local lifetimes, demand-loaded graphs and persistence; verify these on the supported compiler/runtime.

## Reference semantics and lifetime

The [first executable slice](docs/REFERENCES.md) tests shared node references, explicit mutation authority, atomic slot updates and bounded reclamation on persistent order data. Graph-derived field contracts, semantic lookup and hosted typed persistent construction now have executable coverage. Next: predictable temporary lifetimes, first-class typed references, and native/interpreted parity, following the [lifetime decision](docs/LIFETIME.md). A general GC is not a milestone requirement.
