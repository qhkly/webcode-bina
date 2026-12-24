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
