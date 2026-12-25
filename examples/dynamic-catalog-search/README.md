# Bina dynamic catalog prefix and substring search

This small executable shop demonstrates what the prior text primitives enable:
product descriptions are entered after installation and the search query is
supplied at runtime. Bina reads the authorized active documents and executes
the search algorithm. There is no Rust-specific search engine, outside
database, tokenizer or predeclared query vocabulary.

## Example and scope

Four ordinary product identities (tea, mug, gift, book) are associated with
initially empty, versioned document anchors. A separate restricted product,
document class, collection and value domain are outside the ordinary search
grant. Supply arbitrary valid short names/descriptions via `doc-add`;
the existing slice-use pilot persists 1–4 UTF-8 chunks, up to 60 bytes
depending on scalar boundaries. This example uses that smaller document
structure rather than the 256-byte whole-text prototype so it can attach
each document to a declared version anchor. The existing text prototypes
remain unchanged.

`prefix` matches at byte offset zero, `contains` compares exact byte slices
at every possible offset, and `scan` is a separate deliberately simple
byte-by-byte substring algorithm. Bina reconstructs graph text from the
authorized persistent chunk references before comparison. Exact case-sensitive
UTF-8 bytes are compared without normalization, stemming or tokenization.
A complete valid UTF-8 query cannot match at the middle of a multibyte
scalar; it can match across the stored chunk boundary. Composed and
decomposed Unicode remain distinct. Empty, NUL, malformed and oversized
inputs reject rather than silently changing meaning.

Queries are 1–256 UTF-8 bytes (longer than the stored document simply cannot
match). Results use a four-bit mask for this bounded fictional catalog:
tea=1, mug=2, gift=4, book=8. There is no ranking, fuzzy match, inverted
index, pagination or full-text-search claim.

`doc-add` stages the new immutable version before it is indexed by the
product's authoritative current-document relationship. `switch` checks that
the target document exists, then changes the product pointer and visibility
together in one transaction. If the switch fails, both old values remain
unchanged. The prior version remains stored, so a later explicit switch can
restore it. Upload and switch are two distinct transactions; only the
publication/pointer switch is atomic, and the uploaded draft is not
searchable until it becomes active.

Visibility and active-version checks are **business filters**, not deletion
or a per-document access-control mechanism. The trusted search operation
has its declared public document collection grant, including old public
versions; code with that same grant could inspect those records. Restricted
data instead has a separate nominal class, collection and domain (real
authority boundary), not merely a hidden flag. Production per-document
revocation needs explicit narrower grants; this sample does not promise
that archival content is erased or inaccessible to authorized administrators.

```sh
cargo build --offline -p binary-grammar-exp --bin bina
bina app examples/dynamic-catalog-search/catalog.bapp /tmp/bina-search-demo init
bina app examples/dynamic-catalog-search/catalog.bapp /tmp/bina-search-demo doc-add text:e88cb620637570 tea-v1
bina app examples/dynamic-catalog-search/catalog.bapp /tmp/bina-search-demo prefix text:e88cb6
bina app examples/dynamic-catalog-search/catalog.bapp /tmp/bina-search-demo contains text:637570
```

The example stores “茶 cup”. Searching 茶 as a prefix or cup as a substring
returns bit 1 (tea).

## Very small generic missing grant

The previous runtime rejected a dynamic input on `value-read` before
creating a Store. `slice-use` admits an input but cannot read an existing
value's Bytes. The new local `value-query operation domain` is a strictly
read-only combination of these existing gates. It has exactly one bounded
text input, authorizes `keys.input(1)->Bytes` and `keys.bytes(visible Ref)->Bytes`,
and zero new values, zero constructor grants and zero ordinary writes.
It cannot use slice lookup/interning or arbitrary intern. It does not grant
any additional graph references: source data must be in the existing
authorized projection and specific domain; a guessed, ordinary, invisible
or cross-domain Ref does not become a value capability. The existing
64 key-call, graph and execution budgets remain in force. No remote
exposure, new storage format or change to the old declared grants.

## Regression and measured search cost

macOS ARM64, integrated runtime base 240e608. The new offline two-job CLI
build passed. Five new Node tests passed, covering independent JS expected
results and Bina scan comparisons, unknown dynamic text, UTF-8 boundaries,
case and composed/decomposed bytes, hidden/private results, pointer update
and late rollback, same-session/reopen, adversarial read and write grants,
65 key calls, input length and no persistent change on read/rejection.
The final new-test rerun includes an actual attempted ordinary write,
which was denied. Combined old short/segmented/slice/whole-text and search
suite: 27/27 passed. Rust value-domain filter: 10 passed, 0 failures, one
original child worker ignored at top-level; old dynamic local-data-service
filter: 6 passed, 0 failures. No workspace-wide or other-platform claim.

```sh
node --test tools/tests/dynamic-catalog-search.test.mjs
python3 examples/dynamic-catalog-search/benchmark.py target/debug/bina
```

The benchmark seeds the same catalog once. Ten varied queries repeated
30 times per fresh app-session; seven alternating paired runs, with every
result independently checked against Python string matching. Three public
visible records, one hidden and one restricted. End-to-end timing includes
process startup, graph authority, source validation, projection, application
algorithm, and CLI I/O. It excludes initial text storage.

| Path | Median total, 300 requests | Median requests/s | Range |
| --- | ---: | ---: | ---: |
| Bina byte-slice substring | 836.24 ms | 358.8 | 779.77–1534.40 ms |
| Bina naive byte-by-byte | 843.19 ms | 355.8 | 804.47–1109.27 ms |

The medians differ by less than 1% with overlapping ranges. This is useful
correctness and end-to-end cost evidence, **not meaningful demonstrated
speedup**. Both scan the authorized current catalog; no physical index
was added. A real larger catalog workload should decide whether an
incremental Bina-defined token/posting structure helps and justify the
required exact verification, update synchronization and authorization.
