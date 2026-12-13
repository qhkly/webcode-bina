# First usable Bina release: order network -> mall network

User-approved objective: develop an order system first, then evolve its binary network into a complete synthetic mall. Only introduce language features when required by real application needs or core correctness. No Rust implementation of domain rules as a substitute for missing Bina features. Rust may provide audited generic storage, OS, memory, HTTP and other runtime primitives. No private production systems, credentials or customer data in the public demo.

## Acceptance sequence

- A0 (current): executable pure order rules, money in integer cents, validated quantity/price/stock/payment/cancellation. Graph persistence and native/interpretation equivalence. Verified 42 workspace tests.
- A1: typed records/fields and enums, typed errors, order IDs and explicit state machine. Build order creation, cancellation, mock payment and shipping transitions; forbid invalid transitions and numeric overflow. Avoid boolean flags and -1 sentinels. Order instances and business rules use graph identities, not opaque serialized records.
- A2: persistent order and inventory instances, version checks and atomic stock reservation/rollback, restart recovery, idempotency and concurrent update rejection. Test failure cases.
- A3: compose product, inventory, user, cart, order, simulated payment/refund and logistics networks. Introduce strings, collections, modules and typed interfaces only as needed. Identity mapping and conflicts must be explicit; don't merge concepts by name alone. Demonstrate extension without rewriting order rules.
- A4: real local Web storefront and admin UI, typed HTTP/async, authentication and least-privilege access, validation, logs, tests and install instructions. Simulated transactions by default; no real payments or production service without separate authorization.
- A5: AI/user shared workflow: inspect graph, propose a bounded extension, check impact, versioned transaction, diff, tests, rollback. Demonstrate a new mall capability by connecting to existing order network. Native build and portable package, fresh environment install, platform CI, docs, synthetic dataset. Complete acceptance before claiming first usable release.

## Bootstrap comes after usable v1

Keep compiler boundaries modular now, but don't prioritize full self-hosting ahead of A5. After v1 passes acceptance: migrate pure library routines and compiler passes to Bina; compare against Rust implementation and independent fixtures; then stage0 -> stage1 -> stage2 -> stage3 reproducibility. Keep a minimal trusted host as needed. Self-interpretation is not full self-hosting. No promised completion date until actual velocity and complexity of the usable release are established.

## Iteration

Choose one concrete acceptance gate per round, implement in the independent public Bina repository, run tests, record evidence and limitations, commit, review and release through existing gates. Preserve Node + unlabeled directed Link as sole structural primitives. Keep graph authoritative, derive execution representation. Maintain compatibility with Memory kernel without connecting to private data.
