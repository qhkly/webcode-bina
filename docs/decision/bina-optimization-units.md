# Bina Optimization Units and persistent compiled artifacts / Bina 优化单元与持久化编译产物

Status: **proposed development goals, 2026-12-25**. Not a current API, file format, runtime guarantee, or product release. The name Bina Optimization Unit (BOU) and proposed suffix `.bopt` are working names; no conflicting tracked repository use was found at this decision. The actual [mall pilot](../MALL-INDEX-PILOT.md) verifies a narrow dynamic source and native-hot execution path, not this full design.

状态：**2026-12-25 研发目标**，不是现已实现的 API、文件格式、运行时保证或发布承诺。Bina Optimization Unit（BOU，优化单元）和 `.bopt` 是暂定名称；记录决策时未在仓库已跟踪内容中发现重名。[商城试验](../MALL-INDEX-PILOT.md) 仅证明受限的动态源码与原生热点执行，不能算以下设计已完成。

## 1. One semantic source, independently evolving optimizations / 一个语义来源，独立演进的优化

- **BOU is an identifiable object in the authoritative binary network**, not a second representation of business truth. It relates stable identity, kind, scope, immutable definition version, source/IR and dependency identities, applicable capability/security contract, validation evidence, measured cost, lifecycle state and derived artifact references. A logical optimization may have several candidate implementations; the original relationship semantics remain authoritative. No Rust container type becomes the only way to express an optimization.
- BOU 是权威二元网络里有稳定身份的对象，不是另一份业务事实。它关联类型、作用范围、不可变定义版本、源码/IR 与依赖身份、适用权限与安全约束、验证证据、实测成本、生命周期状态和派生产物。一个优化可以有多种候选实现；原始关系语义仍唯一权威，不把 Rust 容器类型变成定义新优化的唯一办法。
- Register/create, query/read, revise and withdraw/deactivate through bounded graph operations; do not overwrite active definitions in place. A validated new version becomes active atomically; keep the original semantics or last verified compatible version as fallback. Distinguish logical withdrawal from artifact reclaim, and preserve required references/audit history in accordance with the lifetime policy.
- 支持有界的登记/增加、查询、更新、撤回/停用（CRUD）。不直接覆盖正在执行的定义；新版本验证后原子切换，保留原语义或最近兼容的已验证版本作为回退。逻辑撤回与产物物理回收分离，按生命周期策略保留引用与必要审计历史。
- Use stable identity links and bounded incremental reverse-dependency queries to find affected units. Collect bounded per-unit hot/cold frequency, read/write mix, build/activation/update cost and measured savings. Do not repeatedly scan the whole graph or delete independent knowledge merely for low activity. AI may propose a new structure or promotion; deterministic checks and real cost evidence decide whether activation is allowed. No speculative optimization without a real use case.
- 用稳定身份关联和有界、增量的反向依赖查询定位受影响单元；按单元记录有界的冷热频次、读写比例、构建/激活/更新成本和实测节省。不要反复扫描整张网络，也不要因低活跃度删除独立知识。AI 可以提出结构或优化，确定性校验和真实成本证据决定能否启用；没有真实需求不预先造复杂结构。

## 2. Proposed disposable compiled package: .bopt / 暂定可丢弃编译产物包

A `.bopt` is a derived, persistable optimization artifact, **not authoritative data**. It can be discarded, regenerated from the verified Bina definition, or replaced by another target artifact without changing the original network. Different physical layouts and compiled forms implement the same observable contract.

`.bopt` 是可持久化但可丢弃的派生优化产物，**不是权威数据**。可从已验证的 Bina 定义重建，也可替换成另一目标平台的产物，不改变原网络。不同物理布局和编译形态实现同一可观察语义。

Proposed manifest before any format is standardized:

- Stable BOU/definition-version IDs, canonical graph and checked IR content hashes; exact source/dependency identities, versions and hashes, compatible scope/schema/layout contract.
- Compiler/backend build identity, toolchain and target architecture/OS, ABI and security-policy identity, expected capability boundary, verification evidence and artifact payload digest. Hashes establish identity/integrity, not trust by themselves; loading requires trusted build provenance and policy.
- Explicit artifact kind, size/bounds and format version. Unknown version/kind fails closed; an arbitrary external executable or unverified native image is never accepted as an optimization.
- 加入稳定 BOU/定义版本 ID、规范化网络与 checked IR 内容 hash、准确源码/依赖身份、版本、hash，以及兼容的范围、schema 和布局契约。
- 记录编译器/后端构建身份、工具链、目标架构/操作系统、ABI、安全策略身份、权限边界、验证证据及产物校验值。hash 只证明身份和完整性，不能单独证明可信；加载依赖可信生成来源和策略。
- 明确产物类型、大小/资源边界、格式版本。未知版本/类型必须拒绝；绝不把外部任意可执行文件或未验证的机器码当作优化产物。

On load or restart, verify manifest and payload against the exact active definition, dependencies, authorization, target and compiler/runtime ABI. Missing, corrupt, stale, incompatible or revoked artifacts must fall back safely and may be rebuilt. A build must not change the active version before validation succeeds. Publish a complete artifact atomically; activation/replacement has explicit version boundaries and in-flight calls finish on their pinned versions or fail safely. No Rust host rebuild for each new Bina-defined structure. Keep execution isolation and bounded, checked memory/host calls; in-process native loading is a future reviewed safety boundary, not permission to execute arbitrary machine code.

加载/重启时按准确生效的定义、依赖、权限、目标及编译器/运行时 ABI 验证 manifest 和产物。缺失、损坏、过期、不兼容或权限撤销时安全回退，必要时重编。构建不能在验证通过前改变生效版本；完整产物原子发布；启停/替换有清晰版本边界，执行中的调用绑定旧版本完成或安全失败。不为每种新 Bina 结构重编 Rust 宿主。保留执行隔离和有界、受检的内存/宿主调用；进程内原生加载是后续需审查的安全边界，不意味着允许任意机器码。

## 3. Phased acceptance, not features by decree / 分阶段验收，不预造全套功能

| Gate | Development goal and evidence / 研发目标与验收 |
|---|---|
| BOU-1 | Minimal persistent registration, lookup and CRUD/version/withdrawal, stable identity and dependency links on the real mall optimization. Verify restart, compatible source changes, invalidation, failed update, rollback, and scope permissions. / 先实现真实商城优化单元最小登记、查询、增改撤回、稳定身份和依赖关系；验证重启、兼容变更、失效、失败更新、回滚和权限。 |
| BOU-2 | Verified derived compiled artifact cache across restart; validate exact input/manifest and dependencies; corrupted/old/missing/revoked artifact rejects and falls back/rebuilds. Measure compile activation, steady execution, updates and amortization, not just benchmark speed. / 编译产物跨重启复用；验证准确输入与 manifest、依赖；损坏/过期/缺失/撤权安全拒绝并回退或重建；量编译激活、稳态、更新成本和临界值。 |
| BOU-3 | Verified version-pinned atomic/native hot activation from a Bina-defined unit with no host rebuild; preserve normal query, transaction, rollback, concurrency, read/write authority and crash boundaries. Prove maintainable end-to-end benefit before promotion. / 无需重编宿主的受验证原生热激活，原子版本切换；守住查询、事务、回滚、并发、读写权限和崩溃边界；有可维护的端到端收益才晋升。 |

## 4. Later service and query architecture / 后续服务与查询方向

The persistent data service and application/optimization execution host should have separable lifecycles when evidence justifies it, with crash isolation and recoverable state. The binary network provides a unified Bina query/relationship semantics, while physical representations can differ by operation: transactional persistent storage/indexing, tokenization/inverted-index search, in-memory cache, and ordered stream/message log. Each capability must declare its own consistency, durability, ordering, retention, transaction and security guarantees; an in-memory cache is not a durable database, an event queue is not an ACID transaction, and search is not necessarily the same snapshot. Do not copy every existing database wire protocol or reimplement every storage system before a demonstrated requirement.

持久数据服务与应用/优化执行宿主在证据支持时应拥有可独立的生命周期、崩溃隔离和可恢复状态。二元网络提供统一 Bina 查询与关系语义，物理组织按场景选择：事务持久化及索引、分词/倒排搜索、内存缓存、顺序流/消息日志。每种能力明确自身一致性、持久性、顺序、保留、事务及安全保证；缓存不等于持久数据库，消息队列不等于 ACID 事务，搜索不必承诺相同快照。没有真实需求前，不复制全部数据库协议，不提前重造所有存储系统。

Remote operation should first expose bounded read-only discovery, status and queries through a standard authenticated, authorized and audited interface. Permission checks are scoped to the exact network/unit and operation; remote writes need explicit grants and normal transaction/rollback semantics. No raw process-memory access, arbitrary native executable upload or unrestricted mutation exposed as management APIs. gRPC is a possible later transport, not a requirement for BOU semantics. AI Studio should visualize the same network identities, dependencies, version/activation and cost/verification evidence, not maintain a parallel model. Only add a service or protocol when a real use case and tests justify it.

远程能力先做有界的只读发现、状态与查询，使用标准、已鉴权、按权限域授权并可审计的接口。权限按准确网络/单元和操作限定；远程写入必须明确授权，并沿用正常事务和回滚机制。管理接口不得暴露任意进程内存访问、原生可执行文件上传或不受限修改。gRPC 可作为后续传输选项，不是 BOU 语义前提。AI Studio 可视化同一网络的身份、依赖、版本/启停和成本/验证证据，不另建一份模型。真实需求和测试证明后才加服务或协议。
