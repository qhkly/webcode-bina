# Bina bounded source slices and scoped graph-value readback

This is a local opt-in extension of the existing typed value-domain bridge,
not a new Rust text container. It closes two generic boundary gaps exposed by
the earlier four-chunk Bina relation sample. Bina still defines chunking,
ordered records, identity, conflict handling and reconstruction.

## New explicit grants

`slice-use operation domain quota field-list` selects an existing
`text-domain` with exactly one dynamic input position. It accepts one
canonical `text:<lowercase UTF-8 hex>` token containing 1–256 well-formed
non-NUL UTF-8 bytes. The transport remains compatible with whitespace-free
local app-session framing. `keys.input(1)` is the original bounded Bytes.

The guest chooses zero-based half-open source ranges `[start,end)` via
`keys.slice_exists(start,end)`, `keys.slice_lookup(start,end)` and, under an
explicit constructor/value grant, `keys.slice_intern(start,end)`. A range must
be within the one admitted input; its contents must form 1–15 complete UTF-8
bytes. A root gets no more than four distinct ranges, at most four newly
interned values under its existing quota and the existing 64 key-host calls.
Repeated ranges and reused values share the same graph identity. The legacy
`keys.exists/lookup/intern(Bytes)` imports are **not** granted in slice mode
and retain unchanged behavior in ordinary value-use. The guest cannot create
arbitrary computed bytes that were not authorized as a source slice.

`value-read operation domain` is independent and **read-only**, without
dynamic input, creation, or writes. It grants only `keys.bytes(Ref)->Bytes`
among the value imports. The Ref must be visible through the existing
reference/collection projection and belong to this specific validated text
domain. A visible reference into a different domain is rejected; an ordinary
object, guessed internal symbol, or ungranted host import cannot reveal text.
Validation of domain members never automatically adds them to the guest's
visible handle table. The existing graph is the exact byte authority; no
caller text, hash substitution, second table or raw NodeId is needed.

The bounded domain has at most 256 members. For a slice input, nominal
validation of potential stored slice matches is bounded by that member
count and the 256-byte input, and does not make those matches available
without the explicit range call. For readback, all bounded domain values are
structurally/canonically checked and the guest must still hold a visible Ref.

All new values and the Bina-defined document record are staged through the
same existing root ChangeSet. Existing nominal type, constructor field,
graph work, call, collection, and write constraints remain enforced.
No changes to the graph's 128-bit representation or remote interface:
text domains are still local only.

## Demonstration

`add` accepts raw text plus a declared document anchor. It uses Bina source
logic to derive up to four canonical UTF-8 chunks dynamically from that one
input. Unused positions repeat the first chunk with an explicit extent.
A repeated equal document is a no-op; different text on the same anchor
returns conflict. Public and private records have separate domain grants.

`read` accepts only the document anchor, follows authorized graph references,
recovers every original chunk as Bytes, and computes a small demonstration
checksum. This checksum is solely a testable output, **not** the text
identity or a hash-only equality test. The test also compares each stored
60-byte document chunk to exact expected bytes inside Bina.

```sh
cargo build --offline -p binary-grammar-exp --bin bina
bina app examples/slice-text/text.bapp /tmp/bina-slice-demo init
bina app examples/slice-text/text.bapp /tmp/bina-slice-demo add text:e88cb6 first
bina app examples/slice-text/text.bapp /tmp/bina-slice-demo read first
node --test tools/tests/slice-text.test.mjs
```

The input bound and storage bound are not the same. `input-length` really
accepts one 256-byte input. Persisting a 256-byte text still fails before
staging: the Bina sample can store at most four chunks, up to 60 bytes
(depending on UTF-8 boundaries). A fifth range deliberately attempted after
staging four chunks and a record fails and rolls back all effects. No
global quota has been enlarged. This proves the narrow general primitives
without pretending that longer text persistence is complete.

The next decision is whether one explicitly bounded *whole sequence* grant
can safely have its own aggregate byte/edge/effect budget and Bina-defined
variable-length sequence cells, retaining legacy four-value grants intact.
That design needs a separate safety argument and true single-transaction
256-byte acceptance. It is not implemented here.

## Regression evidence

macOS ARM64, based on 37a39e8 and its 7fea060 runtime. Before the implementation,
the existing CLI rejected the new slice-use declaration with an invalid
declaration error before creating a Store. After implementation:

- CLI build passed with offline two-job build.
- Six new Node tests passed: 256-byte read, exact persisted chunk readback
  without input, same-session/reopen, invalid encoding/ranges, fifth-range
  rollback and oversized write rejection, read and domain authorization,
  and declaration limits.
- Prior short-text six tests and segmented-text five tests passed against
  the new CLI (combined with the first five new tests: 16/16; the sixth new
  test then passed in a separate rerun).
- Existing Rust value-domain filter: 10 passed, 0 failed, one original
  private worker ignored at top-level. Existing dynamic local-data-service
  filter: 6 passed, 0 failed; old Key128 wire/recovery still works.

No workspace-wide Rust rerun or other-platform claim.
