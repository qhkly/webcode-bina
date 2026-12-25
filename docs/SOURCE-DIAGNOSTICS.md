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

## Runtime diagnostics for a declared local app

The pure interpreter's existing [debugger](DEBUGGER.md) can suspend real
frames and locate graph nodes, but cannot execute a declared app's unresolved
host imports. A valid `check-json` result does not validate an operation's
runtime inputs or grant decisions. The local `bina app` entry now reports
its first actual failing source expression and call chain when available,
using the same checked graph node identities and the interpreter's original
fault observer. For example, a test-only mall program stages both reserve
and create, then calls a helper whose selection exceeds the actual collection:

```text
bina: app reserve: /path/reference-mall-reserve.bina:36:39: runtime: query ordinal out of range [call chain: main -> late; span 36:39-36:61]
```

Here the half-open span identifies exactly `refs.select(field,p,i)` in
the helper's actual source (1-based Unicode scalar lines and columns,
as with `check-json`). The call chain contains real entered function
frames before unwinding, from main to the failing function. It does not
include variable values or speculative steps. A compile failure reports
a source location when available, as in `check-json`; a rejected host
import can fail before any expression is evaluated and explicitly reports
`source span unavailable`. Declaration, input, scope preparation, IO or
commit failures that do not correspond to an executed expression do not
invent source locations. A missing expression map similarly remains unknown.

The app's successful stdout remains its existing JSON result; failures
retain nonzero exit and diagnostic stderr without success JSON. The runtime
location format is currently **human-readable stderr**, not a new
machine-readable diagnostic protocol; `check-json` is unchanged. There is
no interactive hosted debugger or replay. A fault-only observer records
function identities, not lexical-binding snapshots. Both ordinary and
fault-traced host invocation share the identical import authorization,
fuel and evaluator path; the staged transaction is never executed a second
time for diagnosis, and its original error rollback is preserved. The
source map is transient for the source actually checked; it is not saved
into program packages, graph state or executable formats.

```sh
cargo build --locked -p binary-grammar-exp --bin bina --example native_mall
node --test tools/tests/app.test.mjs tools/tests/source-diagnostic.test.mjs examples/mall-comparison/compare.test.mjs
cargo test --locked -p binary-grammar-exp --test binaryc_cli
```

Tests inject a real failure after both stock and order creation were staged,
verify the exact helper expression span with Unicode text and nested
caller frames, assert that the store's complete file digest is unchanged,
then restore the program and confirm a successful reservation. They also
check a located type failure, a pre-invocation ungranted import without a
fabricated location, existing read-only/write-budget behavior, the original
14-step mall workflow, and the existing interactive debugger protocol.
