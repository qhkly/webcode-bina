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

## Planned capability architecture / 能力体系研发目标

The [bilingual architecture decision](docs/decision/bina-optimization-units.md) defines the next development and acceptance gates. These are plans; no implementation beyond the existing public preview is claimed here.

[中英文架构决策](docs/decision/bina-optimization-units.md)规定后续开发及验收边界。以下均为研发目标，不代表当前公开预览新增了相应能力。

- BOU-1: register, query, revise and withdraw durable optimization identities; BOU-2: verify version-linked `.bopt` artifacts across restart with safe fallback; BOU-3: verified, atomic activation of Bina-defined optimizations, measured end-to-end value. / 优化单元登记、查询、修订、撤回；编译产物跨重启验证及安全回退；Bina 定义的优化原子激活与实际收益验收。
- Native Bina-defined transactional relational/document-style data, indexes, full-text search, caches, queues, and log transport/replay. Build for confirmed needs, and validate the distinct consistency, durability, ordering, permissions and recovery contracts. / 按真实需求逐步支持由 Bina 定义的事务关系型/文档式数据、索引、全文搜索、缓存、队列、日志传输与重放；分别验收一致性、持久性、顺序、权限和恢复。
- Prefer modular embedding unless independence, isolation or measured scaling benefit justifies process separation; preserve the atomic transaction boundary and measure the deployment cost. / 默认模块化嵌入，仅独立生存、隔离或实测扩缩容收益等理由才拆进程，保留原子事务边界并计入部署成本。
- **Next service gate:** network-defined typed service/method identity and version, permission-filtered read-only discovery, validated compatible dynamic calls, explicit failures, authorization, restart and fault tests. Keep one semantic authority; external gRPC/Protobuf/REST are optional derived adapters, not the internal protocol. / **服务下一关：** 网络定义的服务、方法、类型、版本和权限发现；授权过滤、版本绑定动态调用、不兼容拒绝及失败/重启测试。只保留一个语义权威，外部 gRPC/Protobuf/REST 按需派生，不作内部协议前提。
- Both runtime and future native whole-application packaging retain local optimization; load-only execution and compile-enabled deployment are separable targets. / runtime 与未来整包原生发布都保留局部优化；纯加载执行与允许编译的部署可独立选择。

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
