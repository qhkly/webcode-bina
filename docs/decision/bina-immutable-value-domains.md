# Bounded graph-native immutable value identity pilot

Status: isolated implemented experiment. Not an enabled BApp argument type,
not a public host import, not part of the HTTP or Unix services. The current
mall declaration still needs predefined request identities.

## Why

A new client's request number cannot be known at initialization. The existing
BApp adapter resolves every argument through its declared objects; its
typed reference implementation authorizes a single construction class and
a precomputed target set. A fresh 128-bit request identifier in the current
mall is rejected before execution as an unknown input type. A separate
transaction to allocate identifiers would create a failure/visibility gap.
A global symbol alias would not solve this: BindSymbol is deliberately
not even a world-graph operation. Such an alias must never be the business
source of truth.

## Smallest native value domain

- Accept exactly 128 bits, external canonical form 32 lowercase hexadecimal
  digits. The checked Bina program receives bounded Bytes (16 actual
  bytes), not a raw graph node ID or a name.
- A trusted declaration grants one exact domain root, kind, authority
  scope, and member anchor, plus an explicit creation quota. These
  identities are graph-bound and must all match. The guest cannot choose
  an arbitrary domain, inspect other domains or mutate layout metadata.
- The kind's 512-node directed chain gives canonical order to 32
  positions and 16 values per position. A value node points to one
  atom for each position, its kind and its domain root. Membership is
  an ordinary binary edge. The exact value is recoverable from this
  graph with **no** dynamic symbol, payload table or independent
  business registry. Distinct domains may hold equal bytes at distinct
  identities; equal bytes in one domain map to the same stable identity.
  A malformed chain, malformed value, redirected member anchor or
  duplicate value fails closed. A privileged raw Store editor is outside
  this guest authorization boundary; an authorized runtime layout mutation
  is deliberately not available.
- The root-local overlay validates a bounded domain and derives a temporary
  exact map from the graph. It stages intern operations into the caller's
  ChangeSetBuilder; it does not commit by itself. A read yields unknown
  without creating anything. A writable root must call intern explicitly,
  and the same new value repeated within the root reuses its staged identity.
  The isolated harness shares that builder with trusted graph effects and
  discards it on Bina execution failure or denied result shape.
- First pilot bounds: at most 256 members per domain, four input values,
  four newly created values per root (explicit quota 0–4), 64 host
  calls and existing checked execution limits. Graph degree is checked
  before allocating adjacency results. The domain-local validation cost
  is bounded, not a full-world scan; it is not asserted to be an
  optimized production lookup. Build an index only after measurement,
  and verify it against the graph.
- Test-only Bina host accepts the complete signatures
  `keys.input(Int)->Bytes`, `keys.exists(Bytes)->Bool`,
  `keys.lookup(Bytes)->Ref`, `keys.intern(Bytes)->Ref`. Inputs outside
  the exact originally supplied values are rejected. `intern` is not
  available in a read-only grant. Refs are opaque and the harness rejects
  Ref/Bytes results before commit. The returned status is Int/Bool; a
  Bina business failure must propagate an error (or avoid staging an
  intern), rather than return a success-shaped result and expect rollback.

## Evidence

`cargo test --offline -p binary-grammar-exp --lib value_domain::tests --quiet`
on macOS ARM64: 8 tests passed, 0 failed, one private subprocess worker
marked ignored in the outer suite (actually executed by the concurrency
test). Tests run actual checked Bina source. They cover fresh dynamic inputs,
same/different exact value identity, domain separation, restart, read-only
lookup, per-root and domain quotas, malformed/foreign inputs, call budget,
ungranted key construction, rejected Ref return, failure after staging two
new values, full graph/allocator/revision and symbol rollback, malformed
layout and duplicate graph identities, and a separate trusted graph effect
in the same ChangeSet. Two independent processes attempt the same value:
one commit is sufficient; the existing Store writer lock may reject the
other, and a later exact retry returns the same identity with no commit.
Reopening recovers identities entirely from graph relations.

The implementation is in `crates/binary-grammar-exp/src/value_domain.rs`.
It does not change production Store wire/journal semantics, typed reference
projection or the current read/command service. The experimental module
is private until it is integrated and authorized properly.

## Next bounded integration (design, not implemented)

Connect the overlay to the existing typed reference root's **same**
ChangeSetBuilder and exclusive Store transaction; do not run the isolated
harness as a separate commit. Bind the view to the exact Store revision and
explicit operation-scoped value grant. Add canonical value input slots to a
Bina declaration and its native interface version, with no dynamic names
or caller-supplied scope. An absent read-only slot must be handled explicitly
as unknown rather than manufactured as an existing Ref.

The typed host currently prepares construction target sets before execution.
A newly interned value has neither an original projection handle nor an
existing nominal instance fact. To use it as a constructor field target,
the trusted host must stage the declared nominal instance fact and admit
the exact scoped value into the opaque reference table; allow only
explicitly designated nominal fields and the exact invocation-local
domain. Do not loosen all typed field target sets or add arbitrary
cross-class construction. Reuse the existing two-Order quota. Charge at
most three new key values (batch and two request IDs) and both Order
creations against the root budget, with symbol-free graph identities.
The test must compare all graph effects on second-item failure, retry,
version/domain conflict and service restart. The existing loopback pilot
remains opt-in; production remote write support is not part of this work.

If this typed bridge cannot preserve the current prepared target and
transaction invariants without a broad permission change, stop and
redesign the narrow value-target boundary first.

Final candidate regression after value domain `deb57bc`: Rust workspace
exit 0 (**346 passed, 0 failed, 9 ignored**); Node agent cold-bundle
check exit 0, 1/1. The added ignored subprocess worker ran separately
inside the passing concurrency test.
