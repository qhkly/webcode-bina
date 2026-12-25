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

### Measured break-even, not an automatic promotion threshold

`python3 tools/mall-session-breakeven.py` and `python3 tools/mall-session-breakeven.py --projection` use the same fixed debug host SHA recorded above. Each size/path has three independent fresh stores and sessions, alternating path order, 100 warm reads, four actual reservations and an immediate post-write read after each. Every result is checked. The projection baseline is the real nonresident Bina compact scan from stage one (not a Rust hash table); the original recursive sample is unchanged. Both share the same host authority cache. The benchmark was run while the full regression suite was executing; timings are illustrative, not production SLOs.

Below each first cost is the paired median extra first stock invocation (including source preparation); read savings are paired median warm-call differences, with observed pair range. Thresholds are estimated **number of warm reads, rounded up**. For mixed reads/writes, first-write and immediately following read cost are included; subsequent write savings and first post-write read are amortized over each write interval, replacing one ordinary warm read. The mixed estimate assumes the same stock workload persists (only four real reservations were measured; replenishment and sustained write-heavy workloads are not measured). A dash means not a credible finite estimate or that baseline is rejected, not that the index is infinitely fast.

|units/products|baseline|extra first ms|warm saving ms (3 pair range)|read-only|100 reads/write|10 reads/write|1 read/write|
|---|---|---:|---:|---:|---:|---:|---:|
|10/1|original|49.308|-0.0412 (-0.0423…-0.0402)|—|—|—|—|
|20/1|original|48.892|0.0412 (0.0354…0.0423)|1187|3920|2607|599|
|30/1|original|49.305|0.1391 (0.1386…0.1399)|355|1319|2631|—|
|32/1|original|call budget|—|—|—|—|—|
|100/10|original|50.539|0.0052 (0.0005…0.0054)|—*|—|—|—|
|100/5, 120/4, 128/4|original|query/call budget|—|—|—|—|—|
|10/1|projection|37.441|0.0287 (-0.0877…0.0479)|—|—|—|—|
|20/1|projection|39.563|0.1516 (0.1459…0.1627)|261|918|857|—|
|30/1|projection|38.126|0.2573 (0.2518…0.2601)|149|532|493|260|
|32/1|projection|36.918|0.2733 (0.2709…0.2736)|136|484|410|—|
|100/1|projection|38.753|1.0731 (1.0065…1.1347)|37|121|97|34|
|100/5|projection|39.283|0.4515 (0.4475…0.4572)|87|299|272|151|
|100/10|projection|39.447|0.3999 (0.3789…0.4106)|99|342|292|107|
|120/4|projection|38.161|0.6003 (0.5930…0.6088)|64|222|188|81|
|128/4|projection|39.045|0.6501 (0.6487…0.6530)|61|206|185|92|

* The original scan's raw 100/10 division gives ~9,665 reads, but the absolute savings are only 0.5–5.4 microseconds and should not be trusted as a stable deployment threshold (the previous session also measured no advantage). Prefer the fastest applicable baseline: for small domains this is the existing original scan; for domains where its legitimate execution budget rejects, the iterative projection is an applicable fallback. The observed crossover depends on total authorized scope size, per-product matches, read/write frequencies, source/authority cold costs, and the baseline; there is no one universal product count. No automatic transition is enabled. The 1000-unit test also now verifies exact results after two reservations, alternate domains, and process restart (mall_index 6/6).

### Like-for-like Bina-defined hash vs Rust HashMap called by Bina

Reproduce: `cargo test -p binary-grammar-exp --lib --offline compare_bina_defined_hash_and_rust_native_hashmap -- --ignored --nocapture`.

The explicitly ignored performance experiment in `collections/hash_bench.rs` uses the production Bina checked interpreter and existing local collection Arena for all three paths. A test-only trusted host retains a handle across phases, so all containers remain live, and divides larger batches into identical 50-operation Bina calls (10 for size 10). Mall graph, transactions and authority are deliberately excluded. No product import, budget or default has changed. Each phase is timed inside the same debug process, after source checking; seven independent rounds rotate path order. Each round builds a fresh map, looks up every key in reverse order, updates every value, and looks up every key again. Every value and checksum is asserted. The identical positive integer keys are generated by `(i*104729+12345)%1000003+1`, with values `i+1` then `i+2`. Both Bina implementations use fixed-capacity open addressing and linear probing from existing array primitives; only the bucket hash differs. Mixed hashes bounded keys with `((k*2654435761)%2147483647)%cap`. Experimental, not a secure hash or product change.

Medians in milliseconds, including Bina interpreter and host calls, excluding source checking. Total is the median of actual phase sums, range across all seven rounds. Same debug executable for all variants; measured alongside workspace tests.

|entries|path|build|read all|update all|read again|total (range)|
|---:|---|---:|---:|---:|---:|---:|
|10|Rust HashMap|0.045|0.056|0.039|0.055|0.195 (0.194–0.246)|
|10|Bina modulo|0.132|0.145|0.124|0.144|0.545 (0.544–0.567)|
|10|Bina mixed|0.134|0.147|0.126|0.146|0.552 (0.551–0.577)|
|100|Rust HashMap|0.394|0.526|0.360|0.518|1.810 (1.777–1.834)|
|100|Bina modulo|1.259|1.400|1.219|1.401|5.292 (5.241–5.434)|
|100|Bina mixed|1.418|1.561|1.364|1.563|5.943 (5.879–6.038)|
|300|Rust HashMap|1.169|1.583|1.075|1.573|5.411 (5.369–5.502)|
|300|Bina modulo|4.411|4.877|4.253|4.913|18.460 (18.321–18.594)|
|300|Bina mixed|3.965|4.383|3.803|4.378|16.502 (16.487–16.721)|
|500|Rust HashMap|1.946|2.618|1.786|2.614|8.989 (8.919–9.034)|
|500|Bina modulo|6.603|7.379|6.396|7.390|27.871 (27.694–27.942)|
|500|Bina mixed|6.494|7.300|6.253|7.280|27.315 (27.219–27.482)|
|1,000|Rust HashMap|3.884|5.250|3.587|5.259|18.003 (17.844–18.965)|
|1,000|Bina modulo|13.402|14.925|12.923|14.970|56.160 (55.980–59.158)|
|1,000|Bina mixed|12.852|14.457|12.307|14.312|53.987 (53.482–54.928)|
|10,000|Rust HashMap|37.911|52.681|36.104|52.805|180.217 (173.104–183.778)|
|10,000|Bina modulo|488.707|502.999|481.611|504.786|1983.548 (1965.666–2021.000)|
|10,000|Bina mixed|131.013|147.622|127.078|147.605|555.645 (536.958–567.066)|

At 10,000 entries, initial insertion averaged 14.8845 probes, max 39 with modulo, versus 1.1464 and 3 with mixed (independent simulation of exactly the same keys/layout). Changing only Bina's source reduces total 3.57x, still 3.08x slower than Rust HashMap. At 1,000 it remains about 3x slower. Demonstrates source-level algorithm evolution and a real remaining gap. It does not isolate individual interpreter/host-call costs, establish release/native-code performance, or imply the mixed hash works for arbitrary signed keys. The simple hash can be vulnerable to chosen collisions; Rust's standard randomized HashMap is a general-purpose keyed hasher and dynamically grows. The Bina fixture knows entry count, reserves a fixed ~50%-loaded table and supports only positive keys/hits/updates (no deletion, resizing, generic salt/adversarial defense). At 10,000 it allocates 40,002 Int cells = 320,016 bytes for array payload; Rust HashMap actual capacity, metadata and allocator footprint not measured, so no memory winner is claimed. Neither fixture tests adversarial misses or duplicate/delete semantics. These omissions favor experimental Bina, not a general replacement. Mall index stays opt-in; no product hash function changed.

Resident-index product regression: 303 Rust tests passed, 0 failed, 3 ignored, plus Node cold-bundle case 1/1. Subsequent 1,000-unit cross-domain/restart test separately covered by mall_index 6/6; benchmark explicitly executed and passes all 126 runs (6 sizes × 3 paths × 7 rounds), no product-runtime modifications.

### Attribution of the remaining runtime gap (test-only)

Commands:
```sh
cargo test -p binary-grammar-exp --lib --offline attribute_hash_lookup_overheads -- --ignored --nocapture
cargo test -p binary-grammar-exp --lib --offline attribute_redundant_probe_operations -- --ignored --nocapture
```

The first experiment separately replays the actual map workload with a counter in the trusted test host (not timing that counted replay), then runs a 9-round microbenchmark for the same loop, key/value types, wrapping function calls, assertions and 50-operation chunks, with sequential keys. The inner operation either does nothing and computes the expected value, or uses one real array read/write, or uses one real Rust HashMap read/write. The no-storage path is only a control/check floor, not a map. All arrays and maps share the same Arena and interpreter.

**Actual container boundary counters**, excluding the one allocation and benchmark control imports:

|10,000 entries|build get/set|read get/set|update get/set|read again get/set|total calls|
|---|---:|---:|---:|---:|---:|
|Rust HashMap|0/10,000|10,000/0|0/10,000|10,000/0|40,000|
|Bina modulo|158,845/20,000|168,845/0|158,845/10,000|168,845/0|685,380|
|Bina mixed|21,464/20,000|31,464/0|21,464/10,000|31,464/0|135,856|

HashMap set internally checks presence and inserts in native Rust; this counter measures Bina-to-Arena import calls, not the number of CPU hash operations in Rust. The Bina map probes 11,464 slots in the mixed case and 148,845 in the modulo case for each 10,000-key phase, as confirmed by counts and the actual source's extra re-read/write operations. The 3.40x boundary-count multiplier in the mixed case is real but is not an exact elapsed-time decomposition.

**Kernel medians**, ms for all operations in one phase, nine independently rotated runs:

|entries|kernel|build|lookup|update|lookup again|total median|
|---:|---|---:|---:|---:|---:|---:|
|1,000|control only|2.312|4.709|2.300|4.687|14.089|
|1,000|array|2.987|4.914|2.918|4.890|15.810|
|1,000|Rust HashMap|3.557|5.109|3.259|5.120|17.049|
|10,000|control only|22.986|46.628|22.917|46.631|139.248|
|10,000|array|29.068|48.765|29.014|48.758|155.646|
|10,000|Rust HashMap|34.591|50.972|32.751|50.918|169.378|

Control computes an expected value rather than importing it, so subtracting durations is not an exact primitive latency. The kernel uses sequential rather than the distribution benchmark's pseudo-random keys. The floor already consumes ~139ms at 10,000; substituting optimized native HashMap only adds ~30ms here, while the Bina-defined mixed-map experiment pays substantially more control/dispatch/probe cost. Each checked import in `compiler/ir.rs` evaluates argument expressions, collects a Vec, checks types, dispatches through HostImports, and checks result type; Arena verifies its import and handle, type and capacity. Bina function calls additionally look up function definitions and construct a BTreeMap binding frame, and variable reads/let/while use BTreeMap lookups/inserts. Rust's HashMap performs its complete inner algorithm using compiled machine code inside one value-level call. The same benchmark executable, same data and same safety limits do not remove this execution-tier asymmetry. No CPU sampling or exact per-expression timing was performed.

The second experiment changes only guest Bina source. Mixed is unchanged; lean avoids a redundant read by encoding slot and occupancy in the probe result, but introduces extra control/auxiliary call; fast uses a direct first-probe case, falling back to the same bounded loop only if collision occurs. Both lean and fast record exactly 95,856 boundary calls at 10,000, vs mixed's 135,856. Seven rotated rounds; same keys and checks as the original map benchmark.

|entries|Bina variant|build|lookup|update|lookup again|total median ms|
|---:|---|---:|---:|---:|---:|---:|
|1,000|mixed|12.704|14.238|12.312|14.257|53.498|
|1,000|lean|14.785|15.336|13.866|15.297|59.205|
|1,000|fast|9.453|10.019|8.690|10.005|38.181|
|10,000|mixed|131.600|146.879|127.203|147.011|552.235|
|10,000|lean|151.132|156.987|143.643|157.113|609.707|
|10,000|fast|102.874|108.932|95.013|108.513|415.997|

Deleting import calls alone did not guarantee speed (lean slower despite 40,000 fewer calls). Fast and lean have identical import counts; avoiding the interpreted helper/loop for first-slot matches yields ~32% lower total time than lean at 10,000, and ~25% lower versus unchanged mixed. This is a controlled guest-side source change, not an improvement in Rust, memory bandwidth, or graph I/O. It demonstrates the relevance of generated control flow and interpreter dispatch as well as array crossing count. No claim of precise allocation/CPU attribution; no release-mode or native-compiled Bina map measurement.

The most useful next direction is to compile/specialize a verified Bina-defined hotspot as a whole (inlined probe arithmetic, local validated slot operations and loop), caching its checked compiled form without rebuilding the Rust runtime. First prove target parity with the same workload and security limits; a separate benchmark is needed for native/optimized execution comparison. Keep the map's mathematical behavior and bounds owned by Bina; do not replace it with a hard-coded Rust HashMap merely to win the benchmark. Preserve the existing opt-in mall path and its transaction/permission tests. Both attribution experiments passed, no product execution code altered.

### Native compilation proof: the same Bina-defined hash, actually executed

Reproduce:
```sh
cargo test -p binary-grammar-exp --lib --offline compare_native_compiled_bina_hash -- --ignored --nocapture
```

**Existing product limitation verified:** normal public `emit_rust` rejects unresolved imports; native ABI2 rejects Ref and Bytes. The test asserts both on an actual checked array-import program. The real mall session cannot yet be compiled this way as-is. This is an isolated test only, not a new supported product ABI.

The test adapts the same guest Bina hash algorithms used above (mixed and first-probe fast) and Rust HashMap competitor to checked ABI2 Int/Bool imports. The Ref token is replaced by a bounded, checked integer handle and Bytes diagnostic assertions by a Boolean guard. The test host implements only generic array allocation/read/write and ordinary Rust HashMap allocation/read/write and failed-check handling. The same primitive implementation is compiled into both the test's interpreted host and generated executable; keys/values/bounds are identical. There is no Rust implementation of the Bina hash/probe algorithm. Bina source is parsed and checked by the existing compiler, then emitted by the existing `Program::emit_native_unit` ABI2 machine-code backend via generated Rust and compiled with real rustc. The generated program executes the exported Bina functions through typed native bindings. No hand-written Rust replacement for guest control flow. A fresh live container is allocated per round, chunks use the same 50 logical operations (10 at size 10), every lookup checks each value and checksum, updates are verified. Arithmetic is checked; callback validates depth, fuel, argument count, storage limit, handle and indexing. Test-only ABI glue casts a trusted host-owned state pointer in the generated executable; guest never receives a pointer or gains raw access. It is not a review of production security or dynamic loading.

Environment: Apple arm64, rustc 1.95.0 (Homebrew). Optimizations `-C opt-level=0` and `-C opt-level=3`, both with overflow checks and panic abort. Same generated executable for each three-way comparison. Bina source checking, emission, and executable compilation measured separately and excluded from run timing. Seven rotating independent rounds for each of six sizes in each of three modes × three paths (378 runs). O3 remains a fairness comparison of compiled guest paths; the Rust competitor also uses a Bina wrapper and native callback, not a direct Rust microbenchmark.

Second complete run: total median ms for build + all hits + update all + all hits again.

|keys|IR Rust|IR mixed|IR fast|O0 Rust|O0 mixed|O0 fast|O3 Rust|O3 mixed|O3 fast|
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
|10|0.223500|0.582708|0.430874|0.014501|0.008084|0.005749|0.003291|0.002708|0.001835|
|100|2.065917|6.270582|5.581249|0.119416|0.073748|0.059624|0.025500|0.022834|0.016914|
|300|6.179667|17.630955|13.561334|0.357623|0.194042|0.142751|0.069420|0.063082|0.045167|
|500|10.440081|29.403332|22.512039|0.615048|0.321665|0.233997|0.118622|0.103001|0.072211|
|1,000|20.805374|57.688917|42.010631|1.238912|0.621043|0.437377|0.242962|0.198039|0.132667|
|10,000|207.851718|593.835909|453.114172|11.908628|6.570467|4.823628|1.244037|1.222680|0.934378|

10,000-key phase medians (ms), with seven-round observed total range:

|mode/path|build|read|update|read again|total range|
|---|---:|---:|---:|---:|---:|
|IR Rust|41.730591|62.978879|39.999205|62.804618|205.697256–208.371661|
|IR mixed|137.576996|161.593835|132.582873|161.290788|591.279754–605.397946|
|IR fast|108.656542|121.763590|99.953623|122.102130|450.757531–454.250334|
|O0 Rust|4.911752|2.013084|2.965028|2.009210|11.832454–11.987225|
|O0 mixed|1.699696|1.726714|1.404762|1.720754|6.459345–6.643999|
|O0 fast|1.347342|1.227241|0.989300|1.249084|4.689451–4.864536|
|O3 Rust|0.358791|0.356791|0.174249|0.373541|1.176994–2.595934|
|O3 mixed|0.254668|0.379759|0.210167|0.376798|1.008343–2.016620|
|O3 fast|0.193040|0.324664|0.131460|0.284547|0.833296–1.102200|

The initial 1,000/10,000 pilot also passed and yielded O3 10,000 totals Rust 0.961755ms, mixed 0.832612ms, fast 0.671278ms. Different absolute times reflect environment variability; both rounds show the specialized fast guest beating the Rust general map in this **specific known-capacity positive-key hit/update workload** (about 25–30% lower elapsed time). The second mixed path is effectively tied; do not claim a robust win from its 1.7% median difference. The fast guest remains fixed-size/no deletion/randomized defense and does not establish superiority in general. The Rust map dynamically grows and hashes arbitrary signed integers; it was not pre-reserved, because the actual baseline `hashmap.new` has no capacity parameter. This is a meaningful public API comparison but sizing benefits the guest; a pre-reserved native-map control would help isolate that advantage.

Second complete run checking/emission: Rust 37.9425/0.0767ms, mixed 75.2300/0.1089ms, fast 100.9459/0.0961ms. Compiling all three together O0 128.007ms (584,008 bytes), O3 194.057ms (489,032 bytes). Compilation itself is a real fixed cost and requires rustc; no claim that new structures can yet be seamlessly compiled/loaded into existing mall sessions. The native experiment supports pursuing checked compiled specialization of guest-defined structures, rather than binding each structure to a hard-coded Rust algorithm. The next product milestone must separately implement and verify portable, safe Ref/Bytes or scoped handle ABI, per-revision artifact validation, session/transaction integration and dynamic activation. No product runtime/API/default, prior regression, or branch outside this test worktree was altered.

### Fairness control: preallocated Rust HashMap

`cargo test -p binary-grammar-exp --lib --offline compare_native_preallocated_hashmap -- --ignored --nocapture`

Adds only a test-host capacity constructor. Same checked Bina→ABI2→rustc machine code, same bounded key distribution, same allocation/check/update semantics, same chunks, seven rotating rounds. Four paths: Rust default, Rust with `HashMap::with_capacity(n)`, Rust with `HashMap::with_capacity(2*n+1)`, Bina fast with `2*n+1` buckets. Rust's standard randomized hasher is unchanged in all variants. Its public `capacity()` is usable entries, not physical bucket count, so these narrow/wide controls bracket the Bina bucket count rather than assert exact equal physical load: at 1,000 Rust capacity 1,792/3,584, Bina 2,001 slots; at 10,000 Rust 14,336/28,672, Bina 20,001 slots. No memory-footprint claim. The Bina deterministic bounded-key mix is not equivalent to Rust's randomized collision resistance; the workload is trustworthy and fixed. Do not use this as a comparison of equal adversarial security or arbitrary-key maps.

O3 medians (milliseconds), seven independent rounds each:

|keys|path|build|lookup|update|lookup again|total (observed range)|
|---:|---|---:|---:|---:|---:|---:|
|1,000|Rust default|0.031294|0.024915|0.013167|0.024708|0.093918 (0.091710–0.112126)|
|1,000|Rust reserved n|0.013585|0.024751|0.013125|0.024707|0.076375 (0.075958–0.087627)|
|1,000|Rust reserved 2n+1|0.013667|0.024791|0.012960|0.024667|0.076125 (0.075534–0.081252)|
|1,000|Bina fast|0.011542|0.018419|0.008126|0.018207|0.056420 (0.055625–0.059831)|
|10,000|Rust default|0.273751|0.283289|0.142584|0.279456|0.982996 (0.963131–1.070156)|
|10,000|Rust reserved n|0.139622|0.280001|0.142539|0.278506|0.840293 (0.832616–0.864136)|
|10,000|Rust reserved 2n+1|0.136711|0.296160|0.142788|0.292514|0.868219 (0.864247–0.912962)|
|10,000|Bina fast|0.131959|0.221626|0.097169|0.224466|0.675984 (0.667383–0.678111)|

O0 total medians (ms) at 1,000: default 1.256960, reserved n 0.996872, wide 0.988503, Bina fast 0.454418. At 10,000: default 12.082000, reserved n 10.061857, wide 10.191120, Bina fast 4.914162. Preallocation materially reduces Rust build cost, as expected; the Bina specialized hash still takes ~20% less than fastest preallocated Rust at 10,000 and ~26% less at 1,000 in this fixed-size, nonadversarial positive-key workload. This is a stronger controlled result than comparing only Rust default allocation, not proof of a general-purpose replacement. The benchmark-only heap primitive remains bounded; production runtime/ABI and default mall path are unchanged. All 168 mode/path/size/round combinations passed (including adapted IR).

### Actual mall session native shadow: verified boundary, not a speed path

`bina app-session <declaration.bapp> <store-dir> --native-shadow` is an explicitly selected diagnostic mode; ordinary app-session behavior and default scan/interpretation remain unchanged. This stage avoids creating another VM or trusting a user-provided native module. It is **not** the final dynamically activated native runtime. It uses the existing checked program/ABI2 code generator and local Rust toolchain to build one isolated executable from a narrow function in the actual, verified Bina operation. The current implementation does not transfer the whole graph, Ref/Bytes, a raw pointer, or a mutable cache to foreign code.

The qualifying function must have 1–8 integer parameters, integer return, only Int/Bool literals/bindings/control/checked arithmetic, and direct exact-signature `cache.read(Int)->Int` imports. It cannot call another function, use graph/Ref/Bytes or write. An explicit structural whitelist selects it from checked IR; no caller supplies native source, executable, imported library, or pointer. Native source is emitted from that sliced checked function, not reconstructed from source text or hard-coded as a Rust hash. A one-shot private temporary directory, fixed compiler arguments and generated ABI2 child replay harness are used. The local rustc trust assumption is the same as the existing build path; this is an explicit developer diagnostic, not an arbitrary native-load API.

The normal interpreter executes once with the existing authoritative `ReferenceEffects` and transaction. While an eligible function executes, the diagnostic records only its Int parameters and the ordered cache-read indices/results already permitted and charged by that invocation. The last valid successful function trace of the first successful operation is copied into the private child; the child must replay precisely those addresses, consume all reads, and return the same result. The child cannot query the actual cache, change graph/transaction state, return a new authoritative result, or observe a Ref. Compilation/child failure, trace mismatch, missing compiler, or timeout produces diagnostic fallback; interpreter return and normal transaction checks are unchanged. Failed original operations do not run the shadow. Limits: 4,096 trace reads, 8 scalar parameters, 256KiB input, bounded 5s compilation/1s child timeout, maximum eight attempted shadows per exclusive-store session, one per checked operation source version. Temporary files are removed. Diagnostics on stderr contain only match/fallback and timing, not values or graph data. Source bundle change already clears checked programs, authority and Bina memory, so the new eligible function is freshly generated and checked with the same host process.

Real integration test:
```sh
cargo test -p binary-grammar-exp --test mall_index --offline -- --nocapture
cargo test -p binary-grammar-exp --lib --offline shadow_eligibility_rejects
```

The 13-operation actual mall sequence (stock checks, duplicate and conflicting requests, reservations, sold out, orders) is compared to the original scan on a separate real store, then reads the same new inventory. At the sixth operation, while the same live host process holds the same declaration/store, both Bina stock/reserve sources are changed to the new mixed-hash function; the old and new operation versions each report two successful shadow verifications (four total). Normal values match the scan at every step. Restart verifies persistent stock/orders; with PATH deliberately empty native compilation fails and old interpreter still returns correct quantities. Static tests reject write, graph Ref, Bytes and unapproved helper calls. A separate shadow-mode rollback test fails after staging a real inventory/order write, observes no shadow for the failed operation, restarts with 2 tea/0 orders, then four concurrent shadow-mode clients compete for one cup: exactly one creates an order, and restart confirms 0 cup/2 tea/1 order. Existing resident index, scope isolation, 1,000 partition, concurrency and rollback checks remain applicable.

Fixed host SHA `aef05979265eb05ef511892a3117b51c70bf66ae55d849eea2dd659164f6b1cd`, debug host, actual small mall 50 warm queries before and after a real reservation. One independent fresh store/session per path, illustrative not a formal speed comparison:

|mode|first stock ms|warm stock median ms|first reserve ms|post-update warm median ms|
|---|---:|---:|---:|---:|
|default resident|63.083|0.344|163.462|0.348|
|native shadow|587.557|0.359|723.514|0.343|

Shadow compiler ~174/202ms and isolated child launch/replay ~350/352ms in this run. The 13-step regression showed four matches with compile 141–149ms and child 351–381ms. There is deliberately **no runtime speed gain** from this stage: it does not replace interpretation, verify all possible cache contents, or prove live native callbacks. It verifies actual checked source evolution and one concrete real trace before moving to trusted native loading. The next product path is a reviewed restricted host ABI for scoped scalar memory access, artifact identity/validation and controlled long-lived execution, keeping authority/transactions and interpreted fallback intact. Do not interpolate unrestricted graph text or load arbitrary untrusted native objects. Avoid another VM unless justified: reuse existing ABI2 emitter/linker with isolated or verified module loading, then measure end-to-end warm queries and writes against existing scan/interpreted paths. The added diagnostic is optional and does not claim the earlier isolated native HashMap benchmark's performance for mall operations.

Targeted results: mall_index first 7/7 including real source switch; added rollback/concurrency shadow test separately 1/1; static shadow eligibility 1/1; reference_io 6/6, typed_reference_io 30/30, app_concurrency 2 passed/1 ignored. Full workspace regression started independently.

### Long-lived native hot execution: actual read path, optional and bounded

`bina app-session <declaration.bapp> <store-dir> --native-hot` is separate from the one-shot `--native-shadow`. This is a real opt-in execution path, not shadow replay: after verification, the numeric result produced by the compiled long-lived child is used by the interpreter's caller, with exact fuel and host-read accounting. The default remains the interpreted resident index (and original scan where selected). The guest's pure Int/Bool/cache-read function is selected from checked IR (largest eligible function), emitted by existing ABI2 compiler, and compiled into a privately generated executable using the local Rust toolchain. No arbitrary third-party artifact, guest pointer, graph handle, or writer is accepted. This is a producer-trusted local child, not an OS sandbox for arbitrary machine code; native security depends on the structural whitelist, generated ABI and local compiler trust. There is no new production Rust hash implementation, no alternate VM, and no host rebuild when an operation source changes.

Only an operation with **zero graph write budget, no create grant and all read-only scopes** can enable this diagnostic execution path. The effects layer independently checks its initial no-write/no-create grant before exposing any snapshot. Reserve remains on the existing authoritative transactional interpretation. The current authorized bank's stable committed integer cells (max 65,536) and globally fresh generation are sent to the child only when needed. No staged allocation, invalidation, writes or new tokens can be used natively. Commit publishes a new generation on cell/token change; rollback and read-only commit do not; clear allocates a new one. The private child imports only bounded cache-cell reads, and retains the snapshot, not the graph. On matching generation the ordinary query sends just scalar arguments and current fuel. A source bundle change destroys checked programs, old workers, authority and derived memory, so the next undefined source is independently checked/compiled.

Every previously unseen parameter tuple in a generation is first interpreted and compared to native output, native read count and exact fuel consumption. Up to 64 tuples are kept as **verification evidence**, not as the returned result: each direct invocation still calls the native worker and verifies its produced value and budgets against that evidence. A newly committed generation requires fresh interpreted comparison and snapshot load. Every 16 direct invocations also executes real interpreted cross-check. A stale generation, unverified tuple or staged change uses the interpreter. Any child failure, timeout, protocol discrepancy, result/budget mismatch or unavailable host charge disables native for that program and falls back before consuming additional logical fuel or reference-read budget. Per-session compilation attempts capped at eight; snapshots capped at 1.5MB ASCII / 65,536 cells, arguments at eight, 4,096 child commands; compiler timeout 5s, snapshot 1.5s, evaluation 250ms. Child is killed/reaped and private directory removed when replaced or dropped. No sensitive values in diagnostic log.

Actual same-session 13-operation integration follows the original scan, runs repeated lookups (20 per stock operation), changes both Bina definitions while live, checks native execution summaries of 37 and 56 direct calls and six+ interpreted verifications, then verifies correct restart and missing-compiler fallback. Shadow and hot each have direct rollback/concurrent contention tests: reserve fails after staging real inventory/order changes, the restart still has 2 tea / 0 orders, then four competing clients create exactly one cup order. Unit tests prove generation changes only on commit/clear, fail closed on stale version or unseen args, consume native result on a verified tuple, and force both a mismatch and a killed worker: interpreter fallback leaves fuel/read budget unchanged. Targeted actual results: mall_index 10/10; reference_io 6/6; typed_reference_io 30/30; app_concurrency 2 passed / 1 ignored; new protocol/version and generation unit tests passed.

#### Real end-to-end acceleration measurement

Run:
```sh
python3 tools/mall-native-hot-bench.py
python3 tools/mall-native-hot-bench.py --total
```

Real data generated into persisted graph, unchanged scope/property budgets. 100 units/10 products in one domain; 1,000 units/100 products across ten domains, with the active domain containing 100 units/10 products (not a 1,000-unit single-domain measurement). Each of three independent rotated sessions runs original stock scan or Bina resident stock, six distinct product aggregate in one Bina call (or total stock by traversing all 201 hash slots), 50 warm calls, real reservation, and another 50 calls. All output checked. Scan batch uses direct scoped projection/iteration; scan total uses direct refs.count, an optimized existing primitive. Native mode uses actual compiled return, not supplied interpreter result. Debug host, concurrent regression activity noted; no claim of precise deployment SLO.

Six-product aggregate, fixed host SHA `f45f669209bf4ebfd5eec6d74293f2cf054c057cd0088763d7ced89bc00ebec9`:

|units|mode|single warm ms|batch warm ms (three-run median range)|batch after-write warm ms|
|---:|---|---:|---:|---:|
|100|scan|0.6157|1.3352 (1.2967–1.3617)|1.3108|
|100|resident|0.6704|0.6926 (0.6853–0.7699)|0.7016|
|100|native hot|0.6921|0.6806 (0.6608–0.7109)|0.8128|
|1000 partitioned|scan|0.6091|1.3265 (1.2706–1.5763)|1.2898|
|1000 partitioned|resident|0.6860|0.6923 (0.6907–0.7110)|0.7200|
|1000 partitioned|native hot|0.7747|0.6856 (0.6553–1.0162)|0.6794|

Native single-query medians did not improve. Six-product aggregation has an obvious gain from resident Bina layout vs scan, but native-over-resident median difference is only ~1–2% and overlaps observed run variability; post-write direction varies. Native first warm stock activation ~547/643ms and first native batch compile+execute ~717/617ms, far more than expected recurring savings. Do not promote these workloads automatically.

Total stock query, fixed host SHA `972bf833a30086efc858bfdd25947da7de165e08ce83d31f88f557fca4ab6268`:

|units|mode|total warm ms (three-run range)|total after-write warm ms|
|---:|---|---:|---:|
|100|scan direct count|0.5099 (0.5073–0.5104)|0.5189|
|100|resident traversal|1.1843 (1.1682–1.1853)|1.1947|
|100|native hot traversal|0.7231 (0.7231–0.7273)|0.7389|
|1000 partitioned|scan direct count|0.5157 (0.5097–0.5201)|0.5339|
|1000 partitioned|resident traversal|1.2049 (1.2021–1.2301)|1.2358|
|1000 partitioned|native hot traversal|0.7518 (0.7317–0.7623)|0.7746|

Actual native traversal reduces the heavier Bina-defined traversal by 39%/37.6% relative to interpretation, including post-update revalidation and continued reads, proving a workload can amortize IPC. Yet the direct existing count primitive remains faster because it directly answers this exact query. Choose the simplest proven path for the actual operation: current small stock lookup scan or resident; six-product batch resident; total direct count. Do not enable native by default merely because native guest microbenchmarks beat Rust, and do not invent complexity to force such a result. The child activation costs ~500ms; the ~0.46ms steady traversal reduction would require roughly 1,100 stable calls to recover cold compilation compared against resident traversal, and cannot beat the faster direct-count baseline. The next performance milestone, only if needed, is a reviewed **in-process trusted ABI2 read-only module** or a generalized bulk primitive to remove IPC; preserve checked guest ownership, artifact validation, safe failure/overflow handling and scoped memory rather than loading unrestricted machine code.

#### Custom aggregate without a direct equivalent count primitive

`python3 tools/mall-native-hot-bench.py --max` runs an actual inventory statistic: maximum per-product available quantity. One unit is reassigned from p1 to p0 in the data fixture, giving p0 11 / p1 9 / others 10. A real reservation of p0 must change the maximum from 11 to 10. The scan baseline is a bounded authorized projection of stock-product/status followed by a temporary per-product grouping table; resident Bina computes max by traversing its same 201 cache slots; native uses the compiled same guest max function. All lookup and post-write results are asserted. As before, 1,000 total is partitioned into ten domains with 100 active units, not a 1,000-unit single-domain benchmark. Same three rotating fresh sessions, 50 warm before/after reads, fixed final host SHA `17a7a28e49f84f2c082e607c56898d6e632cab94cf3d255bd4edb331ea097bb3`.

|units|mode|first max query ms|warm max ms (three-run range)|after-write warm max ms|
|---:|---|---:|---:|---:|
|100|projection scan/group|38.2770|2.1632 (2.1502–2.1771)|2.1625|
|100|resident interpretation|79.2248|1.3816 (1.3705–1.3897)|1.3936|
|100|native hot|553.0429|0.7944 (0.7918–0.8283)|0.8155|
|1000 partitioned|projection scan/group|41.2327|2.2080 (2.1692–2.2332)|2.2004|
|1000 partitioned|resident interpretation|82.0007|1.3896 (1.3773–1.4004)|1.4368|
|1000 partitioned|native hot|584.6510|0.8516 (0.8404–1.0549)|0.9232|

Native warm max reduces runtime ~42.5%/38.7% versus the resident interpreter, and ~63.3%/61.4% versus this equivalent projection/group baseline. Unlike total stock, max cannot be answered by a single existing count; here the native path is faster than both implemented alternatives. This remains an experimentally selected custom aggregate, not a claim every possible baseline is slower. First activation adds ~474/503ms over resident's first max call; at observed steady savings, approximately 808/935 warm max queries are needed to recover that one-time extra latency. The benchmark also activates stock separately, which does not pay off; the global opt-in is not automatic promotion. A practical policy must focus only on a repeatedly used expensive operation and respect the unchanged 1,024-command session cap. The result motivates reusable verified compiled artifacts or an in-process reviewed ABI, rather than automatic JIT of every small query.

Regression note: the initial complete hot regression exposed an existing wide-AST/bootstrap signature test now overflowing its debug interpreter stack. The failure reproduced independently. The optional native dispatch and its argument collection were moved out of the recursive interpreter frame into a non-inlined helper (commit 998a0f8); the exact original test now passes with unchanged stack/budget and unchanged test source. Old shadow workspace run finished 308 passed/0 failed/8 ignored. Latest complete hot workspace regression was restarted after stack fix; latest mall_index all 10 passed.

Final complete regression after the stack-frame fix: `cargo test --workspace --offline --quiet` returned exit 0, **310 passed / 0 failed / 8 ignored** (ignored explicit performance cases and existing platform/concurrency opt-ins remain separately described). `node --test tools/tests/agent-check.test.mjs` returned 1 passed / 0 failed. No host code changed after that run; subsequent [BOU roadmap](decision/bina-optimization-units.md) is design documentation only. All work is on the independent candidate branch.
