# Reusable shipping quote tool — AI-authored prototype

Requirement: a deterministic example tariff in integer cents. For 1–20,000
grams, zone 1 starts at 500 cents, zone 2 at 1000 cents, plus 200 cents per
additional started kilogram. Invalid input returns -1. These are invented
test tariffs, not actual carrier prices.

The authoritative editable tool is the persisted binary graph tool.bnet.
seed.bina records the initial human-readable authoring input, not a second
runtime source. tool.lock registers version 1.0.0 under the shipping alias
and binds the exact graph digest. A consumer publishes the graph into its
own cache and uses the checked lock. Only quote(Int, Int) -> Int is public;
extra is a private helper.

## Reproduce

From the repository root (a scratch cache keeps existing projects untouched):

```sh
cargo build --locked -p binary-grammar-exp --bin bina
d=$(mktemp -d)
b=target/debug/bina
tool=examples/tools/shipping-quote
"$b" package-publish "$d/cache" "$tool/tool.bnet"
rev=$("$b" package-revision "$tool/tool.lock")
"$b" package-interface "$d/cache" "$tool/tool.lock" - shipping
"$b" package-test "$d/cache" "$tool/tool.lock" "$rev" - shipping quote 700 1500 1
"$b" package-invoke "$d/cache" "$tool/tool.lock" "$rev" - shipping quote 2500 2
"$b" package-compile "$tool/tool.bnet" "$d/tool.bpk"
rm -rf "$d"
```

Expected test: 700 cents. Independent invocation: 1400 cents.
The native compiled artifact is for trusted deployment, not automatic
tool execution; package-invoke and package-test reject native closures.

## Actual acceptance and reusable experience

2026-12-13, macOS arm64, local worktree:
- Persisted graph generated from the authored rule. Ordinary run returned 700.
- Source SHA-256: 2983852efb1a012f299712e14eb414e3674f18a369128e5f2d181ccd8a8ebc95
- Lock revision: b379fea0edb128776d568681c32e0692b99632c5a382168c750ecc51497c4f14
- Public typed interface: quote(Int, Int) -> Int.
- Ten positive/boundary/invalid cases passed actual package-test and
  package-invoke. Wrong types, private export, wrong arity, noncanonical
  arguments and stale revisions refused.
- Independently invoked 2500 grams, zone 2: actual result 1400 cents.
- Actual native BPK compilation succeeded; native test/invoke refused.
- The current surface grammar does not implement comment or division
  syntax. The helper uses bounded recursion instead (at most 20 calls
  for this input range); explicit validation precedes arithmetic. This
  is a language limitation, not a reason to weaken validation.
- Tests leave the authoritative graph unchanged.

Re-run the real regression with
`cargo test --locked -p binary-grammar-exp --test packages reusable_shipping_tool`.
This proves one local AI-authored tool workflow, not a live carrier
integration, general autonomous tool registry, or complete mall.
