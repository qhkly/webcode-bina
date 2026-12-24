# Standard containers: first local Vec/Stack slice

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
are separate. No Map/Set/Deque or persistent relationship indexing is
claimed. Next add Map/Set/Deque using standard Rust collections with
defined ordering/iteration and resource limits, only when real examples
need them. A persistent relation index is separately committed with its
graph state, preserving transaction visibility and scoped permissions.

## Actual runnable API

```bina
import vec.new()->Ref;
import vec.len(v:Ref)->Int;
import vec.get(v:Ref,i:Int)->Int;
import vec.set(v:Ref,i:Int,x:Int)->Bool;
import vec.push(v:Ref,x:Int)->Bool;
import vec.pop(v:Ref)->Int;

fn main()->Int {
    let values:Ref=vec.new();
    let a:Bool=vec.push(values,7);
    let b:Bool=vec.push(values,9);
    let c:Bool=vec.set(values,0,42);
    vec.get(values,0)+vec.pop(values)
}
```

Copy the [vector template](../examples/collections/vector.bina) and run
`bina run example.bina` (returns 51). The explicit diagnostic entry
`bina run-collections example.bina` is also available, but everyday source
execution does not need it.
Indices are zero-based. Push and set return true on success; invalid
indices, empty pop, wrong type/signature or resource exhaustion fail
the invocation with a diagnostic. Limits: 64 local vectors and 65,536
total live Int elements; the existing checked runtime fuel also applies.
Aliasing a local vector shares its mutation, while separate new vectors
are independent. No deletion of a live handle during an invocation;
pop removes an element, and all containers are reclaimed at invocation
end even after failure.

This is a small hosted library, not built-in generic Vec syntax or a
new persistent Ref type. The existing opaque Ref value is reused only
within this isolated source execution host. There is no Int-to-Ref cast,
no external handle input, no Ref result, no graph/IO imports, and no
persistent host is mixed into the invocation. A program must declare
exact supported signatures. Ordinary `bina run` on a source file
(`.bina` or `.bpl`) selects the local vector host only when the import set
is nonempty and every declared import matches its exact whitelist.
Pure programs run as before; a mixed, unknown or wrong-signature import
set keeps the old unresolved-import failure. It does not grant graph/IO,
even if the unauthorized import is unused. A directly supplied, validated checked IR package (BINAIR01) now enters
the same restricted path; saved graph snapshots, dependency-linked package
store calls and native images cannot. `check-json` still reports the local import
count because it is a local type-check contract, not a runtime result.
Local handle numbers are not durable
identities. Pure native build, application graph host and strict
self-hosting source compiler are not extended with this capability.
The graph still represents a checked program's semantics, but the
runtime's working vector data is physical Rust storage.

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
[primes.bina](../examples/collections/primes.bina) uses clearer loops
for small integers (repeated subtraction for divisibility; not a large
prime-performance benchmark). Both return true when their fixture cases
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
IO or dependency linking. Unknown or mixed imports are rejected even when
unused; exact imported signatures only. File loading is bounded to the existing
64 MiB checked decoder limit and rejects symlinks/nonregular files. Pure checked
packages still execute without a host. Malformed/foreign packages fail closed.
Native builds and package-store execution remain unchanged. Compiled checks
cannot report source spans because the checked package does not contain the
original source map. Vector errors retain the same categories (out-of-bounds,
empty pop, handle escape). Dynamic Vec is not a fixed-length array type.
