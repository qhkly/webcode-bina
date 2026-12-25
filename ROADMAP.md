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
| 1.0 | Stable specification, usable mall-backed language and parallel compiler bootstrap work | Mall acceptance, security and compatibility gates, published specification, documentation and release artifacts. Compare independent bootstrap stages in parallel. |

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
| P6 | Progressive Bina compiler self-hosting alongside P1–P5. Use each verified compiler stage on the storefront. |

[Full design and acceptance criteria](docs/PERSISTENCE.md). These are planned capabilities, not claims about the current alpha.
## Planned capability architecture / 能力体系研发目标

The [bilingual architecture decision](docs/decision/bina-optimization-units.md) defines the next development and acceptance gates. These are plans; no implementation beyond the existing public preview is claimed here.

[中英文架构决策](docs/decision/bina-optimization-units.md)规定后续开发及验收边界。以下均为研发目标，不代表当前公开预览新增了相应能力。

- BOU-1: register, query, revise and withdraw durable optimization identities; BOU-2: verify version-linked `.bopt` artifacts across restart with safe fallback; BOU-3: verified, atomic activation of Bina-defined optimizations, measured end-to-end value. / 优化单元登记、查询、修订、撤回；编译产物跨重启验证及安全回退；Bina 定义的优化原子激活与实际收益验收。
- Native Bina-defined transactional relational/document-style data, indexes, full-text search, caches, queues, and log transport/replay. Build for confirmed needs, and validate the distinct consistency, durability, ordering, permissions and recovery contracts. / 按真实需求逐步支持由 Bina 定义的事务关系型/文档式数据、索引、全文搜索、缓存、队列、日志传输与重放；分别验收一致性、持久性、顺序、权限和恢复。
- Prefer modular embedding unless independence, isolation or measured scaling benefit justifies process separation; preserve the atomic transaction boundary and measure the deployment cost. / 默认模块化嵌入，仅独立生存、隔离或实测扩缩容收益等理由才拆进程，保留原子事务边界并计入部署成本。
- **Next service gate:** network-defined typed service/method identity and version, permission-filtered read-only discovery, validated compatible dynamic calls, explicit failures, authorization, restart and fault tests. Keep one semantic authority; external gRPC/Protobuf/REST are optional derived adapters, not the internal protocol. / **服务下一关：** 网络定义的服务、方法、类型、版本和权限发现；授权过滤、版本绑定动态调用、不兼容拒绝及失败/重启测试。只保留一个语义权威，外部 gRPC/Protobuf/REST 按需派生，不作内部协议前提。
- Both runtime and future native whole-application packaging retain local optimization; load-only execution and compile-enabled deployment are separable targets. / runtime 与未来整包原生发布都保留局部优化；纯加载执行与允许编译的部署可独立选择。

## Bootstrap implementation strategy

See [progressive self-hosting](docs/BOOTSTRAP.md). Rust hosts the first compiler; replace independently testable components with Bina gradually, rather than requiring self-hosting from day one.

## Human and AI co-development

See [product plan and acceptance gates](docs/PRODUCT-PLAN.md). Deliver an early read-only graph inspection and IDE/MCP vertical slice rather than postponing AI-facing capabilities until the full language is complete.

## First usable release — mall acceptance

[Order-to-mall acceptance](docs/MALL-ACCEPTANCE.md) is the primary application-driven development target. In parallel, implement compiler passes in Bina and use the storefront as a regression case. Track where Rust is still required.

## Open architecture and MCP

See [architecture and release boundaries](docs/ARCHITECTURE.md) and [local MCP preview](docs/MCP.md). The graph is authoritative; runtime and compiler are independent consumers.

## Reference semantics and lifetime

The [first executable slice](docs/REFERENCES.md) tests shared node references, explicit mutation authority, atomic slot updates and bounded reclamation on persistent order data. Graph-derived field contracts, semantic lookup and hosted typed persistent construction now have executable coverage. Next: predictable temporary lifetimes, first-class typed references, and native/interpreted parity, following the [lifetime decision](docs/LIFETIME.md). A general GC is not a milestone requirement.
