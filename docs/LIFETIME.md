# Lifetime management / 生命周期管理

Accepted direction, 2026-12-18. Governed by the [North Star](NORTH-STAR.md).

## Problem and decision

Every execution consumes finite resources; releasing resources safely is
necessary. A tracing garbage collector is one possible implementation,
not a requirement. Bina also stores independently meaningful durable
knowledge and business records. Lack of an incoming edge is not evidence
that such a record is unwanted.

Prefer these rules, in order:

1. Invocation-local values, bindings and scratch storage: release
   deterministically when their lifetime ends. Use escape analysis or
   explicit transfer/retention for values that survive a call.
2. Shared temporary graph objects: retain while live; select the simplest
   safe lifetime mechanism for concrete use cases. Consider region
   lifetimes, ownership/transfer or bounded collection of eligible
   temporaries before general tracing.
3. Durable graph: retain by default, including isolated and rarely read
   nodes. Explicitly authorized semantic deletion ends retention; physical
   reclamation follows only when reference integrity, snapshots, readers,
   history and applicable retention policy permit it.
4. Derived caches/indexes/artifacts: discard and regenerate where safe.

A separate mandatory lifetime type hierarchy, a second persisted object
model, pervasive ownership annotations and a periodic whole-graph GC are
not justified by the current evidence. Reuse node identity, transactions,
existing execution lifetimes and explicit retention/deletion decisions.
The detailed temporary escape mechanism is still open.

## Current implementation and limitations

Existing `Store::preview_reclaim` and `Store::reclaim` are explicit,
candidate-scoped raw-edge primitives, not a safe semantic deletion API
for arbitrary program or data graphs. They assume a trusted caller has
established eligibility and supplied all relevant roots. The existing
prototype checks raw incoming links, reserved identities, symbols,
candidate reachability, revisions and traversal budgets. Existing tests
cover cycles, retained references and restart. No automatic collector is
required or enabled by this decision.

Typed construction currently links durable objects to an explicit root
in the same transaction as their property facts. Raw forward reachability
alone cannot establish semantic ownership: statement bindings can point
toward the subject. Do not use a generic sweep to delete valid type,
property or independent knowledge statements. A future semantic deletion
operation must first define and validate its precise deletion domain.

## Acceptance and next implementation

- Temporary call storage is released without altering durable data;
  returned references remain valid until their actual lifetime ends.
- Failed allocation or update publishes no partial changes.
- An isolated durable node survives ordinary maintenance and restart.
- Removing a reference never implicitly deletes its durable target.
- Explicit deletion checks semantic dependencies and authorization;
  physical reclamation preserves all retained identities and history
  needed by readers and snapshots.
- Introduce tracing or more complex automatic reclamation only if a real
  workload demonstrates an unmet resource bound under simpler mechanisms;
  compare correctness, memory, latency, AI-facing complexity and cost.

These are acceptance requirements, not claims that every case already
has a complete implementation. Existing test evidence:
`cargo test -p binary-storage --test lifetime` and
`cargo test -p binary-grammar-exp --test reference_io --test typed_reference_io`.

## 中文决策摘要

真正需要的是安全释放有限资源，而不是必须有传统垃圾回收器。
优先复用函数作用域、明确的生命周期及引用转移；共享临时对象按实际
需要保留。持久化业务数据和独立知识默认保留，即使没有入边、很少访问，
也不代表应当删除。只有经过授权的语义删除及完整性验证才能进入物理
回收范围。缓存和派生产物按需重建。

当前限定候选范围的回收原语保留，但不能把它当作任意二元网络的自动
垃圾回收器。下一步先验证可预测的临时生命周期和持久化语义；只有具体
场景证明简单机制不足时，才选择更复杂的自动回收机制。

## First implementation: invocation-scoped allocation

The hosted reference adapter now supports invocation-scoped construction
and explicit retention using the existing transactional builder.
Unretained construction does not consume persistent IDs, write durable
facts, or trigger a collector; retained construction publishes its
final state atomically. Internal function calls share the invocation
scope. See [reference implementation and tests](REFERENCES.md#invocation-scoped-construction-and-explicit-retention)
for evidence and the integer-handle ABI limitations.

The checked interpreter now distinguishes `Ref` from `Int`. Internal
function returns are permitted; returning an unretained temporary as a
`Ref` to the host rejects the whole invocation before commit. See
[opaque reference type](REFERENCES.md#first-class-opaque-reference-type).
The legacy integer ABI and native implementation remain separate
compatibility and implementation boundaries.
