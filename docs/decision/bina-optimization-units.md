# Bina Optimization Units and persistent compiled artifacts / Bina 优化单元与持久化编译产物

Status: **development objectives and architectural decisions, 2026-12-25.** This document sets the target and acceptance boundaries for Bina's optimization and service architecture. It is not a current API, file format, product release, or a guarantee that these features are available in public alpha.1. Bina Optimization Unit (BOU) and `.bopt` are working names.

状态：**2026-12-25 开发目标与架构决策**。本文规定 Bina 优化与服务体系的发展方向及验收边界，不是现已发布的 API、文件格式、产品版本，也不代表公开 alpha.1 已具备这些能力。Bina Optimization Unit（BOU，优化单元）及 `.bopt` 为暂定名称。

No conflicting tracked repository use of the working names was found at this decision. The [mall index pilot](../MALL-INDEX-PILOT.md) proves a limited dynamic source/native execution path, not the full proposed system. / 记录决策时未发现已跟踪内容重名；[商城索引试验](../MALL-INDEX-PILOT.md)只证明受限动态源码与原生执行。

A bounded [BOU-1 registry pilot](../BOU-REGISTRY-PILOT.md) now implements real mall graph registration, immutable versions, scoped dependency navigation and withdrawal/restoration. It records declared source identities, not automatic artifact activation; arbitrary anchor/digest registration and full BOU-2/3 remain goals. A bounded version-linked local machine-code artifact prototype is also described there; it separates load-only and compile-enabled runtime modes without claiming portable whole-application native packaging. / 已有受限的 [BOU-1 注册表试验](../BOU-REGISTRY-PILOT.md)，真实商城图内登记、不可变版本、授权依赖导航与撤回恢复；记录声明摘要，不自动激活，任意锚点/摘要注册和完整 BOU-2/3 仍属后续目标。试验文档也记录了版本关联的本机机器码缓存，明确纯加载与允许编译模式分离，不代表可移植整包原生发布已实现。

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

**Both deployment forms preserve local optimization.** In a runtime deployment, an eligible .bopt may be loaded on demand. In a native whole-application package, an optimization may be included at build/link time or distributed as one of several independently versioned .bopt components for localized updates. Neither representation removes compatibility, exact authorization, semantic equivalence or safe fallback requirements. A .bopt represents one derived optimization, not the authoritative source network and not the whole application. These are targets, not claims that native whole-application packaging or independent artifact hot swapping is already available.

**两种发布模式都保留局部优化。** runtime 模式可按需加载合格的 .bopt；整包原生模式既可在构建/链接时编入优化，也可携带多个独立版本的 .bopt 进行局部更新。两种方式都必须满足兼容、准确授权、原逻辑语义等价与安全回退。单个 .bopt 是一个派生优化，不是权威源网络，也不是整个应用。这是研发目标，不表示整包原生发布或独立产物热替换已经可用。

**Compilation is an optional deployment capability.** Keep a load-only runtime separate from the ability to generate new machine code. A runtime deployment should be able to run checked Bina definitions and load compatible, verified artifacts without installing a compiler toolchain. A compile-enabled deployment may generate or rebuild its own verified artifacts. A closed native application may be distributed without compiler capability; any retained local optimization mechanism still needs the same version, verification and fallback contract. This is a design goal, not a claim that today's binaries implement all combinations.

**编译能力按部署选配。** 将纯加载运行与生成新机器码的能力分开。运行环境应能执行受检 Bina 定义、加载兼容且经过验证的产物，而不要求安装编译工具链；允许编译的环境才生成或重建自己的受验产物。封闭原生应用可以不带编译能力，其保留的局部优化仍必须遵守上述版本、验证与回退契约。这是设计目标，不表示现有二进制已支持全部组合。

## 3. Phased acceptance, not features by decree / 分阶段验收，不预造全套功能

| Gate | Development goal and evidence / 研发目标与验收 |
|---|---|
| BOU-1 | Minimal persistent registration, lookup and CRUD/version/withdrawal, stable identity and dependency links on the real mall optimization. Verify restart, compatible source changes, invalidation, failed update, rollback, and scope permissions. / 先实现真实商城优化单元最小登记、查询、增改撤回、稳定身份和依赖关系；验证重启、兼容变更、失效、失败更新、回滚和权限。 |
| BOU-2 | Verified derived compiled artifact cache across restart; validate exact input/manifest and dependencies; corrupted/old/missing/revoked artifact rejects and falls back/rebuilds. Measure compile activation, steady execution, updates and amortization, not just benchmark speed. / 编译产物跨重启复用；验证准确输入与 manifest、依赖；损坏/过期/缺失/撤权安全拒绝并回退或重建；量编译激活、稳态、更新成本和临界值。 |
| BOU-3 | Verified version-pinned atomic/native hot activation from a Bina-defined unit with no host rebuild; preserve normal query, transaction, rollback, concurrency, read/write authority and crash boundaries. Prove maintainable end-to-end benefit before promotion. / 无需重编宿主的受验证原生热激活，原子版本切换；守住查询、事务、回滚、并发、读写权限和崩溃边界；有可维护的端到端收益才晋升。 |

## 4. Later service and query architecture / 后续服务与查询方向

The persistent data service and application/optimization execution host should have separable lifecycles when evidence justifies it, with crash isolation and recoverable state. The binary network provides a unified Bina query/relationship semantics, while physical representations can differ by operation: transactional persistent storage and indexes (including relational or document-style access), tokenization/inverted-index search, in-memory cache, ordered queues/message streams, and log transport and replay. Each capability must declare its own consistency, durability, ordering, retention, transaction and security guarantees; an in-memory cache is not a durable database, an event queue is not an ACID transaction, and search is not necessarily the same snapshot. Do not copy every existing database wire protocol or reimplement every storage system before a demonstrated requirement.

持久数据服务与应用/优化执行宿主在证据支持时应拥有可独立的生命周期、崩溃隔离和可恢复状态。二元网络提供统一 Bina 查询与关系语义，物理组织按场景选择：事务持久化及索引（含关系型或文档式访问）、分词/倒排搜索、内存缓存、有序队列/消息流以及日志传输与重放。每种能力明确自身一致性、持久性、顺序、保留、事务及安全保证；缓存不等于持久数据库，消息队列不等于 ACID 事务，搜索不必承诺相同快照。没有真实需求前，不复制全部数据库协议，不提前重造所有存储系统。

For example, the useful characteristics of PostgreSQL-style transactional data, MongoDB-style document access, Lucene-style search, Redis-style caching, Kafka-style message streams and Flume-style log pipelines may guide what to implement and validate. These examples describe capabilities, not compatible products, cloned APIs, equivalent guarantees or a roadmap commitment to recreate each entire system. Respect applicable third-party licensing when reusing implementations.

例如，可参考 PostgreSQL 式事务数据、MongoDB 式文档访问、Lucene 式搜索、Redis 式缓存、Kafka 式消息流和 Flume 式日志管道擅长的能力，按实际需求定义和验收 Bina 的专长。这里仅说明能力方向，不承诺兼容各产品、复制 API、完全等价的保证或重造各完整系统。复用第三方实现应遵守适用许可。

**Hard capability requirement: Bina-defined specialization, not just service integration.** Independent service deployment is an implementation choice, not the objective. Transactional relational/document-style data, Lucene-style full-text search, caching, queues and log pipelines should progressively become capabilities whose definitions, operations, extensible structure and observable semantics are owned by the same Bina binary network and are actually executable. Mature storage, memory, tokenizer, indexing and messaging primitives may be reused as lower-level implementations; merely wrapping an external database or translating API calls does not fulfill this objective. Deliver each specialization only when needed, with a real application acceptance test and evidence of its characteristic behavior (e.g., transaction rollback, tokenization/inverted-index queries, cache invalidation, queue delivery or log replay), permissions, recovery and measured end-to-end improvement. An embedded invocation and a coarse-grained cross-process invocation must preserve the same user-level contract. Do not promise compatibility with every database/protocol, equivalent performance on all workloads, or identical consistency/durability guarantees across these specialized capabilities.

**能力硬要求：由 Bina 定义专长，而不是只接外部服务。** 服务是否拆分只是部署选择，不是目的。事务关系型/文档式数据、Lucene 式全文检索、缓存、队列和日志管道等，要按需逐步成为由同一个 Bina 二元网络定义、实际执行的能力；其可扩展结构、操作与可观察语义由 Bina 掌握。允许复用成熟存储、内存、分词、索引及消息等底层实现，但仅套一层外部数据库或做接口转译不算达到该目标。每种专长应从真实业务需求出发，用实际应用验收其特性（例如事务回滚、分词/倒排查询、缓存失效、队列交付、日志重放）、权限、恢复和端到端实测提效。嵌入式调用与跨进程粗粒度调用必须保持同样的用户层契约；不预先承诺全部数据库/协议兼容、所有负载都提速，也不强行让不同能力拥有相同一致性和持久性保证。

**Public naming / 对外命名：** Use one Bina name plus a descriptive capability: Bina persistence, transactions, query, cache, search, message queues, log streams, and document/relational capabilities when needed. They share Bina semantics and can be composed or deployed independently; specialization or deployment does not create a separate product brand. Internal technical type and interface names such as Store are unaffected.

统一采用 Bina 加能力描述：Bina 持久化、事务、查询、缓存、搜索、消息队列、日志流，按需增加文档、关系式等能力。共享 Bina 语义，可组合或独立部署，不因专长或部署另造品牌；Store 等内部技术类型与接口名称无需因此重构。

The first [independent local data-process pilot](../LOCAL-DATA-SERVICE-PILOT.md) exercises the same Bina query and Store through an authenticated Unix socket and a separately selected loopback-only HTTP/1.1 adapter, without exposing external networks or remote writes. / 首个独立本地数据进程试验已复用原 Bina 查询与 Store，支持本机 IPC 和仅回环地址的标准 HTTP，未开放外网或远程写入。

Remote operation should first expose bounded read-only discovery, status and queries through a standard authenticated, authorized and audited interface. Permission checks are scoped to the exact network/unit and operation; remote writes need explicit grants and normal transaction/rollback semantics. No raw process-memory access, arbitrary native executable upload or unrestricted mutation exposed as management APIs. External gRPC is a possible later interoperability adapter, not the internal semantic authority or a requirement for BOU semantics. AI Studio should visualize the same network identities, dependencies, version/activation and cost/verification evidence, not maintain a parallel model. Only add a service or protocol when a real use case and tests justify it.

远程能力先做有界的只读发现、状态与查询，使用标准、已鉴权、按权限域授权并可审计的接口。权限按准确网络/单元和操作限定；远程写入必须明确授权，并沿用正常事务和回滚机制。管理接口不得暴露任意进程内存访问、原生可执行文件上传或不受限修改。外部 gRPC 可作为后续互通适配，不是内部语义权威或 BOU 语义前提。AI Studio 可视化同一网络的身份、依赖、版本/启停和成本/验证证据，不另建一份模型。真实需求和测试证明后才加服务或协议。

**One capability contract, two deployment adapters.** When embedded in the same process, use the standard Rust library interface or a local-call adapter. When independently deployed, use the native Bina call contract defined below as the internal semantic authority. External gRPC/Protobuf, HTTP/REST or other adapters are derived only for demonstrated interoperability needs; neither universal protocol support nor day-one coverage is an obligation. Keep the Bina business logic and relationship semantics shared, rather than rewriting them for each deployment. Across the network, serialize explicitly defined values and stable identities, never process-local pointers or temporary handles. Enforce scoped authorization, bounded requests, deadlines/timeouts and explicit failure/retry semantics. A remote call is not a transparent local function call; preserve declared transaction boundaries and do not imply identical atomic guarantees across processes.

**一套能力契约，两种部署适配。** 同进程嵌入采用标准 Rust 库接口或本地调用适配；独立部署以内文所述 Bina 原生调用规范为内部语义权威；外部 gRPC/Protobuf、HTTP/REST 或其他适配仅因互通需求派生，不承诺全部兼容，也不要求第一天就支持。Bina 的业务逻辑和关系语义共享，不为不同部署重写。跨网络显式序列化约定值与稳定身份，绝不传递进程内指针或临时句柄。实行按权限域授权、请求上限、超时及明确的失败/重试语义。远程调用不是透明的本地函数调用；保留已声明的事务边界，不假装跨进程具备同进程原子保证。

### Native Bina call contract / Bina 原生内部调用规范 (development target / 开发目标)

**One semantic authority, no second interface language.** The Bina binary relationship network is the authoritative definition of a public service and its operations, stable service/method identity, parameter order/names and logical types, result/error types, version, compatibility and scoped grants. Derive interface descriptions, invocation bindings and any external schema mechanically from that definition. A client can authenticate, discover only the methods it may call, inspect a bounded typed signature, explicitly choose a compatible version and invoke it without pre-generating language-specific code. Discovery is read-only and must never expose internal graph IDs, ungranted methods, private objects, source, credentials or authorization internals. Do not make a separately maintained `.proto`, REST schema or transport-specific model a second source of truth.

**Separate contract, messages and transport.** A call message identifies the stable service and operation, an explicit compatible contract version, typed argument values/references, and receives a typed return or explicit error. Cross-boundary references use stable serialized identities, not process pointers or temporary handles. Service identity survives ordinary implementation/layout changes; public signature/version is independent of whole-file or whole-application content hash. A compatible addition preserves existing method identity and signature; changed types, required parameters, result/behavior or permissions are explicitly versioned and validated, never silently coerced. Revocation always overrides an old version. Local embedding and independent services use the same logical contract and authorization; transport failures, deadlines, cancellation, retries and transaction scope remain explicit. Authentication, authorization, request limits and audit are mandatory across a process/network boundary.

**Incremental implementation and acceptance.** First prove graph-derived interface discovery and validated version-bound dynamic invocation on a real application: old compatible calls, added capabilities, incompatible version rejection, authorization-filtered discovery, restart-stable identity and no read-side mutation. Start with safe local/message mechanisms whose behavior is verified, and readable structured encoding. Compact binary encodings, batching or compression must earn adoption by real measured cost/benefit, not by inventing a mandatory wire format up front. External gRPC/Protobuf, HTTP/REST or other adapters may be generated or dynamically described only as required for interoperability; they do not control Bina's semantic contract or require manual duplicate schemas. When independent deployment is needed, demonstrate actual failure isolation and data integrity without pretending distributed transactions are ordinary local calls. This is a development objective, not a claim that the present alpha already implements the complete native protocol, all external adapters, or production remote transport.

**唯一语义权威，不另造接口语言。** Bina 二元语义网络是公开服务、方法、稳定服务/方法身份、参数顺序与名称、逻辑类型、返回与错误类型、版本、兼容关系和权限范围的权威定义。接口描述、调用绑定及外部模式由同一份定义自动派生；客户端经过身份认证后，只发现自己有权调用的方法，读取有界类型签名，明确选择兼容版本，无需预先生成专用语言的代码。发现过程只读，绝不泄漏内部图编号、未授权方法、私有对象、源码、凭据或权限内部细节。不得把人工维护的 `.proto`、REST 模式或传输专用模型变成第二份事实来源。

**逻辑契约、调用消息、传输分层。** 调用消息表达稳定服务与方法身份、明确兼容版本、带类型的参数值或引用，收到带类型的返回或明确错误。跨边界引用序列化稳定身份，不传进程内指针或临时句柄。内部实现、存储布局变化不改变服务身份，公开签名的版本不能用整个文件或应用哈希代替。兼容新增保持原有方法身份与签名；类型、必填参数、返回/行为或权限的变化必须显式版本化并验证，不悄悄强制转换；旧版本不能绕过撤权。嵌入和独立部署共用逻辑契约及授权，传输失败、超时、取消、重试和事务范围仍显式表达。跨进程/网络必须有身份认证、授权、请求上限和审计。

**按需实现和验收。** 先在真实应用证明由网络派生接口发现、验证版本绑定动态调用：旧兼容调用不受影响，新增能力可发现，不兼容版本拒绝，按权限过滤发现，重启身份一致、读端不改图。先复用经过验证的可靠本机调用/消息机制和可读结构化编码；紧凑二进制编码、批处理或压缩凭实测收益推进，不预先规定必须自造某种编码。外部 gRPC/Protobuf、HTTP/REST 等仅在互通需要时派生或动态适配，不主导 Bina 的权威契约，不要求人工重复写模式。独立部署需验证真实故障隔离与数据完整性，不能假装分布式事务等同本地调用。这是开发目标，不是宣称当前 alpha 已完成原生协议、全部外部适配或生产远程传输。

Implementation evidence is tracked in the [native call graph pilot](../NATIVE-CALL-PILOT.md), including a local CAS-managed same-Store publication subset, explicitly separate from the complete development target. / 首个网络接口和同一Store本机CAS发布子集试验证据另见[原生调用试验](../NATIVE-CALL-PILOT.md)，不等于全部开发目标已经完成。

For the root transaction, child-method participation and failure semantics, see [Bina transaction boundaries](bina-transaction-boundaries.md); independent services do not acquire atomicity by sharing a propagation identifier. / 根事务、子方法参与和失败边界详见[Bina事务边界](bina-transaction-boundaries.md)，独立服务不能靠传播编号获得原子性。

## 5. Demand-driven deployment: three hard decision gates / 按需部署拆分：三条硬判据

**Default: a modular single process or embedded engine.** Separate source modules and semantic ownership first; a module interface is not automatically a network service. Preserve the same Bina relationship/query semantics whichever deployment is chosen. Evaluate the proposed boundary against these three gates:

1. **Independent survival and authority.** If a module must remain available while its caller crashes, recover/restart independently, or isolate permissions/data from another component, it must occupy a distinct process/failure domain adequate for that requirement. Separate application and database processes isolate application-process crashes; they do not by themselves guarantee high availability against machine, disk or network failure. Define storage recovery, backup/restore and, if required, failover targets separately and prove them by tests.
2. **Measured isolation or scaling benefit.** Otherwise, split for resource interference or independent scaling only when actual business SLOs and controlled measurements (latency distribution, memory/CPU, throughput, fault injection) establish the problem and show the proposed separation addresses it. Include end-to-end serialization/IPC/network, scheduling, operational and recovery costs in the comparison. Adopt only when the total cost remains within the workload's stated budget and the improvement matters. No universal global latency, traffic or memory cutoff.
3. **Atomicity boundary.** Operations whose correctness requires one atomic transaction default to the same transaction/failure domain; do not split them just to obtain independent services. An independently deployed service can expose a coarse-grained atomic operation within its own storage transaction. Cross-domain transactions require an explicit separately justified protocol, failure/retry/idempotency and reconciliation semantics; do not silently replace atomicity with eventual consistency. If these gates conflict, keep the atomic operation in the independently surviving authority and move its callers outside, not its individual writes.

**默认采用模块化单进程或嵌入式引擎。** 先划分源码模块和语义职责，模块接口不等于网络服务。无论部署方式怎样，都维持同一套 Bina 关系和查询语义。是否真正拆分，需要通过三条硬判据：

1. **独立生存与权限隔离。** 某模块必须在调用者崩溃后继续服务、必须独立恢复/重启，或必须与其他组件隔离权限及数据，就应拆到足以满足该要求的独立进程/故障域。应用进程与数据库进程分离可以隔离应用崩溃，但不自动实现机器、磁盘或网络故障下的高可用（HA）。按需求另定存储恢复、备份恢复及故障切换目标，并实际验证。
2. **实际资源或扩缩容收益。** 除上述独立生存要求外，仅当真实业务 SLO、延迟分布、内存/CPU、吞吐和故障注入等对照证明存在资源干扰或独立扩缩容问题，而且拆分确实解决问题时才拆。把序列化、IPC/网络、调度、运维与恢复等端到端额外成本一并计算；收益有业务意义、总成本符合该工作负载的预算才采用。不设全局统一的毫秒、流量、内存阈值。
3. **原子事务边界。** 必须在同一笔原子事务中完成的操作，默认留在同一事务/故障域，不能为了“微服务化”任意拆成分布式事务。独立部署的服务可以在自身存储事务内提供粗粒度原子操作。确实需要跨域事务时，应另行证明必要性，明确提交协议、故障/重试/幂等和对账语义，不把原本的原子性悄悄变成最终一致性。如果判据有冲突，把原子操作完整留在独立生存的权威服务中，拆调用者，不拆它的单次写入。

### Mall example and acceptance / 商城例子与验收

- A small single-user mall can embed the Bina engine with separate source modules. If other clients must keep accessing inventories and orders after the storefront process dies, deploy the data authority independently. Keep inventory decrement and order creation inside one coarse-grained atomic reserve transaction even when the storefront calls it remotely.
- 小型自用商城可嵌入 Bina 引擎、源码按模块组织。如果前台应用崩溃后其他客户端仍必须查库存/订单，则数据权威应独立部署。即使前台远程调用，扣库存与创建订单仍留在同一笔粗粒度 reserve 原子事务中。
- **Acceptance:** compare embedded and proposed layouts under the same representative workload, capacity and failure conditions. Kill the storefront during requests and confirm an independently authorized client can still read committed data; restart both components according to the promised recovery targets; inject a failure between reservation steps and prove no partial order or double sale. Exercise concurrent demand and independent restart, and verify that end-to-end p95/p99 latency, throughput, resource interference, bounded cross-process call count/bytes, and operational cost fit the business-defined SLO and IPC budget. If splitting doesn't give the required isolation or cannot fit the budget, retain/revise the simpler layout. Separately test data recovery/failover where HA is required.
- **验收：** 同一代表性业务负载、资源容量与故障条件下，对照嵌入式与拟拆分方案。请求执行中杀死前台，确认另一个有权限的客户端仍可读取已提交数据；按承诺的恢复目标重启各组件；在预订流程中间注入失败，证明没有半张订单或重复扣售；并发请求与独立恢复实测，同时检查端到端 p95/p99 延迟、吞吐、资源干扰、跨进程调用次数/字节数及运维成本，满足业务明确的 SLO 和跨进程预算。不能达到要求或成本过高就保留/调整简单布局；如果要求 HA，另做数据恢复和故障切换验证。

Use coarse-grained capability calls across deployment boundaries, not one network request per node or array cell. Only introduce service discovery, centralized configuration, circuit breakers, retry/backoff and other distributed-operation mechanisms when components are independently deployed and an actual operational need requires them. Retries on writes must preserve authorization, idempotency and transaction semantics. No parallel data model or protocol expansion merely because source modules are modular.

跨部署边界采用粗粒度能力调用，而不是每个节点或数组元素都发网络请求。只有实际独立部署且运维需求存在时，才引入服务发现、配置中心、熔断、退避重试等分布式机制。写入重试必须守住权限、幂等和事务语义。不能因为源码已经模块化，就额外造一套数据模型或网络协议。
