# Functions — development preview

```rust
fn main() -> Int {
    let base: Int = 40;
    add(base, 2)
}
fn add(a: Int, b: Int) -> Int {
    a + b
}
```

Function definitions, typed parameters, explicit ordered argument lists, calls, return type, and body are graph structures. References use node identity; each call evaluates arguments in caller context and executes the function body in a separate lexical environment. Forward references are accepted. The current type set is Int and Bool. Main has no parameters. All declared source functions are checked, including unused ones. Recursion and mutual recursion are supported with a fixed maximum of 32 nested calls and 4096 calls per execution, shared by both backends. Functions are not yet first-class and cannot capture external variables.

From the development checkout, run:
```sh
cargo run --locked -p binary-grammar-exp --bin bina -- check examples/binary-programming/functions.bina
cargo run --locked -p binary-grammar-exp --bin bina -- run examples/binary-programming/functions.bina
```

The compiler module is a pure shared API: source_to_graph, parse_graph, check_world, check_source, Program::ty/run/emit_rust. Surface parsing, graph validation/lowering, and typed IR are separate modules. CLI owns file access, persistence and native compiler invocation. API and syntax are experimental, not stable ABI.

Verification: compiler integration tests 14/14, bootstrap tests 6/6; workspace 40/40, including ordered arguments, independent call frames, persistence without source, native result 42, malformed graph lists, conflicting call targets, bad arity/types, invalid unused functions, bounded recursion and caller scope isolation. No performance claim: lowering checks each function body once into a shared function table; a graph budget remains. Next: read-only graph inventory and dependencies, then closures and richer types. The recursion guards are not a complete resource or security sandbox.
