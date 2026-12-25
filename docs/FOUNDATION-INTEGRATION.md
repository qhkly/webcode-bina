# Standard collection and arithmetic foundation candidate

Common compatibility base: `7e076b7`. The independent integration source
snapshot is `15e54761122defd5964c6c62bbeb9e7affb18da2` (container commits
`c60d987`, `6502690`, `2cdd249`; precise prelude `c1188f9`, from `dc2c44b`;
checked arithmetic `0b5bdd4`, from `0032a23`; historical strict fixture
`15e5476`, from `0fc399dc`). Git merged without conflicts; no change to the
original candidate trees was necessary.

## Repeatable acceptance

```sh
cargo build --locked --workspace
cargo test --locked --workspace
node --test tools/tests/*.test.mjs examples/mall-comparison/compare.test.mjs
```

Run the example sources and then actually persist and compile each checked
IR package:

```sh
d=$(mktemp -d)
for f in examples/collections/*.bina; do
    n=$(basename "$f" .bina)
    target/debug/bina store-file "$f" "$d/$n.bnet"
    target/debug/bina package-compile-ir "$d/$n.bnet" "$d/$n.bpk"
    target/debug/bina run "$f"
    target/debug/bina run "$d/$n.bpk"
done
target/debug/bina build examples/collections/primes.bina "$d/primes"
"$d/primes"
```

Observed Mac results: source and checked package matched for all eight
examples. Array, brackets (Vec as stack), frequency (hash map/set), ordered
(tree map/set), queue/deque, primes all returned `true`; vector returned
`51`; prelude returned `12`. The ordinary Rust AOT native prime executable
also returned `true`.

An additional real cross-feature sample, with no explicit imports and
constructor-only type inference:

```bina
fn main()->Int {
    let a=array.new(5,0);
    let m=hashmap.new();
    let count:Int=while (i:Int=0; i<10) {
        next: let k:Int=i/2;
        let put:Bool=array.set(a,k,array.get(a,k)+i%2);
        let saved:Bool=hashmap.set(m,k,array.get(a,k));
        i+1
    };
    if count==10 && hashmap.len(m)==5 {hashmap.get(m,4)} else {0}
}
```

Source and checked package both returned `1`; attempting native build of
this mixed sample refused unresolved imports and wrote no executable.
A misspelled/non-whitelisted `map.new()` refused constructor type inference.

## Boundaries

The standard collection runtime is invocation-local and explicitly bounded;
only exact built-in signatures are admitted. It does not confer graph or
I/O authorization or persistent/escaping Ref handles. Fixed-length arrays
and growable vectors are separate kinds. Collection operation type/handle
kind, index, missing key/empty and capacity failures are checked.
The prelude creates only the precise imports actually used. It does not
silently override explicit contracts. Only direct standard constructors can
omit their let annotation. The `while ... next:` spelling lowers to existing
state-loop IR. `/` and `%` use checked signed i64 arithmetic; tags 0–13 are
unchanged, new compiled tags 14 and 15 are appended. Old strict Bina source,
policy and record writers and experimental direct/raw ARM64 native emission
explicitly refuse new division/remainder; pure ordinary Rust AOT supports
them. Native collection imports are not supported. There is no general
generic container system, foreach, or complete Rust-free bootstrap claim.

## Final integrated regression

The Mac run of the exact source snapshot above completed with exit 0:
workspace build passed; 49 Rust suites, 262 passed, 0 failed, 3 pre-existing
ignored (two standalone self-hosting research cases and one crash-child
helper); Node 12 passed, 0 failed. The collection CLI tests passed 5/5 and
integer division integration passed 2/2. Original per-branch acceptance
remains independent. Native runtime behavior was actually exercised on Mac;
this is not a Windows/Linux native binary certification.
