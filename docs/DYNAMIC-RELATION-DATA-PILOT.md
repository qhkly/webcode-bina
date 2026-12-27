# Durable dynamic relation data — 2026-12-27 pilot

## First principle

The declaration defines types, fields, operations and initial constants, not the number of live records. A new object is a new node and typed relations in the existing graph. It should not require enumerating unrelated existing objects just to construct it.

An explicitly marked local point operation may now use the existing bounded durable constructor. It still validates schema, target type, declared field pairs, root membership, quota, direct-only imports, and atomic effects. It cannot enumerate its full collection or gain additional existing owners. No new persisted format or new Bina import is introduced.

The second bottleneck was shared relations: an object with thousands of inbound value/predicate bindings was repeatedly scanned just to find role/marker edges. The generic Graph now can materialize **an exact two-edge join**: B(source, tag) AND B(source, target). It is derived, bounded to four tags and 262144 links per enabled app role/marker index, with no WAL metadata; connect/disconnect maintain it exactly, deletion/overflow discard it, and restoration starts from the graph. A missing index returns to the original bounded traversal; it never returns partial matches. Semantic and fact decoders still validate actual statement/binding shapes. Index construction and maintenance are distinct lifecycle work; the existing 16384 edge / 4096 call / 64 creation-per-operation budgets were not raised.

## Actual evidence

- Prior candidate could not initialize 10,000 records from a monolithic declaration (530166 bytes, existing 64 KiB bound).
- Point constructors alone: a fixed 374-byte declaration and app-session created 4096 real objects in 0.953 s; the next batch refused at the existing property edge budget, with no partial success.
- New indexed graph: **10,000** real devices in a **382-byte** declaration, 156 batches of 64 plus 16; actual app-session execution 1.567 s and final rerun 1.531 s. Reopened persistent store: exact 10,000 root members and 158 commits, sampled first/middle/last typed properties correct, unchanged declaration. This is debug-build single-host timing including session init/commits, not p90 nor a storage throughput claim.
- Separate 1024-record cold-CLI path succeeded in 2.829 s. A 65-object request with quota 64 fails atomically, verified unchanged WAL and membership after reopen.
- Full count of the 10,000 collection still rejects at the unchanged collection grant budget; no WAL change. This is not yet a 10,000-record query solution.

Regression: core 6, app_evolution 9, reference_io 6, typed_reference_io 33, storage 15, pattern 4, app_concurrency/local_data_service/graph_effects 18: **91 passed, zero failed, one existing ignored helper**. Tagged graph test compares results against authoritative edges through tag/target connect, disconnect, duplicate operations, clone, overflow, deletion and rebuild. Temporary stores removed by the test fixture.

Reproduce:
```sh
cargo test -p binary-grammar-exp --test app_evolution --offline --locked -j 1 ten_thousand_dynamic_devices_persist_without_growing_declaration -- --nocapture --test-threads=1
cargo test -p binary-core --lib --offline --locked -j 1
```

## Next

Full scalar aggregate should use checked relations without materializing a property handle/grant for every row. Validate all actual members before deriving an index; keep ordering and type checks, and reuse only at an identical store revision. Do not raise handle limits. A separate necessary follow-up: additive evolution presently rejects apps with constructors; it must discover live instances from actual graph relations, not just the initial declaration, before enabling default-field migration on dynamic data. Do not treat the 10,000-record write proof as proof of upgrade or complete query.
