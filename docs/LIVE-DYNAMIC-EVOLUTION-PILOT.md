# Live dynamic instance evolution — 2026-12-27

The source declares a class, not its lifetime population. The previous
evolution path recognized only named initialization objects and rejected apps
with constructors. That meant the dynamic data pilot could not upgrade.

The checked additive transition now derives every existing instance of each
affected class from the authoritative graph's plain nominal relations. It
validates unique instance types, plain unshared statement shapes, old seed
identity and actual collection membership. Existing operation signatures,
constructor grants/quotas and scope checks remain compatible. It adds the
declared default relation to every actual affected instance (including
anonymous runtime-created objects), not just seeds. New class/default metadata
and those graph facts are committed in the same WAL transaction and the same
application identity is retained. No new syntax, data file, per-app migration
script, store replacement, or permission subsystem.

## Actual proof

- Real app-session created 1024 anonymous devices, 960 good, 64 bad, without
  declaring those devices in source. Then app-evolve added location with
  default home. **430.086 ms** last run (433.863 ms first).
- All 1024 root member IDs identical, old edges subset of new graph, exactly one
  commit. Old state counts unchanged; all 1024 locations home, zero remote.
- Second identical upgrade is a no-op; old binding rejected. New constructor
  adds 64 bad devices with both fields, correct final counts (1088 home,
  128 bad). The persisted index reads actual graph, not new source counts.
- 1088 old members with a single additive default: existing 1024-default
  safety budget rejects *before* any WAL change. Old declaration still reads
  all original data. This bound is now actual cardinality, not seed count.
- Simulated torn dynamic upgrade with 128 actual instances: truncate only
  new WAL record; reopen old declaration, 64 good/64 bad and original IDs
  preserved, new field absent. Reapply upgrade and get 128 home.
- Duplicate live instance type injected into temporary store rejects before
  metadata or graph changes. All previous seed and related-entity upgrade
  tests continue to pass.

Final actual tests: app_evolution 13, typed_reference_io 33, reference_io 6,
app_concurrency/local_data_service/graph_effects 18, binary-storage 15:
**85 passed, 0 failed, one explicitly ignored helper**. Real local debug-build
single observations, not formal proof or cross-platform release.

## Next design question
This candidate materializes a default fact for each actual object, preserving
the existing explicit-fact semantics and original atomic effect budget.
Ten-thousand-record **write and scalar-count** acceptance is already separate;
ten-thousand-record **add-field** is not yet supported. Instead of blindly
raising the 1024 default-fact limit, compare a class/field default relation
resolved on demand against bounded atomic materialization, including explicit
overrides, missing-field correctness, old graph compatibility and recovery. The
goal is less work for AI and the runtime, not more special-case syntax.
