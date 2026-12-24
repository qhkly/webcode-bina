# Explicitly authorized byte streams

The checked interpreter supports typed host imports:
    
    import io.read(n: Int) -> Bytes;
    import io.write(data: Bytes) -> Int;

Ordinary execution does not grant these imports. A trusted host must
provide the corresponding stream and exact signature; all imports are
checked before execution. Reads and writes return actual transfer sizes;
an empty read denotes EOF. The existing call/depth guards and explicit
transfer and call budgets apply. Guests cannot open paths or sockets.

Use a trusted self-hosted compiler distribution to build the example:

    bina package-compile-direct stage-3/cache stage-3/bina.lock app examples/io/copy.bina copy.bpk
    bina run-io copy.bpk input.bin new-output.bin

The file command accepts one explicit regular input file and a new output
path, with a shared 128 KiB transfer budget and 1024 host calls. Output is
staged in memory and published without overwriting only after successful
execution. The available copy size is less than half the transfer budget
when an additional EOF read reservation is required. This is not an
adversarial filesystem sandbox. A live stream can have external side
effects before an error; file staging is a separate publication policy.

The checked interpreter can also use already-open TCP streams supplied
by the host. Socket creation, timeouts and connection authorization remain
host responsibilities. Native machine code, package-wide effect linking,
debugger effects and general graph effects are not implemented by this
interface.

Regression tests: authorized_io_acceptance and host_effects. The former
also builds three actual compiler generations, compiles the copy example
with generation three, deletes the compiler cache and executes the file
command on 49,169 binary bytes. It rejects output overwrite and checks
that a failed over-budget invocation publishes no partial file.

For the ordinary checked interpreter, prefer the assertion-based example
`copy-checked.bina`. The strict self-hosted `copy.bina` fixture above is
retained unchanged because the strict frontend/writer does not yet
support the new assertion operation.

    bina store-file examples/io/copy-checked.bina copy.bnet
    bina package-compile-ir copy.bnet copy-checked.bpk
    bina run-io copy-checked.bpk input.bin new-output.bin

The checked example reports `USER_ASSERT: write made no progress`
instead of simulating failure with an invalid byte access. Explicit
stream permissions and the staged-output publication boundary are
unchanged. See [checked errors](../../docs/ERRORS.md).

## Explicit pipe/standard streams

The ordinary checked package can opt into standard input/output with
`run-stdio`. The short A+B example uses explicit IO imports and the
existing local integer text formatting:

```bina
import io.read_int()->Int;
import io.write(data:Bytes)->Int;

fn main()->Int {
    let a:Int=io.read_int();
    let b:Int=io.read_int();
    io.write(byte_push(int.format(a+b),10))
}
```

Run:

```sh
bina store-file examples/io/a-plus-b.bina add.bnet
bina package-compile-ir add.bnet add.bpk
printf '3 5\n' | bina run-stdio add.bpk
# 8
```

Only the program's explicitly written bytes go to stdout; the main
return value is not printed. Diagnostics are sent to stderr, and an
invalid integer, missing integer, arithmetic overflow, failed assertion
or exhausted resource budget exits nonzero with no normal stdout.

`io.read_int()` is an exact, stdio-only capability (not an implicit
import). It skips leading ASCII whitespace (0x09–0x0D and 0x20), then
reads one decimal token using the same checked i64 parser as
`int.parse`. It supports optional sign and leading zeros. The first
space after a token is consumed, but no subsequent byte is prefetched;
raw `io.read` can be mixed with it. EOF after a token completes that
token, while EOF before a token is an error. The token is bounded to
256 bytes, and every physical one-byte read including EOF is charged
to the existing call and transfer budgets; arbitrary short reads do not
lose input. There is no interactive prompt/read-ahead buffer.

Only `run-stdio` assembles this stream host and a fresh local
collections/text Arena. The exact existing import contracts are checked
before any input is consumed, even unused imports; Ref results cannot
escape. The shared byte budget is 128 KiB and the stream call limit is
1024, including underlying reads during read_int, with the existing
evaluator, local container and text budgets unchanged. This mode
does not grant file paths, sockets, graph authority, system commands,
or ambient IO. `run`, `run-io` and existing graph-stream profiles retain
their former support and do not gain read_int. Terminal stdin is not
granted in this initial noninteractive profile; use a pipe or redirect
when reading. Output-only programs may write to a terminal.

Stdout is staged up to the bounded stream budget and published only
after success. Input is not rewindable. A write/flush failure during
the final publication itself may have already emitted a prefix; the
CLI reports the failure without claiming rollback. Input/pipe waits
are ordinary stream behavior, not a guarantee of wall-clock timeout.

Run `cargo test --locked -p binary-grammar-exp --test stdio` for the
real pipe, binary bytes, short reads, raw/token mixing, preflight
permission and resource limits, staged failure and partial publication
checks.
