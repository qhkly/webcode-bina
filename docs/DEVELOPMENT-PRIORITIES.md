# Bina next-work priorities

Goal: a simple, correct relation-first language that an AI can use for real applications.

| Priority | Work |
|---|---|
| Important and urgent | Stable identities; exact relation semantics; atomic changes, recovery and preservation of existing data; an end-to-end real application upgrade gate. Fix demonstrated failures first. |
| Important, not urgent | Reduce AI authoring friction and measure it using independent real tasks; extend text and data capacity when a real application needs it; profile real workloads before optimizing. |
| Urgent but less important | Release/IDE integration compatibility and packaging only when blocking an actual delivery. |
| Neither | Self-hosting for its own sake, speculative optimizations, copying other languages' features, repeated synthetic benchmarks. Defer. |

No new feature merely because it is possible. The next engineering increment must address a demonstrated core correctness or real application blocker. Keep the current candidate separate until its integration and recovery gates pass; no release or mainline merge implied.
