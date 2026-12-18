# Node references and lifetime — first executable slice

Design direction: [Bina North Star](NORTH-STAR.md).

The logical object is a stable node, not a memory address. A value slot in
this restricted prototype consists of two ordinary edges:

```text
order -> amount-slot -> value-before
```

Changing the local binding of a parameter does not modify the graph.
Changing the slot atomically replaces the second edge. Two references to
the same order observe the same change; the old value node is unchanged.
A slot is a dedicated node with exactly one incoming owner edge and one
outgoing value edge. This is a restricted graph shape for the experiment,
not a replacement for the general role/binding representation.

## Implemented and verified

- `reference_io::run_references` exposes bounded, explicitly granted
  `refs.get(owner,slot)` and `refs.set(owner,slot,value)` capabilities to a
  checked Bina program. The host supplies the exact revision, handles,
  read/write grants and permitted target nodes. These are authorization
  inputs, not a second persisted object model. Reads see staged writes.
  Only a successful invocation publishes the net change in one storage
  transaction. An error leaves graph and revision unchanged.
- `Store::preview_reclaim` and `Store::reclaim` operate on an explicitly
  selected candidate domain. A candidate with an incoming edge from
  outside the domain, a protected kernel identity, a symbol, or a
  supplied live/durable root is retained together with its reachable
  candidates. Unreachable cycles can be collected. Every node outside
  the domain is conservatively retained. Stale revisions, missing nodes
  and exceeded traversal budgets reject the operation.
- `examples/order-system/reference-update.bina` passes the same order
  through a function, updates its value slot, and reads through a
  different local reference. Tests execute the checked package,
  verify aliasing and lexical rebinding, reject unauthorized writes,
  verify failed-invocation rollback, keep an old value while it is live,
  reclaim it when no longer retained, close the disk-backed store and
  reopen it from its WAL. The order retains the same node identity.

Run:
```sh
cargo test -p binary-grammar-exp --test reference_io --test graph_effects
cargo test -p binary-storage
```

## Boundaries and next decisions

The current Bina ABI uses invocation-local integer handles, not a new
first-class reference type. The host grants slots and permitted target
values; the compiler does not yet derive grants from graph type contracts.
The effect adapter and collector currently run in Rust. Native-machine-code
effect execution, a typed reference/field API, graph-backed allocation and
return-value root management, automatic candidate discovery, and concurrent
reader/root coordination remain to be implemented. Reclamation is explicit
and candidate-scoped, not automatic global GC; a trusted caller must
supply all relevant live roots. Existing snapshots are not rewritten.
Do not run a global destructive sweep over a mixed program/data graph.

Next acceptance: derive field contracts from the authoritative graph,
rather than require a caller to enumerate permitted targets; expose
semantic property lookup, then extend the same tested reference/lifetime
semantics to both interpreted and native execution.
