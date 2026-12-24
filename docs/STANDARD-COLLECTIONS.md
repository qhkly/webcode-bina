# Standard containers: local Int collections

## Physical containers and the logical relation graph

Bina's graph is still the authoritative persisted relationship representation.
The current Graph implementation uses a Rust HashSet of node IDs, and
HashMap of IDs to BTreeSet adjacency in both directions
(`crates/binary-core/src/lib.rs`). The Store combines graph, symbols,
WAL, snapshots and single-writer persistence. The typed reference host
grants and stages actual graph-property edits within one invocation;
`refs.count/find/select` currently scan granted slots (including staged
edits) and charge the slot count against the same operation budget
(`reference_io.rs`). They are not a random-access vector or a secondary
value index.

The existing language types are Int, Bool, Bytes and Ref; Bytes uses
Arc<[u8]> with a 65,536-byte limit. Byte indexing directly accesses one
element; slicing copies the selected bytes and appending duplicates the
original data. There was no language Vec, Map, Set, Deque or generic
template type. Do not emulate a growable stack with repeated Bytes copies
or encode its elements as persistent graph edges.

The first separate local container host stores actual mutable Rust
Vec<i64> values, not graph nodes. It provides a vector and, via push/pop,
a LIFO stack. Point lookup/update and len are O(1); pop from the end is
O(1), push is amortized O(1) with occasional reallocation. Reading a
range by k point lookups costs O(k), not O(1). A future middle insert or
remove must shift elements, O(N), and is intentionally absent today.
These are structural complexity properties of the actual Rust Vec storage
and direct indexing; interpreter/host overhead and runtime benchmarking
are separate. Map/Set/Deque/Queue now share the same local arena, using
standard Rust containers as described below. No persistent relationship
indexing is claimed. A persistent relation index is separately committed with its
graph state, preserving transaction visibility and scoped permissions.

## Actual runnable API

```bina
fn main()->Int {
    let values=vec.new();
    let a:Bool=vec.push(values,7);
    let b:Bool=vec.push(values,9);
    let c:Bool=vec.set(values,0,42);
    vec.get(values,0)+vec.pop(values)
}
```

Copy this example and run `bina run example.bina` (returns 51).
The [existing explicit-import vector template](../examples/collections/vector.bina)
works unchanged. [Prelude example](../examples/collections/prelude.bina)
uses array, vector and queue without import declarations (returns 12). The explicit diagnostic entry
`bina run-collections example.bina` is also available, but everyday source
execution does not need it.
Indices are zero-based. Push and set return true on success; invalid
indices, empty pop, wrong type/signature or resource exhaustion fail
the invocation with a diagnostic. Shared limits: 64 local containers and 65,536
total live entries (one map pair is one entry); the existing checked runtime fuel also applies.
Aliasing a local vector shares its mutation, while separate new vectors
are independent. No deletion of a live handle during an invocation;
pop removes an element, and all containers are reclaimed at invocation
end even after failure.

This is a small hosted library, not built-in generic Vec syntax or a
new persistent Ref type. The existing opaque Ref value is reused only
within this isolated source/checked IR execution host. There is no Int-to-Ref cast,
no external handle input, no Ref result, no graph/IO imports, and no
persistent host is mixed into the invocation. The ordinary source frontend now supplies only referenced standard collection
imports that are absent from explicit declarations, using the exact same signature
table as the arena whitelist. Explicit declarations (including wrong signatures
which the hosted entry must reject) are never silently replaced. No whole library
is imported: pure programs with no collection call retain zero imports.
`let values=vec.new()` omits the type only for a direct recognized standard
constructor; it lowers to the old local Ref binding and the existing checker
checks the real initializer. It is not a general inference system or a
kind-specific nominal type; the arena still checks the exact handle kind.
Unknown qualified calls, wrong argument types, mixed host imports, and
Ref escape remain rejected. The checked graph and BINAIR01 package contain
the synthesized explicit import signatures and use the very same host path.
No native or strict self-hosting capability is added. Ordinary `bina run` on a source file
(`.bina` or `.bpl`) selects the local container host only when the import set
is nonempty and every declared import matches its exact whitelist.
Pure programs run as before; an unknown or wrong-signature import
(even mixed with valid container imports) keeps the old unresolved-import failure. It does not grant graph/IO,
even if the unauthorized import is unused. A directly supplied, validated checked IR package (BINAIR01) now enters
the same restricted path; saved graph snapshots, dependency-linked package
store calls and native images cannot. `check-json` still reports the local import
count because it is a local type-check contract, not a runtime result.
Local handle numbers are not durable
identities. Pure native build, application graph host and strict
self-hosting source compiler are not extended with this capability.
The graph still represents a checked program's semantics, but the
runtime's working container data is physical Rust storage.

## Readable while syntax (same IR)

Old syntax continues to work:

```bina
fn main()->Int {while i:Int=0;i<42{i+1}}
```

The reference source frontend also accepts:

```bina
fn main()->Int {
    while (i:Int=0; i<42) {
        next: i+1
    }
}
```

Parentheses and the explicit `next:` label are independently optional.
The next-state expression may contain existing let bindings, calls and
conditionals. It is evaluated once per true iteration, and the loop
returns the final state. It is not arbitrary mutable assignment, break,
continue or multi-state syntax. Both spellings generate the same graph
and compiled package; the same interpreter and native code generator
run the resulting IR. The strict direct Bina compiler's experimental
source grammar was not expanded; use the ordinary checked frontend.
A wrong next-state type is located at the actual failing expression.

Real examples: [brackets.bina](../examples/collections/brackets.bina)
uses a mutable vector stack to match three bracket kinds, rejecting
mismatches, premature closing and unclosed opening characters;
[primes.bina](../examples/collections/primes.bina) uses trial division with `n % candidate` and `candidate <= n / candidate`
to avoid multiplication overflow. For positive signed 64-bit input, trial
division takes O(sqrt(n)) constant-width integer operations, subject to
the runtime’s existing execution limits; it is not a performance benchmark. Both return true when their fixture cases
pass. Run:

```sh
cargo build --locked -p binary-grammar-exp --bin bina
target/debug/bina run examples/collections/brackets.bina
target/debug/bina run examples/collections/primes.bina
cargo test --locked -p binary-grammar-exp --test collections_cli
cargo test --locked -p binary-grammar-exp --lib collections::tests
```

The tests cover the actual CLI, valid/malformed vectors, limits,
isolation of two vectors, aliases, wrong signatures, graph import denial,
non-escaping handles, source span, old/new graph and package equality
and native execution of the pure loop program. The general standard
container design deliberately remains a small host layer, not a rewrite
of the ownership or lifetime model.

### Checked IR package execution
The same source can be compiled and run without a custom Rust host:
```sh
bina store-file examples/collections/vector.bina vector.bnet
bina package-compile-ir vector.bnet vector.bpk
bina run vector.bpk
```
Expected: `51`, exactly as ordinary source run. This uses existing checked
BINAIR01 serialization/validation, not native BPK objects. The explicit
`bina run-collections vector.bpk` diagnostic entry also works. Each invocation
creates a fresh arena; no external handle input or Ref output, graph authority,
IO or dependency linking. Unknown imports or mixes containing an unsupported import are rejected even when
unused; exact imported signatures only. File loading is bounded to the existing
64 MiB checked decoder limit and rejects symlinks/nonregular files. Pure checked
packages still execute without a host. Malformed/foreign packages fail closed.
Native builds and package-store execution remain unchanged. Compiled checks
cannot report source spans because the checked package does not contain the
original source map. Vector errors retain the same categories (out-of-bounds,
empty pop, handle escape). Dynamic Vec is not a fixed-length array type.

### Standard Int collections in the same arena

All aliases are exact, explicit typed imports. Each has
`len(c:Ref)->Int`; constructors are `new()->Ref` except fixed `array.new(length:Int,initial:Int)->Ref`. Other operations below use the Ref as
the first argument (all key/value types are Int). A Ref from another kind
is rejected at runtime before mutation; no external input/return of an
opaque handle. Multiple *authorized* container kinds can be used in one
program; participating imports from the graph or I/O hosts are rejected.

| Alias | Remaining exact operations | Rust storage and structural complexity |
|---|---|---|
| `array` | get(c,index)->Int; set(c,index,value)->Bool | Box<[i64]> fixed length, O(n) initialization and O(1) indexed read/write/len; no resize or push/pop |
| `vec` | get(c,index)->Int; set(c,index,value)->Bool; push(c,value)->Bool; pop(c)->Int | Vec; O(1) indexing/pop, amortized O(1) push (reallocation worst O(N)); LIFO stack |
| `hashmap` | contains(c,key)->Bool; get(c,key)->Int; set(c,key,value)->Bool; remove(c,key)->Bool | HashMap; expected/average O(1) lookup/update/delete, insertion amortized, pathological worst O(N); no order API |
| `treemap` | same as hashmap, plus lower_bound(c,key)->Int | BTreeMap; O(log N) operations and first range position, deterministic signed Int order |
| `hashset` | contains(c,key)->Bool; insert(c,key)->Bool; remove(c,key)->Bool | HashSet; expected/average O(1) lookup/insert/delete, insertion amortized, pathological worst O(N); no order API |
| `treeset` | same as hashset, plus lower_bound(c,key)->Int | BTreeSet; O(log N) operations and first range position, deterministic signed Int order |
| `deque` | push_front(c,value)->Bool; push_back(c,value)->Bool; pop_front(c)->Int; pop_back(c)->Int; front(c)->Int; back(c)->Int | VecDeque; amortized O(1) push either end, O(1) pops/peek (occasional reallocation O(N)) |
| `queue` | push(c,value)->Bool; pop(c)->Int; peek(c)->Int | VecDeque; FIFO, same bounds as deque |

`map.get` for a missing key fails, never silently returns zero; use
`contains` if absence is expected. `map.set` returns true on success
and overwrites an existing value; `remove` is true if an item existed.
Set insertion is true only for a new key and removal only for an existing
key. Empty pop/peek fails. Ordered lower_bound returns the **key**, not
the map value: the smallest key equal to or greater than the requested key,
or an explicit diagnostic if there is none. It uses the underlying
`range(key..).next()`; a future k-result range operation would cost
O(log N + k), but returning multiple keys is not provided yet. No hash
iteration order or timings are guaranteed.

A single arena owns at most 64 live handles and 65,536 total live entries
across all eight kinds; a map key/value pair is one entry. Overwrite and
duplicate set insertion do not increase the count, removal/pop releases an
entry; an insertion rejected by the shared limit leaves the old container
unchanged. This is a logical entry limit, not an exact heap byte limit:
capacity and Rust collection overhead remain implementation details.
The existing interpreter fuel/call-depth limits also apply, and all
arena memory is dropped at the end of each invocation (success or failure).
There is no general deallocation, persistent Ref, compile-time sized array syntax,
generic key/value type, or native collection ABI in this slice. Fixed arrays have
a runtime-selected immutable length and mutable Int cells.

Actual runnable examples, each returns true:
- [array.bina](../examples/collections/array.bina) demonstrates fixed-length
  initialization, indexed updates, alias sharing, independent arrays and sum.
- [frequency.bina](../examples/collections/frequency.bina) counts duplicate
  integers, updates values, and exercises hash-set membership.
- [ordered.bina](../examples/collections/ordered.bina) inserts unsorted
  signed keys; verifies exact and in-between lower bounds, removal and
  duplicate behavior for both tree collections.
- [queue.bina](../examples/collections/queue.bina) exercises FIFO ordering,
  interleaved enqueues, and both deque ends.

The CLI test compiles each through source -> graph snapshot -> existing
checked IR package, runs both entry points and compares actual results.
Tests include missing values, empty queue/deque, wrong handle kind,
forbidden hash ordering, invalid signatures/mixed external imports,
no Ref escape, malformed package, repeated invocation and the unchanged
native import rejection. A separate unit test fills the shared arena
across kinds, verifies replacement/duplicate insertion at capacity,
rejects growth, removes and reinserts, and checks the shared handle cap.
These verify functionality and boundary behavior, not performance timing.


### Fixed-length Int array

```bina
import array.new(length:Int,initial:Int)->Ref;
import array.len(a:Ref)->Int;
import array.get(a:Ref,index:Int)->Int;
import array.set(a:Ref,index:Int,value:Int)->Bool;
fn main()->Int {
    let a:Ref=array.new(3,7);
    let changed:Bool=array.set(a,1,21);
    array.get(a,0)+array.get(a,1)+array.len(a)
}
```

Returns 31. The array owns exactly three Int cells, each initialized to 7.
Length is chosen at creation and immutable thereafter; storage is a boxed
slice, not a growable Vec interface. Zero length is valid; negative lengths
fail, and creation is refused before allocating if it exceeds the shared
remaining entry budget. Initialization costs O(n) and indexed reads/writes
and length lookup are O(1). Bounds are zero-based, negative or out-of-range
indices fail without mutation. Passing an Array Ref to `vec.push` is a
kind mismatch, not a resize. There is no array push/pop import. Both source
and directly loaded checked IR packages use this same arena and whitelist.
Compiled package diagnostics do not invent original source positions.
`array.bina` and boundary fixtures exercise both actual CLI paths; a
mixed-capacity unit test verifies creation budgets, empty allocation, writes
at full capacity, rejected growth without side effects, and released queue
capacity reused by a new array. Native compilation rejects these imports;
generic array types, list literals and compile-time lengths are not claimed.

### Prelude decision and acceptance

Choose ordinary qualified calls with on-demand precise imports instead of a
large implicit import block or a second runtime. This preserves inspectable
checked contracts, graph semantics and capability boundaries; only source
notation changes. Existing explicit imports and annotated variables work
unchanged. The import signature table is shared by both name resolution and
the Arena capability checks. Local runtime operation complexity is unchanged.
CLI tests remove the explicit declarations from all six existing collection
examples, compare the implicit and explicit signatures and source/checked
package execution, verify no imports for ordinary scalar/byte programs, and
check unknown names/diagnostics, explicit signature mismatch, mixed hosts,
wrong types, Ref escape and native refusal. Nominal container types, general
generics, native ABI and foreach are separate work.

### Fixed Array fold (ordinary hosted source and checked IR)

A fixed Array created locally with `array.new` can be traversed without
manually maintaining an index or a separate mutable accumulator:

```bina
fn main()->Int {
    let values=array.new(3,4);
    let changed:Bool=array.set(values,1,5);
    for item in values with total:Int=0 { next: total+item }
}
```

The result is 13. `item` (Int) and `total` (Int, Bool or Bytes) are
lexical bindings within the body. The initial expression is evaluated
once, before the loop; the `next:` expression must return the same
accumulator type. Its final value is the expression result. Empty arrays
return the initial value. A Bool accumulator becoming false never
implicitly breaks the loop. The fixed Array is traversed left to right;
length is read once and the present element value is read exactly once
per iteration. Mutating an element through a checked alias is allowed,
so future iterations see its then-current value. This is not a snapshot.
It cannot resize the fixed Array.

This narrow feature deliberately requires a local binding demonstrably
created by the exact standard `array.new` import (or a lexically proven
alias). Vec is supported separately with the protected behavior below;
unknown Ref and references returned from arbitrary functions are not guessed
to be Arrays. Both graph lowering and checked-IR decoding
validate origin and exact len/get imports; the host independently checks
the actual handle kind. The graph uses the additive `array-fold` op and
BINAIR01 reserves new checked expression opcode 11: old opcodes and
legacy packages retain their existing encoding, old readers reject the
new opcode. The runtime maintains the iteration index and accumulator
directly: no temporary collection, no recursion, no copied input.
Traversal is O(N) plus the actual work of the body; loop and host-read
fuel are both charged against existing invocation limits. Native objects,
and strict Bina-owned writer/type policy remain unsupported.

The earlier alternative of emulating this with a one-cell hidden Array
would consume user container capacity and obscure ownership; recursion
would exhaust the existing call-depth budget; treating a Boolean step
as a break would change ordinary fold semantics. This specialized,
checked expression is deliberately smaller and safer than adding
arbitrary mutable states. The test suite checks source, stored graph and
checked package parity, alias writes, nested/scoped folds, type errors,
unproven Ref, mismatched collection kind, forged same-signature import identity, empty input,
all iterations with false accumulator, exact invocation counts, and
fuel exhaustion. Run the executable fixture with
`bina run examples/collections/array-fold.bina` (13).

### Ordinary fixed Array foreach

When no explicit accumulated state is needed, use the simpler form:

```bina
fn main()->Int {
    let values=array.new(4,3);
    let alias:Ref=values;
    let count:Int=for item in alias { array.set(values,3,item+1) };
    count*10+array.get(values,3)
}
```

Expected 45: each of the four elements is visited, including the last
element after earlier writes. The body executes exactly once per item,
and its scalar result (Int, Bool or Bytes) is deliberately ignored. The
expression returns the number of completed visits (Int), or 0 when
empty. False is not a break. Errors fail the evaluation, rather than
returning a partial success count. No general mutation, break or
continue is implied. The body may perform existing checked local Array
operations; aliases and current-value semantics are the same as fold.
The item is lexical to that body.

The source graph has an explicit `array-foreach` operation (with internal
count/discard identities inaccessible to source code), which lowers to
the already validated ArrayFold plus a scalar let to discard the body
result and increment the count. This requires no new bytecode opcode,
hidden container, copying, recursion, or new host permissions.
The previously generated pure and fold package bytes remain unchanged.
Array origin, lifetime, host and fuel rules remain identical. Unknown
Ref and Ref-valued bodies are rejected in this hosted subset; native
and strict Bina-owned compilation remain unsupported.
Run `bina run examples/collections/array-foreach.bina` (45).

### Protected dynamic Vec iteration

A local Vec created with `vec.new` (or a provable local alias) supports
the same ordinary fold and foreach syntax. For example:

```bina
fn main()->Int {
    let values=vec.new();
    let first:Bool=vec.push(values,3);
    let second:Bool=vec.push(values,5);
    for item in values with total:Int=0 { next: total+item }
}
```

Expected 8. The foreach fixture returns 25 after updating the second
element through an alias. Length is read once, current elements are read
in order exactly once, and false scalar results never stop traversal.
Like Array, empty Vec returns the initial state or count 0; the caller
may mutate an element with `vec.set` and later iterations read its
current value.

Structural changes are different: from just before the first length
read until completion/error, the invocation-local Arena guards the
actual Vec handle against `vec.push` and `vec.pop`. This includes all
aliases, calls and nested traversals. An attempted resize fails before
mutating the Vec, even a pop followed by push that would restore the
same length. Nested traversal of the same Vec increments the protection
count, and both success and error (including exhausted fuel) release it.
Other, non-traversed Vecs can grow or shrink. The initial accumulator
expression runs before the guard; after iteration completes ordinary
resize is permitted again. No copying, recursive traversal, additional
collection, durable graph mutation, or reallocation is needed.

Both the source graph and checked package validate the exact constructor
origin and matching len/get imports, not simply Ref or equal signatures.
The same existing checked opcode 11 is used, distinguished by the
validated import pair. Old pure/Array package bytes remain unchanged;
an Array-only reader explicitly rejects a Vec import pair. Hosts that
support the old collection imports without implementing the trusted
structural guard fail closed on Vec traversal. No extra standard import
or external grant is exposed by the guard. Unknown Ref, mismatched
kind, other collection kinds, native and strict Bina-owned compilation
are not supported here. Tests cover the true source/graph/checked
execution, precise read counts, current-value alias writes, nested
traversal, zero iterations, guard cleanup after structural error/fuel,
permission denial and an explicit old expression layout/wide/deep gate.

Run `bina run examples/collections/vec-fold.bina` and
`bina run examples/collections/vec-foreach.bina`.

### Local decimal integers and UTF-8 text (Bytes)

The same ordinary-source/checked-IR prelude provides these exact local,
IO-free imports. It does not introduce a String type; Bytes remains an
immutable byte sequence of at most 65,536 bytes. In the ordinary source
frontend a quoted literal is Bytes sugar (at most 28 UTF-8 bytes, no
escapes). Use hex literal Bytes for arbitrary binary content.

| Function | Meaning |
|---|---|
| int.parse(value:Bytes)->Int | Strict ASCII decimal `[+-]?[0-9]+`; leading zeros and -0 allowed, whitespace/empty/invalid syntax errors, signed 64-bit overflow separately diagnosed. |
| int.format(value:Int)->Bytes | Canonical ASCII decimal with no leading plus or padding; handles MIN/MAX. |
| utf8.valid(value:Bytes)->Bool | Rejects malformed Unicode encoding as false. |
| utf8.len(value:Bytes)->Int | Count Unicode scalar values, not bytes or grapheme clusters. |
| utf8.at(value:Bytes,index:Int)->Int | Zero-based scalar index; returns its Unicode code point. |
| utf8.slice(value:Bytes,start:Int,end:Int)->Bytes | Half-open scalar range, one validated scan and bounded copy; empty range at end is valid. |
| utf8.from_codepoint(value:Int)->Bytes | Valid Unicode scalar to UTF-8 bytes; rejects negative, surrogate and above U+10FFFF. |

Invalid UTF-8 (including overlong, truncated and surrogate encodings) is an
error for len/at/slice; negative/out-of-range indexes and reversed slices
are errors. No implicit normalization, grapheme segmentation, or case
conversion. A Chinese ideograph and emoji each count once as scalar values;
a base letter and combining accent count twice. Existing byte_len/byte_at/
byte_slice continue to count raw bytes. Text validation, scalar counting,
index and slice scan are O(n) in input byte length; repeated scalar indexing
can be O(n²), not O(1). Decimal parsing is O(n); formatting and scalar
encoding are bounded by 20 and 4 bytes respectively.

The existing evaluator limits remain unchanged. A separate fresh local-host
text work budget is 64 times Bytes::MAX_LEN (4 MiB) per invocation, counting
conservative byte work: valid 1x input, len/at 2x, parse/slice 3x (including
validation/scan/output copy), format 20 and codepoint encoding 4. Exceeding
the budget is an explicit error before the operation; it is not a global
heap limit. Local operations never read files/network or attach graph
authority. Legal collection and text imports can mix; unsupported/forged
signatures deny the whole invocation, even unused. Ordinary source and
directly loaded checked BINAIR01 packages share the exact signature table
and evaluator. Native builds and strict self-hosted source prelude not
supported; existing pure programs remain unchanged.

Run `bina run examples/collections/text.bina` (true), or store-file,
package-compile-ir and run its checked package. The CLI regression checks
MIN/MAX, malformed decimal/UTF-8, Chinese+emoji+combining scalars, byte
versus scalar lengths, slice bounds, unknown imports and mixed permissions;
the budget unit test exercises maximum-sized inputs. No source location
is fabricated for compiled IR diagnostics.

### Non-throwing checks for expected missing/invalid values

`int.valid(value:Bytes)->Bool` runs the same checked ASCII-decimal parser as
`int.parse`: syntax/overflow return false; matching signed-i64 data returns
true. This is not a catch-all: unknown imports, invalid types and exhausted
text work budget are errors. It charges the same work as parse.

`treemap.has_lower_bound(c:Ref,key:Int)->Bool` and
`treeset.has_lower_bound(c:Ref,key:Int)->Bool` check whether a key equal to
or greater than the argument exists using `range(key..).next()`. Empty or
above-maximum range returns false, otherwise true; O(log N), with no
sentinel. Wrong handle kinds still fail. The existing `lower_bound` remains
an explicit error for a missing range, and hash containers do not expose
these ordered operations.

See `examples/collections/guards.bina`, which runs the same on source and
checked IR packages.

### Typed Bytes collections

These two explicit aliases complement, rather than change, the existing
Int collection APIs. They use the same ordinary frontend prelude and
exact typed imports. They are not generic type syntax or a String type.

| Alias | Exact operations |
|---|---|
| vec_bytes | new()->Ref; len(v:Ref)->Int; get(v:Ref,index:Int)->Bytes; set(v:Ref,index:Int,value:Bytes)->Bool; push(v:Ref,value:Bytes)->Bool; pop(v:Ref)->Bytes |
| hashmap_bytes_int | new()->Ref; len(m:Ref)->Int; contains(m:Ref,key:Bytes)->Bool; get(m:Ref,key:Bytes)->Int; set(m:Ref,key:Bytes,value:Int)->Bool; remove(m:Ref,key:Bytes)->Bool |

Example: `examples/collections/bytes_containers.bina` builds a list of
Chinese words, an emoji, empty Bytes and non-UTF8 bytes; counts occurrences,
including equal contents from different allocations; and checks updates,
lookup and removal. Run it as ordinary source or through
store-file -> package-compile-ir -> run, both return true. For example:

```bina
fn main()->Int {
    let words=vec_bytes.new();
    let counts=hashmap_bytes_int.new();
    let p:Bool=vec_bytes.push(words,"中文");
    let q:Bool=hashmap_bytes_int.set(counts,vec_bytes.get(words,0),1);
    hashmap_bytes_int.get(counts,byte_concat("中","文"))
}
```

A Bytes value is immutable Arc-backed storage. Cloning it is O(1) sharing,
not copying content. Indexed get/set/len and pop are O(1); push is
amortized O(1). Map keys compare and hash exact bytes (including invalid
UTF-8 and embedded zeros), not allocation identity; no implicit
normalization or case-folding, so composed and decomposed characters
can be different keys. Check UTF-8 explicitly if the application needs
it. Map lookup/insert/remove cost O(k) hashing for a k-byte key plus
expected constant probes; pathological collision behavior may cost O(N*k).
Growth can also rehash stored keys. No key ordering is exposed. Missing
key, empty pop, invalid index/signature, and wrong handle kind fail
explicitly. Replacement of an existing key changes only its Int value;
no implicit zero for missing keys.

Both kinds share the existing 64-container/65,536-live-entry limit.
There is an additional 4 MiB **logical retained Bytes payload** cap:
one charge per stored vector slot or distinct map key equal to its
byte length, even if slots share an Arc. Integer map values contribute
one existing entry, not additional Bytes. Replacing a vector slot
checks the net delta before mutation; popping/removing releases the
logical charge. Duplicate map keys do not increase it. Failed capacity
checks do not change stored values. This is not a physical heap cap,
nor is it a guarantee that Bytes returned from a pop are deallocated:
other references may share the payload. Each invocation discards its
entire local arena. The independent per-invocation hash work budget is
16 MiB (four times the retained-byte cap): charge query key bytes+1
per requested hash, and reserve all existing key bytes and entries
before known hash-table growth. It bounds requested key/rehash work,
not exact CPU or adversarial collision comparisons. Failed operations
may consume already reserved work, but cannot mutate data on a rejected
budget check. The existing per-value 64 KiB and evaluator fuel bounds
remain unchanged.

Typed handle kinds are distinct from the Int counterparts; Bytes
results are allowed, Ref results/external handles remain forbidden.
Just like Int collections, checked package imports are validated in
their entirety. Explicit stdio execution can combine the same arena
with the already-authorized io imports; ordinary run still rejects
IO, graph and unknown imports. Native builds, strict self-hosted
prelude, Bytes foreach/fold, generic types and ordered Bytes maps
are not claimed. No new IR/ABI or dependency is introduced.

The CLI tests exercise text/binary keys, source/checked package parity,
different Arc content equality, capacity failure, unauthorized/mixed
imports and native rejection. Unit tests measure logical cap charging,
replacement/pop/remove release and no mutation on exhausted hash
work. The explicit stdio pipe test echoes Chinese/emoji through the
Bytes vector and map and returns a count; ordinary run rejects it.
