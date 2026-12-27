# Scalar relation count pilot — 2026-12-27

The previous dynamic-record candidate creates 10,000 durable devices, but its
ordinary object projection cannot grant 10,000 property handles. Counting
relations does not need to give the program a handle for each matching object.

No new Bina syntax or declaration marker. For a plain local read-only operation
with only typed refs.input and refs.count(Bytes,Ref) imports, the runtime
automatically validates every member and every declared field of the same
collection scopes, then derives (field,value) → count. It keeps no per-row
grant, Slot or target set. No new reference authority is exposed to the guest.
Existing field name resolution, type/membership checks, duplicate-owner and
schema-field rejection, and read-only semantics are maintained. Programs
requesting a legacy implicit projection ordinal use the unchanged ordinary
projection; validation and budget errors are not swallowed, and point
operations still refuse collection enumeration. Other import combinations,
interfaces, artifacts, value domains and writes use their existing paths.

One cached count index is allowed per exclusive session, keyed by exact store
revision, vocabulary and ordered collection roots/classes. Source change clears
it. A write changes the revision and invalidates it before any next read.
Index construction has its own explicit ceiling (16,384 validated field rows,
262144 graph edges, within the existing typed-host ceiling), not a raised
4096 guest handle or call limit. Guest arguments have their original bounded
validation. Index memory is disposable; graph/WAL is authoritative.

## Actual proof

10,000 real devices, same 382-byte app declaration, created in 1.549 s (prior
stage). Cold CLI count of state good = 10,000: **940.700 ms** including process
startup, reopen, graph indexing and validation. Session first count including
session startup = 857.950 ms. Different input value bad = 0 on the same
validated revision: **330.041 μs**. Commit 16 additional bad devices in
25.468 ms; count good = 10,000 after revision rebuild in 213.215 ms; count bad =
16 in **326.792 μs**. Reopen: exactly 10,016 members, 159 commits. Read-only
count did not append to WAL. These single debug-build measurements are not p90.
A previous actual full projection of the same 10,000 records failed its grant
budget; no timing ratio is claimed.

Small fixture verifies legacy implicit input ordinal still works and a
wrong-class member causes rejection with unchanged WAL. Previous collection
and write/creation tests remain. Latest regression: 10 app evolution, 33 typed
reference, 6 raw reference, 18 app/service/graph checks = **67 passed, zero
failed, one existing ignored helper**.

Reproduce with existing isolated cached debug build:
```sh
cargo test -p binary-grammar-exp --test app_evolution --offline --locked -j 1 -- --nocapture --test-threads=1
cargo test -p binary-grammar-exp --test typed_reference_io --test reference_io --test app_concurrency --test local_data_service --test graph_effects --offline --locked -j 1 -- --test-threads=1
```

Limitations: 10k result proven for one declared field; a larger field×member
product or graph validation may still hit the explicit build limits. This is
scalar count only, not arbitrary large find/select/snapshot or large write
projection. Next address additive field evolution for runtime-created objects,
using actual live class membership, not seed objects from source.
