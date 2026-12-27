# Shared default relation pilot — 2026-12-27

## Principle and scope

A class field's declared default is one authoritative relation (field → reserved
default predicate → typed value). An object without an explicit property
inherits that relation. An explicit different value is a normal plain fact;
returning to the default removes the checked exclusive override statement and
bindings. New constructors omit redundant default facts and may omit the
defaulted field argument entirely, but every non-default required field still
must be present. The typed runtime resolves effective properties, whereas raw
graph traversal sees the schema default and explicit overrides separately.

The existing `default Class field object` declaration remains the only syntax.
Comparison is opt-in: `bina app-evolve V1.bapp V2.bapp STORE --shared-defaults`.
Ordinary materialized evolution remains the default; no format migration or
mainline release. Existing source constructor code can remain byte-identical,
including its old inputs and constants. The constructor inherits a typed
default only from its declared class and scope. Read-only authority, type
checks, write limits, atomic commit and statement shape checks are retained.
Named override structural nodes or policy-driven reset paths are rejected
rather than silently removed. Metadata is validated against the current
declaration for subsequent transitions; default changes are still disallowed.

Scalar count builds one base count from the actual member cardinality and the
one validated default relation, adjusts for explicit overrides, and validates
actual members and stored fields. Its bounded construction counts actual
materialized property rows and default definitions, not fictitious per-owner
copies. Existing graph-edge/call/handle, field-count and creation budgets
remain; member cardinality has the same 16384 ceiling. No new persistent
secondary data store.

## Measured evidence

Actual app/Store tests, Mac ARM64 cached debug build, isolated temporary stores:

| check | result |
|---|---|
| 129-member identical schema/default, physical evolution | WAL +28,200 B |
| same 129-member schema/default, shared evolution | WAL +1,914 B |
| 10,000 actual devices, shared additive field | 1.243 s, WAL +1,919 B |
| 10,000 effective defaults, cold scalar count after upgrade | 953.064 ms, count 10,000 |
| object override | 9,999 home + 1 remote, one explicit location statement |
| revert override; append 15 with defaults | 10,015 home, zero explicit location statements |
| implicit creation after upgrade | previous append source unchanged, old args unchanged, 193 home, zero explicit location statements |
| required non-default omitted | rejected before WAL append |
| staged write then failure | unchanged WAL |
| torn shared upgrade | old data and declaration recovered, new metadata absent, reapply succeeds |
| duplicate/wrong-type default | rejected; subsequent schema transition rejects metadata drift |

Original 10,000 member IDs and old graph edges preserved. Exactly one schema
transition commit; same-mode idempotence, wrong-mode retry rejected. The
129-member controls use the same field schema and data; storage overhead is
not proportional to instance count in shared mode. Upgrade still validates
live population, loads graph and calculates delta, so 1.24 s is not constant
runtime or production p90. Graph format and WAL codec unchanged.

Latest actual regression: app_evolution 17, construction policy 1, typed
references 33, raw references 6, app/service/graph 18, storage 15 =
**90 passed, zero failed, one existing ignored child helper**. Only construction
filter was run in lib (78 unrelated tests filtered). No cross-platform or
mainline release claim.

## Credible traditional control, not a straw man

SQLite 3.53.2 on same Mac, 10,000 rows with real condition foreign keys, WAL,
FULL synchronous, fresh connection for each independent temporary copy:

- Static enum: `ALTER TABLE devices ADD COLUMN location TEXT NOT NULL DEFAULT 'home' CHECK(location IN ('home','remote'))` worked; in-connection
  schema transaction 0.839 ms, WAL +4,152 B. Reopen count correct, invalid
  override rejected. Mature SQL can already represent scalar defaults cheaply.
- With foreign keys enabled, inline
  `ALTER TABLE devices ADD COLUMN location TEXT NOT NULL DEFAULT 'home' REFERENCES locations(name)`
  actually rejected ("Cannot add a REFERENCES column with non-NULL default value"),
  rolled back. This is the meaningful related-entity comparison, not a claim
  that SQL cannot evolve.
- Stronger SQL alternative: create typed locations, create a singleton
  location default referencing them, add nullable FK column, expose effective
  view with COALESCE. This worked without copying the old rows: 0.298 ms,
  WAL +16,512 B; update remote, reject wrong FK, reset NULL, reopen all correct.
  SQLite is much faster in this experiment; timings include different
  process/open/validation costs, so no direct throughput ratio. The practical
  distinction is that the app must define the SQL migration/view and make
  effective reads/resets use it. Bina's declaration and existing typed
  constructor/operation model supply those semantics without changes to
  previous constructor code.

## Decision

Recommend shared defaults for a controlled pilot rather than enabling globally
yet. The benefit proven here is **less application upgrade code** and no
per-object rewrite for declared relations, not a claim of novel database
defaults or general performance superiority. Next execute a fair AI authoring
comparison: same new business and changing requirements, no implementation
hints, both tested on real persistent data; compare edits, errors, repair
effort and time. General large find/select/write scopes, arbitrary migrations,
and external high-level framework comparisons remain unproved.

Reproduce with cached debug build:
```sh
cargo test -p binary-grammar-exp --test app_evolution --offline --locked -j 1 -- --nocapture --test-threads=1
cargo test -p binary-grammar-exp --lib construction_tests --offline --locked -j 1
cargo test -p binary-grammar-exp --test typed_reference_io --test reference_io --test app_concurrency --test local_data_service --test graph_effects --offline --locked -j 1
cargo test -p binary-storage --lib --test final_state --test writer_gate_lifecycle --test lifetime --offline --locked -j 1
```
