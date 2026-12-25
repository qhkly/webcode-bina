# Bina derived business value cache

This is a business result cache, rather than the existing inventory lookup
index or BOU compiled-artifact cache. No new Rust runtime or storage engine
is implemented. Bina defines the calculation, cache layout, hit/miss/fallback
and source-version policy using existing scoped session memory.

## Source and cache

The authoritative graph contains two fictitious catalogs, products, nominal
unit prices, inventory units, their availability, and a monotonically
advancing catalog epoch. The public initial aggregate is 2 x 10 + 3 x 20 =
80; the private fixture starts at 1 x 30 = 30. These are demonstration
integer amounts, not real money or a production accounting system.

`scan-total` traverses the authorized graph and computes the current value of
available stock. `cached-total` uses the same Bina calculation on a miss,
then holds four session-local cells: a layout marker, an opaque token for
the graph's epoch, the derived amount, and a hit count. `hits` returns -1 if
the cache has no cells, 0 on the first fill, and increments only on an
actual cache hit. A hit is valid only when the graph's current epoch still
matches the stored token. An epoch mismatch drops the old cells and
returns a newly computed amount, with a later request filling the cache
again. `clear` explicitly discards the cells without graph mutation.

`update-price` and `update-stock` only change their authorized source field
and graph epoch together; same-value edits are no-ops. The published sample
uses ordinary graph writes, whose successful commit causes the existing
session host to conservatively invalidate all derived banks before another
operation can read them. Tests also explicitly exercise a cache-aware
writer that retains the old bank: Bina's epoch check prevents reading
stale value even then. A cache-aware writer can stage explicit invalidation
on the same root; the test verifies this too. On an injected late failure
after both source writes and invalidation were staged, source bytes remain
unchanged, and the failed session discards all its memory. Restart computes
from the original graph.

The public fixture uses a finite sequence e0 through e4 so version identity
cannot be recycled. After four actual changes another is rejected before
effects; this is a deliberately bounded prototype, not an arbitrary
revision service. A real application would need an adequately sized
monotonic version representation.

Cache banks are keyed by the existing authorized collection/class scope.
Public and private catalogs use distinct banks; clearing public memory
does not clear private memory. An ordinary successful graph write
conservatively clears all banks. The session opens one Store and the
existing lock/revision boundary is respected. No TTL, background refresh,
remote cache, Redis emulation or independent service is introduced.

The app's declared Bina methods are trusted to follow the source-version
contract and use their common cache layout. A cache token and version are
not proof against a malicious method already granted the same bank that
arbitrarily overwrites its value or mutates the source without advancing
the epoch. Source changes to the loaded application also cause the
existing session host to discard memory. Public/private separation is the
existing scope authority, not a new security policy.

## Run

```sh
cargo build --offline -p binary-grammar-exp --bin bina
bina app examples/business-cache/catalog.bapp /tmp/bina-cache-demo init
printf 'hits\ncached-total\nhits\ncached-total\nhits\nupdate-price public-tea thirty\ncached-total\nscan-total\nquit\n' |
  bina app-session examples/business-cache/catalog.bapp /tmp/bina-cache-demo
```

The cache is deliberately available in app-session, not as a persistent
secondary database. Direct app invocations can use `scan-total` or the
ordinary source updates. No cache state is written into the graph or WAL.

## Evidence and small benchmark

macOS ARM64, unchanged 32ba54a CLI/runtime, candidate based on b5d8132.
Six Node tests passed on the real CLI. They demonstrate cache miss, hit
and explicit clear with unchanged durable bytes; separate public/private
bank results; versioned price and stock changes; a retained stale cell
being rejected by a version mismatch; a cache-aware explicit invalidate
on successful commit; a late failure after both source updates and cache
invalidation were staged; unauthorized source/read rejection and version
exhaustion; discarded cache and correct recomputation after restart.
No runtime code changed and no workspace-wide Rust rerun is claimed.

```sh
node --test tools/tests/business-cache.test.mjs
python3 examples/business-cache/benchmark.py target/debug/bina
```

Same initialized graph, 500 aggregate calls per fresh app-session and
seven alternating paired runs. Every result is asserted 80. The cache path
also asserts 499 actual hits, and the fresh path asserts no cache. Timing
includes process startup, source/authority preparation, execution and I/O,
not initialization.

| Path | Median (500 calls) | Median calls/s | Range |
| --- | ---: | ---: | ---: |
| Bina result cache | 437.40 ms | 1143.1 | 418.67–443.35 ms |
| Bina fresh graph aggregate | 445.62 ms | 1122.0 | 429.91–455.76 ms |

The 1.9% median throughput difference is small and ranges overlap; there
is **no convincing end-to-end performance advantage on this tiny catalog**.
It confirms real cached results and invalidation correctness, not a
production speed claim. A larger, genuinely repeated expensive aggregate
would be the right reason to revisit optimization, rather than adding a
cache platform for its own sake.
