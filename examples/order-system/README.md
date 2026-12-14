# Bina order rules

`order.bina` defines unit price, opening stock, order validation, inventory changes, simulated payments, cancellation and shipping. The zero-argument entry checks an order of three items and returns 5997 cents.

```sh
cargo run --locked -p binary-grammar-exp --bin bina -- check examples/order-system/order.bina
cargo run --locked -p binary-grammar-exp --bin bina -- run examples/order-system/order.bina
cargo test --locked -p binary-grammar-exp --example mall_checkout
```

The [browser demo](../mall/README.md) calls these rules and persists inventory and orders in a single change set per transition. It uses integer action and status codes. Explicit domain types and typed errors remain open work. Tests cover retries, conflicting requests, insufficient stock, underpayment, cancellation, restart, different prices for new and existing orders and invalid input. No real payment occurs.
