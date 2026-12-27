# Relation-query index pilot — 2026-12-27

## Decision
The graph remains the source of truth. Do not persist another copy of the relations or change query meaning. Reuse work already done inside a single invocation:
- Semantic validation and property decoding now share the already-read incoming adjacency of the same immutable node. Every original graph/type/binding check remains.
- Lazily derive a field → value → ordered owners index from the *validated* slots at the first find/count/select, paying the existing slot traversal budget once. Counts use the stored set size; finds preserve zero/one/multiple behavior; ordinal selection preserves ascending owner identity (subsequent ordinal traversal is charged). Staged writes and constructors maintain the index; unsuccessful invocations discard it. No index survives an invocation or becomes authority.
- Point methods, snapshot/rows, package/source/store formats, graph limits and declaration limits are unchanged.

## Reproducible evidence

| Workload | Prior candidate 6d40ae0 | This candidate |
|---|---|---|
| CLI 500 devices, ordinary full-scope borrow | failed property-query edge budget (previous real reproduction) | success, 66.686 ms |
| CLI 500 devices, full-scope count after borrow | prior full scope exceeded edge budget | 499 unheld, 1 held by Bob; count 56.656 ms |
| Explicit existing typed host entry, 1000 members, 8 counts in one invocation | new identical test failed reference query budget | all eight counts correct, 27.241 ms (another run 28.326 ms) |
| CLI 1000 devices, 53,166-byte declaration | — | init 616.31 ms; full count refused by unchanged property query edge budget |
| CLI 10000 devices, 530,166-byte declaration | — | rejected at init by existing 64 KiB declaration-size gate |

For a separate, simpler CLI fixture: 500 devices init 200.07 ms; count 56.53 ms (all 500). These are real debug-build single observations, not production p90 or speedup ratios. The 1000-member host test uses the existing documented host edge ceiling (262144), not a changed application default (16384); 4096 call budget unchanged. The 1000-member test also proves staged mutation changes the indexed count and find immediately, ordered selection, exclusion of an out-of-scope matching object, and persistence. Creation after initial query and failed creation rollback tested separately.

Final live test results: app_evolution 7, reference_io 6, typed_reference_io 33, app_concurrency 2, local_data_service 14, graph_effects 2, binary-storage 15. **79 passed, 0 failed, 1 explicitly ignored helper**. The 500-device three-version evolution test still verifies old relation preservation and point operations; it now also verifies full-scope borrow and count without widening budgets.

Run with the established isolated cached build, offline locked, one job:
```sh
cargo test -p binary-grammar-exp --test app_evolution --test typed_reference_io --test reference_io --offline --locked -j 1 -- --nocapture --test-threads=1
cargo test -p binary-grammar-exp --test app_concurrency --test local_data_service --test graph_effects --offline --locked -j 1 -- --test-threads=1
cargo test -p binary-storage --lib --test final_state --test writer_gate_lifecycle --test lifetime --offline --locked -j 1 -- --test-threads=1
```

## Next boundary
The remaining bottleneck is **initial full collection projection**, not repeated lookup. A 1000-member full app query still fails; a 10000-member monolithic seed declaration cannot even start. Do not claim either as solved, and do not raise limits to hide it. Separate executable declaration from bulk durable data; then evaluate a derived, revision-bound relation index / bounded query cursor over real data, preserving whole-scope validation, ordering, staged writes, and atomicity. Measure actual 1k/10k data independently of source and handle size. Do not introduce new language syntax merely for this pilot.
