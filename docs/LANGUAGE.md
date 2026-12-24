# Bina alpha.1 language reference

A source file ends in .bina. Legacy .bpl is accepted in this preview.
A complete program has exactly one zero-argument main entry, for example `fn main() -> Int { expression }` or `fn main() -> Bool { expression }`. Other typed functions are supported; Bytes and Ref are preview types. For an executable teaching profile, see [Agent quickstart](AGENT-QUICKSTART.md) and [machine-readable profile](agent-profile.json).

Core expressions: signed decimal i64 literals, true/false, parentheses, prefix -, ! and ~, +, -, *, /, %, &, |, ^, <<, >>, ==, !=, <, <=, >, >=, &&, ||, `if condition { expression } else { expression }`, and `let identifier: Int = expression; expression` (Bool is also supported). Precedence from lowest to highest: ||, &&, bitwise |, ^, &, equality, relational comparisons, shifts << and >>, +/-, */%, and prefix -/!/~. Binary operators are left-associative; nested prefix operators apply from the inside out. Arithmetic requires Int; equality requires equal operand types. Conditional conditions are Bool and branches must have equal types. Let initializers must match their annotation. References bind lexically by graph node identity and cannot escape their scope. Values are immutable. Arithmetic overflow fails at runtime. The selected branch alone executes.

`bina check` validates the supported graph and inferred result type; an `OK local` with unresolved imports does not prove linked execution. `bina check-json` optionally provides [structured source diagnostics](SOURCE-DIAGNOSTICS.md) with actual source spans or null. `bina run` interprets it. `bina graph` emits WML from source. `bina store` installs a checked graph into a new directory. `bina build` emits a host native executable using rustc. The CLI refuses an existing output file. Graph export is an interchange view; facts are encoded using existing nodes and unlabeled directed links. Scope is not an access-control or isolation boundary.

Typed [functions](FUNCTIONS-PREVIEW.md), local state loops, [local package locks](PACKAGES.md), [hosted reference effects](REFERENCES.md) and [local MCP editing](MCP.md) already have development previews, each with explicit boundaries. Still not supported as general production features: closures, mutable assignment statements, textual class declarations, unbounded collection queries, remote/multi-user effects, FFI or arbitrary round-trip source edits. No stable syntax/ABI promise in alpha.1.


### Local state loop

A loop is an expression, with a typed state, initializer, Boolean
condition and next-state expression:

    fn main() -> Int {
        while n: Int = 0; n < 1000 { n + 1 }
    }

The result is 1000. The initializer sees the outer scope; the
condition and update see the local state. The update must return the
same type as the state (Int, Bool or Bytes). If the condition is
initially false, the initializer is the result. The state does not
escape its lexical scope. Iterations consume the shared execution
fuel, and exceeding the budget fails instead of running forever.
The seed compiler, checked package interpreter and standalone native
backend support this expression. The strict bootstrap frontend also
supports the original single-state while form shown above; its
parse/compile regression tests pass. The optional parenthesized header
and explicit next-state label below remain ordinary checked frontend sugar.

### Hosted reference preview

The checked frontend and interpreter support opaque `Ref` values and
quoted UTF-8 Bytes literals (up to 28 bytes, no escapes). The reference
host exposes authorized name lookup and field access by name. See
[reference semantics and scope](REFERENCES.md#semantic-names-and-scoped-field-access).
The standalone compiler supports Ref in checked packages using the existing hexadecimal Bytes syntax. Closed native exports now support opaque Ref computation with trusted typed inputs. Native graph effects and standalone quoted-text syntax remain unsupported.

The [standard container experiment](STANDARD-COLLECTIONS.md) introduces
an optional parenthesized while header and explicit next-state label
without changing the checked graph or IR, and an isolated local Int
vector/stack host.

### Checked integer division and remainder

`Int` division `/` truncates toward zero; `%` returns the remainder with
the sign of its dividend. They have the same precedence as multiplication.
For example, `(0-7)/2` is `-3` and `(0-7)%2` is `-1`. A zero divisor
produces a runtime error, as does `Int::MIN / -1` or `Int::MIN % -1`
(where `Int::MIN` denotes the minimum signed 64-bit value, not source
syntax). Lazy conditional branches keep their existing behavior. The
ordinary source frontend, checked package and Rust AOT `bina build`
implement these operations; experimental strict Bina policy/record and raw
ARM64 emission paths do not yet support them and reject them. The graph
vocabulary adds operator atoms only when used; existing compiled operator
tags 0–13 retain their meanings, with division and remainder appended as
14 and 15. Older binaries will not understand packages using the new tags.

### Prefix negation

`-x` accepts an `Int`, `!x` accepts a `Bool`. Both bind more tightly
than binary arithmetic or comparison. For example `-x*2` is `(-x)*2`,
`!(x==0)` negates the comparison, and `!!ready` preserves `ready`.
The ordinary checked frontend lowers expression negation to `0-x` and
logical negation to `x==false`, without duplicate operand evaluation or
new IR opcodes. Negation of the minimum signed 64-bit integer fails with
checked arithmetic overflow; a textual signed literal of that minimum is
still valid and retains its historical graph and checked package encoding.
`!=` remains the distinct inequality operator. Existing lazy `&&`/`||`
behavior is unchanged. The experimental strict bootstrap frontend does not
implement the new prefix grammar; it rejects the new source forms rather
than falling back. Lowered old IR remains unchanged, so ordinary checked
package execution and Rust AOT use their existing binary Sub/Eq semantics.

### Integer bit patterns

`&`, `|`, `^`, `~`, `<<` and `>>` work on signed 64-bit Int bit
patterns, not Bool. Complement `~x` lowers to `x ^ -1`. Left shifts
discard high bits; right shifts are arithmetic (sign-extending). A shift
count outside 0–63 fails at runtime, even for zero input. Bitwise operations
are not mathematical checked arithmetic; e.g. `1 << 63` is i64 MIN and
`-2 >> 1` is -1. Use parentheses when comparing masked bits:
`(flags & mask) == mask`. Existing logical `&&` and `||` remain lazy.
The ordinary interpreter, checked packages and Rust AOT implement these
semantics. Binary operation tags 16–20 append AND, OR, XOR, left shift,
right shift, without renumbering 0–15. The experimental strict
Bina lexer/type policy/record writer and raw ARM64 emitter do not implement
these new operations and reject them. No unsigned integer type is implied.
