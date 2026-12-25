# BOU-1 registry pilot / BOU-1 优化单元注册表试验

**Scope:** a real mall fixture implements the first bounded registry gate from [BOU decision](decision/bina-optimization-units.md), not a complete optimization manager or activation system.

## Representation and lifecycle / 表示与生命周期

`examples/order-system/mall-bou.bapp` extends the actual resident mall declaration with Bina nominal classes, typed properties and separately granted collections. All state lives in the same authoritative binary graph and shared Store commit log as the inventory and orders. There is no parallel registry database or Rust BOU-specific storage schema.

- A declared authorization anchor `BOUKey` has a stable identity and direct reference to the registered unit. Its scoped business target `BOUScope` directly relates to an actual Product. Registration constructs a new durable BOUUnit and changes the anchor pointer in the **same atomic transaction**; it is not a pre-existing unit disguised by a flag.
- The unit holds kind, scope, state and current-version reference. Revision creates a new durable immutable BOUVersion with previous-version, unit, definition and dependency references; the current pointer updates atomically. Existing version collection is read-only even during an explicit constructor grant. Old versions remain live. Definition records reference digest identities; validation/cost metadata initially says unverified/unmeasured, never fabricated evidence.
- A dependency anchor has a direct stable reference to the BOU key, target Product and a real sample StockUnit. Reverse lookup follows those relationships and the current version rather than scanning arbitrary graph nodes. Withdrawal is a logical state transition, disables active reverse lookup and retains both unit identity and immutable history; restoration reuses exactly that unit.
- Each product's registry collections have separate read/write grants. Bina source implements all registration/revision/query/state semantics. Other scopes, wrong nominal classes, immutable versions and missing authorization fail closed. Data reads and original reserve transactions continue independently of registry state.
- Preauthorized anchors, candidate definitions/digests and dependency bindings are deliberately declared by the pilot. New unit and version records are runtime-created with independent durable NodeIds. Arbitrary new anchors/digest atoms and global dependency indexing are not implemented by this fixture. The current app API navigates dynamic identities through named stable anchors, not raw external NodeId input. Revision has an expected-current definition precondition and idempotent exact retries, not an external exact-version CAS token; exclusive graph transactions and immutable version chains remain authoritative. Per-unit prepared scopes still enumerate bounded members, particularly previous versions; there is no repeated global graph search.

中文：注册和版本是 Bina 类型、属性、二元关系中的真实持久节点；锚点直接关联商品范围和新建优化单元，版本链不可变、当前指针同事务切换。依赖锚点反向直达单元，逻辑撤回不删除业务数据或版本。商城示例的授权锚点、候选源码摘要及依赖绑定预先声明，unit 与 version 运行时新建；尚未实现任意动态新增锚点/摘要、全局依赖索引或外部精确版本 CAS。授权仍会有界准备本单元集合，不全图扫描。验证/成本初始标记未验证、未测量，不自动启用编译产物。

## Generic transaction improvement

A prevalidated typed writable property can now reference the one node durably constructed under an explicit same-invocation creation grant if its exact authoritative nominal class matches. This is generic, not a BOU or mall exception. The fresh node is not permitted through raw/untyped reference grants, a custom target policy, mismatched nominal classes, readonly properties, or a scoped temporary creation. The constructor and existing property replacement share the existing staged commit, so a later failure publishes neither. The generic typed test demonstrates acceptance for durable exact-class linkage, rejection for a temporary node; previous tests remain intact.

通用 typed refs 补齐同一事务中刚持久创建的对象引用：必须有显式创建授权、精确名义类型与既有可写属性；临时、无类型授权、自定义 target policy、错类型、只读均不放宽。构造与指针替换走同一个既有事务暂存提交，失败不发布。

## Real mall acceptance

Run:

```sh
cargo test -p binary-grammar-exp --test bou_registry --offline
cargo test -p binary-grammar-exp --test typed_reference_io --test reference_io --test mall_index --offline
```

Manual quickstart on a **fresh** directory:

```sh
bina app-session examples/order-system/mall-bou.bapp ./fresh-bou-store
# enter:
init
bou-tea-register bou-key-tea bou-index
bou-tea-revise bou-key-tea bou-def-none bou-def-stock-v1 bou-dep-tea
bou-tea-status bou-key-tea
bou-tea-reverse bou-dep-tea
stock tea
bou-tea-withdraw bou-key-tea
bou-tea-reverse bou-dep-tea
bou-tea-restore bou-key-tea
quit
```

Definition digests in the declared fixture are SHA-256 over the stock-session and reserve-session source bytes (in that order, each prefixed by its u64 little-endian byte length). The v2 source changes `key%cap` to the tested mixed hash expression in both. Integration acceptance recomputes both digests, inspects actual durable unit/version IDs/links, verifies version history on restart, changes both source files while the same app-session process remains alive, records the new definition version, and executes real stock queries/reservations on the same graph. **The registry records the definition identity; it does not automatically activate or validate the referenced source**. BOU-2/3 still must bind artifacts to exact checked source, IR and dependency/security evidence and safely choose runtime activation. A declared digest is metadata until that check is implemented.

Separate tests reject wrong scope, wrong type, writes to immutable existing versions and a late assertion failure after creation/pointer staging; checkpoint revision/node count/current pointer remain unchanged. Four competing register and revision attempts each create just one durable record (other clients either receive duplicate result or lose the existing exclusive Store lock). Withdrawal/restoration preserve real inventory/order objects and past versions.

Targeted execution: BOU registry 3/3, typed-reference 31/31, reference I/O 6/6, mall index 10/10. Full workspace regression started separately. No public release, migration of an existing incompatible declaration, native artifact cache, automatic hotspot promotion or service/API expansion is claimed.

## BOU-2 native artifact pilot / BOU-2 原生编译产物试验

This extends the registry fixture with explicit `artifact` bindings on read-only tea/cup lookup operations. The binding is a generic declaration of graph field paths (not a Rust implementation of BOU-specific fields or stock algorithms): stable anchor→unit, unit key/state/current/scope, version owner/definition/dependency, and dependency key/target. The runtime validates the selected stable business target against the operation's declared constant, the current registered state, version/owner/dependency/scope identities, and the exact declared source dependency digest. The source digest is the same length-prefixed stock/reserve pair recorded by the BOU definition. Only read-only, no-create operations with a fixed declared target and no dynamic arguments qualify in this first binding format. The binding is refreshed upon Store revision change, source bundle changes rebuild checked programs; changing unrelated operation source can reuse the same artifact if exact declared dependencies are unchanged. This is explicit dependency metadata, not automatic analysis of every possible dependency.

新增声明式 `artifact` 绑定，将只读商品查库存操作映射至稳定key、当前unit/version、定义摘要、依赖和商品范围，运行前逐项验证。字段路径由Bina声明配置，Rust不硬编码商城或BOU字段名称。只读、无创建权限且目标匹配才允许。Store版本变化时刷新绑定，源码变化使checked program失效；非依赖源码变更不必重编同一个局部产物。这是显式依赖清单，并非全自动依赖推断。

The derived cache package is `BOPT0001` containing a canonical manifest and **actual native executable machine-code bytes**, not source text, not merely Bina IR, not a complete application. The stock hot function is still selected from checked Int/Bool/cache-read IR and emitted by existing ABI2. Manifest binds stable BOU anchor/unit/version/definition/dependency/scope and receipt anchor, declaration/operation authorization contract, exact operation source and declared source dependencies, canonical checked IR and generated code digests, exact current host binary, target OS/arch, ABI/security policy and compiler identity. The compiler fingerprint includes local rustc executable bytes and verbose reported identity; this is a controlled local toolchain identity, not a complete cryptographic attestation of every linked SDK/toolchain component. The payload SHA-256 is recorded independently as a receipt in the trusted application's Store ordinary graph: reserved symbol identities and one stable edge to the actual BOUVersion node. No artifact file can grant itself trust by modifying its own manifest or checksum. The reserved namespaces cannot be declared as application symbols. The local disposable cache is bounded to 128 packages / 64MiB per store (directory inspection bounded to 256 entries); existing compatible hits remain readable, new oversized/cache-full publications fall back instead of deleting history. Receipt publishing is explicit derived metadata before the business invocation; it does not mutate inventory or BOU version records. Graph revision may increment for the receipt, so normal authority revision invalidation still applies.

The local trust boundary is the existing Store, checked source, host and local build toolchain. A party who can change this entire trusted authority can already change the application; the receipt is not a defense against complete same-user/store compromise. A portable package or externally supplied native object without an independently recorded trusted receipt is not executable. Never treat an untrusted imported Store together with its supplied receipt as local provenance; a future distribution/import flow needs independently trusted signing/provenance verification. The cache directory is private, files are bounded, symlinks rejected, a complete package is atomically published, and the independent receipt is committed only after publication. A missing or corrupt package/receipt safely falls back; compile-enabled mode can rebuild from trusted checked source, load-only mode cannot create a receipt or execute unverified bytes. Store backup and cache are independently disposable: a missing package does not erase version identity or business data. No claim of arbitrary signed third-party import or portable cross-host native deployment yet.

派生包采用暂定 `BOPT0001` 格式，manifest 加真实原生子进程机器码（不是仅IR缓存，更不是源网络或整个应用）。manifest 绑定BOU稳定身份、当前定义/依赖/范围、操作权限契约、精确源码及声明的依赖、checked IR、生成代码、宿主、目标、ABI、安全策略与编译器身份。可信本地编译后，另在既有权威Store图中登记产物摘要receipt，通过稳定边关联实际BOUVersion；包不能仅靠篡改自身manifest和摘要获取授权。保留命名空间不得由应用声明冒充。信任边界是既有Store、已check源码、宿主及本机工具链，不声称能抵御整个可信Store或同权限用户被攻陷。私有目录、有界文件、拒绝符号链接、原子发布完成包后才提交receipt；丢失/损坏则回退，允许编译的模式从源码重建，没有可信receipt或匹配产物时，纯加载模式不执行。receipt是显式派生元数据而非业务事务写入，可能改变Store revision但不改库存/版本事实；不依赖外部任意机器码。

### Separate capabilities / 生成与加载分开

- `bina app-session <mall-bou.bapp> <store> --native-hot-cache`: explicit local compilation + verified reuse. Requires local trusted rustc to identify the current compilation toolchain; if an exact receipt/package exists, skips actual machine-code compilation.
- `bina app-session <mall-bou.bapp> <store> --native-hot-cache-load`: explicit load-only path. It does not discover, hash, invoke or require rustc. Verifies the current host/ABI/source/IR/dependencies/authorization and the recorded compiler identity + payload digest from the trusted receipt, then copies verified executable bytes into a private isolated child and executes. Missing/revoked/corrupt artifact -> ordinary interpreter fallback, never implicit compilation.
- Ordinary app-session and previous `--native-hot`/shadow remain separate; no default cache or native behavior changes. Exact source still goes through existing Bina checks and ABI2 code generation to establish identity, so this is not a claim of compiler-free pure native whole-application packaging.

编译生成与预编译加载分别启用。runtime带经授权的编译器和可编译定义时可以按需生成；纯原生exe如果不携带这些组件就不能自动生成新的.bopt，只能在可信边界内装载已有且经过验证的产物。整包原生未来可编入优化或携带独立的局部.bopt；默认生产不强制附带完整工具链。本试验验证本机应用runtime的受控子进程缓存，不代表跨机器生成/分发、整包原生商城或进程内任意动态库已完成。

Independent packaging reference measurements (old host/native samples, not the new .bopt payload): macOS ARM64 return-42 example release CLI 2,615,024 B (stripped 2,275,424, gzip 1,156,891); standalone native exe 431,736 B (stripped 373,408, gzip 159,861); native runner 412,448 B (stripped 336,128); previous temporary native-hot worker 451,728 B (stripped 390,936). Empty PATH runtime/native exe ran; old native-hot generation without rustc safely fell back. Local rustc+driver+LLVM+target libraries approximately 351 MiB, full local Rust toolchain ~365 MiB, clang/ld/SDK ~398 MiB more; these are local disk measurements, **not** a redistributable minimum package (nor is a full LLVM installation the minimum). Build-machine compilation with verified runtime loading is the preferred production direction.

独立体积参考测量（旧host/原生样例，勿与新.bopt混淆）：macOS ARM64 release CLI 2,615,024B，独立native exe 431,736B，runner 412,448B，旧临时worker 451,728B；完整本地Rust约365MiB，生成机器码所需rustc+driver+LLVM+target lib约351MiB，clang/ld/SDK约398MiB另计。均为本地实测，不是最小可再发行工具包，不应把整套工具链默认塞进生产exe。

### Acceptance and constraints / 验收及边界

```sh
cargo test -p binary-grammar-exp --test bou_registry --offline -- --nocapture
```

The real persistent mall registry first registers tea and version v1, builds an actual native artifact (observed payload 451,728 bytes; complete .bopt 452,641–452,645 bytes depending on manifest shape), then restarts with **empty PATH and load-only**. It logs a trusted cache hit and actual compiled-artifact-loaded/native-used result, with no rustc compilation. The version-linked receipt is independently checked in the graph; successful load-only reuse does not change Store revision. Tests corrupt the machine-code payload **and update the self-declared manifest digest**; trusted receipt rejects both, load-only falls back with correct stock/unchanged Store revision, compile-enabled rebuilds. Missing package also falls back/rebuilds. A new stock/reserve source pair cannot run under old BOU digest; revising to its declared v2 creates another artifact and receipt for the new stable version. Withdrawal removes active execution on the next graph revision; restoration of the same version hits the trusted cache. Another unregistered target cannot use this artifact. Unrelated operation source edits still hit because the artifact key uses only the declared source dependencies; app's normal source-bundle invalidation remains conservative. A real reservation still updates inventory correctly.

Compile-stage measured ~130–165ms for the worker under initial isolated probes; local host/toolchain hashing, graph/source checks, receipt commit and OS launch also cost time. On a first paired measured loaded machine, build first/verification/warm 604.8/588.1/1.48ms versus load-only 408.8/868.2/1.75ms. Concurrent full-regression activity induced a timeout in another activation; it correctly fell back, so this is **not** a robust performance comparison. Artifact reuse avoids real compilation, not all parsing or child startup. The separate startup timeout now allows bounded initial OS loader delays (one-shot shadow 3s, first native snapshot 5s), while native evaluation 250ms, subsequent snapshot 1.5s, fuel/read bounds and fallback remain unchanged. The old rollback diagnostic tests exposed this startup issue under parallel full tests; final validation was rerun without weakening assertions or execution budgets. Final serial acceptance on `ff3e4ad`: the targeted BOU registry/mall/reference/typed-reference suites passed 52/52; `cargo test --workspace --offline --quiet` returned 0 (316 passed, 0 failed, 8 ignored), and the Node cold-bundle check (`node --test tools/tests/agent-check.test.mjs`) passed 1/1. Earlier overlapping runs exposed native-child startup delays and were not counted as passing; one obsolete run was stopped before the final non-overlapping suite.

### BOU-3 promotion check: real process/IPC cost (2026-12-25)

Five non-overlapping repetitions in shuffled mode order, same Mac ARM64 debug host (`sha256:108799a49a006f3b9af278d233d1fb887b9183c3fef8c26dcf7fa4f8ea1423cb`), fresh identical logical mall per trial. In a fresh Store initialize and register/revise tea to stock v1 as above; load-only additionally prepares the trusted package in a *prior* process (3 tea stock reads), then restarts with empty `PATH`. Timed sequence: **20 `bou-tea-stock`, `reserve tea req-a`, 20 `bou-tea-stock`, `quit`**. Time each request to newline JSON response using a monotonic clock, first request includes process launch, total includes exit; the cold-per-call mode opens/closes `app-session` each request. Timing excludes logical setup and the prior cache seeding for the load-only case. `bina app ... bou-tea-stock` directly cannot run this session-only source (`ungranted host import cache.size`); it was not treated as a performance result. No code, permissions, fuel, transaction, or rollback changes; all 820 timed operations returned the same expected stock 2/created/stock 1 results (existing rollback/concurrency regression remains 316/0/8). Both native modes genuinely used native results 35 times and interpreter verification 4 times per trial, not fallback-only. No equivalent complex statistic has an active BOU binding in this fixture.

Median milliseconds, medians of each run's warm median (requests 3–20, and the 2nd–20th after reservation):

| Mode | New process first | Second / verification | Warm read | Reserve | First read after write | Warm read after write | 41 operations + exit |
|---|---:|---:|---:|---:|---:|---:|---:|
| Fresh interpreted session each call | 70.635 | 70.956 | 71.010 | 161.806 | 71.232 | 70.930 | 3001.147 |
| Same interpreted session | 70.581 | 1.256 | 1.123 | 148.939 | 1.691 | 1.119 | 266.420 |
| Native compile-enabled, empty cache | 582.524 | 358.049 | 1.179 | 151.998 | 3.447 | 1.188 | 1143.823 |
| Native load-only, seeded cache, empty PATH | 411.493 | 310.715 | 1.158 | 149.726 | 3.405 | 1.152 | 930.129 |

Total ranges across five runs: fresh 2956.10–3019.12ms; resident interpreted 264.30–269.16ms; compile-enabled 1138.82–1156.12ms; load-only 717.19–3728.29ms (one OS startup outlier retained; all five executed actual native reads). Load-only median total is about 214ms lower than compile-enabled but still 3.49x the resident interpreted total. Warm native reads have no positive measured savings even after compilation is removed. These are debug-host end-to-end results on one small stock query, not machine-code kernel throughput or a production release benchmark. **No finite break-even is justified** by this workload; keep native-cache opt-in, do not automatically promote merely because a cache exists. For a future BOU-3 promotion, require a representative real bound hotspot with stable net savings after cold/startup, IPC, consistency validation, updates, and maintenance costs; derive a per-workload break-even and preserve error/rollback behavior. No fabricated universal threshold.

五轮真实商城验证：新进程、首次校验、持续查询、真实库存扣减都计入；跨重启加载确实避免再次编译，但此次简单库存查询原生IPC成本高于解释器的查询成本，尚无净收益，不晋升生产默认模式。不为追求速度数字改变业务或安全边界。
