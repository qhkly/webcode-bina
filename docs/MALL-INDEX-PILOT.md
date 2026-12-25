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

## Stage 2: resident Bina-defined map, not a fresh index per call

The opt-in `bina app-session <declaration> <store-dir>` keeps one exclusive Store open, accepts bounded whitespace-separated commands, and keeps volatile cache cells across commands. It memoizes validated programs by exact loaded source bytes; changed source bundles discard compiled programs and the cache before use. A generic checked transactional memory overlay publishes changes only after successful graph commit. The cache domain is the collection-root/class set, and non-cache-aware graph writes invalidate it. Stable session tokens are checked against currently authorized refs on every resolution; freshly created invocation-local refs cannot become tokens. The session stops on an operation error; restart discards cache and rebuilds from the graph.

Bina source `reference-mall-*-session.bina` itself defines the open-addressed hash-table layout (linear probing, at most half full) plus a linked list of available stock units for each product. A cold query builds from scoped projections, then warm queries access resident buckets. A successful order removes one list head and decrements the matching count, not a rebuild. The selected stock ref is revalidated against its product and current availability before reservation; mismatch invalidates the cache and uses the ordinary scan. Cache coherence for cache-aware operation source is a trusted application contract, not runtime proof of arbitrary Bina cache code correctness. Scope-set isolation is not a multi-tenant sandbox. The graph remains authoritative.

Tests: same process cold/warm query, resident cell size stable, incremental updates, non-cache graph write invalidation, restart rebuild, source definition change while running, transactional overlay drop/no publish, prior store equivalence and five concurrent races. Default scan path unchanged.

Single debug measurement, 10 warm queries median (ms); first operation of each definition includes source check. Same binary SHA-256 2ab418c8d12e5aa8e6c1aa8b89044ecc6cc497756ac2e2eebc30bb074d2fab5b.

| units | variant | first stock | first reserve | warm stock | warm after reserve | second reserve |
|--:|---|--:|--:|--:|--:|--:|
|3|scan|12.654|28.698|0.699|0.939|5.547|
|3|resident|60.243|148.413|0.784|1.037|5.508|
|10|scan|13.553|31.345|1.656|1.840|5.293|
|10|resident|61.535|149.666|1.658|1.878|6.090|
|20|scan|15.423|30.632|3.374|3.652|7.294|
|20|resident|63.128|151.541|3.327|3.583|8.021|

A separate 30-unit run achieved similar warm medians (scan 5.722ms, resident 5.574ms), but a second reservation exceeded the existing property edge budget in the scan. These measurements do **not** establish benefit at current small scale; grant preparation still walks graph facts for every query.

Scale probe: `python3 tools/mall-session-scale.py`. Actual 100 stock units across 1 or 10 products: init succeeds, first stock fails existing property edge budget. 1,000 units across 1 or 10 products: declaration 67,676/67,703 bytes, rejected by existing 64KiB app-document limit. 10,000 units/100 products: 698,063 bytes, same rejection. No higher-scale performance claims. Existing typed capability limits (4,096 handles, finite call/edge/slot budgets) must remain fail-closed; larger stores need bounded import and selective authorization rather than an unbounded increase.

Current default stays scan until total representative workload benefit and broader correctness evidence. Resident session is an opt-in experiment, not the final system of arbitrary dynamically evolving structures.

## Stage 3: measured scales, reuse of exact-revision authority, bounded domains

Investigation of the 100-unit failure found repeated validation of the same shared semantic node's incoming relations and duplicate discovery/field authorization reads. Reader memoizes **successful** semantic identity validation only within an immutable graph revision. Collection discovery transfers its already-budgeted fact and semantic caches to the subsequent property grant validation; the same graph and remaining edge budget are used. No edge/call/handle/declaration limit was raised. All 30 typed reference tests pass.

An exclusive `app-session` now also retains at most eight validated authority snapshots. Keys include exact revision, vocabulary, ordered extra handles, collection root/class/write flags, create grant and original resource budgets. Hits clone only that prevalidated authority; they still run normal checked execution and commit. A change in graph revision discards cached grants, and source changes discard them and compiled definitions. This is not an unbounded cross-store or cross-session grant. Each Bina cache domain has separate bounded cells and tokens (max eight domains); reads switching domains retain them independently. A committed write keeps only the current cache-aware domain, or clears all if not cache-aware. This intentionally invalidates potentially overlapping dependencies across domains. The new partition test proves distinct cache sizes and cross-domain invalidation on commit.

Actual debug measurements, no limit changes. Same host SHA-256 4fd09187e6f10392563d387ce0b73e7d67edf140d450451e6a6271fd9a4d97d5. Warm medians (milliseconds), first operation includes source verification and initial grant discovery:

| units / products | variant | first stock | first reserve | warm stock | warm after reserve | second reserve |
|---|---|---:|---:|---:|---:|---:|
|100/1|scan|refused by recursive call budget|—|—|—|—|
|100/1|resident|66.429|153.678|0.552|0.548|8.345|
|100/10|scan|16.542|30.970|0.602|0.607|7.994|
|100/10|resident|66.286|154.822|0.594|0.632|7.405|
|100/50|scan|17.605|33.315|0.793|0.813|9.204|
|100/50|resident|68.344|155.073|0.885|0.923|9.338|
|1000/10 partitioned|scan|refused by recursive call budget|—|—|—|—|
|1000/10 partitioned|resident|69.214|157.660|0.719|0.761|11.347|
|1000/100 partitioned|scan|15.979|32.324|0.350|0.396|7.707|
|1000/100 partitioned|resident|65.004|154.442|0.551|0.502|6.223|

The 1000-unit test creates all real persistent unit nodes in one store, partitions collection capabilities per product, and actually queries two scopes; 10-product case 100 units per scope, 100-product case 10 per scope. Only two products' operations are active in the fixture (remaining units and collections persist). It uses shorter nominal StockUnit class name S, preserving schema relationships; declarations 60,036 and 62,916 bytes fit unchanged 64KiB limit. Alternate domain first/warm/back measurements for the resident path: 69.774/0.783/7.478ms (1000/10) and 63.485/0.569/4.094ms (1000/100). Re-entering an earlier domain after another read reuses Bina memory; authorization may need one rebuild after revision changes. Scan path fails for 100 units in one product, not a timing win. Single unpartitioned 1000 remains rejected by property-edge budget; 10000 still rejected by declaration bound. No unbounded import or limits raised.

The actual dominant warm gain above is safe host authorization memoization, also applied to original scan, not a claim of resident Bina map speed alone. Current small groups do not show reliable overall speed advantage, and cold costs are higher. Snapshot cloning and exact authority revalidation after committed mutations remain linear; the Bina hash bucket access itself is expected amortized constant lookup but end-to-end runtime is not. Common source functions in the two session sample files are duplicated pending source-module composition; both must be updated together. The optimized path is an experimental selectable implementation, never substituted automatically for the scan. For genuinely large single domains, design bounded segmented import and selective per-revision graph authority, then validate—not remove limits.
