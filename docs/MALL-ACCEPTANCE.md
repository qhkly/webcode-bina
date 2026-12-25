# First usable Bina release: order network -> mall network

User-approved objective: develop an order system first, then evolve its binary network into a complete synthetic mall. Only introduce language features when required by real application needs or core correctness. No Rust implementation of domain rules as a substitute for missing Bina features. Rust may provide audited generic storage, OS, memory, HTTP and other runtime primitives. No private production systems, credentials or customer data in the public demo.

## Acceptance sequence

- A0: executable order rules with money in cents. The [loopback checkout](../examples/mall/README.md) also exercises parts of A1, A2 and A4. Typed records, full concurrency coverage and production access controls remain open.
- A1: typed records/fields and enums, typed errors, order IDs and explicit state machine. Build order creation, cancellation, mock payment and shipping transitions; forbid invalid transitions and numeric overflow. Avoid boolean flags and -1 sentinels. Order instances and business rules use graph identities, not opaque serialized records.
- A2: persistent order and inventory instances, version checks and atomic stock reservation/rollback, restart recovery, idempotency and concurrent update rejection. Test failure cases.
- A3: compose product, inventory, user, cart, order, simulated payment/refund and logistics networks. Introduce strings, collections, modules and typed interfaces only as needed. Identity mapping and conflicts must be explicit; don't merge concepts by name alone. Demonstrate extension without rewriting order rules.
- A4: real local Web storefront and admin UI, typed HTTP/async, authentication and least-privilege access, validation, logs, tests and install instructions. Simulated transactions by default; no real payments or production service without separate authorization.
- A5: AI/user shared workflow: inspect graph, propose a bounded extension, check impact, versioned transaction, diff, tests, rollback. Demonstrate a new mall capability by connecting to existing order network. Native build and portable package, fresh environment install, platform CI, docs, synthetic dataset. Complete acceptance before claiming first usable release.

## Compiler and runtime acceptance

Use the mall to discover missing Bina types and operations for network messages, binary data, storage and program evolution. Require deterministic validation, interpreter/native parity and the existing application gates on the supported toolchain. Rust may implement generic compiler/runtime mechanisms, but must not substitute for missing Bina domain rules. Existing Bina compiler passes and independent rebuild tests remain valuable regression evidence; a Rust-free compiler rebuild is optional research, not mall acceptance. Track host capabilities and semantic boundaries explicitly.

## Iteration

Choose one concrete acceptance gate per round, implement in the independent public Bina repository, run tests, record evidence and limitations, commit, review and release through existing gates. Preserve Node + unlabeled directed Link as sole structural primitives. Keep graph authoritative, derive execution representation. Maintain compatibility with Memory kernel without connecting to private data.


## Checked-package self-hosted checkout

The public bootstrap CLI rebuilds all fourteen compiler modules three
times, then the third-generation compiler builds the actual order rules
and HTTP protocol modules. The local checkout host has an explicit
`--compiled PACKAGE_DIR` mode, with no source compiler fallback.
The reproducible Node built-in test in tools/tests/mall-selfhost.test.mjs
runs the real loopback socket server, deletes all compiler directories,
checks the HTML response, fragmented order request, exact 5,997-cent
total, simulated payment/shipping, duplicate requests, stock exhaustion,
cancellation and restart recovery. Missing/corrupt order packages fail
without altering the persisted order data. The original source mode is
retained. This exercises the existing narrow checkout demo, not the
full multi-user mall or browser UI; the host runtime, socket, graph
persistence and HTML remain hosted. Native backend self-hosting and
language-level IO remain open.


## Single-call transaction policy

The order module now owns the entire pure decision/projection step in
its transition export. The host no longer loops over individual business
projection slots or decides when an event is a successful mutation. It
validates a transient 34-byte transaction result, then uses the existing
graph adapter and atomic commit. Four unsigned 63-bit cells preserve
the graph's prior integer range; the runtime never stores this byte row
as a separate persistent model. Read-only and rejected results must
preserve all prior fields. Tests compare the original decision/projection
exports, exercise integer boundaries up to Int::MAX, reject malformed
transaction results without modifying an existing graph, and run the
actual third-generation compiled HTTP checkout including restart and
idempotency. Old rule artifacts without the new signature must be
rebuilt; order data need not migrate. General graph capability effects,
network and storage IO still belong to the host and remain open.


## Scoped graph link plans

Bina now computes the actual link additions and removals for each
63-bit graph cell via cell_plan(snapshot: Bytes, value: Int) -> Bytes.
The host grants exactly the cell-to-basis directed pairs and provides
their link-presence bytes. A valid plan starts with 1, followed by
(opcode, slot) pairs (1 connect, 2 disconnect). These slots are not
persistent node IDs. The host verifies that the plan produces the
requested value and combines all cell changes into one transaction.
New row allocation and row-chain connections remain trusted host
operations; initialization still uses the existing host adapter.

The reusable graph_io::GraphTransaction binds an exclusive store borrow
and expected revision, rejects stale revisions, unauthorized slots,
nonexistent endpoints, duplicate or inconsistent changes, and limits
allocation and operation counts. Its per-call slot scope is host-supplied
and cannot be expanded by guest bytes. Invalid adapter results abort
the enclosing transaction before commit. No labels or new persistent
representation are introduced. The scoped adapter is an explicit
host/guest byte protocol, not yet a general language-level graph effect.

Tests cover link scope, stale revisions, allocation and operation
budgets, atomic rejection after earlier staging, full signed-positive
Int range, malformed plans, and the third-generation compiled HTTP
checkout with persistence and retries. Rebuild older rule artifacts:
both transition and cell_plan exports are required. Existing business
graph data need not migrate. Host authorization, structural allocation,
storage durability and socket operations remain part of the trusted
runtime.

The HTTP module now decides whether to wait for another fragment or reject
an incomplete request at the 2048-byte or 32-read limit. The host still
enforces socket deadlines and buffer capacity, and sends replies after
business transactions commit. Rebuild old HTTP artifacts to provide
`receive_step`; the host validates the required exports before serving.
Existing order data is unaffected.


## Bina session orchestration

The compiled checkout now executes session.bina for each accepted TCP
connection through the existing typed HostImports interpreter. It reads
request chunks from an authorized stream, delegates HTTP framing to the
Bina wire program, selects home/checkout/failure and writes the response
with short-write handling. Host capabilities are limited to these
operations, check the complete checkout request again, allow at most one
response preparation, and reject writes before successful preparation.
The checkout capability calls the existing atomic graph transaction before
returning its receipt; a failed network send cannot undo that commit.
The host still owns sockets, deadlines, stream budgets, store access,
and the checkout/graph adapter. This is not an OS-independent runtime
or a completely Bina-owned storage transaction executor.

The source-mode compatibility path still uses the earlier host loop.
Rebuild the three compiled artifacts (order, HTTP and session); existing
order data needs no migration. Tests exercise fragmented input, truncated
requests, early writes, disconnected output, duplicate checkout and
ungranted imports, as well as real loopback HTTP with third-generation
compiler-produced packages.
