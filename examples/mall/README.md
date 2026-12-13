# Bina Mall Demo (work in progress)

This is the public repository's first graph-native application. The
authoritative executable source for this demo is the persisted graph
in `program/` (kernel metadata and WAL), not a text source file.
The seed was imported once from the order-rule example.

Current slice: order calculation and payment validation only, returns
5997 integer cents. No storefront, live order storage or database
transactions are implemented yet.

From the repository root:

```sh
cargo build --locked -p binary-grammar-exp --bin bina
target/debug/bina check examples/mall/program
target/debug/bina run examples/mall/program
target/debug/bina build examples/mall/program target/mall-demo
```

Use the Bina MCP server with an authorized working copy of the graph.
The current preview creates separate candidate graphs; it does not yet
provide in-memory project editing or atomic commit to the original.
The end-to-end MCP test loads this checked-in graph, changes a payment
literal in a candidate, and verifies execution and network isolation.

```sh
node --test tools/tests/mcp.test.mjs
```

The future Web mall uses Bina's native persistence for application
data, separately versioned from executable program graphs, without
ORM or an external database. See docs/MALL-ACCEPTANCE.md and
docs/PERSISTENCE.md. Do not store live customer data in Git.
