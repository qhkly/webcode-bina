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
