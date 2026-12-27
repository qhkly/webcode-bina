# Bina bounded dynamic short-text identity pilot

The catalog recognizes terms supplied after installation, without declaring
every possible term in advance. Bina itself defines the tag association,
duplicate detection and lookup in two separate scoped graph domains. The
existing typed reference host validates and executes these operations.

> Current candidate: exact whole-text values now extend beyond the original
> 15-byte pilot using one durable value identity and private ordered chunks.
> The original bounds and measurements below describe the initial pilot;
> explicit slice/sequence chunks still use that compact width.

## Contract

`text-domain public-words CatalogWord public-scope` chooses an explicit
local-only text encoding for a previously empty nominal kind. The familiar
`value-use` declaration binds each operation to a specific domain, its input
positions, permitted constructor fields and the existing new-value quota.
A kind cannot mix key and text encodings. The existing `value-domain`
declaration and its 128-bit identity API remain unchanged.

The pilot accepts **1–15 UTF-8 bytes**, excluding NUL. This is a byte limit,
not a character count. Case and Unicode combining sequences remain distinct
unless application logic explicitly normalizes them before input; no silent
normalization or truncation occurs. For example, the precomposed U+00E9 and
the two-codepoint e + U+0301 are distinct terms.

The local CLI and app-session accept canonical `text:<lowercase UTF-8 hex>`
tokens. Hex is only an unambiguous input envelope and allows text including
whitespace. Inside Bina, `keys.input` returns the original Bytes; the existing
`keys.exists/lookup/intern` validate and operate on the same input bytes.
A guest cannot independently intern arbitrary computed values that were not
granted as this root's inputs.

On the graph, the existing exact 128-bit layout holds a length byte,
the UTF-8 bytes and zero padding. The canonical mapping is injective, with
no hash collision, alternate string table or second source of truth.
The graph domain root, nominal kind, fixed scoped membership and value
relations remain authoritative; BApp declaration fingerprint binds the
encoding contract. On lookup the host validates the whole bounded domain's
canonical text encoding as well as its existing structural grants. The
same text in two domains has independent stable identity.
A failed transaction stages neither the value nor its tag. The established
single-root quotas remain max 4 inputs, 4 new values, 256 domain members and
64 key-host calls, with graph and write budgets still enforced.

Text-domain interfaces cannot be published over the current network pilot;
there is no remote text exposure. The existing local CLI is the authority
boundary, not per-user remote authentication. This is a deliberately small
short-text identity type, not arbitrary-length text storage, tokenization,
full-text search, collation, fuzzy/prefix matching or a general String type.
Longer text should get an explicitly designed bounded graph-native layout
based on real requirements, not unbounded allocation or truncation.

## Example

```sh
cargo build --offline -p binary-grammar-exp --bin bina
bina app examples/dynamic-text/catalog.bapp /tmp/bina-text-demo init
bina app examples/dynamic-text/catalog.bapp /tmp/bina-text-demo public-add text:e88cb6 tea
bina app examples/dynamic-text/catalog.bapp /tmp/bina-text-demo public-search text:e88cb6
bina app examples/dynamic-text/catalog.bapp /tmp/bina-text-demo private-search text:e88cb6
```

The hex token denotes 茶. Public search returns bit 1 for tea; private search
returns 0 until expressly associated in that domain. Adding the same public
term to cup returns bits 1+2. A real catalog needs paged stable result
identities rather than this bounded bitmask.

## Tests

```sh
node --test tools/tests/dynamic-text.test.mjs
cargo test --offline -p binary-grammar-exp --lib value_domain
cargo test --offline -p binary-grammar-exp --test local_data_service dynamic -- --test-threads=1
```

macOS ARM64, candidate from integrated 42bc524: local CLI build passed;
Node 6/6 verified actual Unicode/whitespace input, exact identities,
different domains, read-only and unauthorized calls, malformed/oversize
encoding, late rollback, same-session and restart reads, and four competing
processes with lock retries. Rust value-domain test filter: 10 passed,
0 failed, one pre-existing child worker ignored in the top-level suite
(and exercised by the concurrency test). Includes canonical padding and
malformed graph-value rejection. Existing local-data-service dynamic filter:
6 passed, 0 failed, including the old Key128 command wire and recovery.
No workspace-wide Rust rerun or other-platform claim.
