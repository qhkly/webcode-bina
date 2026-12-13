# Order system: first Bina acceptance project

This is the first executable slice of the future mall, not a deployed order system. All business decisions in order.bina are implemented in Bina. The Rust host contains only generic language/compiler functionality.

Run from the repository root:

```sh
cargo run --locked -p binary-grammar-exp --bin bina -- check examples/order-system/order.bina
cargo run --locked -p binary-grammar-exp --bin bina -- run examples/order-system/order.bina
```

Output: 5997 (integer cents). The demo calculates price and remaining stock, checks quantity and available inventory, exact payment and cancellation eligibility. It does not actually charge, reserve stock, persist order instances or perform state transitions. The temporary -1 error sentinel and boolean state flags will be replaced by typed errors and explicit order states.

Test coverage: eleven order-rule scenarios, positive/negative type checks, boolean precedence and short-circuit evaluation, persistence of program graph with source removed, and native executable parity. All 42 workspace tests pass locally on macOS. The new version is not released yet.

Next: introduce typed records and field access, represent order identity/state/amount and stock as binary graph structures; then typed errors, state transitions, actual atomic persistence with restart and concurrency tests.
