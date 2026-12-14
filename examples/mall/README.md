# Bina local checkout

This loopback demo sells one synthetic item for 1,999 cents with ten units in stock. It supports placing an order, simulated payment, cancellation, simulated shipping and lookup after restart. Run the following in the repository root with a fresh, private test directory.

```sh
cargo build --locked -p binary-grammar-exp --example mall_checkout
target/debug/examples/mall_checkout target/mall-local serve 18765
```

Open http://127.0.0.1:18765/ and order three items. Expect 5,997 cents due and seven items left. Pay and ship using the simulated buttons. Stop the process, repeat the second command and reload the page in the same browser. Reusing the same port keeps browser order history. The order itself is stored on disk. The CLI can also look up an order after stopping the server.

```sh
target/debug/examples/mall_checkout target/mall-local get ORDER_ID
cargo test --locked -p binary-grammar-exp --test bootstrap_stream --example mall_checkout
```

## What runs where

- On initial import the Rust seed starts a Bina scanner and resumable parser. The host refuses fallback for signatures and expressions in `http.bina` and `../order-system/order.bina`. It still constructs and checks the program graph.
- `rules.bnet` and `http.bnet` are loaded on subsequent starts. A source edit does not overwrite an existing installation. Use a separate directory to try a different version.
- The browser sends an eight-byte message. Bina checks framing, decodes the fields, calculates costs in cents, checks transitions and encodes replies. Retrying a completed action with the same order ID leaves stock unchanged. The tab remembers a pending ID before it sends an order.
- Rust owns the loopback socket, runtime, dispatch, conversion of unsigned cells to a graph and journal I/O. The host commits stock and order updates together in `orders/`. Each stored bit is indicated by a link. No external database is needed.
- This is a single-writer, unauthenticated local experiment. Keep it on loopback and use synthetic data only. It has no public endpoint, real payments, accounts or fulfillment integration.

## Wire format

`GET /` returns HTML. `POST /checkout` uses `application/octet-stream`, one message per connection and big-endian integers. The request has one byte each for version (1) and action (0 lookup, 1 place, 2 pay, 3 cancel, 4 ship), a nonzero 32-bit order ID and a 16-bit quantity or amount. The 13-byte response carries five single bytes (version, result, state, stock, quantity), two 16-bit amounts (unit and total) and the 32-bit order ID. Prices and totals must fit those limits.

The server accepts at most 2,048 request bytes, 22 POST headers and 32 reads within three seconds. It rejects unsupported framing, waits for complete input and closes the connection after a reply. This deliberately small protocol covers the demo.

## Separate MCP fixture

The original `program/` graph still evaluates the order-rule example to 5997. The editor regression uses that fixed graph in isolation. Store mutable test data outside this fixture.

```sh
cargo build --locked -p binary-grammar-exp --bin bina
target/debug/bina check examples/mall/program
target/debug/bina run examples/mall/program
node --test tools/tests/mcp.test.mjs
```
