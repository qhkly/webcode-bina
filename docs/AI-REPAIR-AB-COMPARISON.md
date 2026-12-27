# Independent AI implementation comparison: repair tickets — 2026-12-27

Follow-up: [actual SQLAlchemy ORM/DAO/Service third arm](AI-REPAIR-ORM-COMPARISON.md) distinguishes the raw SQL lower bound from a layered application.

## Method

Two fresh, independent inherited-model agents worked sequentially (Bina first,
Python+SQLite second), from the same business contract. Neither was given the
other arm's implementation. Each could consult its own tool/documentation.
The Bina runtime was compiled at candidate 2bcf8f2; neither agent changed it.
This is one controlled authoring exercise, not a statistical benchmark of
models or languages. Time reports are approximate, including different
documentation/test boundaries; no token use estimate is asserted.

V1: register six preprinted ticket keys, assign pending tickets to junior/senior,
close only by matching assignee, reject duplicate/inapplicable operations,
status/count, persist across restarts. V2: upgrade the actual V1 store without
reset/copy, add normal/urgent priority default normal, permit priority changes
only while pending, prohibit junior urgent assignment, retain old state, count
priority. Both expose identical public shell interface and JSON results.

## Actual results

| Metric | Bina | Python+SQLite |
|---|---:|---:|
| Independently prewritten black-box sequence (each call fresh process) | 56/56 | 56/56 |
| Implementer own tests (different suites; not directly comparable) | 80 passed | 87 passed |
| V1 authoring lines reported by agent | 85 nonblank application + 27 wrapper | 88 physical Python + 3 wrapper |
| V2 active implementation, measured nonblank/noncomment | 112 Bina + 27 wrapper = 139 | 109 Python + 2 wrapper = 111 |
| Approximate elapsed authoring | ~148s from first file to verified, docs discovery before | ~93s including documentation/verification |
| Public CLI median elapsed across independent 56 calls | 28.845ms | 41.891ms |

The CLI numbers include process spawn, shell wrappers and version probes; not
an engine-throughput or statistical latency comparison. Old data retained on
upgrade in both. Bina original WAL inode/prefix retained, 11156→13071 bytes;
SQLite same inode, table root page and row identities, in-place ALTER TABLE
with CHECK and default, user_version marker. SQLite also tested concurrent
register/assign and direct integrity violations; Bina's agent did not test
concurrency. Both are sequentially correct under the common test. Neither
authoring exercise is a cross-platform release or actual power-failure test.

## What actually cost AI effort

Bina V2 declaration adds the priority type, field, default and two operations,
and changes assignment guard. Existing register constructor, closure, status
and count programs remain byte-identical. No business migration script.
The agent needed trial and error:
1. Evolution rejected appending a previously existing constant to an old
   operation; otherwise missing junior reference failed on a fresh invocation.
2. Supplying the same identity as input + constant was rejected as duplicate
   handles.
3. A fieldless roster was rejected by the collection adapter. The final V1
   model uses a typed technician grade with a scoped roster, exposing roles
   without duplicate references. These were real corrected drafts, not failures
   in the final 56 cases.
4. A 27-line wrapper probes the persisted declaration on most ordinary calls,
   adding tool/CLI ceremony. It does not implement business decisions.

SQLite used ordinary explicit Python operations, CHECK constraints,
BEGIN IMMEDIATE, and ALTER TABLE ADD COLUMN priority with default. Its agent
reported no test failures during initial implementation/upgrade; both
implementations reuse registration without a new priority parameter. This
particular fixed enum is readily handled by SQL's native additive column
evolution, so shared defaults are not a unique advantage on this workload.

## Verdict and next

**This experiment does not prove Bina saves AI overall effort yet.** It is
functionally capable, and native sparse defaults work without migration code;
but the familiar Python/SQLite stack was faster to author on this trial and
the final public implementation was shorter after counting the Bina wrapper.
The friction is not the relationship model itself. It is incidental adapter
semantics AI must discover. Investigate (without weakening actual property
authority):
- Aliased graph references should be able to occupy multiple argument
  positions; separate positional input bindings from unique property grants.
- Membership-only collections need not invent a field just to express identity.
- Separate readable identity/value selection from owner/write authority;
  do not simply remove additive-evolution safety checks.
- Use an explicit reliable persisted version query, rather than an operation
  probe for each CLI dispatch.

After any such improvements, repeat the exact workload with fresh independent
agents, and use additional changed-requirement workloads involving related
entities rather than only enum columns. Avoid mistaking code line count,
familiarity, or single-sample wall-clock time for inherent language superiority.

Reproduction:
```sh
python3 examples/ab-repair-acceptance.py examples/ab-repair-bina/run.sh
python3 examples/ab-repair-acceptance.py examples/ab-repair-sqlite/run.sh
python3 examples/ab-repair-bina/test.py
(cd examples/ab-repair-sqlite && python3 test_repair.py)
```
For Bina use existing cached binary or set BINA_BIN explicitly. The acceptance
runner creates isolated temporary stores, checks exact values and outcomes,
then removes them. No production data, mainline change, or push.
