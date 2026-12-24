# Explicit checked stdio integration

Exact source `a9515b41cfaa87024a0dd57caf0ea6c8b5e4be60` is the sole
increment atop accepted base `b2b32ab`: six changed files including
runtime/CLI, dedicated tests and examples. Adopted by fast-forward in
an independent candidate worktree. No syntax, IR or operator-tag changes.

## Reproduce

```sh
cargo build --locked --workspace
cargo test --locked --workspace
node --test tools/tests/*.test.mjs examples/mall-comparison/compare.test.mjs
d=$(mktemp -d)
target/debug/bina store-file examples/io/a-plus-b.bina "$d/add.bnet"
target/debug/bina package-compile-ir "$d/add.bnet" "$d/add.bpk"
printf '3 5\n' | target/debug/bina run-stdio "$d/add.bpk"
printf -- '-9 4\n' | target/debug/bina run-stdio "$d/add.bpk"
```

Actual outputs: `8\n` and `-5\n` only, no extra numeric return value.
The explicitly authorized input/output path takes checked packages, not
raw source. Actual arithmetic overflow (MAX + 1), integer-token overflow
(MAX+1 as input), and invalid decimal input each failed with zero stdout.
The old ordinary run of this source or checked package refused unresolved
imports; old run-io refused io.read_int and created no output.

After staging a write, the following checked package failed with
USER_ASSERT: abort and zero stdout:

```bina
import io.write(b:Bytes)->Int;fn main()->Int{let n:Int=io.write("hello");let x:Bool=assert(false,"abort");n}
```

Even an unused unknown import was rejected before execution, and a Ref
return was rejected as an escaping local container handle. The dedicated
stdio tests verify that preflight refusals consume zero input bytes,
wrong signatures are refused, raw/token mixing preserves order, and
bounded input/work and final publication failure are handled.

The old binary copy example compiled into a checked package copied
25,600 bytes (all 256 byte values repeated 100 times) exactly through the
new pipe, without extra text or a return-value suffix. The original
run-io still copied those bytes exactly to a new file, refused overwriting
and left the existing output unchanged. All fourteen previous collection
examples, including pure arithmetic, Array/Vec traversal and text guards,
retained byte-identical WML/BPK relative to the previous b2b32ab executable.

## Boundaries

The new explicit mode permits only matching standard local operations and
the exact authorized restricted stream operations. The new integer input
operation is not a grant in default run, old file IO, or other existing
stream profiles. Terminal stdin is not implicitly granted by this
noninteractive profile. No filesystem paths, socket, process, graph, or
unknown host authority is created. Input is bounded and stdout staged
until guest success. Input cannot be rewound; an operating-system
write/flush failure during publication may have emitted a prefix. This is
not rollback of the external stream or a wall-clock timeout guarantee.
Existing native/std/strict restrictions still apply. The acceptance here
is on Mac, not Windows/Linux native certification.

## Complete final regression

One full Mac run on exact source `a9515b4` completed with exit 0:
workspace build passed; 53 Rust suites, 288 passed, 0 failed, 3 existing
ignored (two standalone self-hosting research tests plus a crash-child
helper). Node 12/12 passed; stdio 5/5. The older wide AST, deep 98/99/100
boundary and 64-bit Expr layout guard also passed with existing limits.
