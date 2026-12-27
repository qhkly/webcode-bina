# Bina local declarative application entry (v1)

A small reusable host adapter eliminates the per-application Rust schema,
fixture, grant/input binding and terminal dispatch in the mall example.
This is a **checked local application declaration**, not new Bina language
syntax or a second ORM. Existing Bina source files still contain the
business decisions. The declaration directly initializes the existing
World graph's nominal types, field contracts, object facts and collection
edges via one installation commit. There is no authored SQL schema or
separate persisted object model; the existing graph remains the authoritative
persistent schema and data. The declaration configures exactly what the
caller can pass and which operation has which authority over that graph.

## Run the same mall

From the repository root:
```sh
cargo build --locked -p binary-grammar-exp --bin bina --example native_mall
D=$(mktemp -d)
target/debug/bina app examples/order-system/mall.bapp "$D" init
target/debug/bina app examples/order-system/mall.bapp "$D" stock tea
target/debug/bina app examples/order-system/mall.bapp "$D" reserve tea req-a
target/debug/bina app examples/order-system/mall.bapp "$D" reserve tea req-a
target/debug/bina app examples/order-system/mall.bapp "$D" orders
```
Every invocation reopens the durable store. The output is compatible with the
original example's one-line JSON (created, already-created, sold-out,
request-conflict, stock and orders). To run the 14-step comparison and
fail-closed regression:
```sh
node --test examples/mall-comparison/compare.test.mjs tools/tests/app.test.mjs
cargo test --locked --workspace
```

The supplied mall is [mall.bapp](../examples/order-system/mall.bapp) and
three actual Bina programs; no app-specific Rust is needed. It binds the same
graph field labels as the original mall; Request's nominal class is named
RequestIdentity to avoid its name being normalized to the request field label.
The old Rust example remains as a regression target, not a dependency of
the new app.

## Exact declaration format

One UTF-8 record per line, whitespace delimited. Blank lines and full-line
`#` comments are allowed. First meaningful line must be `bapp 1`.
Identifiers are ASCII letters/digits/underscore/hyphen, at most 80 bytes.
Normalized graph names (including fields, classes, objects, collection
roots) are globally unique; the vocabulary and fingerprint namespace are
reserved. Each declared field has one nominal class as its value type.
Forward references are checked after parsing; no implicit names are created
for missing references.

```text
bapp 1
class Shelf
class Book located-at:Shelf
objects Shelf north south
object Book one located-at=north
object Book two located-at=north
collection library Book one two
op count count.bina Shelf - library:r - 0 count
```

- `class NAME FIELD:TARGET_CLASS ...`: declares a nominal class and its
  complete field set; no fields is valid.
- `object CLASS NAME FIELD=OBJECT ...`: initializes an object of CLASS.
  Every declared field appears exactly once and its target has the exact type.
- `objects CLASS NAME ...`: shorthand for multiple fieldless objects.
- `collection NAME CLASS MEMBER ...`: named typed collection root; may be
  empty. Membership is explicit; overlapping seed membership is rejected.
- `op NAME SOURCE ARG_CLASSES CONSTANT_OBJECTS SCOPES CREATE WRITES OUTPUT`:
  defines an actual Bina operation. SOURCE is one local .bina filename in
  the declaration's directory (no traversal or symlink escaping). Argument
  classes and constant object names are ordered comma-separated lists or
  `-` for none. Inputs are named declared objects of their exact class,
  not arbitrary node IDs. Constants are appended to inputs in that order.
  Existing runtime input references are **1-based**. In an application,
  repeated argument/constant values occupy their own `refs.input` positions
  but resolve to one canonical object identity, including in point operations.
  This does not duplicate field access, write budgets, or durable identities;
  business rules must reject duplicate requests if they are invalid.
  During additive evolution, an appended constant may name an existing object
  of an existing argument type. It was already admissible as that argument;
  the operation signature, scopes, and budgets remain unchanged.
  A collection may also contain members of a class without fields.
  Such membership does not grant any property slot, and does not change
  the constructor's existing field requirement. SCOPES is a comma-separated
  list of `collection:r` (read-only) or `collection:w` (writable).
  Duplicate/unknown scope roots fail. CREATE is one scoped collection root
  or `-`; a constructor grant does not enable edits to existing read-only
  objects. WRITES is an explicit ordinary field-write budget 0..64.
  Runtime traversal/call budgets are fixed at 16,384 and 4,096.
  OUTPUT is an Int JSON property name, or
  `result=0:sold-out,1:created,...` for an integer result mapping.
  An unmapped result code returns `{"result_code":N}` as a successful
  integer result, not an apparent rollback after the transaction committed.
  Local application operations may declare `text=value` to return a complete
  UTF-8 JSON string in the named property. Their guest return type must be
  Bytes; invalid UTF-8 fails before any graph commit, including operations
  that create or update objects. This does not grant any additional access
  or return reference handles. Existing integer contracts still require Int,
  and an existing declared output contract cannot change during evolution.
  Published interface contracts continue to support integer results only.
  No other implicit host capability is provided.

The example below is sufficient to run the bookshelf declaration above:
```bina
import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
fn main()->Int {refs.count(refs.named("located-at"),refs.input(1))}
```

The core runtime still checks actual graph scope, field types, reads,
staged writes, and constructors at invocation. The generic adapter only
builds and binds the exact existing typed API; it does not introduce a new
transaction mechanism or grant all objects merely because they have names.

## Authority and storage boundary

The trusted local operator selects the declaration and the directory. Its
exact UTF-8 bytes are SHA-256 bound to the initialized store using a reserved
graph symbol. The adapter refuses even a comment-only declaration edit on
that store; a different policy/schema needs an explicitly new store.
Changing a source file changes program behavior but cannot silently expand
the declaration's grants, input classes, constants, constructor or budget.
Permission failures and invalid graph operations leave the durable data
unchanged (verified with before/after file digests). The original typed
engine remains responsible for atomic operation commit. Installation creates
facts and membership edges together using the existing World install; the
existing kernel-metadata installation ordering still applies.

This is not multi-tenant authentication or a tamper-resistant OS sandbox.
A process with raw write access to its storage or binary is outside this
boundary. An owner can authorize a business program to perform permitted
writes; the host cannot infer the owner's intended business policy. The
declaration is not a schema migration tool, and does not track subsequent
object changes or reconstruct the store on each invocation. Source changes
are allowed deliberately under the original grant; there is no code signing
claim. Input identity names are the initial declared seed objects in this
minimal format. Dynamic named-object inputs, multi-object constructor
transactions, automatic migrations, distributed writers, physical power-loss testing,
network serving, and production authorization are not added by this slice.

## Re-measured application cost

Using the same physical nonblank/non-comment application line rule as
[MALL-COMPARISON](MALL-COMPARISON.md), the declared mall uses 19 declaration
records plus 32 Bina reservation lines and 20 Bina query lines: **71
application lines, zero application Rust and zero SQL.** The previous
complete Rust-hosted example used 287 lines (52 Bina + 235 Rust); the
conventional Node/SQLite comparison uses 86 lines with 19 explicit SQL
statements. All three implementations execute the same 14 public
multi-process steps; the adapter's own tests additionally verify rollback,
authorization, declaration binding, exact persisted relationships and
a second unrelated tiny graph schema. This is one concrete example, not
a general productivity ranking.

At the declaration milestone f2290c2, the new generic adapter itself was approximately 452 nonblank/non-comment
Rust lines plus the CLI/module registration, counted as **one-time reusable
host/runtime implementation**, not omitted as if no Rust exists. Engines
and adapter implementation cost are distinct from the 71 per-example lines.
The old host's 235 lines were an example as written, not a proven mandatory
per-app minimum. No comparable timed development or production performance
measurements have been made.

Next assess this entry in AI Studio's normal IDE path before widening the
declaration syntax; use the same checks, a fresh local store and explicit
reverification of authorization.

For a failing Bina operation, the [runtime source diagnostic](SOURCE-DIAGNOSTICS.md#runtime-diagnostics-for-a-declared-local-app)
now locates the actual failing expression and call chain on stderr when
available. Normal JSON results, explicit grants, and rollback remain the same.

## Local concurrent reservation and recovery

Run `cargo test --locked -p binary-grammar-exp --test app_concurrency -- --nocapture`.

The existing OS advisory single-writer lock is held from before WAL recovery
until Store closes. A second process fails fast with a nonzero exit, empty
success stdout and `writer.lock held` diagnostic. Busy is retryable, not
sold-out; there is no automatic queue or concurrent write execution.

The real CLI test starts four independent reserve processes for the last cup
in each of 20 fresh fixture stores. Exactly one order succeeds each round,
cup stock is zero, tea stock unchanged, the winning request is idempotent,
and losing requests return sold-out on retry. Actual arm64 Mac run:
80 initial requests, 20 created, 60 lock-busy, 0 immediate sold-out;
all 60 losing retries returned sold-out. Scheduling may differ.

A separate real child takes the Store lock and writes a simulated incomplete
three-byte WAL header. The app rejects another reservation while locked.
After killing the child, the next process recovers the committed order,
truncates the torn tail and accepts a fresh reservation. The child helper
is marked ignored in the outer harness because this recovery test explicitly
invokes it. Both substantive tests passed.

This verifies local process contention, lock release on death, and one
deterministic torn-tail case. It is not a targeted interruption of a commit
syscall, exhaustive power-loss testing, network-filesystem or distributed
locking, or a throughput benchmark. No runtime changes were required.

### Experimental additive schema evolution (locally validated candidate)

For a plain local app (including declared durable constructors), without
published interfaces, value domains or optimization artifacts, `bina app-evolve old.bapp new.bapp STORE`
is an explicit operator-requested transition, not ordinary app startup.
Existing class fields, seed identities, collection membership, operation input
types, scopes and write budgets must remain compatible. New required fields
need a typed explicit `default Class field object` declaration; omitted
seed values are filled from that declaration (not guessed). New classes can
have their own typed fields, seed objects and collections. Existing classes
can receive new fields and new named seed objects of their existing exact
type. An existing collection keeps its class and every existing member; it
can append only newly declared seed objects of its type. New collections
can use an existing class, but also only admit new seed objects. Moving old
objects between collections or newly granting collection membership to an
old uncollected seed is rejected. Actual runtime-created members remain
unchanged; the live graph and seed bindings are checked even when no field
is added. A new name must not collide with an existing graph symbol.
Existing operations can accept a newly declared object of the same input
type under their unchanged scopes and budgets. This is declaration evolution
for named initialization facts, distinct from ordinary runtime constructors
that add data without changing the declaration.
One WAL change set installs the new definition, seed, membership and default
relations and retargets the current fingerprint alias on the same application
identity. Existing object IDs and stored values are not replaced. Default targets
are discovered from validated live instance relations and actual collection
membership, not only the declaration seeds. The existing 1024-default-fact
atomic materialization budget applies to the actual population; an oversized
transition refuses before any durable changes.
See [dynamic-object evolution](LIVE-DYNAMIC-EVOLUTION-PILOT.md).

For a controlled experiment, the optional command flag `--shared-defaults`
uses the same explicit `default Class field object` declaration but records
one field-level default relation instead of a fact per existing instance.
A typed read inherits it unless there is an explicit override. Constructors
can omit a defaulted field, and setting an override back to the default
removes its plain checked property statement. Raw graph traversal sees
the single default relation and explicit overrides; typed queries resolve
effective values. Existing declarations without this mode behave as before.
See [10,000-instance shared defaults and SQL comparison](SHARED-DEFAULT-RELATION-PILOT.md).
A repeated exact transition is a no-op; an old declaration cannot be used as
the current one. No optional-field semantics, general schema migration,
permission subsystem, distributed migration, or source-code signing is added.
Mac ARM64 local acceptance on the isolated candidate: five
`app_evolution` CLI tests passed, including original node identity/relations,
two successive upgrades, new related entities with collection membership,
a new subgraph referencing an existing value without modifying an old class,
explicit defaults, old binding rejection, idempotence, persisted operation
results and simulated torn-WAL recovery. Related existing language/service
tests: 49 passed (one explicit child-process helper ignored); storage tests:
15 passed. No failures. This is not full cross-platform validation or a release.
See [the three-version comparison](RELATION-EVOLUTION-COMPARISON.md).

### Exact text values are first-class relation endpoints

`text-domain` keeps the historical compact graph layout for existing short
text. Longer text uses a private ordered chain of compact byte chunks behind
one value identity. Exact UTF-8 bytes, not a digest, determine equality within
the declared domain. Distinct business objects may reference the same textual
value; separate domains do not share value identities. No migration of existing
short values or new source declaration is required. The older runtime cannot
read the new extended representation. The current bounded domain traversal
budget and nonempty non-NUL UTF-8 contract still apply; this removes the fixed
15-byte identifier limit, not the need for resource limits. Explicit slice and
segmented sequence operations retain their 15-byte chunk contract.

### Exact lookup and authorized value readback together

For a local read-only text-domain operation, compose the existing records
`value-use operation domain 0 -` and `value-read operation domain`.
Both must name the same domain; their order does not matter. This explicitly
grants the ordinary (one to four) exact inputs and their lookup, plus
`keys.bytes(Ref)->Bytes` of already visible references within that domain.
For example, locate a device by its exact serial relation and read its
measurement value via a granted field in the same operation. The measurement
need not be an input. The complete text value uses the existing exact value
limit, not the 256-byte slice-input limit. The guest need not scan records
or split the value into fixed chunks. Unknown or ambiguous object lookups
remain subject to the ordinary relation query rules.

No ordinary writes, interning, constructors, slice operations, remote
interface, other domain, or invisible reference become authorized. Existing
standalone `value-use`, `value-read`, and `value-query` grants retain their
previous behavior. A combined binding can survive additive schema evolution
only unchanged; adding readback to a previously exact-only operation is not
silently granted by evolution. This is exact text, not a new scalar numeric
storage representation.

### Additive evolution with exact dynamic identities

Existing key/text-domain layouts and existing operations' value bindings
must remain unchanged. Exact-value uses may coexist with an additive ordinary
field upgrade. Static shared defaults also apply to constructors that bind
dynamic identities; dynamic identity fields themselves remain explicit.
An exact lookup with zero new-value quota may update ordinary properties
under the existing writable collection scope. The dynamic identity slot
remains read-only, including when another valid identity is supplied.
Slice/sequence/readback-specific value-use modes are not covered.

### Dispatch against the persisted declaration

`bina app-current STORE OPERATION OLD.bapp NEW.bapp -- INPUTS...` accepts
an explicit list of 1–16 candidate declarations. The runtime chooses the
one already bound to the existing store and executes the operation once
under the same exclusive store lock. No probing business query, automatic
upgrade, or new store creation is performed. Missing or multiple matches
fail closed. Initialization and evolution remain explicit.
Add `--raw-text` before the declaration list to pass ordinary text arguments
directly. The active declaration identifies their type; legacy hex-wire calls
remain unchanged and a literal `text:` prefix is not interpreted as wire input.

### Experimental point operations

For a plain local operation that only reads/writes the supplied objects,
add `point operation-name` to the declaration. Existing collection scopes
still determine access: the runtime checks each explicit argument/constant
against actual root membership and validates that member's field/type
relationships. Values reached by a field can be returned, but do not become
additional property owners unless explicitly supplied and in scope.

Only typed `refs.input/named/get/set` and explicitly granted durable
`refs.create(field,value,...)->Ref` imports are accepted. A point constructor
creates new members under its declared collection without exposing preexisting
members not explicitly supplied. The existing per-operation creation quota,
field/target type checks and atomic commit remain in force. Full-collection
`find/count/select/rows/snapshot`, positional numeric get/set, published
interfaces, value domains and cached authority are not available in point mode.
There is no silent fallback to a full grant. An ordinary operation without the
marker retains the original complete-collection semantics and validation; point
mode validates the selected subgraph, not unrelated rows. Edge and call budgets
are unchanged. The graph maintains an optional bounded in-memory join index
for exact role/marker relationships; it is rebuilt from the graph, not stored
as another data format.

See [10,000 durable dynamic records](DYNAMIC-RELATION-DATA-PILOT.md).
Additive evolution also supports these runtime-created records within the
existing bounded default-materialization budget (see the evolution section).

A point marker can be added through `app-evolve` without changing a class or
rewriting old data; an existing marker cannot be removed by additive evolution.
See the [500-device proof and limitations](POINT-OPERATION-PILOT.md).

### Scalar aggregate execution

A plain local read-only full-collection operation whose program imports only
`refs.input` and `refs.count(Bytes,Ref)` automatically uses a bounded,
revision-specific relation count index. Every granted member and field is
validated, but no per-row object grant is created. Repeated counts on the
same revision reuse the index; successful writes invalidate it. Point
operations cannot use full-collection counts. Legacy implicit input ordinals
continue through the ordinary projection. Internally this is a scalar
execution optimization, not a new language feature or a wider handle limit.
See [10,000-member count evidence](SCALAR-RELATION-COUNT-PILOT.md).

### Relation-derived record results (local application)

An operation can declare `record=result` instead of an integer, enum, or text result.
Its program returns Bool and invokes `result.record` exactly once with alternating
UTF-8 key and scalar value (Int, Bool, or UTF-8 Bytes) arguments. Example:

```
import result.record(k:Bytes,v:Bytes,k2:Bytes,v2:Int)->Bool;
fn main()->Bool {result.record("name","设备甲","count",1)}
```

The CLI returns `{"result":{"name":"设备甲","count":1}}`. This is an ephemeral
projection of values read or computed by the program within one invocation,
not a stored object, identity, new relation, or change to the graph format.
Fields are chosen explicitly by the caller's program. Existing relationship
authority still governs all reads. A record permits at most 32 unique nonempty
UTF-8 keys (256 bytes each); text uses the existing bounded Bytes type.
Invalid values, duplicate keys, absent or repeated record construction, or false
return fail before commit. Old result contracts are unchanged. Record outputs
are local app contracts, not yet published interface contracts.

Compatible local operation-only declaration changes may evolve the existing
application without adding a schema field. New independent value domains may
also be installed additively using the same initialization layout, while
existing domain identities, encodings, and operation bindings remain unchanged.
A new domain may use a newly introduced value kind or share a compatible
established value kind; unrelated old kinds are not reinterpreted as value
layouts. Read-only value readback and record projection may be introduced in the
same upgrade. Existing operation signature, scope, creation, output and write
budgets remain subject to the existing compatibility checks.
