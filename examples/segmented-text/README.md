# Bina relational composition of bounded text

This is a Bina-defined ordered sequence, built from the existing scoped
short-text identity primitive. No new Rust code or storage layout is added.

A TextRecord has an explicit logical extent and four ordered references to
immutable TextChunk values. Chunks are interned once within their domain.
Full identity is the tuple (extent, ordered exact chunk identities); repeated
creation discovers the original record and commits nothing. The extent
distinguishes a literal tilde from an unused slot, whose canonical padding is
a tilde chunk. Public/private domains and collections are independent.

Canonical splitting is checked by executable Bina code: greedily pack UTF-8
scalars into a chunk until the next scalar would exceed 15 bytes. The short
text primitive already validates UTF-8; the Bina method checks the leading
byte of each next chunk to calculate its scalar width. This proves each
nonfinal chunk is maximal without relying on a caller's splitting convention.
Noncanonical segmentation or padding is rejected before staging anything.

A record uses 1–4 nonempty chunks; 60 bytes is the upper bound, not a guarantee
that every 60-byte UTF-8 string fits. E.g. 13 four-byte emoji are 52 bytes but
require five greedy chunks and are rejected. No empty text, NUL, normalization,
truncation, arbitrary text reads by identity, prefix search or remote interface
is provided. The current BApp transport needs explicit canonical chunks and
an extent; `find` confirms the exact input against persisted record references,
reassembles the granted input Bytes and returns the length. It does **not**
return text solely from a persistent record identity.

## Evidence and comparison

Existing Key128 layout was not changed. The direct short-text primitive stores
up to 15 bytes in one exact graph value, while the relational composition
demonstrates ordered reuse beyond that limit. For two 60-byte ASCII texts in
fresh separate stores, one pair shared three chunks, one pair shared none.
Real WAL byte deltas under the same already-built 7fea060 CLI:

| Layout | First insertion | Second insertion | References to first chunk |
|---|---:|---:|---:|
| Three chunks reused | 4514 B | 2084 B | 2 |
| No chunks reused | 4514 B | 4514 B | 1 |

The shared second insertion used about 54% fewer WAL bytes (not a disk-size,
memory, throughput or cross-platform guarantee). The full record remains a
distinct identity. The measurement is reproducible with the included script.

```sh
cargo build --offline -p binary-grammar-exp --bin bina
node --test tools/tests/segmented-text.test.mjs
python3 examples/segmented-text/measure-layout.py target/debug/bina
```

macOS ARM64: five Node tests passed twice using the unchanged 7fea060 CLI,
including ordered swaps, shared chunk references, same/different text,
domain isolation, canonical rejection, exact durable byte equality on
failure/no-op, rollback after all chunks and record are staged, reopen
and four independent competing processes. No Rust rebuild was needed.

## 256-byte RED and proposed next generic primitive

A real 256-byte ASCII request needs 18 chunks. The test submits all 18 to the
existing operation and confirms rejection; even changing its declaration
to list 18 dynamic inputs is rejected before effects. The existing maximum
four typed dynamic inputs and four new values are real authority constraints,
not simply performance tuning. A 52-byte emoji example similarly exceeds
the fixed four positions. Multi-commit ingestion would break the desired
single-transaction rule; raising all old quotas or truncating is not a fix.

For a genuine bounded 256-byte sequence the next design should separate
a single explicitly granted Bytes input from the derived chunk values:

1. Add a general bounded local input contract (e.g. one Bytes input <=256 B,
   with explicit UTF-8 validation where the Bina text contract requires it).
   Raw input bytes must not grant access to arbitrary graph data.
2. Consider a narrowly authorized, generic operation for interning exact
   **slices of that granted input** in a declared value domain, with explicit
   per-root slice count, total byte work and graph/effect limits. Existing
   `keys.intern` deliberately rejects anything absent from the four granted
   inputs. Preserve that rule for old Key128/text15 applications. For UTF-8
   chunks, worst-case 256 B needs more than 18 chunks (e.g. 4-byte scalar
   alignment). Derive a specific upper bound and prove budget exhaustion
   rolls back every staged effect; do not globally loosen limits.
3. Prefer a Bina-defined ordered immutable sequence (e.g. a bounded chain of
   immutable cells pointing to reusable chunk identities, with canonical
   termination, visited/count limit and stable head/sequence identity)
   over adding a new Rust text container or hardwiring 18 fields. Explicitly
   verify staged references, exact type and same-domain membership under
   one existing ChangeSet builder. The current `refs.create` is constrained
   to one authorized class/constructor scope per root; avoid multi-class
   expansion unless a concrete necessity is proven. An ordered fixed tuple
   is useful for this experiment but not a general variable-length layout.
4. For actual retrieval solely by identity, a separate scoped, bounded
   value-to-Bytes read primitive may be needed; today `keys.input` reads
   only a granted invocation input, and lookup returns an opaque Ref.
   Never expose raw NodeId or use unverified hash equality. A hash may later
   accelerate candidate selection only if complete bytes/order are verified
   against graph authority.

These are design requirements and falsifiable next tests, not implemented
features. The simple-correct target is to let Bina own the sequence definition
and evolve the layout later, with generic storage/authority primitives
remaining responsible for safety. No storage schema or remote wire change
is made by this demonstration.
