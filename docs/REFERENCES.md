# Node references and lifetime — first executable slice

Design direction: [Bina North Star](NORTH-STAR.md).

The logical object is a stable node, not a memory address. A value slot in
this restricted prototype consists of two ordinary edges:

```text
order -> amount-slot -> value-before
```

Changing the local binding of a parameter does not modify the graph.
Changing the slot atomically replaces the second edge. Two references to
the same order observe the same change; the old value node is unchanged.
A slot is a dedicated node with exactly one incoming owner edge and one
outgoing value edge. This is a restricted graph shape for the experiment,
not a replacement for the general role/binding representation.

## Implemented and verified

- `reference_io::run_references` exposes bounded, explicitly granted
  `refs.get(owner,slot)` and `refs.set(owner,slot,value)` capabilities to a
  checked Bina program. The host supplies the exact revision, handles,
  read/write grants and permitted target nodes. These are authorization
  inputs, not a second persisted object model. Reads see staged writes.
  Only a successful invocation publishes the net change in one storage
  transaction. An error leaves graph and revision unchanged.
- `Store::preview_reclaim` and `Store::reclaim` operate on an explicitly
  selected candidate domain. A candidate with an incoming edge from
  outside the domain, a protected kernel identity, a symbol, or a
  supplied live/durable root is retained together with its reachable
  candidates. Unreachable cycles can be collected. Every node outside
  the domain is conservatively retained. Stale revisions, missing nodes
  and exceeded traversal budgets reject the operation.
- `examples/order-system/reference-update.bina` passes the same order
  through a function, updates its value slot, and reads through a
  different local reference. Tests execute the checked package,
  verify aliasing and lexical rebinding, reject unauthorized writes,
  verify failed-invocation rollback, keep an old value while it is live,
  reclaim it when no longer retained, close the disk-backed store and
  reopen it from its WAL. The order retains the same node identity.

Run:
```sh
cargo test -p binary-grammar-exp --test reference_io --test graph_effects
cargo test -p binary-storage
```

## Boundaries and next decisions

The current Bina ABI uses invocation-local integer handles, not a new
first-class reference type. The host grants slots and permitted target
values; the compiler does not yet derive grants from graph type contracts.
The effect adapter and collector currently run in Rust. Native-machine-code
effect execution, a typed reference/field API, graph-backed allocation and
return-value lifetime management and concurrent reader/root coordination
remain to be implemented. Automatic candidate discovery is optional and
requires evidence under the [lifetime decision](LIFETIME.md). Reclamation is explicit
and candidate-scoped, not automatic global GC; a trusted caller must
supply all relevant live roots. Existing snapshots are not rewritten.
Do not run a global destructive sweep over a mixed program/data graph.

Next acceptance: derive field contracts from the authoritative graph,
rather than require a caller to enumerate permitted targets; expose
semantic property lookup, then extend the same tested reference/lifetime
semantics to both interpreted and native execution.

## Graph-derived typed fields

The next executable slice uses the existing statement/role/binding graph
grammar rather than a second persisted schema or dedicated anonymous slot
format. The application declares ordinary predicate nodes for instance-of,
has-field and value-type. For example:

```text
order-one instance-of Order
Order has-field amount
amount value-type Amount
100 instance-of Amount
200 instance-of Amount
order-one amount 100
```

Each line is encoded using the existing unlabeled directed links and role
binding nodes. A caller identifies the order and the shared field definition,
not a property-specific internal binding. `inspect_property` returns the
owner, class, field, expected type and current value under a bounded query
at a specific revision. `run_typed_references` derives valid targets from
visible nodes of the declared graph type, and reuses the existing reference
execution and atomic commit path. The host grants read/write access to the
owner/field pair rather than enumerating permitted target values. Wrong types,
ambiguous declarations, absent fields, invalid handles, stale revisions and
ungranted changes are rejected. Updating the property changes only its object
binding edge; its owner, shared field definition and other schema facts stay
unchanged. The test executes a checked package, verifies graph inspection,
mutation and rollback, and reloads a checkpoint.

This is a strict direct-fact subset, not general inference: statements for
the inspected subjects must be plain, unshared and unreferenced; no qualified
facts or historical fact rewriting. Exact nominal type matches only; no
subtyping, optional fields or schema migration. Runtime handles are still
integers, the trusted host supplies vocabulary and visible-node capabilities,
and the query/effect implementation remains Rust-hosted. Next: allocation
and first-class typed references, explicit durable roots, and native
execution parity. No new persisted object/schema format is introduced.

```sh
cargo test -p binary-grammar-exp --test typed_reference_io --test reference_io --test graph_effects
```

## Typed construction and durable object identity

The checked reference runtime now also supports one explicitly authorized
`refs.create(fields:Bytes)->Int` call per invocation. The host grants a
class and a separate existing root. The constructor derives the full required
field set and exact nominal types from the class's graph declarations.
The temporary ABI takes little-endian (field handle, value handle) u16
pairs in any order. Every declared field must be supplied exactly once.
No caller-maintained copy of the schema or per-field allowed-value list
is needed.

The constructor allocates a fresh object node and encodes its instance-of
and field statements using the existing statement/role/binding shape.
A root-to-object link records explicit durable retention. The returned
invocation-local handle can cross function boundaries and access or
modify the new object's fields using the same transaction overlay as
existing objects. All creation, initialization, root linking and subsequent
writes commit together only after successful execution. Failed calls,
missing or duplicate fields, wrong types, repeated creation and later
execution errors publish neither data nor allocated identities.

The successful host result includes the handle table for translation
to persistent node identity. In particular, the numeric guest handle
is not a durable ID. The same class definition is reused across instances.

`examples/order-system/reference-create.bina` is executed in the
checked-package regression: create an order, return the reference from
a function, update through an alias, reopen the on-disk store, and
inspect the same object and its updated field while the previous order
remains unchanged. Additional tests cover a two-field constructor
and rejected transactions. Run:

```sh
cargo test -p binary-grammar-exp --test typed_reference_io --test reference_io --test graph_effects
cargo test -p binary-storage --test lifetime
```

This is a hosted executable slice, not yet a first-class constructor
syntax or native-machine-code effect ABI. One construction is permitted
per invocation; existing visible values only are accepted as initial
values. The root link retains the object identity in candidate-scoped
raw-edge reclamation. A fact points toward its subject through a binding,
so a forward-only raw-edge collector cannot infer all semantic ownership
from that root. Do not sweep live property statements on the basis of
raw reachability alone. Semantic ownership must be respected whenever reclaiming explicitly
eligible nodes. Automatic global collection is not a requirement. See the
[lifetime decision](LIFETIME.md): prioritize predictable temporary lifetimes,
explicit deletion and safe bounded reclamation. First-class typed
references and native/interpreted parity remain open.

## Invocation-scoped construction and explicit retention

Following the [lifetime decision](LIFETIME.md), the same constructor
now has a scoped execution mode (`run_typed_scoped_creation`). Its
new object and property changes live in the existing private transaction
builder and reference overlay, with no additional persisted representation.
Internal functions can return and share the object's local handle.
If the caller authorizes retention, `refs.retain(handle:Int)->Bool`
links the newly created object to the granted durable root. Successful
execution publishes the retained object and its final field values in
the same atomic commit. If the object is not retained, its private
allocation and writes are discarded on invocation exit; unrelated
authorized updates to existing objects still commit.

The existing explicit durable-creation API retains its behavior.
We chose the invocation scope and existing builder over a tracing
collector or a separate temporary graph store: the lifetime is known,
so the uncommitted allocation can be dropped directly. No sweep, durable
node deletion, or durable identity-counter advancement is needed.

The checked-package tests repeat temporary creation and mutation 32 times
with byte-identical persisted checkpoints, verify retention and reopening,
verify existing-object updates survive temporary disposal, and reject
ungranted/repeated retention and failure after promotion. The host's
result handle table never exposes a discarded object's provisional ID.

Limitations: one new object per invocation, initial values and reference
targets are existing visible nodes, no nested temporary object graphs,
and the current integer ABI cannot distinguish a scalar from a reference.
A discarded handle cannot be resolved after the invocation; explicitly
retain an object before returning a durable reference to the host.
First-class reference typing, richer escape semantics, and native
effect parity remain open. No general GC is introduced.

## First-class opaque reference type

A checked program can now declare a parameter, local binding or result
as `Ref` rather than `Int`. The value carries node identity and supports
identity equality, function arguments and return values. Arithmetic,
ordering, mixed scalar/reference equality and implicit integer-to-reference
conversion are rejected during checking. There are no reference literals.
The checked package stores type information, never live reference values.

The existing capability adapter supports typed `refs.input`,
`refs.create`, `refs.get`, `refs.set` and `refs.retain` signatures.
Input indices select only nodes in the explicitly granted invocation
table. The adapter reuses the same authorization, graph-derived field
contracts, transaction and lifetime rules; a typed reference does not
by itself grant permission to modify an object. Returning a discarded
temporary as a `Ref` is an error before any commit. Retention preserves
its identity. Legacy integer signatures remain available for earlier
examples.

This reuses the existing type checker and interpreter rather than adding
a parallel reference language. The reference type is not a second object
store and does not introduce GC. The checked package format adds type
tag 3; previous type tags remain unchanged. The self-hosted strict type
policy and package compiler now implement this type (see below); native
closed reference computation is now supported with a typed caller (see below); graph reference effects still require the checked host.
The constructor byte-pair ABI and explicit input selection are transitional;
class-specific static reference types and ergonomic field/constructor
syntax remain open. The host must respect the invocation authority and
store identity boundary.

The `examples/order-system/reference-typed.bina` checked-package test
exercises construction, function calls, alias mutation and retention.
Negative tests cover arithmetic, mixed types, invalid input selection,
wrong field values, and unretained escape; a discarded object leaves the
checkpoint unchanged.

## Semantic names and scoped field access

The checked reference runtime now resolves granted identities by name.
For example:

```bina
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Ref {
    let order:Ref=refs.named("order-one");
    let next:Ref=refs.named("200");
    let changed:Bool=refs.set(order,"amount",next);
    refs.get(order,"amount")
}
```

The reference frontend lowers quoted UTF-8 literals to the existing
immutable Bytes representation. No new string type or package encoding
is required. Quoted literals currently support at most 28 UTF-8 bytes,
without escapes or control characters; the stricter self-hosted lexer
does not yet implement this syntax.

Name resolution uses an ephemeral, bounded view of the existing symbol
codec, restricted to the invocation's authorized identities. Qualified
homonym bindings preserve ambiguity; name lookup rejects multiple
visible candidates. Field names resolve only among slots granted for
the selected object. The lookup reuses existing normalized labels,
including Chinese aliases, and does not introduce a separate
persisted name index. Names are convenient selectors, not stable
identities or authorization. After resolution, operations use the
same opaque Ref, graph type contracts and transactional overlay as
before. A later rename may change which name resolves, but does not
change an already-resolved node's identity.

We chose name-based access instead of a second object model or a
special property grammar. This reduces manual handle selection while
keeping the permission and lifetime rules unchanged. The tests verify
package roundtrip, bilingual aliases, rejection of ambiguous and
ungranted names, read-only and type checks, and exact equivalence
between quoted and hexadecimal Bytes literals.

See `examples/order-system/reference-named.bina`. The constructor
still uses the earlier field/value handle-pair ABI. Native execution
and the self-hosted frontend still require corresponding support.

## Semantic constructor arguments

The existing `refs.create` operation also accepts alternating field
selectors and typed reference values, for example
`refs.create("amount", refs.named("200"))`. Its declared import
signature determines arity: up to 16 pairs under the existing 32-argument
limit. Field selectors may be Bytes names or opaque Ref identities.
Names resolve only among the fields of the granted constructor class.

Both the legacy byte-pair ABI and the typed argument form normalize
to the same checked constructor. Every declared field must occur once,
and each value must satisfy its graph-derived type contract. Argument
order does not affect the resulting graph or durable identities.
Construction remains limited to one object per invocation, and
explicit retention and transaction rollback follow the existing rules.

We chose ordinary typed function arguments over a new record syntax,
argument container type or parallel schema. This removes manual
encoding of numeric field and value handles with no new persistence
format. The constructor class and durable root are still explicitly
granted by the host. See `examples/order-system/reference-create-named.bina`.
Tests compare the complete persisted checkpoint against legacy
construction, test name ambiguity scoped to the constructor class,
multi-field order independence, invalid types, permissions and rollback.
The native and strict self-hosted paths still lack the reference effects ABI.

## Self-hosted compiler support for Ref

The strict Bina type policy and package writer now support the same
reference tag 3 as the checked host frontend. The standalone Bina
compiler recognizes Ref in signatures, imports, locals, return types,
branches and loop state. Identity equality is supported; arithmetic,
ordering and conversion from Int remain rejected. The lowering stack's
internal call marker now uses 255 rather than colliding with the Ref
type tag. Existing Int, Bool and Bytes package encodings are unchanged.

This reuses the existing scanner, parser, type policy, lowering and
writer; no parallel compiler or object representation is introduced.
Tests compare packages byte-for-byte against the seed compiler,
including the typed order example, reject invalid reference programs,
and rebuild the standalone compiler for three byte-identical
generations. The third-generation native compiler compiles the typed
order example after the earlier executables have been deleted.

The output is a checked package, not native execution of Ref effects.
The standalone compiler still uses the existing hexadecimal Bytes
literal spelling; quoted text and native reference-effect execution
remain open. The hosted transaction/authority adapter is still required
to execute graph mutations.

## Native closed reference computation

The Bina ARM64 emitter now accepts Ref type tag 3 in checked closed
modules. A Ref is an opaque 64-bit node identity in a scalar ABI slot,
never a machine pointer. Existing lexical bindings, function calls,
branches, loops and equality instructions suffice; no new heap,
ownership mechanism or GC is needed. The native image metadata and
call protocol support Ref as a distinct type. The trusted caller
must supply only references it already has authority to use. Zero
is rejected, and a closed native export returning Ref must return
one of its typed input references, not a scalar or a newly minted
identity. Both the runner and host-side call adapter check this.
The runner validates the result before publishing a success frame.
Standalone process wrappers do not expose reference-valued exports.

The ARM64 acceptance suite executes real machine code for reference
selection, identity comparison, forwarding through a function and
loop state. It covers high-bit and maximum 64-bit identities and
compares native results with the checked interpreter. The isolated
runner tests cover valid typed inputs, zero rejection and a deliberately
mismatched trusted image that attempts to return an unrelated scalar
as a reference. The existing self-hosted metadata and wire-protocol
tests also cover the new type tag.

This is native **computation over existing references**, not native
allocation, field lookup, persistence or graph mutation. Those still
require the transaction/authority adapter; unresolved imports remain
rejected by the native exporter. Native images contain trusted machine
code and are not a sandbox for adversarial machine instructions.
The next effect boundary must reuse the same graph contract and
transaction semantics, not give native code unrestricted graph access.

## Bina-owned target contract selection

The first native graph-contract policy is
`examples/bootstrap/reference_contract.bina`. Given the expected nominal
type and a bounded sequence of visible value types, it returns a selection
mask. Both construction and property mutation use the same selection
policy via `run_typed_creation_with_policy`. The host projects these
types from the authoritative graph; the policy never sees a database
copy or receives graph mutation authority. The same policy can execute
as a checked package or through `NativeReferenceContract` as ARM64 code.

The adapter excludes structural field identities before calling the
policy, batches at most 256 type identities per call, enforces a
65,536-row invocation budget, and reuses the result for fields with the
same nominal type. Invalid masks, wrong-type selections, and policy
failures reject the operation without a Rust-policy fallback. The
existing graph shape, revision, permissions, type and transaction guards
remain in force. A trusted but incomplete policy can restrict the
allowed set; it cannot expand it beyond the exact graph type contract.

We chose a small deterministic, bounded selection operation over a
parallel graph runtime or a separate schema. The native test compiles
the policy using Bina's native compiler stages, emits an image, removes
the compiler and emitter distributions and package, and runs the image
in the real order transaction path. The full checkpoint and object
identities match the existing transaction path byte-for-byte. Incorrect
value types roll back without publishing data. Tests also cover 600
candidate rows split across three calls, shared selection caching,
structural exclusions, invalid outputs and maximum-sized native batches.

This is an opt-in migration slice. The default path remains the existing
checked host, and no performance improvement is claimed for subprocess
policy calls. Native graph traversal, mutation staging, durable storage
and the general reference-effect execution boundary remain to be
migrated. The bounded projection is transient and is not a new persisted
representation.

## Bina-owned replacement plans

The opt-in reference policy now has a second export,
`replacement_plan(rows:Bytes)->Bytes`. Each input row is the initial
and final 64-bit value identity of an already authorized field.
For each changed row, Bina returns the ordered four-byte record
`[2,row,1,row]` (disconnect old, connect new). Unchanged rows
produce no operations. The policy is bounded to 256 rows per call;
the adapter splits larger overlays into deterministic batches.

The existing transaction adapter retains the mapping from rows to
actual binding nodes. It validates every planned operation, including
completeness, order, write authority, and the exact target contract,
before committing the private builder. The policy cannot supply
arbitrary edge or node identities. Missing, duplicate, malformed,
or extra edits reject the entire invocation, including any staged
construction and retention. Unretained temporary objects are excluded
before planning. Restoring a field to its initial value is a no-op.

Both selection and replacement now run through the same policy
interface and the same native runner, without a second graph model.
The native contract image contains two exports in fixed order;
old one-export contract images must be regenerated. The original
non-policy execution path remains available. No performance benefit
over the simple host loop is claimed; this migration is for executable
self-hosted graph semantics, with deterministic host verification at
the authority boundary.

Tests compare complete checkpoints for combined construction and
mutation, check malformed plans and atomic rollback, and verify
no-op and temporary release. Both the checked policy and the native
policy process the full 256-row batch, including row index 255.
Graph traversal, fact allocation, write-overlay execution and physical
durability still use the host implementation. General native graph
effects remain unfinished.

## Bina-owned constructor layout

The native reference contract now provides a third export,
`construction_plan(fields:Int,durable:Bool)->Bytes`. It produces
the ordered node allocations and directed links for an object, its
type fact and all required property facts. The plan uses bounded local
slots, not persistent IDs or memory addresses. It preserves the existing
statement/role/binding grammar and allocator order, including the root
link for immediate durable construction. Scoped construction retains
the existing explicit retention behavior.

For 1..32 fields, the host checks the complete layout before allocating
anything, binds external slots only to the already-authorized roles,
class, root, fields and values, and executes the validated operations in
the private builder. Invalid instructions fail closed. The same builder
and transaction commit path serves both hosted and native policies.
There is no additional persisted schema or object store.

We chose one bounded constructor plan instead of individual native
calls per edge or a second graph engine. The host still verifies the
layout, allocates persistent IDs, and commits the transaction; this
is a self-hosted semantic planning step, not replacement of the storage
engine. The native contract image now has three exports in fixed order;
regenerate older images. Tests compare the exact operation sequence
for every supported field count in both retention modes, reject
corrupted layouts before allocation, compare native and checked plans
up to 32 fields, and preserve the earlier end-to-end checkpoint
equivalence and rollback coverage. No speed improvement is asserted.

## Bina-owned semantic fact decoding

The reference contract has a fourth export,
`decode_facts(roles:Bytes,rows:Bytes)->Bytes`. Each row describes
three already-read binding nodes, using their six outgoing endpoint
identities. Bina identifies the value endpoint for each of the
subject, predicate and object roles, independent of endpoint or
binding order. The policy receives at most 64 rows per call and
returns three local endpoint indices per row, never a new identity.

The graph reader remains responsible for bounded adjacency reads
and the plain, unshared statement shape. It verifies each decoded
endpoint against the actual role edge, requires distinct bindings
and nonreserved, nonstatement values, and checks the subject identity.
Ambiguous and qualified facts remain subject to the existing contract
checks. Failed decoding aborts before any transaction is published.
The same decoded facts feed type matching, construction and mutation;
`inspect_property_with_policy` also permits a read-only semantic query
without running a guest transaction. The default reader uses the same
validation without a policy subprocess.

This reuses the existing authoritative graph, semantic fact cache and
native policy runner rather than adding a new query engine or stored
representation. Tests compare reference and native semantic reads,
exercise a full 64-row batch with nontrivial endpoint order and 64-bit
identities, reject malformed output, and preserve atomic transaction
equivalence. The reader still obtains adjacency and enforces budgets
in the Rust host. No general native graph traversal or storage engine
replacement is claimed. The four-export image replaces the previous
three-export policy image; regenerate earlier images.

## Bina-owned transaction encoding

The fifth contract export, `encode_operations(rows:Bytes)->Bytes`,
encodes batches of at most 128 graph operations into the existing
canonical changeset body. The transient transport uses a tag and two
64-bit identity slots; the persistent format is unchanged. The host
adds the operation count and validates the complete decoded sequence
against the authorized changeset before writing any bytes. Symbol
operations remain on the ordinary storage path.

The same commit path handles WAL, delta capture and graph application.
Malformed counts and trailing bytes are rejected before publication.
Tests cover 300 operations across batches, byte-identical portable
deltas, replay, physical WAL writes and reopening, and rejection
without modifying the WAL or checkpoint. The existing CRC, physical
I/O and recovery engine remain in Rust. This is an opt-in self-hosting
step, not a performance improvement claim. Regenerate older policy
images for the five-export contract.

The sixth contract export, `decode_operations`, reverses the canonical
graph operation encoding into bounded fixed-width rows. It rejects
unknown tags, truncated records and batches exceeding 128 operations.
The opt-in commit path checks the native round trip against the
authorized input, in addition to the existing storage validation.
This is a decoder foundation for recovery, not a replacement for WAL
replay or CRC validation. The extra round trip is a verification cost,
not a performance optimization. Regenerate earlier policy images.

## Scoped object lookup (native persistence, hosted runtime)

A checked Bina program can uniquely locate a persistent object by an
authorized property and an opaque value identity, then use the existing
reference operations on that same object:

```bina
import refs.named(name:Bytes)->Ref;
import refs.find(field:Bytes,value:Ref)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Ref {
    let order:Ref=refs.find("amount",refs.named("200"));
    let updated:Bool=refs.set(order,"amount",refs.named("100"));
    order
}
```

`refs.find` also accepts a Ref field selector. It searches only the
explicitly granted slots; a name is resolved among those fields, not
among arbitrary graph objects. Exactly one matching object is required.
An absent or ambiguous match is an error, including when a staged
write changes the result. Such errors roll back the invocation. The
same object identity survives persistence and reopening the store.
The scan is charged against the existing host call budget, and never
grants new read or write authority.

This is the first unique-property lookup on the checked reference
runtime, not a general ORM query engine or native executable feature.
No independent relational table, mapping file, index or storage format
is introduced. Multi-result queries, indexing, ergonomic field syntax and schema
evolution remain open.
The `reference-find.bina` regression exercises construction, query,
update, duplicate rejection, rollback, scoped access, and disk reopen.

### Collection-level authority and automatic member discovery

The hosted runtime now supports one explicit `CollectionGrant` for a
durable root and a class. The root's direct outgoing edges are the
collection membership; fields come from the class's existing
`has-field` declarations. The runtime derives member, field and current
value references from the graph. The trusted host no longer needs to
list every object or repeat each field grant; any additional assignment
values are explicitly supplied. Read-only and writable scopes are
distinct. Unknown, mixed-class or malformed members fail closed, and
the discovery work consumes the same edge budget as the execution.
The underlying typed reference transaction remains authoritative.

This demonstrates object querying without SQL or a second ORM mapping.
It is an explicit bounded collection capability in the hosted runtime,
not yet automatic global class enumeration or a public query service.

### Bounded multi-object queries and transactions

`refs.count(field:Ref,value:Ref)->Int` returns the number of matching
authorized objects (including staged changes); zero is valid. With a
`CollectionGrant`, a declared field is available even for an empty
collection. The field may also be a Bytes name if at least one granted
slot resolves it. `refs.select(field:Ref,value:Ref,ordinal:Int)->Ref`
returns an opaque reference to the zero-based match, in internal object
identity order. The Bytes field form works as above. An invalid or
out-of-range ordinal fails the invocation; it is not a reference handle
and does not grant access. Ordering is not a business sort order. Recompute
selection after changing a matching property, as staged changes affect the
query. Each query charges all authorized slots against the call budget.

The runnable [order persistence example](../examples/order-system/README.md)
creates two distinct orders, counts pending orders, settles them in a
single transaction and verifies identity and state after reopening the
store. If a later write exhausts its budget, neither update is published.
This is a local simulation, not a real payment system.

### Explicit cross-collection relationships

A relationship is a typed reference property, not a foreign-key number or
duplicated value. A trusted host can call
`run_typed_collections_references` with 1–32 explicit collection grants
in one transaction. The older single-collection entry point delegates
to it. Each grant retains its own write flag. The same edge, handle,
slot, call and write limits apply across the combined scope; duplicate
roots and overlapping members fail closed. A visible relationship target
does not thereby authorize reading or modifying that target's fields.

The guest uses existing `refs.get`, `refs.find`, `refs.count` and
`refs.select` on the combined authorized scope: for example, it finds a
customer by tier, finds orders pointing to the customer, and follows an
order's customer reference to read that customer's tier. No new query
grammar, separate object mapping, SQL engine or implicit join is needed.
A global property query matches granted objects with the selected field;
a field shared by multiple classes participates across those classes.

`order_relationships` is a bounded disk-backed demonstration: the host
seeds a customer/order graph and grants read-only customer and writable
order collections. The Bina source selects the unique authorized VIP
customer and marks only that customer's orders paid, in one atomic local
simulation. A second VIP outside the customer scope is not discovered.
This is not a general join optimizer, indexed search, multi-VIP batch,
schema-language declaration, or production payment implementation.
Tests cover forward/reverse traversal, ungranted targets, read-only
fields, overlapping grants, shared work limits, rollback after a staged
write, reopen and repeat without a new commit. Runtime scanning remains
linear in the bounded granted slots; no extra durable index is introduced.


### Collection-scoped creation in the same transaction

`run_typed_collection_creation` adds an explicit durable CreateGrant to the
existing collection-scoped transaction. Its class and root must match a
supplied collection grant. Constructor fields are obtained from that class;
the host does not relist the collection members or fields. A read-only
collection remains read-only for existing objects, even when explicitly
authorized to create a new member. All fields must be initialized exactly once
with allowed references of the declared types. Neither property updates nor
the new object are published on failure.

The fictional [native mall](NATIVE-MALL.md) reserves a single available
StockUnit linked to Product and creates one Order linked to that same unit
and a Request in one commit. An already accepted identical request returns
the original logical decision without new allocation, a conflicting request
or sold-out product leaves the checkpoint unchanged. Tests include failures
after both the reservation and creation have been staged. This reuses the
existing graph and transaction semantics rather than adding table mappings
or query grammar. The pre-provisioned request and discrete stock identities,
linear bounded queries and local cooperating host are sample constraints,
not a production inventory/concurrency claim.

### Standalone relation pilot (ordinary local apps)

A declaration such as `relation holds-duty Employee DutyKind` registers an
independent, multi-valued predicate, not a required Employee field. An operation
explicitly lists `holds-duty` among its existing constants and uses its existing
owner collection scope and write budget. Given visible endpoint references,
`refs.related(owner,predicate,target)` tests a pair; `refs.link` and
`refs.unlink` make it present or absent. Repeated links and absent unlinks
succeed without another durable change. Reads observe staged edits; errors
roll back atomically. A compatible `app-evolve` can add the predicate without
rebuilding old objects or populating empty values. Relation-conditioned
categories are computed from current facts, not stored as copied memberships.
This bounded pilot does not add a dynamic class language or combine relation
operations with point, value-domain, constructor, or artifact modes.
