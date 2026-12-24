# Fixed Array fold, foreach and unary integration

Initial integration `23919e21fd6e8850708850e77c4c14a1a2ab7360`
combines exactly `787f47e` (from `0f60bf4` Array fold), `66dca6d`
(from `ee0bf3d` ordinary foreach) and `23919e2` (from `01a04be` unary
negation), on the common accepted base `86bd5e6`. The integration was a
clean cherry-pick into an independent worktree. The final source snapshot
`013e86a46a5fb76c581072a8e0463be1328a83e7` includes two narrowly scoped
regression fixes. The original full run aborted at
`bina_wide_ast_and_signature_exceed_legacy_limits`: a 24-parameter and
24-argument source comparison executes the Bina parser recursively, and
adding fold-specific local state enlarged the common evaluator stack frame.
Commit `29b8107` moves that fold branch to its own non-inlined helper. The
unchanged wide fixture passed at the existing thread stack. The second full
run aborted in `bootstrap_stream::boundaries_names_and_nested_scopes`:
the strict audit had returned, but ordinary source parsing of 98 nested
parentheses overflowed its stack. Commit `013e86a` moves the large fold/
foreach parsing branch to a separate helper, restoring the existing boundary
(98/99 nesting accepted, 100 rejected) rather than increasing any limits.
A layout probe also measured the pre-fold 64-bit Expr as 40 bytes and the
inline fold variant as 64 bytes. Moving the four fold-only IDs to one box
restores the common representation to its prior budget (a new unit test
asserts at most 40 bytes). The four ID values retain their existing wire
order, and the old unboxed candidate's checked packages for fold, foreach,
cross, false-fold and pure inputs were compared with the boxed version:
byte-for-byte identical. Neither fix changes fuel, depth, permission checks,
IR encoding or traversal semantics. Logs for both failed runs and the
instrumented diagnostics were retained independently; the old fixtures were
not changed. The final affected suites passed 27/27, plus the layout 1/1.

## Reproduce

```sh
cargo build --locked --workspace
cargo test --locked --workspace
node --test tools/tests/*.test.mjs examples/mall-comparison/compare.test.mjs
```

Source/persisted graph/checked package acceptance uses the same actual CLI as
[the first integration](FOUNDATION-INTEGRATION.md):

```sh
d=$(mktemp -d)
for f in examples/collections/*.bina; do
    n=$(basename "$f" .bina)
    target/debug/bina run "$f"
    target/debug/bina store-file "$f" "$d/$n.bnet"
    target/debug/bina package-compile-ir "$d/$n.bnet" "$d/$n.bpk"
    target/debug/bina run "$d/$n.bpk"
done
```

All ten examples agreed across source and checked IR. The eight existing
examples' WML and BPK outputs were also compared with the independently
built `86bd5e6` CLI: byte-for-byte identical. New `array-fold.bina` returned
13 and `array-foreach.bina` returned 45. Existing outputs are recorded in
[the first acceptance](FOUNDATION-INTEGRATION.md). A combined program
(with no explicit imports) was tested in both modes:

```bina
fn main()->Int {
    let a=array.new(3,2);
    let alias:Ref=a;
    let count:Int=for x in alias {
        let changed:Bool=array.set(a,2,-x);
        !changed
    };
    let sum:Int=for x in a with total:Int=0 {
        next: total+(for y in a with inner:Int=0 {next:inner + -y/x})
    };
    let empty=array.new(0,9);
    let empty_count:Int=for z in empty {-z};
    let empty_fold:Int=for z in empty with total:Int=7{next:total-z};
    count*10+sum+array.get(a,2)+empty_count+empty_fold
}
```

Result: 30. This computes three visits even though each foreach body returns
false, observes writes through the alias, nests a fold with checked
negation/division, and preserves the empty fold initializer while reporting
zero foreach visits. A separate Bool fold validated that a false
accumulator **does not terminate traversal**:

```bina
fn main()->Int {
    let a=array.new(3,1);
    let b=array.new(1,0);
    let all:Bool=for x in a with state:Bool=false {
        next: let wrote:Bool=array.set(b,0,array.get(b,0)+x);
        !wrote && state
    };
    if !all {array.get(b,0)} else {0}
}
```

Source and checked package both returned 3 (all three writes executed).
Pure arithmetic `fn main()->Int{let x:Int=7; if !(x==0) {-x/2+9%4} else {0}}`
returned -2 in source and checked package, and in the actual Rust AOT
native executable. The prime example returned true in all three paths.
Building the combined Array program as a native executable was rejected
with unresolved package imports and no executable was created.

Real CLI refusal cases also passed: Vec iteration, unproven external Ref
iteration, a foreach body returning a Ref, a forged `array.get` signature,
and a Bool fold step when the accumulator was Int. The dedicated tests
additionally cover a forged import identity, fuel limits, exact body
invocation count, malformed checked IR, source spans and lexical scope.

## Boundaries

Array fold uses appended expression opcode 11; existing IR operation
encodings are not renumbered. Foreach lowers to the same checked fold with
an internal count, not another opcode. Unary negation and logical not lower
to existing checked subtraction and equality. Prefix operators bind above
binary operators; negative literal representation and checked overflow
behavior are preserved. Ref/host kind, exact import permissions, bounds
and execution fuel still apply. Ordinary iteration is currently restricted
to proven local fixed Int Arrays, not dynamic Vec or unknown Ref. No hidden
container or extra host permission is created. Native collection imports,
strict self-hosted frontend forms and raw ARM64 fold emission are unsupported;
these are intentional explicit rejections, not complete native/self-hosting
support. This is a Mac acceptance, not a Windows/Linux native certification.

## Final complete regression

The Mac run of final source `013e86a` completed with exit 0: workspace build
passed, 50 Rust suites: 270 passed, 0 failed, 3 pre-existing ignored (two
standalone self-hosting research cases and one crash-child helper). Node
12 passed, 0 failed. The prior wide-AST and deep nesting regressions passed
without an increased thread stack, and collections CLI passed 8/8. The
combined cross-feature examples and native pure arithmetic remain as above.
