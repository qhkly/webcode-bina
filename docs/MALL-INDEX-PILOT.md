# First Bina-defined compact stock layout (experimental)

Decision: [pilot](decision/bina-native-stock-index-pilot.md). The observed shop operation repeatedly scans authorized slots to count/select stock units. The proposed reusable layout is a compact list of available unit ordinals. It is produced by Bina, not a Rust stock/map implementation.

## Actual implementation

- General reference host primitives: bounded zero-initialized contiguous integer scratch memory, allocation/read/write, scoped reference ordinal conversion; generic authorized field row count and ordered projection into pairs of owner/value ordinals. Allocation is charged against call budget; all offsets/lengths/ordinals are checked. The memory is invocation-local and never durable authority.
- Bina code in examples/order-system/reference-mall-{stock,reserve}-index.bina defines a compact list by in-place filtering of the stock-product relation and checking stock-status. It retains traversal order, then chooses the first available unit and uses the existing transactional mutation. This is a candidate layout; ordinary mall.bapp continues using the scan. mall-index.bapp is a separate declaration for fresh stores.
- Existing store bindings intentionally hash declarations. The integration test therefore keeps the declaration bytes unchanged, replaces only its referenced Bina source files, then runs stock/reserve/other operations in fresh CLI processes on the same store using the same compiled host. This demonstrates runtime source loading across invocations, not live hot-swapping within one process. Source/compiled-package scratch tests, staged projection, scope, bounds and rollback checks protect the generic primitives.
- 13-step original-vs-compact comparison includes inventory, repeat request, cross-product conflict, sold-out, order list, subsequent process restart and source-layout switches. Five rounds of four competing processes reserve the single cup; only one created per round. No persistent index, no unrestricted reference escape, no claim that dynamic general data structure or native AOT is completed.

## Measurement and decision

Run python3 tools/mall-index-bench.py target/debug/bina. It creates only temporary synthetic expansions of the real mall declaration and changes only the stock operation source after init. The same host SHA-256 was e441ec3ed8f909c38a67a21c776156d3a683e413ece7b25aa12b10fea1f5493e before/after. One debug run (milliseconds, wall clock includes startup, graph grant decoding and source validation, no statistical confidence):

| stock units | scan ms | compact ms | result |
|---|---:|---:|---|
| 3 | 17.10 | 28.01 | equal 3 |
| 10 | 18.42 | 29.15 | equal 10 |
| 30 | 24.21 | 35.10 | equal 30 |
| 60 | 25.24 | 36.60 | both fail existing property query edge budget |

Compaction replaces repeated stock-product scans with a bounded field projection and per-row operations, but end-to-end wall time is worse in these actual small cases. At 60 units both paths reach a preexisting graph/property decoding budget, not a demonstrated runtime index benefit. Therefore do **not** switch the default layout, raise budgets silently, or claim efficiency. A future index must amortize build/maintenance costs across accesses, remain versioned/transaction-consistent, and show measured benefit. This pilot supplies verified Bina-owned layout behavior, not the final dynamic evolution milestone.
