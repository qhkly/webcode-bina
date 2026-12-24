# Checked failure and ordinary branches

Bina keeps expected data choices separate from execution failures. Use
ordinary conditions for expected absence (for example map.contains
before get, or length before pop). Do not encode absence as a magic
integer that can also be a real value. Type errors, missing capability
grants, invalid handles, bounds, division/overflow and exhausted budgets
remain hard errors. The guest cannot catch them to continue a failed
invocation or to commit partially staged output.

## Explicit assertions in ordinary checked source

```bina
fn main()->Bool {
    assert(2+2==4, "calculation failed")
}
```

`assert(condition: Bool, message: Bytes) -> Bool` is a pure intrinsic
(no import or capability). Both arguments are evaluated once, in the
ordinary left-to-right order, even when the condition is true: an error
while evaluating an argument remains that original error. The operation
validates the message even on success; it is never emitted on success.
A true condition returns true. A false condition aborts the invocation
with the diagnostic `USER_ASSERT: <message>` and no normal result.
There is no guest `catch`, retry, implicit rollback of external effects,
or exception object.

The message must be 1–256 UTF-8 bytes, with no Unicode control
characters, line/paragraph separators or directional formatting marks
(U+061C, U+200E/F, U+2028–U+202E, U+2066–U+2069). Invalid messages fail
with a distinct validation diagnostic that does not echo the invalid
bytes. The limit is in bytes, not characters. The existing quoted
literal length limit is unchanged; build longer valid messages with
ordinary Bytes operations if necessary. The unqualified function name
`assert` is now reserved by the ordinary reference source frontend.

The graph uses an explicit `assert` operation. Existing Bin checked
IR opcode and operand format are reused with additive operator tag 21;
all older tags remain unchanged. The checked decoder validates exact
Bool/Bytes operands. Old readers reject unknown tag 21. Source and
checked-package execution share the same runtime helper; the transitional
Rust AOT executable embeds that same helper verbatim and exits nonzero
on failure. Source CLI runs report the actual assertion source span
and call chain; checked packages omit source locations and do not invent
them. Rust AOT currently reports the same diagnostic but retains its
existing generated-Rust panic context, not a Bina source span.
Strict Bina-owned frontend/type policy/record writer, experimental raw
ARM64 and scalar native library/package profiles do **not** implement
this operation and reject it explicitly. The ordinary checked and Rust
AOT paths are the supported ones.

## Explicit stream failure

[copy-checked.bina](../examples/io/copy-checked.bina) uses a real
assertion when an explicitly granted writer makes no progress. Its
checked CLI file execution stages output and publishes only on success;
assertion failure discards staged output without overwriting an existing
path. Direct pre-opened streams may already have had external effects
and cannot be rolled back. The older [copy.bina](../examples/io/copy.bina)
fixture remains unchanged for the strict three-generation compiler
regression, until that separate frontend supports assertions.

Run `cargo test --locked -p binary-grammar-exp --test assertion --test host_effects`
for ordinary source/graph/checked/Rust AOT, message and operand checks,
argument evaluation order, strict/raw rejection, true short-write
and no-progress behavior, and real `run-io` staged file publication.
