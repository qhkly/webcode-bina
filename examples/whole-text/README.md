# Bina whole bounded UTF-8 sequence pilot

This demonstrates one complete **1–256-byte** text saved atomically, including
the worst-case 22 distinct chunks of a 256-byte sequence of four-byte
Unicode scalars. The authoritative graph is still Bina's exact immutable
short-chunk identities and its Bina-defined ordered record. There is no hash
substitute for identity, separate database, Store format change or remote
contract change.

This is deliberately a **bounded wide-record proof**, not the final general
variable-length data structure. Bina defines a record with an explicit extent
and 22 ordered chunk fields. The actual count varies by input; unused
positions repeat the first chunk. A later independently justified Bina-owned
sequence layout could replace this representation. Nothing here requires
pursuing an unlimited String or container library in Rust.

## Independent whole-sequence authority

The local-only `sequence-use operation domain ordered-fields extent-field
extent-values` declaration admits exactly one original canonical
`text:<lowercase UTF-8 hex>` input, explicitly bound to an existing text domain.
It names the 22 ordered fields and their 22 distinct extent markers in Bina's
declaration. The operation MUST have precisely one durable record constructor
for those 23 fields, zero ordinary writes, explicit read collections and
nominal domain authorization. The separate descriptor does not grant arbitrary
multi-object creation or other writes.

The original `value-use` and `slice-use` four-value/four-range limits remain
unchanged. Only the new whole-sequence grant admits at most 22 distinct
source ranges/new chunks, with the existing 64 key-host invocation calls,
256 domain members and projection/resource constraints still enforced.
Source slices must be exact non-NUL UTF-8 and 1–15 bytes, complete scalar
boundaries, start at zero and proceed contiguously in order. Every nonfinal
slice must be greedy: another complete scalar could not fit. A nonfinal
chunk is therefore at least 12 bytes (next scalar width <=4). At most 22
chunks suffice for 256 well-formed UTF-8 bytes, including 64 four-byte
scalars. Repeating an already authorized range is harmless but consumes
a call; it creates no separate unrelated value.

Bina chooses and interns the ranges, checks full stored tuple equality and
returns no-op for a previous exact record. The existing packed
`refs.create(Bytes)` accepts invocation-local authorized field/value ordinal
pairs; the Bina code uses bounded scratch cells and emits that packet. No
raw durable graph IDs are admitted. Existing constructor type and target
checks also apply. The whole-sequence guard verifies at construction and
before commit:

- there are no gaps, extras or incomplete coverage;
- ordered field values equal the exact domain chunk identities for those
  source ranges; the declared extent is accurate and remaining positions
  use canonical first-chunk padding;
- one record only, no further slice operations after sealing, no staged
  independent chunks without the whole record;
- maximum graph operations are explicitly 1438 (22 fresh values x 50 plus
  one owner+membership and 24 facts x 14). Actual final ChangeSet length is
  checked; reuse costs less, but never increases the allowed byte, range
  or graph operation budget.

All of these effects remain in one existing ChangeSet builder. Any rejected
range, invalid constructor, extra operation or later execution error drops
the entire transaction. The host knows only the declared ordered field and
extent contract and safety limits for this experimental grant; allocation,
lookup, exact equality, reconstruction and packing are expressed in Bina.

## Usage

```sh
cargo build --offline -p binary-grammar-exp --bin bina
bina app examples/whole-text/text.bapp /tmp/bina-whole-demo init
bina app examples/whole-text/text.bapp /tmp/bina-whole-demo add text:e88cb6
bina app examples/whole-text/text.bapp /tmp/bina-whole-demo count count-01
bina app examples/whole-text/text.bapp /tmp/bina-whole-demo read-first count-01
```

The sample `read-first` is an intentionally narrow diagnostic selection by
declared extent, not a public durable identifier API: Bina obtains actual
graph Bytes using the separately granted `value-read` operation and returns
a simple checksum to fit the current Int result contract. The tests also
independently verify **every exact stored chunk byte** against the expected
input in Bina, without providing input text at later read time. The checksum
does not decide identity. Same whole text reuses one persistent record with
zero durable writes; different order yields distinct records; identical bytes
in a different domain get independent identities.

No empty/NUL text, automatic Unicode normalization, arbitrary-length data,
new user-facing identity API, general sequence type, or remote read/write
surface is implemented by this pilot.

## Real evidence

macOS ARM64, candidate based on c9aab123. Old CLI rejects new declaration
before creating a Store. The new offline two-job build succeeds.

- Five whole-text Node tests pass. They persist/reopen 256-byte ASCII (18
  chunks), 256-byte distinct emoji (22 chunks), mixed Chinese/emoji,
  duplicate/no-write, ordered swaps, independent scopes, exact readback and
  four competing processes. Negative programs try gaps, noncanonical
  ranges, incomplete coverage, orphan values, wrong extent and field order,
  ungranted fields, ordinary writes, a second constructor, extra slice
  after sealing and a late failure; each leaves durable bytes unchanged.
  257 bytes, invalid UTF-8, NUL, malformed descriptor, multi-constructor,
  ordinary write grants and remote declarations fail closed.
- One Rust integration test inspects the actual graph after a real 256-byte
  worst-case call: **207 nodes + 1231 links = 1438 graph additions**, exactly
  one commit. A second 256-byte text changes only its last chunk and reuses
  the other 21: **102 nodes + 286 links = 388 additions**, one commit.
  Repeating either text yields no additional commit or graph change.
- Whole-text and prior slice/short/segmented Node tests: 22/22 passed.
  Existing value-domain Rust filter: 10 passed, 0 failed, one original
  private worker ignored at top-level. Existing local-data-service dynamic
  filter: 6 passed, 0 failed, including original Key128 remote wire and
  recovery. This is targeted evidence, not a workspace-wide Rust rerun or
  another-platform guarantee.

```sh
node --test tools/tests/whole-text.test.mjs tools/tests/slice-text.test.mjs tools/tests/segmented-text.test.mjs tools/tests/dynamic-text.test.mjs
cargo test --offline -p binary-grammar-exp --test whole_sequence_budget
cargo test --offline -p binary-grammar-exp --lib value_domain
cargo test --offline -p binary-grammar-exp --test local_data_service dynamic -- --test-threads=1
```

The wide record is not an efficiency claim: its unused slots cost graph
facts. A future variable-length sequence should reduce this overhead,
but must preserve exact identity, authorization, transaction completeness,
and the rollback/reopen tests. Avoid binding the language's future evolution
to this bounded pilot shape.
