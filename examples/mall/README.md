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

## Self-hosted compiler deployment

The same checkout can run without editable program graphs or runtime source
compilation. From the repository root, build the host and generate a fresh
compiler directory:

```sh
cargo build --locked -p binary-grammar-exp --bin bina --example mall_checkout
target/debug/bina bootstrap-seed examples/bootstrap target/mall-stage0
target/debug/bina bootstrap-rebuild examples/bootstrap target/mall-stage0 target/mall-stage1
target/debug/bina bootstrap-rebuild examples/bootstrap target/mall-stage1 target/mall-stage2
target/debug/bina bootstrap-rebuild examples/bootstrap target/mall-stage2 target/mall-stage3
mkdir target/mall-packages
target/debug/bina package-compile-direct target/mall-stage3/cache target/mall-stage3/bina.lock app examples/order-system/order.bina target/mall-packages/order.bpk
target/debug/bina package-compile-direct target/mall-stage3/cache target/mall-stage3/bina.lock app examples/mall/http.bina target/mall-packages/http.bpk
target/debug/bina package-compile-direct target/mall-stage3/cache target/mall-stage3/bina.lock app examples/mall/session.bina target/mall-packages/session.bpk
target/debug/examples/mall_checkout --compiled target/mall-packages target/mall-selfhost-data serve 18765
```

All output directories and files must be new. The explicit compiled mode
loads trusted checked packages and refuses missing, malformed or unresolved
packages without falling back to a source compiler. After compilation the
compiler cache is not needed at runtime. Order data still uses the same
separate binary graph journal; the HTML, socket and host storage adapter
remain in the host executable. This is not a native-machine-code build,
a browser UI test, or an authenticated production service.

Run the reproducible loopback regression:

```sh
node --test tools/tests/mall-selfhost.test.mjs
```

It builds three compiler generations, compiles the two real modules,
removes the compiler directories, sends actual fragmented HTTP requests,
checks payment, stock, retries, shipping, cancellation and restart
recovery, and verifies that a missing/corrupt compiled rules package
cannot cause fallback or data changes. It uses temporary synthetic data.

## What runs where

- On initial import the Rust seed starts a Bina scanner and resumable parser. The host refuses fallback for signatures and expressions in `http.bina` and `../order-system/order.bina`. It still constructs and checks the program graph.
- `rules.bnet` and `http.bnet` are loaded on subsequent starts. A source edit does not overwrite an existing installation. Use a separate directory to try a different version.
- The browser sends an eight-byte message. Bina checks framing, decodes the fields, calculates costs in cents, checks transitions and encodes replies. Retrying a completed action with the same order ID leaves stock unchanged. The tab remembers a pending ID before it sends an order.
- Rust owns the loopback socket, runtime, dispatch, conversion of unsigned cells to a graph and journal I/O. The host commits stock and order updates together in `orders/`. Each stored bit is indicated by a link. No external database is needed.
- This is a single-writer, unauthenticated local experiment. Keep it on loopback and use synthetic data only. It has no public endpoint, real payments, accounts or fulfillment integration.

## Transaction boundary

The order program exports transition(event, id, value, stock, state,
quantity, total). One invocation decides whether to commit and returns
the result code and complete projected stock/order state. The transient
34-byte result has a one-byte commit flag, one-byte result code, and four
eight-byte big-endian nonnegative Int cells. This is not a new storage
format: the existing binary graph remains authoritative. The host
validates framing and nonnegative cells, rejects inconsistent results,
and commits one atomic graph transaction only when requested. Read-only
and rejected transitions leave the previous cells unchanged. The former
decide and project functions remain exported for compatibility with other
callers and regression comparison.

The updated host requires both transition and cell_plan exports.
Bina receives the 63 granted cell-to-basis link-presence bits and computes
the connect/disconnect plan using local slots only. The trusted host checks
scope, operation budget, store revision and resulting value before one
atomic graph commit. Real node allocation and row structure remain
host operations. Rebuild older order.bpk
files into a new package directory; do not overwrite the old package.
For a previous source-mode installation, back up its rules.bnet before
generating the new program graph, or select the compiled mode. Preserve
the orders directory and its journal. No business-data schema change is
needed. Program artifacts and source directories are trusted.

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

Compiled deployment now requires session.bpk. Bina owns the connection-level request loop, route selection and response writes. The trusted host grants bounded streams and checkout operations, validates complete requests before mutation, and enables response writes only after the selected operation has returned successfully. Existing order data is unchanged. The older source-mode path is retained for compatibility.
