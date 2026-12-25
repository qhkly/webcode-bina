# Bounded typed Bytes collections and algorithm templates integration

Exact integrated source `c613ea17b1fc6a3f98be47f0b9997659d49c0d30` on
common accepted `d5d35b2`, containing only `2420dec` (from `e1d9493`,
typed local Bytes containers) and `c613ea1` (from `df6f44b`, six
executable algorithm examples and quickstart). Both merged cleanly in
a separate worktree. No new compiler IR, wire opcode, native ABI or
ambient host permission.

## Repeatable acceptance

```sh
cargo build --locked --workspace
cargo test --locked --workspace
node --test tools/tests/*.test.mjs examples/mall-comparison/compare.test.mjs
d=$(mktemp -d)
for f in examples/collections/*.bina examples/algorithms/*.bina; do
    n=$(basename "$f" .bina)
    target/debug/bina run "$f"
    target/debug/bina store-file "$f" "$d/$n.bnet"
    target/debug/bina package-compile-ir "$d/$n.bnet" "$d/$n.bpk"
    target/debug/bina run "$d/$n.bpk"
done
```

All 21 examples agreed in source and checked package modes: 15 collection
examples including the new Bytes container example (true) and six
[algorithm templates](../examples/algorithms/README.md). BFS, binary
search, bit flags, stable deduplication returned true; GCD returned 6,
prefix sum returned 5. GCD and bit flags were also compiled with
`bina build` and returned 6 and true in real Rust AOT executables. The
original fourteen collection examples' WML and BPK were byte-for-byte
unchanged when compiled with the previous d5d35b2 executable. A separate
pure bitwise/arithmetic input also produced identical old/new BPK and
returned 8. Native build of the new Bytes collection example rejected
unresolved package imports and produced no executable.

## Explicit stream host and Bytes collections

The following source was compiled through a stored graph into a checked
package, using ordinary exact standard imports and explicit io imports:

```bina
import io.read(n:Int)->Bytes;import io.write(b:Bytes)->Int;
fn main()->Int{
  let words=vec_bytes.new(); let counts=hashmap_bytes_int.new();
  let input:Bytes=io.read(16);let p:Bool=vec_bytes.push(words,input);
  let w:Bytes=vec_bytes.get(words,0);
  let inserted:Bool=hashmap_bytes_int.set(counts,w,1);
  io.write(byte_concat(vec_bytes.pop(words),int.format(hashmap_bytes_int.get(counts,input))))
}
```

Real pipe input `中文🙂` produced exactly `中文🙂1` (byte comparison).
Ordinary `bina run` refused unresolved package imports; the existing
A+B stdio pipe continued to produce 8 from input 3 5. There is no implicit
IO grant or tokenization claim: the sample reads one Bytes value and
counts it once. The dedicated Bytes container example covers repeated keys,
different UTF-8 encodings, invalid UTF-8 and zero-length Bytes.

## Resource boundaries

The 4 MiB invocation-wide logical retained Bytes budget was exercised by
pushing 64 values of 64 KiB into a Bytes vector and then inserting an
additional one-byte Bytes key in a map. Both source and checked IR refused
with "local retained Bytes limit exceeded", rather than ignoring the
shared limit. Independent input/checked-package stress with 300 lookups of
a 64 KiB key also refused "local Bytes hash work limit exceeded" at the
16 MiB work budget. Source diagnostics pointed to the actual call.

These are narrow typed containers `vec_bytes` (Bytes values) and
`hashmap_bytes_int` (Bytes keys, Int values), not general generics,
String objects, Unicode-normalized keys, ordered Bytes maps, or
Bytes foreach. The old Int containers retain their operation contracts.
Exact local host signatures, type/handle checks, bounds, Ref escape
checks, arena/entry and execution limits still apply. Logical retained
bytes and hash work are bounded, not guarantees of exact allocator
footprint or performance. Native collection imports and strict Bina
host/source support remain unavailable. Native evidence here is Mac
only, not cross-platform certification.

## Complete final regression

One full Mac run on exact source `c613ea1` completed with exit 0:
workspace build passed; 54 Rust suites, 294 passed, 0 failed, 3 existing
ignored (two standalone self-hosting research tests and a crash-child
helper). Node 12/12 passed. Algorithm templates passed 3/3 including
actual source/graph/checked package execution and existing A+B pipe.
Previous wide AST, deep 98/99/100 boundary and 64-bit Expr layout guard
passed with existing limits. Strict bootstrap tests for the original
single-state while grammar passed; this does not extend strict support
to the newer syntax sugar or library features.
