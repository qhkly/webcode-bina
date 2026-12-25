# Bina bounded business event log and independent replay

This executable Bina sample is different from a single-consumer queue. A
successful fictional mall stock reservation and its immutable business event
are staged together in the same trusted typed-graph root transaction.
Multiple independent readers can read or rewind the same log using
invocation-supplied cursors. Reading never acknowledges, consumes or removes
an event.

## Graph contract

- StockUnit state is mutable, under the reservation's stock write grant.
  Its product relationship and the original stock unit collection are fixed
  in this sample.
- ReservationEvent is an append-only record with log scope, sequence,
  product, reserved stock unit and dynamically supplied exact Key128
  request identity. The event record itself is the durable business receipt
  for this reservation-only model; it is not a second external logging
  database. The existing root constructor permits new events, not edits to
  old event fields.
- A new successful request checks availability and the next free log
  sequence, then atomically interns its identity, changes stock status and
  creates the immutable event. A same-ID same-product retry returns the
  existing success; a different product conflicts. A rejected or sold-out
  request leaves no event, key or stock change.
- Stable sequences are named cursor values zero (origin), one through four.
  Every appended event occupies a unique next sequence. `next` returns the
  next number after a caller-owned cursor, or zero for no next event.
  `read` returns the event kind/product and `read-unit` identifies the
  recorded stock unit. `status` resolves the original exact request ID to
  its sequence. The unit selection algorithm need not follow a lexical
  name order; the chosen unit is persisted and never substituted on replay.
- `replay` traverses the ordered event sequence, validates its contiguity,
  scope and unique correctly typed stock units, then subtracts recorded
  reservations from the fixed initial inventory membership. It does not
  read current available/reserved status when deriving this result.
  `stock` independently counts current available stock, and tests compare
  the two. Replay derives a read model; it does not overwrite or restore
  production stock, trigger payment, send messages or perform external
  side effects.
- Public and private operations reuse the same Bina source and explicitly
  granted scope constant (second ordinary reference handle after the
  operation's input). Their stock and event collections and request identity
  domains are separate. Same key/sequence in one does not disclose or
  affect the other. Local CLI authority is assumed; no remote endpoints or
  per-user network authentication are introduced.

Each log has a **four-event lifetime capacity**. Full means full even after
all readers finish: log records are retained; no queue-like acknowledgement
or pruning makes room. Public fixture stock has five units, so a full log
really rejects an otherwise available reservation. This makes the capacity
boundary explicit rather than silently losing business audit history.

This is not a production event-stream service, unlimited retention,
Kafka-compatible protocol, multi-Store transaction, ordered timestamp,
exactly-once external processing or durable consumer-offset implementation.
Readers own their cursor; two independent processes may contend on the
existing Store writer lock and retry explicitly. A later workload can
justify a larger Bina-defined sequence/index, not a hidden unbounded log
engine or new backend today.

## Run

```sh
cargo build --offline -p binary-grammar-exp --bin bina
bina app examples/event-log/mall-log.bapp /tmp/bina-log-demo init
bina app examples/event-log/mall-log.bapp /tmp/bina-log-demo reserve 00000000000000000000000000000001 tea
bina app examples/event-log/mall-log.bapp /tmp/bina-log-demo next zero
bina app examples/event-log/mall-log.bapp /tmp/bina-log-demo read one
bina app examples/event-log/mall-log.bapp /tmp/bina-log-demo read-unit one
bina app examples/event-log/mall-log.bapp /tmp/bina-log-demo replay tea
bina app examples/event-log/mall-log.bapp /tmp/bina-log-demo stock tea
```

Two callers independently replaying zero -> one see the same reservation;
both returned stock views show one remaining tea unit.

## Evidence

macOS ARM64, unchanged 32ba54a CLI/runtime. Five Node tests passed including
verified duplicate/parameter-conflict handling, sold-out and full-log
rejection, exact unchanged bytes on read/no-op/failure, multiple independent
cursors and rewinds, ordered replay against current materialized stock
and immutable recorded unit identity, separate private scope and same
request identity within independent domains, a fault after all staged
business/event writes, denied event mutation, and actual competing
processes with explicit lock retries. Two independent concurrent callers
each completed the same full log without consuming it.

A focused Rust integration test uses the real Store and original CLI:
the late fault leaves revision, node and edge counts unchanged; the successful
reservation plus event advances the revision **exactly once** with both
effects visible; status, replay, independent reading, same-ID success and
conflict leave that revision and graph unchanged. This passed twice,
including after the final shared-source simplification. No Rust runtime
code changed, no workspace-wide rebuild/test claim or other-platform claim.

```sh
node --test tools/tests/event-log.test.mjs
cargo test --offline --jobs 2 -p binary-grammar-exp --test event_log_atomic
```
