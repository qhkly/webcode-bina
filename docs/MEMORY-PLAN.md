# Unified binary-relation memory plan

Approved direction: 2026-12-19. Implementation and acceptance are pending.

**Relationships describe the world. Classification abstracts shared characteristics. Methods abstract recurring patterns. Events embody change.**

**Load on demand. Allocate by event. Release by lifetime. Persist validated changes.**

## Invariants

- Stable node identity is independent of physical location. Reuse shared identities and immutable values without conflating distinct entities.
- Load only the graph neighborhood and code required by execution. Eviction is not deletion. Bound cache memory and pin live resources.
- Allocate temporary resources dynamically, with checked sizes and explicit budgets. Event arenas are an implementation option; nested calls may use shorter lifetimes. Transfer or promote escaping results before releasing exclusive temporary resources. Failure releases temporary resources without publishing partial graph changes.
- Durable knowledge is retained by default, even when unreferenced. Explicit logical deletion and safe physical reclamation are separate. Follow LIFETIME.md; no default whole-store tracing collector.
- Persist selected validated node/link deltas transactionally; recover using logs and snapshots. External effects require explicit semantics; rollback cannot undo arbitrary external effects.
- Native execution may use registers, stack and contiguous buffers. The graph is the semantic authority, not a requirement to represent each machine allocation as a persistent node.

## Ordered implementation and acceptance

1. Remove structural 64 KiB ceilings when they constrain supported applications or their compilation. For the experimental native compiler path, retain the following historical capacity targets as optional research, not prerequisites for the Rust-hosted path. Inventory package offsets, lengths, counters, frame encoding, allocator, stack and instruction encoding independently. Use checked wide internal arithmetic and versioned wire fields; preserve legacy seed compatibility. Allocate dynamically with explicit budgets rather than increasing fixed arenas. Test actual native compile/emit at 65534, 65535, 65536, 65537 bytes and a realistic 1 MiB case; extend to 10 MiB after measuring resource use. Reject malformed, overflow and allocation failure safely. Existing Rust 64 MiB bound is separate.
2. Implement event-local resource ownership and independent invocation state using existing mechanisms first. Test nested/concurrent events, shared identities, escaping values, failed events, repeated execution and bounded retained memory.
3. Implement demand-loaded graph access with bounded cache and live-reference protection. Test a store larger than cache, local queries, eviction/reload and unchanged identities. Measure peak memory and I/O against eager loading.
4. Reuse transactional persistence and lifetime machinery for event deltas. Test commit, abort, restart, stale concurrent updates, retained independent knowledge and explicit safe reclamation.
5. Validate source/native observable equivalence, real application execution with the supported toolchain, persistence and resource limits. Record measured time, peak memory, limitations and reproducible commands. Independent Rust-free three-generation self-hosting is optional research under the [compiler boundary decision](decision/compiler-boundary.md), not a memory or release acceptance gate.

Do not introduce a new collector, storage engine or event framework where existing mechanisms suffice. Stage 1 does not depend on rewriting the graph runtime. All stages require actual tests, review and official integration; do not bypass release gates.
