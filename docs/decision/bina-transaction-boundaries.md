# Bina transaction boundaries and method composition / Bina 事务边界与方法组合

## Development direction / 开发目标

A transaction is a correctness boundary, not a framework annotation, IoC proxy, or network propagation trick. Define the operation, method-call relationships, intended atomic effects and authority in Bina's own semantic network. One top-level atomic business operation against one authoritative Store owns the transaction; ordinary nested Bina method calls in that operation join the *same* transaction by default. They see staged changes, share the original scoped read/write/creation grants and resource budgets, and cannot create an independent commit by merely being called. The Store alone commits the validated combined graph change set durably once when the root succeeds, or rolls it back entirely on failure. The compiler/runtime must enforce these semantics consistently; future richer transaction definitions should be graph-expressible, not a second hand-maintained Spring-style proxy/annotation system. The current executable boundary is the BApp root operation's declared grants and the checked Bina function-call representation; this is not yet arbitrary nested or independently selectable transaction objects in the language.

A typed operational error, budget exhaustion, unauthorized access, or explicit assertion failure must propagate through the full call chain, even when the caller does not use a submethod's ordinary returned value. A general successful Boolean/Int/enum value is **not** automatically an exception or generic rollback policy: define business invariants explicitly. A composite that requires every child to satisfy a business condition must assert that condition before the root returns (e.g. a sold-out result may be a legitimate read-only outcome; it must not be treated as successful completion of a larger mandatory purchase). Avoid ambiguous business return after partially staging writes. Do not infer success/failure from arbitrary numbers or silently swallow an effect error. Existing VM failure propagation and Store transaction validation, not a new runtime interception mechanism, are the initial implementation.

Independent transactions, savepoints, cross-Store calls, asynchronous events, and external effects are different boundaries; they do not become atomic by inheriting a transaction identifier. Default to one domain for operations requiring one atomic outcome. If independent effects are truly necessary, model idempotency, durable outcomes, compensation or coordination explicitly and prove their failure behavior. Do not implement distributed 2PC/Saga or Spring propagation modes preemptively. Different services may still be embedded in the same transaction domain where appropriate, or separated when proven operational requirements justify it.

事务是正确性的边界，不是框架注解、IoC代理或网络传播编号。Bina在自己的语义网络中定义根业务操作、方法调用关系、必须原子的效果与权限。同一权威Store中的一个根操作拥有事务，普通子方法默认加入同一事务，读到暂存变化，共享原有权限及预算，不能因被调用自行提交。根成功后Store合并校验并一次持久提交；失败则全部回滚。现有可执行边界是BApp根操作授权和编译检查后的Bina方法调用网络，还不是任意独立/嵌套事务对象。未来丰富语义仍由Bina表达，不另造框架代理。

操作错误、权限拒绝、预算耗尽、显式断言失败必须贯穿调用链，调用方即使不使用子方法返回值也不能吞掉错误。普通Int/Bool/枚举值并不自动代表异常；业务组合要求全部成功时，必须在根返回前明确验证业务条件，失败用断言等真实错误退出。不能凭返回数字猜测提交条件，也不能在暂存部分写入后用正常失败码冒充回滚。独立事务、跨Store、异步事件或外部效果不是同一原子域；需要时明确协调、幂等与补偿而非假装单Store原子性，不提前照搬Spring传播模式或建设2PC/Saga平台。

## Current proof: actual composed mall reservation / 当前真实商城验证

The existing `ReferenceEffects` invocation owns one `ChangeSetBuilder`, typed collection grants, write/host-call limits, and optional transactional session-memory overlay. Checked VM function calls pass the same host context and fuel through the call tree. Only after `program.run_with_host` succeeds does the host validate staged replacements and apply one `Store::commit` when there are effects; memory changes follow successful durable commit. An error exits before this point. There is no nested host `App::execute` or separate Store open from Bina source. Existing atomic single-invocation tests already proved stock + order; this slice makes the actual ordinary mall reservation visibly composed of Bina methods in `examples/order-system/reference-mall-reserve.bina` without changing its BApp declaration or increasing grants:

1. `main` checks idempotent request identity / conflict; `reserve_available` finds stock.
2. `reserve_stock` stages the existing typed stock-status update.
3. `create_order` stages the durable order with the existing constructor permission.
4. `verify_staged_reservation` sees both the newly staged stock status and created order fields through the same reference host, explicitly asserts the binding/product/request/status invariants, then the successful root returns.

Actual `mall_transactions` integration test uses isolated real mall sources and Store, not a mock. It injects child assertion failure after stock staging, then after creation with the parent's Boolean unused, and through a resident `app-session`; also invalid nominal write, second stock write hitting the existing budget, and second creation after the one-use constructor permission was consumed. Every failure returns an error/no normal success output and preserves exact sorted graph nodes, edges, allocator next identity and Store revision. Restoring only the source (no data reinit) gives one durable commit for stock+order; new processes see stock1/order1. Same request retries, conflict and sold-out do not mutate; two independent root callers contend for the final cup and exactly one reservation succeeds (the existing exclusive writer lock may reject a concurrent process, a later read/retry sees sold-out). Final stock tea0/cup0, 3 orders, 3 successful reservation commits. Existing 13-step scan/index behavior comparison passes with the composed method. The only code changes in this slice are the real Bina business source and process-level regression; no compiler or transaction engine rewrite, no read/write/creation budget relaxation.

Initial/default limit: a declared constructor is a one-use capability per root invocation, including through child calls; this test specifically proves a second creation is denied and rolls both staged effects back. This is not general support for unlimited multi-object creation or combining independent exported App operations. The follow-up bounded durable-create slice below explicitly adds a root quota for a real two-item operation, preserving the one-use default and temporary-handle safety; do not lift the guard merely because nested calls are allowed. Arbitrary cross-application transaction composition, explicit savepoints and independently committed child transactions are not implemented here.

## Next protocol boundary (design only) / 下一步协议边界（仅设计）

Keep one server-side coarse-grained, version-bound composite command if remote business writes are ever explicitly authorized. Its entire root call and method tree run in one authoritative Store transaction; the client does not hold a long-lived open transaction over multiple network round trips. Reuse native interface identity/version and permission validation, define unique idempotency request identity and durable result record within the same transaction, enforce shared bounds and authorization, reject stale versions before effects. Network disconnect/timeout after commit is an **unknown client outcome**, not proof of rollback; resolve status by the same request identity rather than blind retry. Cancellation before commit must discard effects; after commit it cannot undo by losing a response. A remote failure or unauthorized call never widens root grants. Current HTTP/IPC services stay read-only; no new remote write, transaction endpoint, 2PC or cross-Store manager is implemented or enabled by this decision. Future work requires a separate explicit real use case and failure/restart tests.

若后续确有远程写授权，优先一个粗粒度的服务端组合命令，根方法一次事务完成，不让客户端跨多次网络往返持有事务。请求身份、版本、授权、幂等和持久结果需要同一事务设计；超时/断线不等于未提交，查询同一请求的持久状态避免重复写。提交前取消应丢弃暂存，提交后不能靠断线撤销。当前远程服务仍严格只读，本决策不启用远程写或长活事务。

Final acceptance of `e979990`, native Mac ARM64: `mall_transactions` 1/1, existing 13-step scan/index comparison 1/1, complete `cargo test --workspace --offline --quiet` exit 0 (**326 passed, 0 failed, 8 ignored**), Node actual compiler cold-bundle check 1/1 exit 0. Earlier test harness snapshot comparison was corrected to sort graph iterator order; exact nodes, edges, allocator identity and revision are compared after each induced failure. Source comments unsupported by current surface parser were kept in the decision document instead of the executable example. No transaction engine change, remote write, release or deployment.

## Bounded multiple durable creations in one root / 同根事务显式多对象创建

The actual mall schema currently models **one Order per stock unit**, not a generic cart or OrderLine relation. This next slice therefore demonstrates one atomic **two distinct products → two existing Order objects** batch, rather than inventing a new commerce model. `examples/order-system/reference-mall-reserve-pair.bina` uses Bina's own `reserve_one`, `available_unit`, `reserve_stock`, `create_order` methods twice inside the same root operation. It checks request uniqueness, stock availability and the staged object's product/unit/request/status, then asserts distinct created identities and final references. Either member failure is a real operation error, not a partial success enum. An already committed member request rejects the whole batch; previous independent single reservation behavior remains idempotent as before. The existing typed collection entry rejects duplicate opaque input handles, so this pilot uses different Product and RequestIdentity inputs (same-product/same-request repeated inputs fail preflight; no widening alias rules for this use case).

### Explicit declaration, bounded by existing resources

In a **fresh copy** of the existing mall declaration and sources, also copy `reference-mall-reserve-pair.bina` and append the root operation:

```text
op reserve-pair reference-mall-reserve-pair.bina Product,RequestIdentity,Product,RequestIdentity available,reserved,open stock:w,orders:r orders:2 2 orders
```

This uses the existing BApp `create-scope` slot with optional explicit `:quota`. `orders` (or `orders:1`) retains the original one-use constructor grant, `-` means no creation. `orders:2` permits at most two ordinary durable creations into the exact same declared Order collection/type in that root, not arbitrary constructors or independent subtransactions. The next `2` is the existing shared mutation allowance for stock updates. No replacement of the business graph or bound App fingerprint; enabling a new operation requires its own new initialized declaration as before. Example actual fresh run: `bina app <copy> <fresh-store> init`, then `bina app <copy> <fresh-store> reserve-pair tea req-a cup req-b` → `{"orders":2}`, `stock tea` → 1, `stock cup` → 0, `orders` → 2.

- Explicit quota >=1 and <= existing App effect limit 64, and when >1 combined creation quota + declared write budget must be <=64. Legacy default budget semantics are unchanged. In addition, the internal collection invocation enforces the same original granted scope and call budget, existing 4096 handle/call ceilings (available handles after projection for a multi-create), and existing typed target-set budget (16,384 entries, charging the constructor target-set size for each explicitly granted instance). Every actual create consumes a host call, checks full declared fields/types, visible values/handle and allocator bounds, and stages nodes in the same existing validated Store change set. Graph query and write budgets, VM fuel and commit handling are not enlarged. Remaining constructor count is private per root invocation; there is no reset on a nested call. Final use consumes the grant, further calls fail. Public typed/scoped/custom-policy creation APIs keep their one-use semantics; a temporary/scoped or custom-policy constructor cannot opt into multi-create through this path.
- Per created durable object, retain its exact NodeId→nominal-class membership in the invocation only. Existing typed assignment rule can recognize multiple explicitly authorized created durable objects without granting arbitrary reference targets; constructor field targets **remain the original explicitly authorized visible value sets**, not auto-expanded to newly created handles. Other properties are not writable merely because they share a type. Temporary `pending`/retain and raw reference return restrictions are unchanged; no object escapes a failed operation. Existing authority-cache key includes create quota, so prepared capability cannot accidentally widen across otherwise similar roots. An explicit >1 quota is included in the private interface authority graph and method version; default/explicit one retains the same method signature version. Business schemas/signatures are not migrated and remote service remains read-only.

### Actual evidence

`mall_transactions` now has 4 process tests: old nested root proof plus three new batch tests. Actual successful root creates two distinct persisted order IDs with their correct original request/product/unit relationships, both stock units reserved, all changes one commit; later process reopens graph and checks typed values and exact identities. Second item unavailable (cup prior reservation), second preexisting request after first new item staged, duplicate input/request preflight, deliberately wrong nominal constructor value on second item, read-only permission on second inventory collection, shared write budget exhaustion, default one-create grant refusal, over-quota third invocation, and explicit failure after both allocations preserve the exact sorted graph, allocator and revision. Invalid declared zero/oversized/combined-effect limits reject. Two processes race a batch on the last cup: exactly one entire two-order batch commits, loser leaves neither first stock change nor partial order. A resident process commits one batch and the next batch fails; restart sees only the first pair. Original single reservation still succeeds and remains idempotent. Existing typed reference 31/31 and reference 6/6 tests passed in the targeted run; interface version unit verifies explicit quota changes version while legacy one-use equals `:1`.

**中文。** 当前商城一个库存单元一张Order，先验证一次原子购买两个不同商品、创建两张真实订单，而不先重造购物车/明细模型。根声明显式 `orders:2`；默认一次、临时构造和策略接口不扩大。配额与原写入合计仍受64上限及原句柄、调用、目标集合、类型/可见权限约束，共享同一事务；子方法不能重置。实际两订单ID和对应商品、库存、请求均持久且不同；第二项缺货/已有请求/权限错误、构造类型错误、默认一次和第三次配额失败、全部暂存后的断言等都严格整体回滚。并发两个批次只一组成功，驻留失败不损之前已提交组。保留当前不允许重复输入Ref的限制，不开放远程写，不宣称已实现任意多Store/独立子事务。

Final bounded multiple-create acceptance on Mac ARM64, code commit `ee035dc`: process mall transactions 4/4, reference 6/6 and typed reference 31/31, interface quota-version check 1/1, entire `cargo test --workspace --offline --quiet` exit 0 (**329 passed, 0 failed, 8 ignored**); Node cold compiler bundle check exit 0, 1/1. No production deployment, remote writes or main change.

### Durable exact batch replay — local pilot

The bounded pair sample is extended by the separate
`examples/order-system/mall-receipts.bapp` (new Store only; no migration).
It defines `BatchIdentity` with its stable graph identity and domain field,
plus a `BatchSlot` and explicit `BatchVersion`. Each of the two Orders
records batch identity, position, version, Product, RequestIdentity and
StockUnit in the **same** successful commit as both reservations. The batch
result is represented by these authoritative two relationship records:
the result of this particular operation is exactly two orders. There is
no second Rust outcome database, no separate success write, and no
additional constructor class or expanded quota. Bina source performs
the checks and defines the behavior using existing typed graph operations.
Ordinary single orders in this separate declaration use a reserved
no-batch sentinel outside the batch collection.

Before any purchase or status query, the Bina method compares the batch's
domain with its fixed, declaration-granted domain (not a parameter
selected by the caller). The first purchase must find zero matching batch
orders and both individual requests unused. The two created orders are
checked before commit. A replay must find exactly two distinct order rows,
their expected ordered slots, the original semantic operation version,
exact two product/request bindings and consistent unit/product references.
It returns the same `{"orders":2}` without staging writes. Reordering
items or changing either parameter is a different call. Read-only
`batch-status` returns unknown for zero rows and committed for a valid
complete receipt; malformed or ambiguous receipts fail closed rather
than inventing success. This pilot treats the receipt links (identity,
ordered members, version, and original allocation) as immutable; current
stock/order status is not substituted for original outcome. Future
cancellation, deletion and arbitrary outcome shapes must explicitly
preserve a durable historical receipt.

The authority boundary is a trusted local application declaration with
fixed business-domain grant and existing Store permissions; the test
adds independently bound domain and version operations to the same
declaration. It is **not** network authentication or arbitrary user-key
issuance. IDs are named/predeclared like the existing RequestIdentity;
no runtime token minting, receipt expiry, schema migration, remote write,
payment, distributed transaction or cross-Store atomicity is implemented.
A future external caller must be authenticated and bound to the correct
operation/domain by the service before invoking it. Semantic versions are
explicit Bina business markers, not whole-source hashes or an automatic
migration mechanism; a changed contract must use a new marker.
The Store retains its existing exclusive process lock. A competing
process may receive lock contention rather than an operation result; it
can retry using the unchanged batch ID and parameters after lock release.

Evidence on macOS ARM64: `cargo test --offline -p binary-grammar-exp --test
mall_transactions --quiet` 9/9 passed. Five new tests use real separate
CLI processes and Store reopening, including a successful first command
with stdout discarded (lost application reply), exact replay, reordered
or changed parameters, version mismatch, distinct bound domain mismatch,
positive alternate domain/version, second-item inventory failure,
independent single orders, identical concurrent calls and conflicting
concurrent calls. For each failed or replayed call the assertions compare
the full graph nodes, edges, allocator identity and commit count.
Both concurrent cases produce exactly one successful commit; a loser
may see the existing lock error and can retry, with exact arguments
succeeding and different arguments rejecting. The graph is inspected
directly for the two durable original Order IDs and batch bindings.

Final candidate regression after receipt implementation `065b721`: Rust workspace
exit 0 (**334 passed, 0 failed, 8 ignored**); Node agent cold-bundle check
exit 0, 1/1. No production Rust code changed in this slice.

### One versioned command across processes — isolated loopback pilot

A single client-to-data-service command can carry a whole atomic application
transaction. The separate fictional `mall-command-pilot.bapp` is bound to a
new Store. Its Bina declaration specifies one `interface-command purchase
<sha256-of-Bina-source>`, an explicit interface semantic revision, nominal
argument types, fixed constants/domain, collection rights, and the existing
two-create/two-write quota. The command marker and exact source digest are
bound into the authoritative interface relationship graph and the command
version. They do not change ordinary read method hashes. The service verifies
the graph and declaration, verifies the checked Bina source against its
digest, and pins the checked Program for the lifetime of the process. It
does not execute client-supplied code. An altered file cannot replace the
active program or start a fresh service under the old digest; a different
command definition requires a new explicitly bound declaration/version.
This is not general live schema migration.

The ordinary HTTP and Unix services still accept **only reads**, including
if a declaration contains the pilot marker. The distinct
`app-serve-http-command-pilot` is an explicit test-mode startup requiring
exactly the declared command, a read-only allowlist, and its own ephemeral
`BINA_COMMAND_PILOT_TOKEN` (not the ordinary query token). It binds only
127.0.0.1 with existing bounded request framing, deadlines, operation
validation and short token lifetime. A Store with managed read publication
cannot start the pilot, so withdrawal cannot be bypassed. Discovery exposes
only the permitted methods and identifies the command as
`local_command_pilot: true`; private grants/digests and request arguments
are not exposed. Only the versioned `/v1/call` can execute the single
command. Unversioned queries, unknown writes, wrong tokens/services/
versions/types/domains and malformed requests are rejected.

One request calls the pre-existing Bina root method and one Store commit;
a replay may perform zero commits. No transaction handle is left alive
over HTTP. Responses occur after execution; a failed connection does not
mean the command failed. In that case the client may query batch-status
and repeat the original exact request, never fabricate a new request ID.
An execution rejection is redacted; a client uncertain about the result
checks the durable batch record. This remains **one Store/one atomic
transaction, across two processes**. It is not distributed atomic commit,
multiple Store coordination, production remote writes, TLS, end-user
multi-tenant login or payment processing. The pilot uses a single locally
configured bearer and a Bina domain constant, not a general identity
provider. Do not enable it for real accounts or public networking.

Evidence on macOS ARM64: existing local-data-service integration suite
9/9 and dedicated interface marker/version test 1/1. A separate Python
client sent a complete HTTP command and closed without ever reading its
reply. A subsequent client discovered committed status, inventory tea=1,
cup=0 and two orders, revision +1. Same request returned the same result
without a second commit, including after service termination and restart.
A new batch failing on the second product left the first inventory
untouched and status unknown; wrong credentials, domain, method, version
and argument types did not change revision. Two independent Python
processes issued the same command concurrently and both received the
original two-order result while the Store advanced once. Source mismatch
and missing authoritative graph marker were rejected before listener
startup. Ordinary HTTP remained read-only even on the command declaration,
and managed publication prevented pilot startup. Durable graph nodes,
edges, allocator and revisions were compared on reopening, and the audit
contained neither credentials nor private business arguments.

Final candidate regression after command pilot `72927b5`: Rust workspace
exit 0 (**338 passed, 0 failed, 8 ignored**); Node agent cold-bundle
check exit 0, 1/1. No public network listener or production deployment.
