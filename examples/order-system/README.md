# Bina order rules

`order.bina` defines unit price, opening stock, order validation, inventory changes, simulated payments, cancellation and shipping. The zero-argument entry checks an order of three items and returns 5997 cents.

```sh
cargo run --locked -p binary-grammar-exp --bin bina -- check examples/order-system/order.bina
cargo run --locked -p binary-grammar-exp --bin bina -- run examples/order-system/order.bina
cargo test --locked -p binary-grammar-exp --example mall_checkout
```

The [browser demo](../mall/README.md) calls these rules and persists inventory and orders in a single change set per transition. It uses integer action and status codes. Explicit domain types and typed errors remain open work. Tests cover retries, conflicting requests, insufficient stock, underpayment, cancellation, restart, different prices for new and existing orders and invalid input. No real payment occurs.

## Native persistent objects without SQL

The separate hosted example uses the graph's class/field declarations and
collection grant, not a database table or a hand-written object mapper.
The Bina programs create, count and settle orders; the Rust host opens the
store and supplies a bounded authority. The example simulates payment
status only. The same directory is reopened by each command:

```sh
cargo build --locked -p binary-grammar-exp --example order_persistence
# Choose a new empty directory.
target/debug/examples/order_persistence ./demo-orders init
target/debug/examples/order_persistence ./demo-orders create
target/debug/examples/order_persistence ./demo-orders create
target/debug/examples/order_persistence ./demo-orders status # 2 pending
target/debug/examples/order_persistence ./demo-orders settle # 2 changed in one commit
target/debug/examples/order_persistence ./demo-orders status # 0 pending
target/debug/examples/order_persistence ./demo-orders settle # 0, no new commit
cargo test --locked -p binary-grammar-exp --example order_persistence
```

See `reference-order-create.bina`, `reference-order-count.bina` and
`reference-order-settle.bina` for the business code. The test covers a
late failure that rolls back both objects, out-of-range selection, distinct
object identities and actual disk reopen. The current demonstration is
bounded to a small explicitly authorized collection; indexing, general
relationship queries, sort/aggregate and production concurrency are
future work.

## Cross-object relationships without SQL

The related-order example grants two collections, not a list of manually
mapped object IDs. Its Bina program reads Customer.tier through a typed
Order.customer reference, queries orders pointing at the unique
authorized VIP customer and updates Order.status atomically.

```sh
cargo build --locked -p binary-grammar-exp --example order_relationships
# Use a new empty directory.
target/debug/examples/order_relationships ./related-orders init
target/debug/examples/order_relationships ./related-orders pending # 4
target/debug/examples/order_relationships ./related-orders settle-vip # 2
target/debug/examples/order_relationships ./related-orders pending # 2
target/debug/examples/order_relationships ./related-orders settle-vip # 2, no new commit
cargo test --locked -p binary-grammar-exp --example order_relationships
```

The two unrelated orders remain pending, and customer properties are
read-only. The result of settle-vip is the number of matching orders
processed, not a count of new commits. The sample has one authorized VIP
customer and one additional hidden VIP; it intentionally exercises
scope and does not simulate a real payment. See
`reference-vip-settle.bina`.


## Reserve inventory and create an order together

The [fictional native mall](../../docs/NATIVE-MALL.md) uses a StockUnit
identity linked to Product and creates an Order with an explicit request
identity in the same atomic graph transaction. It has a versioned local
JSON CLI contract for IDE integration and fourteen restart-separated
command checks in the agent harness. See `reference-mall-reserve.bina`.

## Retry an entire two-product purchase

`mall-receipts.bapp` is a separate sample with a named batch identity, not a
migration of an existing mall Store. Its two orders form the persisted batch
result. The source is Bina; it uses the same bounded atomic Store operations
as the earlier mall examples without adding a Rust receipt database.

```sh
cargo build --locked -p binary-grammar-exp --bin bina
# Use a new empty directory (not an existing mall Store).
target/debug/bina app examples/order-system/mall-receipts.bapp ./receipt-demo init
target/debug/bina app examples/order-system/mall-receipts.bapp ./receipt-demo batch-status batch-a
# {"result":"unknown"}
target/debug/bina app examples/order-system/mall-receipts.bapp ./receipt-demo purchase batch-a tea req-a cup req-b
# {"orders":2} -- one atomic commit
target/debug/bina app examples/order-system/mall-receipts.bapp ./receipt-demo batch-status batch-a
# {"result":"committed"}
target/debug/bina app examples/order-system/mall-receipts.bapp ./receipt-demo purchase batch-a tea req-a cup req-b
# {"orders":2} -- same batch, no second commit
```

A different product/request in either slot, a different operation version,
or a different bound business domain cannot reuse that batch identity.
The example uses fixed, predeclared request/batch IDs and a trusted local
CLI, not a network identity or arbitrary idempotency-key issuing service.
An independent order does not count as a batch receipt. See the
[transaction decision](../../docs/decision/bina-transaction-boundaries.md)
for the distinctions between persisted result, lock contention and failure.

### Local cross-process command experiment (not production)

`mall-command-pilot.bapp` adds one explicit versioned command to the
receipt example. It must use a new fictional Store. The ordinary local
read services still cannot execute it. For reproducibility, run the real
isolated integration tests:

```sh
cargo test --locked -p binary-grammar-exp --test local_data_service local_versioned_command
cargo test --locked -p binary-grammar-exp --test local_data_service local_command_pilot
cargo test --locked -p binary-grammar-exp --test local_data_service local_command_marker
```

The tests start a loopback-only, separately authorized
`app-serve-http-command-pilot` process on an ephemeral port, use real Python
clients, and stop it. They demonstrate lost-reply recovery and exact
replay, not distributed commit across databases. See the
[transaction decision](../../docs/decision/bina-transaction-boundaries.md)
for why this pilot remains separate from production read services.

### Dynamic request identity, without predeclared request numbers

`mall-dynamic-receipts.bapp` is a separate local-only fictional mall.
Its nominal key value domain contains no predefined keys. The Bina
purchase receives three exact 128-bit inputs, materializes them only
through its explicit scoped grant and shares the same transaction
builder as inventory reservation and Order creation.

```sh
cargo build --locked -p binary-grammar-exp --bin bina
# Fresh directory, not an existing mall Store.
target/debug/bina app examples/order-system/mall-dynamic-receipts.bapp ./dynamic-mall init
target/debug/bina app examples/order-system/mall-dynamic-receipts.bapp ./dynamic-mall batch-status 00000000000000000000000000000001
# {"result":"unknown"}; no creation
target/debug/bina app examples/order-system/mall-dynamic-receipts.bapp ./dynamic-mall purchase 00000000000000000000000000000001 tea 00000000000000000000000000000002 cup 00000000000000000000000000000003
# {"orders":2}; all three keys and both orders, one commit
target/debug/bina app examples/order-system/mall-dynamic-receipts.bapp ./dynamic-mall purchase 00000000000000000000000000000001 tea 00000000000000000000000000000002 cup 00000000000000000000000000000003
# {"orders":2}; same result, zero new commits
```

The existing predeclared and loopback command samples are unchanged.
This dynamic-value declaration does not expose a network listener or
native shortcut. See the [immutable value domain decision](../../docs/decision/bina-immutable-value-domains.md).

### Versioned loopback command with newly generated request IDs

`mall-dynamic-command-pilot.bapp` is a separate explicitly authorized
experiment combining the dynamic key domain with the existing local
command pilot. Dynamic discovery advertises the KeyIdentity positions,
canonical `key128-lower-hex` encoding and opaque logical value domain ID.
The real Python clients in the integration suite discover the contract,
send fresh identifiers and prove lost-reply recovery and exact retry:

```sh
cargo test --locked -p binary-grammar-exp --test local_data_service dynamic
```

Ordinary HTTP/Unix services reject this dynamic sample. The isolated
command listener is not a production service. See
[phase 3 of the value domain decision](../../docs/decision/bina-immutable-value-domains.md#phase-3-versioned-dynamic-value-command-across-loopback-processes).
