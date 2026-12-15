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
