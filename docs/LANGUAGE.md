# Bina alpha.1 language reference

A source file ends in .bina. Legacy .bpl is accepted in this preview.
A program has exactly one zero-argument entry: `fn main() -> Int { expression }` or `fn main() -> Bool { expression }`.

Expressions: signed decimal i64 literals, true/false, parentheses, +, -, *, ==, `if condition { expression } else { expression }`, and `let identifier: Int = expression; expression` (Bool is also supported). Multiplication binds more tightly than addition/subtraction, then equality. Operators are left-associative. Arithmetic requires Int; equality requires equal operand types. Conditional conditions are Bool and branches must have equal types. Let initializers must match their annotation. References bind lexically by graph node identity and cannot escape their scope. Values are immutable. Arithmetic overflow fails at runtime. The selected branch alone executes.

`bina check` validates the supported graph and inferred result type. `bina run` interprets it. `bina graph` emits WML from source. `bina store` installs a checked graph into a new directory. `bina build` emits a host native executable using rustc. The CLI refuses an existing output file. Graph export is an interchange view; facts are encoded using existing nodes and unlabeled directed links. Scope is not an access-control or isolation boundary.

Not supported: general function definitions/calls, loops, closures, mutable variables, strings, classes, packages, effects, FFI, MCP or round-trip source edits. No stable syntax/ABI promise in alpha.1.
