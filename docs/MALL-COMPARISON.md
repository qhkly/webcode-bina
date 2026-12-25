# Same fictional mall in Bina and Node/SQLite

This is an implementation comparison, not a speed benchmark. It compares
one small existing Bina application (e0974bd, tested at f541a65) against
a minimal conventional JavaScript/SQLite implementation using Node's
built-in `node:sqlite` (Node v24.16.0, SQLite 3.53.0, local arm64 Mac).
There is no extra ORM/framework on either side. Both use three discrete
stock units, product/request identity, and one order per successful
reservation; no real customer data or network service.

## Run and verify

From the project root:
```sh
cargo build --locked -p binary-grammar-exp --example native_mall
node --test examples/mall-comparison/compare.test.mjs
cargo test --locked -p binary-grammar-exp --example native_mall
```

Optional `BINA_MALL_HOST=/absolute/path/to/native_mall` selects a frozen
compiled example. The comparison reads the identical 14 expected terminal
outcomes in `examples/agent-tasks/tasks.json` (native-mall). Each step opens
the same implementation's isolated disk store in a separate process.
The test removes its temporary directory on completion.

| Check | Bina | Node/SQLite |
| --- | --- | --- |
| Identical 14-step public CLI workflow | 14/14 | 14/14 |
| One order and unit reservation, idempotency, conflicts, sold-out and request reuse | passed | passed |
| Failure after stock update and order creation rolls back | passed | passed |
| Invalid request type/reference after stock update rolls back | passed | passed |
| Reopen; each order has distinct exact unit, matching product and reserved state | passed | passed |

For rollback the Bina unit test stages both writes and then induces an
invalid ordinal; the SQLite test writes both rows within an explicit
transaction and throws a test callback. The Bina invalid-constructor
case uses a Product where a Request is required; SQLite inserts an
unrecognized request with foreign key enforcement enabled. These are
equivalent application invariants, not identical error mechanisms.
The Bina test additionally checks explicit graph grants, read-only and
write budgets; the minimal SQLite comparison does not implement those
additional authorization mechanisms. Its composite foreign key enforces
the order-unit/product relation and its uniqueness constraints enforce one
order per request and unit. It does not duplicate a general Bina permission
engine. Production concurrency, crashes/power loss and scale have not been
tested in this comparison.

Observed local run: the shared terminal+SQLite rollback Node test suite
passed 2/2 (14 steps per implementation); the existing Bina test
`reserve_is_atomic_idempotent_scoped_and_durable` passed 1/1. Execution
durations in this local test run were about 1.14 s for the combined Node
test process and 0.42 s for the Bina unit test body. They exercise different
work and include startup, so **do not compare those numbers as relative
runtime performance**. No comparable timed development sessions were
recorded; do not fabricate time saved.

## Count actual application code, not just the nice-looking snippet

Count nonblank physical lines excluding standalone `//` comments, from
the business sources and host implementation only; test code and reusable
compiler/runtime/SQLite engines are excluded for both. A Rust multiline
format or a JavaScript one-line SQL wrapper affects these counts; they
are a transparent size proxy, not an intrinsic language complexity metric.

| Category | Bina | Node/SQLite |
| --- | ---: | ---: |
| Main reservation policy (including Bina imports) | 32 Bina | 12 JS |
| Stock/order queries and row adapters | 20 Bina (inline in Rust) | 6 JS |
| App persistence/schema/fixture/transaction setup | 81 Rust | 32 JS |
| App host glue, validation and CLI, excluding above | 154 Rust | 32 JS |
| Other top-level JS imports | included in Rust host | 4 JS |
| **Total** | **287** (52 Bina + 235 Rust) | **86** |
| Explicit SQL statement occurrences in app | **0** | **19** |

Bina sources: `examples/order-system/reference-mall-reserve.bina` and
`crates/binary-grammar-exp/examples/native_mall.rs` up to (not including)
`#[cfg(test)]`. The two embedded Bina query raw strings count as Bina,
and `fn initialize` up to `fn id` counts as schema/fixture. Remaining
nonblank host lines count as glue, including wrappers and imports.
SQLite source: `examples/mall-comparison/sqlite-mall.mjs`; categories
follow its section comments, with 4 JS imports separately. The 19 SQL
statement occurrences count one PRAGMA, nine statements in schema/fixture
initialization (including BEGIN and COMMIT), three transaction-control
statements, and six prepared operations. Test-only SQL is excluded.
Bina's 0 SQL does not mean 0 persistent schema or host cost.

The 235 Rust lines are the **actual example host as written**, not a measured
mandatory per-application minimum. The shared compiler, SDK's
`run_typed_collection_creation` / `run_typed_collections_references`,
storage and transaction internals are reusable engine work and are NOT
included. Fixture/schema declarations, app-specific grants and product/request
binding are per-example concerns today; the terminal wrapper, checked dispatch
pattern and generic resolver/transaction invocation can be factored or
reused rather than rewritten in every application. We have not implemented or
measured that factoring. Likewise SQLite's reusable engine is excluded, while
its example schema, transactions, SQL operations and terminal wrapper are
included. The comparison therefore measures two complete example
implementations, not cumulative language engineering cost or a theoretical
best-case application.

The Bina application does not use a traditional SQL-to-object mapping,
since the graph itself stores the object relationships. It **still
requires substantial Rust host wiring** to construct the graph's class and
field contracts, bind granted scopes, resolve input identities and start
the runtime. Its standalone Bina source is locally type checked but has
eight unresolved host imports; the compiled example is required to run it.
The Node implementation uses straightforward parameterized SQL and row
objects, without a second domain model. In this particular implementation
the conventional solution is shorter overall. Do not claim the Bina
application is already less code, faster, cheaper or better at large-scale
storage from this example.

## Recommendation

Next prioritize a small language-native declaration/initialization path for
typed entities, fields and collection scopes, with a reusable host entry
that derives bindings from that declaration. Aim to eliminate the repeated
81-line manual graph/schema setup and as much of the 154-line host glue as
possible **without weakening typed grants, rollback or durability**.
Re-run these same contracts and count the total application code afterward.
That is a concrete way to turn the existing graph model into practical ORM
value, rather than treating the lack of SQL alone as success.

### Follow-up: declarative local Bina app

The original two-way count above is the frozen comparison before the
generic adapter. The [declarative application](DECLARATIVE-APP.md) now
uses 19 declaration records + 52 Bina business/query lines, **71 application
lines, no per-application Rust source**, while a reusable host adapter
is separately implemented in Rust. The same comparison test now invokes
all three entries against the same 14-step fixture. This is a measured
improvement for this example, not evidence that all Bina applications
are shorter than all SQL applications.
