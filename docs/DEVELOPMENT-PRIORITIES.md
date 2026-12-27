# Bina next-work priorities

Goal: a simple, correct relation-first language that an AI can use for real applications.

| Priority | Work |
|---|---|
| Important and urgent | Stable identities; exact relation semantics; atomic changes, recovery and preservation of existing data; an end-to-end real application upgrade gate. Fix demonstrated failures first. |
| Important, not urgent | Reduce AI authoring friction and measure it using independent real tasks; extend text and data capacity when a real application needs it; profile real workloads before optimizing. |
| Urgent but less important | Release/IDE integration compatibility and packaging only when blocking an actual delivery. |
| Neither | Self-hosting for its own sake, speculative optimizations, copying other languages' features, repeated synthetic benchmarks. Defer. |

No new feature merely because it is possible. The next engineering increment must address a demonstrated core correctness or real application blocker. Keep the current candidate separate until its integration and recovery gates pass; no release or mainline merge implied.

## Critical gate: dynamic registration and evolution

- Torn final WAL record at five offsets in registration and five offsets in additive upgrade: complete old graph, symbols, allocator and revision recovered; byte-identical old log; retry reproduces the complete committed graph without duplicates.
- Four concurrent registration attempts (one duplicate) and a concurrent upgrade: three durable identities, one duplicate response, correct priority after the upgrade.
- App evolution / concurrency and storage: 42 passed, one existing subprocess helper ignored. The torn-log test models power interruption in the log; it is not a physical power-cut test.
