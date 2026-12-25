# Bounded text, ordered guards and explicit assertions integration

The fourth integration source is `ab13084bad607a9fa4da71a79864d0dafcb381b4`,
on common accepted base `e8dbf06`. It contains only `33f5034` (from
`2a57660`, text operations), `fb94d5f` (from `e7ede09`, guards), and
`ab13084` (from `5915c92`, assertions). Both branches merged cleanly
without broadening the standard host import allowlist. Ordinary auto-run
still requires every import to match an exact standard signature.
A pure assertion program uses source-aware checked execution only when
there are no imports. Neither path grants IO or runs guest effects twice.

## Repeatable acceptance

```sh
cargo build --locked --workspace
cargo test --locked --workspace
node --test tools/tests/*.test.mjs examples/mall-comparison/compare.test.mjs
d=$(mktemp -d)
for f in examples/collections/*.bina; do
    n=$(basename "$f" .bina)
    target/debug/bina run "$f"
    target/debug/bina store-file "$f" "$d/$n.bnet"
    target/debug/bina package-compile-ir "$d/$n.bnet" "$d/$n.bpk"
    target/debug/bina run "$d/$n.bpk"
done
```

Fourteen examples agreed in source and checked-package mode. The new text
and guard examples returned true. All twelve previous examples retained
byte-identical WML and BPK relative to the previous accepted e8dbf06
executable, including protected Vec traversal. The cross-feature fixture:

```bina
fn main()->Int {
    let v=vec.new();
    let text:Bytes="中文🙂é";
    let n:Bool=assert(utf8.len(text)==5,"scalar count");
    let p:Bool=vec.push(v,int.parse(int.format(-9223372036854775808)));
    let q:Bool=vec.push(v,int.parse(int.format(9223372036854775807)));
    let valid:Bool=assert(int.valid("9223372036854775808")==false,"overflow");
    let total:Int=for x in v with score:Int=0 {next: score+(x&7)};
    let m=treemap.new();
    let a:Bool=treemap.set(m,total,utf8.at(text,2));
    let b:Bool=assert(treemap.has_lower_bound(m,total),"bound");
    treemap.lower_bound(m,total)+treemap.get(m,total)
}
```

Source and checked package both returned 128585, observing five Unicode
scalars (not grapheme clusters), MIN/MAX decimal round-trips, overflow
validation, Vec fold, bit masking, Tree lower-bound guard and assertions.
Native build correctly refused the unresolved standard imports and did not
produce a file. Pure assertion example:
`fn main()->Int{let ok:Bool=assert(2+3==5,"arithmetic");if ok {17}else{0}}`
returned 17 in source, checked package and Rust AOT. False example
`fn main()->Bool {assert(false,"中文🙂")}` failed in all three modes with
USER_ASSERT; the source located it at line 1, columns 18–37. The native
process returned failure, rather than a normal false value.

The 4 MiB invocation-local text work budget was exercised by building
16 KiB Bytes through ten doublings of sixteen ASCII bytes, then looping
300 times over `utf8.len` with a true assertion on its result. Both
source and checked package failed with "local text work byte limit
exceeded" (not false, assertion failure or a partial success). An ordinary
source importing both io.write and int.format failed unresolved imports.

## Controlled IO

```sh
python3 -c 'from pathlib import Path; Path("input.bin").write_bytes(bytes(range(256))*150)'
for n in copy copy-checked; do
    target/debug/bina store-file "examples/io/$n.bina" "$n.bnet"
    target/debug/bina package-compile-ir "$n.bnet" "$n.bpk"
    target/debug/bina run-io "$n.bpk" input.bin "$n-output.bin"
    cmp input.bin "$n-output.bin"
done
```

Both old and checked copy returned 38400 and the published bytes matched.
The following checked package, after staging a nonempty write, refused
publication on an explicit false assertion:

```bina
import io.write(b:Bytes)->Int; fn main()->Int{let n:Int=io.write(bytes(0x6162));let ok:Bool=assert(false,"cancel output");n}
```

Actual run-io reported USER_ASSERT: cancel output and no output file
existed. See the host-effect tests for stalled-writer and atomic output
coverage. The older strict copy fixture was not changed.

## Boundaries

Text operates on immutable Bytes, not a new String type; UTF-8 scalar
operations are not grapheme normalization. Parsing is checked signed
decimal i64; guards do not hide the shared text work budget. Tree
lower-bound presence checks do not fabricate absent values. All existing
arena, execution, IO and authorization limits remain. Assertion is an
explicit hard failure, not a catchable exception or a Bool conversion.
Its appended binary Op 21 preserves existing tags and common Expr layout.
Strict Bina source/type/record paths and raw experimental ARM64 assertion
emission do not support the new assertion. Standard text and collection
host native ABI is not implemented. Older readers cannot execute packages
using newly introduced operations/imports; existing old packages remain
compatible. Native acceptance here is on Mac only.

## Complete final regression

One full Mac run on source `ab13084` completed with exit 0. Workspace
build passed; 52 Rust suites, 283 passed, 0 failed, 3 pre-existing ignored
(two standalone self-hosting research tests and one crash-child helper).
Node 12/12 passed. Collections CLI passed 11/11; assertions passed 4/4;
old wide AST, deep 98/99/100 parser boundary and 64-bit Expr layout guard
passed without modifying resource limits or historical fixtures.
