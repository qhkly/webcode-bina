# Structured source diagnostics (CLI preview v1)

The original `bina check <path>` remains unchanged. Its plain text is
useful in terminals, but a bare diagnostic such as
`type error: variable initializer` does not tell an IDE what to highlight.
The opt-in source-only verb is:

```sh
cargo build --locked -p binary-grammar-exp --bin bina
target/debug/bina check-json path/to/code.bina
```

The CLI usage text includes the verb; older clients can discover support
there. On Windows the binary is `bina.exe`. JSON is emitted as a single line
on stdout for valid invocation arguments. Success returns exit 0; an
invalid source or read failure returns one diagnostic, exit 1, and the
plain message on stderr (the same behavior as traditional check).
This is a source check, not runtime validation, dependency linking, or a
general-purpose LSP. It accepts `.bina` and legacy `.bpl` sources, not
persisted graphs or packages where original source positions are unavailable.

## Contract

Success:

```json
{"ok":true,"file":"code.bina","result_type":"Int","unresolved_imports":0,"diagnostics":[]}
```

The result type comes from the checked compiler, and unresolved imports
is the count of imports requiring a compatible linker/host. Zero is not
a promise of runtime success (e.g. overflow may occur later). A nonzero
count is local typing only.

Failure (for source beginning exactly as shown):

```text
fn main()->Int {
    let n:Int=true;
    n
}
```

```json
{"ok":false,"file":"code.bina","diagnostics":[{"severity":"error","message":"type error: variable initializer","phase":"type","span":{"start_byte":31,"end_byte":35,"start_line":2,"start_column":15,"end_line":2,"end_column":19}}]}
```

- `file` is exactly the path argument, not an inferred absolute path.
- `phase` is `lexical`, `syntax`, `type`, `graph` or `io`. A compiler
  failure without a proven source range has `span:null` (e.g. no main).
- `start_byte` and `end_byte` are zero-based half-open UTF-8 byte offsets
  in the exact source that was checked. Endpoints are character boundaries.
- Line and column endpoints are one-based Unicode scalar counts, not UTF-16
  offsets, screen cell widths or grapheme indexes. LF advances lines;
  CRLF is preserved in byte offsets. For an editor index in UTF-16, convert
  this range against the same source snapshot or use the UTF-8 offsets.
- A zero-length span points to a position such as EOF. A range may cover
  a whole relevant expression instead of one character. Do not fabricate
  a position for null or apply the range to a modified buffer.
- Only the first detected failure is reported. No error-recovery,
  incremental validation, cross-file source map or runtime stack map yet.

Internally, the ordinary source lexer retains short-lived byte ranges and the
parser records ranges for file-local expression identities in memory only
when the trace is requested. The exact same WML graph is compiled.
The type-lowering path identifies its actual failing expression node;
the CLI recovers its source range through the WML compiler's local ID
table. Unmapped graph errors retain a null position. There is no graph
format change, no guessed position derived from searching error text, and
no duplicate type checker.

## Verify

```sh
cargo test --locked -p binary-grammar-exp --test source_diagnostic
cargo test --locked -p binary-grammar-exp --lib compiler::diagnostic::tests
node --test tools/tests/source-diagnostic.test.mjs
```

The checks compare ordinary and diagnostic outcomes, verify exactly the
same graph with/without trace, test lexical UTF-8 ranges and CRLF, an
unknown call, unexpected EOF, type error in an initializer or nested
expression, and unknown/no location. The Node test exercises the actual
CLI help, old check/run, valid/invalid JSON, Unicode file path and hosted
local check. No change to the persisted program or storage format is needed.
