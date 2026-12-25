# Pilot: Bina-defined evolving available-stock index (2026-12-25)

Status: proposed implementation target; not an implemented index.

## Problem and selection

The existing real mall (examples/order-system/mall.bapp) stores StockUnit -> Product and StockUnit -> StockState relations. reference-mall-stock.bina counts matching units; reference-mall-reserve.bina finds an available unit and updates stock and orders atomically. The existing refs.count/find/select path scans scoped slots. Preserve that path as the correctness oracle and fallback.

First candidate: product -> available-stock units, a secondary index over the existing graph, with stable unit/product identities and an efficient bounded layout. Do not invent a new business fact or silently alter which unit is selected. Start with a simple layout suited to measured workloads; an ordered grouped dense array with offsets is a candidate, not a requirement to implement every container. Compare against scan and measure maintenance cost.

## Implementation gates

1. Describe the index definition and lookup/build/update operations in Bina. Use only a minimal safe general-purpose storage substrate if needed (e.g. bounded contiguous slots, including scoped opaque references). Do not add a Rust "stock index" or per-container high-level host operation. Do not expose raw NodeIds/address arithmetic as unvalidated references. No unrelated generic system rewrite.
2. AI observes real mall relation shape and lookup workload and proposes the layout; record the observed input, hypothesis, cost and decision. Bina/deterministic validation checks constraints and membership. The actual host binary is built once and hashed; after that, a new Bina index definition is loaded and used without rebuilding it. If the current execution boundary cannot support this, implement the smallest reusable checked boundary first and document precisely what is still missing. A toy integer-only or local-array test is only a component, not milestone acceptance.
3. The graph is authoritative. Index contents are derived, versioned and either transaction-consistent or invalidated before reuse; missing/invalid/stale index falls back to scan. No new permission or reference escape. Rebuild or switch layouts without changing program semantics. Preserve rollback, idempotency, scoped authorization, and stable identities.
4. Test real mall process through the user entry point: scan/index equality including empty/missing products, sold-out, request identity conflict, multiple available units, successive reservation, rollback, concurrent processes, restart/rebuild, stale/corrupt projection, ungranted references, and old baseline regressions. Measure build, lookup, update, memory and total workload at varied sizes. Verify fixed host hash before/after, and a genuinely changed layout/definition; don't label a test fixture or plan as real dynamic evolution.
5. AI Studio eventually displays the graph, readable Bina definition and derived layout/measurements for the same objects. No new GUI until the actual pilot works.

Keep the tested six-batch candidate and all existing application behavior. No merge, push, or release without approval. This is a small, reversible research implementation, not full compiler self-hosting.
