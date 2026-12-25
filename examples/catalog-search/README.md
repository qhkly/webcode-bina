# Bina exact-token catalog search pilot

This executable example searches a small fictional shop catalog using Bina
graph relationships, not an external search API or a Rust-specific engine.
Six public products each have two keyword relations; a seventh visible
staff-only product belongs to a different collection, outside every
operation's grant.

- `search` follows reverse keyword references (posting lists) for both fields,
  checks listing visibility, and eliminates duplicate matches where the same
  keyword appears in both fields.
- `scan` traverses the authorized catalog and checks each listing's fields,
  an independent baseline with the same results.
- `retag` and `visibility` operate on the authoritative graph, so the next
  query observes the new relationships. There is no duplicated secondary
  database or manually synchronized posting table.
- The result is a bitmask solely for this bounded example: tea-leaf=1,
  tea-set=2, cup-set=4, herbal-tea=8, herbal-gift=16, cup-organic=32.
  Example: tea matches 11 (1+2+8), excluding restricted staff-only and hidden
  listings. A real catalog will need stable paged result identities instead.
  Visibility is a business filter; the separate collection grant is the
  security boundary.

This is **exact matching of predeclared keywords**, not full-text search.
Current BApp operation inputs accept declared graph objects or explicitly
granted canonical Key128 values. The language already supports local Bytes
and UTF-8 operations, but BApp has no general bounded text input and no
variable-length persistent text value domain. It would be misleading to
call this arbitrary search text, tokenization, Unicode normalization,
prefix/fuzzy matching, ranking, or Lucene compatibility. The graph's existing
reverse-reference lookup is reused; the pilot does not implement a new
physical inverted index or guarantee asymptotic performance.

A possible next increment, when a real catalog needs arbitrary terms, is a
bounded typed text value/input contract and a tested exact-text identity
mapping, then tokenization and actual dynamic posting membership. Derive a
specialized physical structure only if real workload evidence merits it.

```sh
cargo build --offline -p binary-grammar-exp --bin bina
bina app examples/catalog-search/catalog.bapp /tmp/bina-catalog-demo init
bina app examples/catalog-search/catalog.bapp /tmp/bina-catalog-demo search tea
bina app examples/catalog-search/catalog.bapp /tmp/bina-catalog-demo scan tea
bina app examples/catalog-search/catalog.bapp /tmp/bina-catalog-demo retag tea-leaf tea
node --test tools/tests/catalog-search.test.mjs
python3 examples/catalog-search/benchmark.py target/debug/bina
```

## Evidence

macOS ARM64, unchanged integrated CLI 42bc524: four new Node tests passed.
These verify exact expected results, unauthorized collection exclusion and
write rejection, no duplicate matches, rollback after staged retag,
read-only persistent bytes, full reopen/restart and same-process
post-write reads. Existing Rust runtime is untouched.

The reproducible Python benchmark used one initialized store, five terms
repeated 100 times per operation, alternating order over seven pairs of
fresh app-session processes, asserting every response. It includes startup,
source verification, projection, execution and CLI I/O, excludes initial
store construction. One measured run:

| Path | Median total (500 operations) | Median ops/s | Range |
| --- | ---: | ---: | ---: |
| reverse references | 200.18 ms | 2,497.7 | 197.43–202.32 ms |
| authorized catalog scan | 226.31 ms | 2,209.3 | 220.66–227.06 ms |

The six-record fixture showed about 13% higher end-to-end throughput.
This does not establish large-catalog performance, production capacity,
runtime-only speedup, or a need for new native optimization. No new
machine-code artifact or BOU promotion was introduced.
