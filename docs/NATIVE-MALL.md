# Native mall — local reference checkout v1 (experimental)

The preceding [order samples](../examples/order-system/README.md) query or
update objects and construct an individual order. This fixture exercises the
next essential business requirement: **reserve inventory and create an order
in the same graph transaction**, not two independent writes.

It is a fictional shop: two tea inventory units, one cup inventory unit and
four pre-provisioned request identities. No real money, customer data, or
production service is involved. This is a separate executable fixture from
the older browser mall; it does not silently change that demo's protocol.

## Try it (CLI and IDE contract)

```sh
cargo build --locked -p binary-grammar-exp --example native_mall
target/debug/examples/native_mall demo-native-mall init
target/debug/examples/native_mall demo-native-mall stock tea
target/debug/examples/native_mall demo-native-mall stock cup
target/debug/examples/native_mall demo-native-mall orders
target/debug/examples/native_mall demo-native-mall reserve tea req-a
target/debug/examples/native_mall demo-native-mall reserve tea req-a
target/debug/examples/native_mall demo-native-mall reserve cup req-a
target/debug/examples/native_mall demo-native-mall reserve tea req-b
target/debug/examples/native_mall demo-native-mall reserve tea req-c
target/debug/examples/native_mall demo-native-mall reserve cup req-c
target/debug/examples/native_mall demo-native-mall orders
```

Use a new directory for init and the same directory for later commands.
On Windows use `native_mall.exe`. Every invocation opens and closes the
store. Use one local cooperating host; do not invoke competing writes.
The executable path and argv are independent (no shell interpretation).

| Action/argv after directory | JSON stdout on success |
| --- | --- |
| `init` | `{"result":"initialized"}` |
| `stock tea` or `stock cup` | `{"stock":2}` (remaining count, initial tea) |
| `orders` | `{"orders":0}` (open order count, initially zero) |
| `reserve <tea\|cup> <req-a\|req-b\|req-c\|req-d>` | `{"result":"created"}`, `{"result":"already-created"}`, `{"result":"request-conflict"}`, or `{"result":"sold-out"}` |

A business rejection (sold-out or request-conflict) is a normal successful
command with the stated decision and no write; an actual execution or
validation error gives a nonzero exit, diagnostic stderr, no success JSON.
Do not interpret a command failure as a sold-out decision. The terminal
contract is versioned only as an example, not a stable product ABI.

The Bina business source is
[`reference-mall-reserve.bina`](../examples/order-system/reference-mall-reserve.bina).
`bina check` on this file returns local typing with eight unresolved
imports; plain `bina run` cannot resolve them, so use the example
host above for full execution. The CLI does not expose arbitrary
user-provided source, raw graph identities, or caller-selected grants.

Expected business behavior: first tea reserve creates an order and leaves
one tea. Repeating the same product/request creates no new order; the same
request with another product returns conflict. A second tea sale exhausts
the tea. A third tea request fails without consuming that request; the
same request can then reserve a cup. Final open order count is three.

## What the language/runtime owns

The graph includes Product, StockUnit, Request, Order, StockState and
OrderState entities with graph-declared field contracts. A discrete stock
unit is a persistent reference linked to a Product and its StockState;
an Order links to the Product, exact StockUnit, Request and OrderState.
These are one graph representation, not rows duplicated into ORM models.

The Rust host seeds the fictional graph, supplies the two collection scopes
(StockUnit writable, existing Order read-only) plus a separate explicit
Order creation grant and request/product identities. The business program
checks for duplicate requests, finds a suitable available unit by its
product and state, stages its new reservation state, and constructs the
typed order with all declared fields. The runtime publishes both changes
in one commit or neither. No app-specific table, mapper, SQL statement,
or numeric node ID arithmetic is needed.

The added public SDK entry `run_typed_collection_creation` uses the same
collection/constructor validators and underlying transaction engine. It
requires an explicit constructor grant whose root and class match one
of the supplied scopes; the grant authorizes initialization of one new
object but does not make read-only existing members writable. Constructor
fields, members and current values are discovered from the same declared
graph. Edge, handle, slot, target, call and write budgets remain bounded
and shared. Older single and multi-collection read/update APIs remain
compatible. The change is one host entry point, not another query
language or persisted data layout.

## Reproducible acceptance

```sh
cargo test --locked -p binary-grammar-exp --example native_mall
node tools/agent-check.mjs
node --test tools/tests/agent-check.test.mjs
```

The focused test checks identical persistent order/unit identities after
reopening, and an intentionally late failure **after stock staging and order
allocation**; the full checkpoint must be unchanged. It also checks type
mismatch, read-only scope, write budget, constructor outside scope,
duplicate/conflicting request, sold-out/retry and no duplicate order/unit
identity. The agent harness runs fourteen separate native_mall processes
against one fresh store (JSON contract and actual outcomes).

This is intentionally the smallest useful vertical increment. Production
concurrent inventory management, quantity arithmetic, indexes, arbitrary
request creation, schema migration and UI/payment integration are future
work; the local stock-count helper uses bounded recursion and is suitable
only for this small fixture. The request identities are synthetic, not
authentication credentials. No runtime performance or fewer-token claim
is measured. A comparable SQL/ORM solution must satisfy the identical
request, read/write, atomic rollback and restart semantics before
comparison.

For a conventional implementation of the same contract and a full code-cost comparison, see [Mall comparison](MALL-COMPARISON.md).

The same fixture now also runs through the [declarative application entry](DECLARATIVE-APP.md),
without an app-specific Rust host.
