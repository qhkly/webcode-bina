# Data capability integration candidate — 2026-12-25

Status: independently validated Mac candidate; not merged to local main, not published. This report describes the tested tree `c035600ff299f29f596e0bdb16ddf322f7a484ca`, without changing its runtime or examples.

## Integration scope

- Anchor `42bc524e5059802015e7c2e02896baf581329cf3`; cumulative `487b652` (scoped text, chunk composition, bounded whole sequence, dynamic catalog search, atomic event log, and disposable derived business cache).
- Merge `9030384` (bounded durable queue), `353933c` (restore original app mutation regression assertions), and `a04e2e5` (exact keyword relation postings). The latter and the dynamic-text prefix/substring example are distinct, complementary capabilities. All source worktrees were clean, all merges conflict-free. No extra runtime changes introduced by the merges.
- The anchor's README files, AGENTS, ROADMAP, existing docs, and LICENSE are byte-identical to the tested tree. Public origin/main `46df340b703348fdb09fe202ba2fc058b8366cd8` is already an ancestor; both public QA documents, LICENSE and bilingual license rationale/letters remain byte-identical to that public revision. No new license terms or website candidate `756b606` are included. The private Linux pilot evidence `6b79180` remains an independently retained ref: it documents an older tree and does not establish interoperability of this candidate.

## Real acceptance

Environment: macOS ARM64, Homebrew Rust 1.95.0, Node v24.16.0. Fresh dedicated build target, one build job and serial test execution, offline/locked dependencies. System data volume remained about 20 GiB free; the build volume about 476 GiB free. No shared service or other worktree was modified.

```sh
export CARGO_BUILD_JOBS=1 CARGO_NET_OFFLINE=true
cargo test --offline --locked --workspace -- --test-threads=1
cargo build --offline --locked -p binary-grammar-exp --bin bina --example mall_checkout
node --test --test-concurrency=1 tools/tests/*.test.mjs
```

- Rust: 60 reported test result groups, 361 passed, 0 failed, 9 explicitly ignored; approximately 750.6 seconds summed test execution; process exit 0. Ignored entries retain their original reasons (subprocess fixtures and standalone self-hosting research); not asserted as passes.
- CLI and mall example freshly built: exit 0.
- Node: all 14 test files, 57 passed, 0 failed, 0 skipped/cancelled/todo; 72.484 seconds; exit 0. The previously failing app mutation file now passes all 5 tests with original assertions. New sample tests cover identity and scope, exact UTF-8, rollback, restart, concurrent publication, queue read/ack, ordered independent replay, search update/visibility, and cache hit/invalidation without stale values.
- Clean worktree and `git diff --check` passed after testing; local main and origin/main remained unchanged.

## Boundaries

The measured candidate is not yet independently verified on Linux or Windows, does not claim cross-platform or production release readiness, and does not turn the bounded examples into universal data stores. The native typed-network interface remains separate from these local text pilots. The queue and log are bounded single-store examples; dynamic search is exact prefix/substring, not full-text ranking; the disposable business cache example has no demonstrated material throughput advantage. Nothing here claims distributed atomicity, Kafka/Redis compatibility, or unrestricted dynamic graph write authority.
