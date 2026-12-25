# Bounded graph-native immutable value identity pilot

Status: phase 1 graph value experiment, phase 2 explicitly granted local
BApp bridge, and phase 3 isolated versioned loopback command pilot.
Existing declarations, ordinary read services and non-dynamic command
contracts remain unchanged. No production remote writes or existing Store
migration.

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

The phase 1 implementation is in `crates/binary-grammar-exp/src/value_domain.rs`.
It does not change the Store wire/journal semantics. The private overlay
is used by the narrowly granted local bridge in phase 2.

## Phase 2: local typed bridge (implemented)

The separate local declaration `mall-dynamic-receipts.bapp` adds
`value-domain mall-keys KeyIdentity mall-key-scope` and
`value-use purchase mall-keys 3 order-batch,request`. The named kind
is an empty nominal class, with no ordinary predefined instances or
ordinary collection. The domain has an exact stable root, class/kind,
authority scope and member anchor, installed in the same graph as the
application. For a value-bound operation, argument slots of that nominal
class are canonical 128-bit inputs, in their declared order among value
slots (`keys.input`); ordinary Ref arguments keep their order among
ordinary inputs (`refs.input`). The compatibility of the prior
predeclared Ref input contract is unchanged.

The value overlay is prepared at the exclusive Store revision, charges
its graph traversal against the established typed edge budget, and stages
new key identities together with nominal instance facts into the existing
ReferenceEffects builder. No separate intern transaction, no change to
Store format, no second business registry. The constructor's designated
value fields have initially empty target sets, even when existing orders
have visible keys. Only a successful exact domain/input lookup or intern
adds that one opaque key Ref to those designated targets. Existing nominal
facts for input keys are checked before execution. Other field targets and
ordinary typed APIs retain their prior checks. Ordinary scopes may not
grant write access to objects containing value-key fields; even on a newly
created object those designated fields are read-only after construction.
The shared effect budget includes the write quota, two-Order quota and
three new value identities. The dynamic mode cannot reuse the old session
authority cache or native shortcut. It is limited to local CLI/session
execution; existing HTTP/Unix services reject it before opening a
listener, and app declarations with interfaces/artifact bindings reject
this experimental value mode. A future wire type must explicitly bind
canonical encoding and grants into the original versioned contract.

Bina defines the actual purchase and query in
`reference-mall-dynamic-purchase.bina` and
`reference-mall-dynamic-status.bina`. One fixed service key namespace
is shared by this fictional mall, and fixed buyer grants are checked by
the Bina methods on the saved Order records. This makes a reused batch
ID in a different buyer operation a conflict/denial, rather than a
second transaction under another namespace. The three input keys
(batch and two item requests) must be distinct and cannot exchange roles.
The original ordered product/request mapping, operation version, buyer,
batch and stable StockUnit are persisted in the two Orders. The existing
predeclared demo is unchanged. No real payment or cross-Store authority.

Evidence: mall integration suite 14/14, typed reference suite 31/31,
existing local-service suite 9/9, standalone value suite 8/8 (worker
executed by concurrency test). Real CLI inputs were never predeclared.
One successful root creates three anonymous immutable key values and
two Orders with one Store commit; all key labels remain absent. An
independent client discards the successful result, then a new process
finds committed status and exact retry has no commit. Changed/reordered
parameters, wrong buyer/version, reused individual request, key role
collision, second-stock shortage and exhausted key quota leave *all*
graph nodes, edges, allocator, symbols and revision unchanged. Unknown
status creates nothing. Two independent processes competing for the
same batch converge on exactly one commit, including after reopen. A
resident session sees its prior transaction; failure on the next batch
does not discard the earlier success. Positive alternate buyer/version
calls prove their original contract works while an unauthorized replay
fails. Deliberately changed Bina programs cannot put a key into a
Product field, smuggle an unrelated visible historical key into another
constructor, modify the immutable key field, or intern from a read-only
grant. Invalid declarations and native/HTTP shortcuts are rejected.

The phase 2 local declaration itself stays local-only. The separate phase 3
declaration below supplies the bounded canonical wire encoding and
versioned grants; arbitrary caller text is never treated as an existing
Ref. No claims of high-volume key-domain optimization: this pilot still
respects the 256-member bound and invokes the ordinary typed graph runtime.

Final candidate regression after value domain `deb57bc`: Rust workspace
exit 0 (**346 passed, 0 failed, 9 ignored**); Node agent cold-bundle
check exit 0, 1/1. The added ignored subprocess worker ran separately
inside the passing concurrency test.

Final bridge regression after `7c62c9e`: Rust workspace exit 0 (**351 passed,
0 failed, 9 ignored**), Node agent check exit 0, 1/1. The private subprocess
worker is separately run by the concurrency test.

## Phase 3: versioned dynamic value command across loopback processes

The separate `mall-dynamic-command-pilot.bapp` binds the same actual Bina
purchase and status programs to the already isolated command service.
It declares the one explicit `interface-command` with pinned source
digest plus explicit semantic revisions for every value-bound method.
A dynamic interface without that marker, positive command value grant,
or explicit dynamic method versions is invalid. Native shortcuts/artifacts
remain disabled.

Native discovery marks every dynamic argument slot with its declared
nominal `type` (e.g. KeyIdentity), `encoding: "key128-lower-hex"`, and a
stable opaque logical `value_domain` ID derived from the service and the
declared domain/kind/scope. Clients can compare that ID across methods
without recovering internal graph IDs, labels or private grants. It is
not a token, an authorization claim, a Store identity or a cross-Store
reference. The canonical wire value is exactly 32 lowercase hexadecimal
digits **after** the existing URL-form decode; leading zeros are retained.
Ordinary Ref input slots keep their previous descriptor and semantics.

The authoritative method graph records each key parameter's type,
encoding and logical domain ID, with private authority relationships
for the actual declared domain root, kind, scope, member anchor,
creation quota and exact constructor field set. These plus parameter
order and the existing authority/source/revision fields enter the
method version. Changing the value quota, scope or position changes the
affected version; an unrelated ordinary method retains its old version.
Discovery checks the actual graph before returning public metadata.
The command service additionally checks the real bounded value domain
before listener startup. It uses the existing checked Bina Program,
typed reference root transaction and graph-backed immutable key overlay.
No new cross-Store protocol or Rust business registry is introduced.

Ordinary HTTP and Unix read services still reject dynamic declarations.
Only the separately enabled command pilot, explicit marker, ephemeral
command token and allowlist can expose this declaration. The command
name must be the single marker; dynamic read methods must use its same
declared key domain. The command's fixed buyer scope is still checked by
the Bina order methods, with no caller-chosen authority. A managed Store
cannot use the pilot. Requests are loopback-only, length/deadline bounded,
versioned and redacted; no arbitrary command source or remote execution
grant. Host verification retains all typed field, graph, value and
transaction limits. Uncertain replies are recovered by exact ID status
and replay, not by starting a second transaction.

Evidence: local-data-service suite 14/14 (five new dynamic command tests),
interface unit suite 3/3, mall transaction suite 14/14. A real independent
Python client read discovery, checked the key slots and common domain ID,
sent the discovered version with three previously unknown request IDs
and closed without reading its reply. Subsequent status found committed;
inventory tea=1/cup=0 and two orders; exactly one revision advance.
After service restart the same parameters returned two orders without
changing graph, allocator, symbols or revision. Changed parameters,
business buyer/version conflicts, wrong credentials/service/version,
unmarked operations, noncanonical/oversized keys, excessive arguments
and body size failed without mutation. A second-item failure left the
new three-key set absent, first inventory unchanged, and status unknown.
Two independent Python clients used the same discovered contract and
converged on one commit. No key labels, credentials or argument values
appeared in the audit. Missing command marker, different dynamic read
domain, managed publication, removed key encoding/field authority edge
or corrupt actual member anchor refused startup. Ordinary Unix/HTTP
remained fail-closed. This is still a single-Store loopback experiment,
not production authentication, public network access or multi-Store
transaction support.

Next practical limitation: the key domain is still bounded at 256
members per domain and revalidated from the graph per root. A real
larger-request workload should measure that validation and lookup cost,
then derive and verify a reusable index from the graph if beneficial.
Do not silently lift its budget or replace authoritative key relations
with an external registry.

Final phase 3 regression after `8b22f32`: Rust workspace exit 0
(**357 passed, 0 failed, 9 ignored**), Node agent check exit 0, 1/1.
No public listener or production deployment.
