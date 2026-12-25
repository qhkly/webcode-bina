# Bina message queue: bounded single-Store pilot

This is executable Bina source, not a new storage engine or Rust queue
adapter. One declared queue and one logical consumer use the existing typed
graph runtime, durable Key128 identities and single-Store transactions.

- `Message` is an immutable event record with a request identity, a sequence
  slot and one of two demonstration payload kinds. Events are created only by
  publish; no operation has event-update permission.
- `QueueSlot` is separate mutable consumer state: unused, pending or
  acknowledged. `next` finds the oldest pending slot, `read` returns the
  payload kind while pending (or acknowledged/absent), and `ack` changes only
  slot state. A consumer can explicitly acknowledge a known pending slot;
  this is not a lease or a competing-consumer protocol.
- `publish` accepts a fresh 32 lowercase hex character ID; equal ID and
  payload returns the existing outcome without writing, conflicting payload
  is rejected. Publishing atomically stages identity, immutable event and
  pending state. A late failure leaves none of those changes behind.
- Eight lifetime slots: acknowledged records are retained and not reused, so
  full means full even after all acknowledgements. There is no dynamic
  retention, compaction, arbitrary payload, subscription, multi-tenant or
  network delivery policy. No claim of Kafka compatibility, distributed
  ordering, exactly-once processing or production readiness.

Run in a new test directory using the built CLI:

```sh
bina app examples/message-queue/queue.bapp /tmp/bina-queue-demo init
bina app examples/message-queue/queue.bapp /tmp/bina-queue-demo publish 00000000000000000000000000000001 tea
bina app examples/message-queue/queue.bapp /tmp/bina-queue-demo next
bina app examples/message-queue/queue.bapp /tmp/bina-queue-demo read slot-1
bina app examples/message-queue/queue.bapp /tmp/bina-queue-demo ack slot-1
```

The test opens the real store afresh for each CLI operation. Independent
concurrent writers handle explicit writer-lock contention with retry; the
queue guarantees one durable record for an identical request, not one
external side effect per consumer. It also checks byte-level durable content
unchanged on rejected/no-op calls and a late injected failure, and verifies
that acknowledgement cannot mutate an event. The existing local CLI authority
is assumed; this sample does not create remote permission or expose a service.

```sh
cargo build --offline -p binary-grammar-exp --bin bina
node --test tools/tests/message-queue.test.mjs
```

The smallest evidence-backed next question is whether a real workload needs
more than the bounded slots: only then derive a suitable retention, sequence
and lookup structure from Bina definitions rather than freezing today's
layout or adding a special Rust queue engine.

## Regression evidence (macOS ARM64, integrated runtime 42bc524)

Queue-specific Node suite: 5 passed, 0 failed with the already-built, unchanged
integrated CLI. The pre-existing `tools/tests/app.test.mjs` separately reports
1 pass / 4 failures on both the integrated baseline and this candidate
(the test and fixture bytes are identical). Those failures are not attributed
to this queue; they remain a separate test-maintenance issue. No new runtime
code was added and this candidate did not rerun the Rust full suite.
