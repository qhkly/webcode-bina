# Native persistence and evolvable programs / 原生持久化与软件演化

## Vision

Bina is both a graph-native programming language and a natively persistent data platform. A separate database product or traditional object-relational mapping (ORM) layer is not required for its core programming model. Classes, properties, instances, relationships and program rules share one binary graph representation (Node + unlabeled directed Link). The language declares types and invariants once; the storage engine preserves those identities and relationships directly.

Bina 的目标是成为一门自带数据库能力的编程语言，而不是另外创造一套需要映射的数据库。类、属性、实例、关系和业务逻辑采用同一二元表达，类型及约束只定义一次。修改类与属性时，程序和持久化数据可在兼容性检查、显式迁移与事务保护下共同演化，不要求维护独立的 ORM 映射和关系表结构。

## Architecture and distribution / 架构与发布

- One versioned binary kernel; project networks remain independently persisted and loaded on demand. Shared knowledge and dependencies use explicit identities, revisions, permissions and composition. One representation does not mean one giant database.
- Native object persistence: stable identities, typed property access, optional/default values, explicit incompatible changes, versioned migrations, atomic writes, rollback and constraints. Existing records must not be silently corrupted.
- Storage reliability: indexing, query planning, concurrency control, durable transactions, crash recovery, backup/restore and reproducible performance benchmarks. Performance is a measurable goal, not a current claim.
- Two execution modes: distribute a checked program graph for runtime loading and authorized evolution (like Node.js), or compile a native executable without requiring the original program graph. Both modes retain native application-data persistence. Program revisions and live business state have separate write permissions and lifecycles.
- Embedded storage first; the same engine may also run as a standalone Docker database service with a versioned network API, authentication and transaction semantics. This is another deployment mode of Bina, not a separate database implementation.
- Open language specification, storage kernel, runtime, compiler, SDK, MCP, CLI, persistence/service protocol and baseline developer interfaces. AI Studio remains a separate proprietary IDE and may provide advanced visualization, orchestration and intelligent graph composition.

## Acceptance / 验收标准

1. Build a real order demo with typed classes/properties, order identity and instances persisted directly as graph data, not opaque serialized objects.
2. Add an optional property to a populated order graph, preserve existing identities and values, apply explicit incompatible migrations only after validation, test rollback and restart.
3. Reserve inventory atomically, test concurrent orders, duplicate requests, failed payment and crash recovery.
4. Compose product, inventory, user, order, simulated payment/refund and logistics networks into a working local mall with storefront and admin UI.
5. Verify both graph and native release modes against the same persistent data semantics, then validate the Docker service, access controls, backup/restore and measured throughput.
6. Use the same persistent order data to verify any supported compiler path against the language and storage semantics. Retain self-hosting experiments only as optional evidence; Rust elimination is not a persistence or release requirement.

These are end-to-end roadmap objectives. In addition to checked persistent program graphs, the development checkout now demonstrates bounded native object persistence, explicit class-derived collection scope, typed cross-object relationships and atomic updates in the [order-system examples](../examples/order-system/README.md). General schema evolution, indexed queries, Docker service, production concurrency and complete mall remain undelivered.

## Reference and lifetime implementation

See [the first executable reference/lifetime slice](REFERENCES.md) for the tested scoped reference operations, transactional updates, conservative cycle reclamation and restart verification. The first-class typed/native reference path remains a roadmap item.

Lifetime and retention follow the [engineering decision](LIFETIME.md): durable data remains by default; temporary resources use predictable lifetimes first; logical deletion is distinct from safe physical reclamation.

### Recovery validation

WAL recovery validates each complete, checksummed change set against the
current graph before applying any operation. An empty or semantically invalid
record terminates the recoverable prefix just like a damaged record; the
remaining tail is truncated. A failure to apply an already validated change
is instead a recovery error, not a successful partial recovery.
The regression test injects valid-checksum invalid transactions and verifies
the exact checkpoint (including allocator, symbols and revision), truncation
and subsequent append/reopen. This is record-level recovery validation,
not a guarantee of atomic multi-file snapshot publication.

## Bina 本身即查询语言

Bina 的对象、属性、类和关系与持久化使用同一图模型。数据库查询不要求
另写 SQL，也不要求将对象转换成关系表；应优先发展语言自身的对象构造、
按属性定位、关联遍历、筛选、排序、聚合及原子事务。SQL 仅是未来外部
关系数据库对接的可选兼容机制，并非 Bina 的核心语义。

当前实验已验证：在受限的集合与类授权下，运行时从图中的类声明和集合
成员直接派生字段和对象访问；按属性找到唯一对象、修改后持久化、重启
恢复同一身份，错误时完整回滚。见 [参考语义](REFERENCES.md)。
多结果与组合查询、索引、语言级集合语法、类结构演化和商城真实集成尚待
验证，不视为已完成的生产级数据库。

订单样板现已可独立运行：`examples/order-system/README.md`。Bina 代码直接创建订单、计数、逐个选择对象并批量修改状态；整个修改只产生一次提交。多次独立进程重开同一磁盘目录，不需要 SQL、数据库表或业务对象到表的映射。当前是有界集合的本地模拟，索引、通用关系查询与并发事务仍需研发。

For root-operation atomicity, nested method semantics and the actual composed mall proof, see [Bina transaction boundaries](decision/bina-transaction-boundaries.md). / 根业务事务、子方法同事务及真实商城验收见[Bina事务边界](decision/bina-transaction-boundaries.md)。
