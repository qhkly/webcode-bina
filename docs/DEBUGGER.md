# Interpreter debugger (first stage)

Bina exposes a synchronous observation hook on the checked Program. The
ordinary interpreter and debugger share the evaluator, lexical binding
rules, checked arithmetic, short-circuit control flow and call budget.
During a debug stop the actual evaluation stack remains suspended;
no replay or speculative evaluation is used. The graph is not modified.

## CLI

    bina debug-session program.bnet

The first response is a stop before evaluating the root expression.
A client sends one ASCII-whitespace-separated command per line, with
a maximum of 256 bytes including the newline. Responses are flushed.

    STOP <sequence> <entry|step|breakpoint> <frame-count> <function-id|-> <expression-kind> <calls-remaining>

Function IDs and binding IDs belong to the loaded checked graph snapshot.
The root frame is represented by "-", since the checked entry body
is not evaluated as a normal function call. The sequence is a per-run
event number, not a persistent graph location.

Commands at a stop:

* functions OFFSET: list up to 32 callable function IDs.
* break ID / clear ID: set or clear a function-entry breakpoint.
* stack: list frames from root to current, each index:function-id:binding-count.
* vars FRAME OFFSET: list up to 32 actual lexical bindings as node-id=value.
* step: stop at the next expression boundary.
* next: stop at the next expression boundary at the same or shallower
  call depth, or an explicitly set breakpoint.
* out: stop when execution reaches a shallower call depth, or an explicitly
  set breakpoint.
* continue: run to a function-entry breakpoint or termination.
* quit: abort the suspended execution without saving anything.

Inspection replies begin OK; invalid inspection commands return ERR
and leave the session paused. Resume commands return the next STOP or
END value VALUE. END aborted indicates quit or EOF while paused; runtime
errors produce END error and a nonzero process exit. No unsaved graph edits
are made. The ordinary interpreter call/depth budgets remain in force,
and debug observation is capped at 100000 expression events. Up to 128
function breakpoints are accepted.

## Boundaries and next steps

This is source/checked-interpreter debugging, not native BPK machine-code
debugging. Steps are expression boundaries, not source lines or individual
graph statement IDs. Function-entry breakpoints are implemented; arbitrary
expression breakpoints, async interrupt while running, reverse execution,
conditional breakpoints, native debug symbols, profiling and DAP adapters
are not yet implemented. A client may terminate a stuck debug child.
The graph snapshot is loaded once and is not automatically reloaded.
Do not execute untrusted native artifacts through an interpreter debug path.
Next: reuse the protocol in AS99's authorized project session manager,
then add graph-location mapping and bounded runtime state inspection.

## Verified acceptance

Real CLI session on a persisted BNET: entry stop, function breakpoint,
caller/callee variables, lexical initialization, step and step-out,
step-over depth, final value equal to ordinary run, invalid commands,
quit and EOF abort; original BNET bytes unchanged.

## Graph locations and runtime diagnostics (v2)

Use `bina debug-session-v2 program.bnet` for a versioned extended
wire protocol. The old debug-session STOP/END format remains compatible.
The v2 STOP appends an expression node ID (or "-" for unlocated IR):

    STOP <sequence> <reason> <depth> <function|-> <kind> <calls-remaining> <node|->

Both modes support nodes OFFSET (up to 32 node-id:kind entries),
location, break-node ID and clear-node ID. Function and node breakpoints
share the 128 breakpoint limit. IDs identify actual checked source
expression nodes, not event positions. Source locations are carried
through checked lowering but are excluded from legacy IR serialization
and native emission. They do not introduce an extra interpreter step.
They are scoped to the loaded snapshot, not globally stable across edits.

When a located expression fails, v2 reports the innermost failure before
unwinding its enclosing calls:

    END error <node> <function|-> <depth> <message>

The process exits nonzero. Unlocated errors retain END error.
Debugger command/transport aborts are not reported as source faults.
Runtime exceptions terminate the debug run; postmortem resume, full
exception-frame snapshots, asynchronous interruption and native debug
symbols remain future work.

Acceptance: actual persisted BNET with nested integer overflow,
node discovery, node breakpoint, correct function/depth/node, exact
64-bit parameter value and same innermost error node, clear breakpoint,
unchanged graph; v1 session regression and full workspace tests
67/67 Rust plus 2/2 MCP passed on macOS.

## Resource observation (first stage)

`bina network-stats program.bnet` reads a single saved, checksummed
snapshot, limited to 64 MiB, and reports its SHA-256, exact file size,
physical graph node count and directed link count. It does not run or
modify the program. All statistics refer to the loaded bytes, not a
subsequent read of the path.

`bina profile-run program.bnet` adds opt-in counters to the same checked
interpreter used by normal execution. It reports:

- expressions: expression evaluations entered, excluding location wrappers;
- calls: function bodies entered, excluding the main entry body;
- max_call_depth: nested function calls, main at depth zero;
- peak_live_bindings: maximum number of lexical bindings in active frames
  at expression boundaries, excluding temporaries and pending arguments;
- elapsed_ns: instrumented interpreter wall-clock duration, excluding
  snapshot loading and compilation; not an uninstrumented benchmark;
- visited_nodes: distinct executed source expression node IDs;
- hot_node: up to 32 most frequently visited nodes, ordered by count then ID.

The profile uses no interactive debug snapshots and does not change normal
run behavior. It has a separate one-million-expression budget in addition
to existing call limits. Runtime failures retain partial counters and a
bounded error message, then exit nonzero. Compilation failures do not
produce a complete execution report. Both commands reject non-BNET inputs
and oversized or corrupt snapshots. They do not execute native packages.

These are logical graph and interpreter measurements, not actual heap
allocation bytes, CPU time, native stack usage, RSS, or a leak detector.
Physical memory profiling, allocation attribution, graph state diffs,
native instrumentation and desktop/MCP resource views remain future work.

Acceptance: exact SHA-256/bytes and graph counts, 13 expressions/1 call/
3 live bindings and result 22, recursive call and binding counts, skipped
short-circuit branch, failure counters, and unchanged source snapshot.

## Physical network snapshot comparison

    bina network-diff before.bnet after.bnet - - 0 32

Both inputs are independently read once (64 MiB limit per file), checksum
validated and identified by SHA-256. Incompatible kernel metadata is
rejected. The command does not execute a program or modify either file.
It compares the actual stored graph and symbol bindings, not source text,
derived facts or inferred semantic equivalence.

    BINA-NETWORK-DIFF 1
    before SHA256 BYTES NODES LINKS NEXT_ID SYMBOL_BINDINGS
    after SHA256 BYTES NODES LINKS NEXT_ID SYMBOL_BINDINGS
    counts ADDED_NODES REMOVED_NODES ADDED_LINKS REMOVED_LINKS ADDED_SYMBOLS REMOVED_SYMBOLS
    page OFFSET LIMIT TOTAL
    node added|removed NODE_ID
    link added|removed FROM_ID TO_ID
    symbol added|removed NODE_ID LABEL_SHA256

Records are ordered by category (node, link, symbol), then by each
category's actual comparison key (node ID, ordered pair, label and ID).
Only up to 32 records are emitted; counts cover the whole comparison.
Stored labels are represented by their UTF-8 byte SHA-256, rather than
unbounded or potentially control-character-containing text. A symbol
rebind is one removal and one addition. A link reversal is likewise
a removal and an addition. Snapshot byte differences and allocator
next_id differences can exist even if the change counts are zero.

For subsequent pages, supply both exact digests returned on the first
page, with an offset and limit in 1..32 for the limit. Any digest mismatch
rejects the comparison. A nonzero offset without both digests is refused.
Same-numbered nodes in unrelated networks are not necessarily the same
semantic object. Use these ID-based changes on known related snapshots;
the engine does not yet attest lineage or compute semantic diffs.

Acceptance: actual storage snapshots with one node, edge, and label
removed and added, equal counts but changed identities; 3 exact pages,
same-file zero diff, end page, stale digest and invalid pagination
rejection; both files remain byte-identical.

## Operating-system process resource profile

    bina profile-system program.bnet

An opt-in extension of profile-run, preserving the original profile-run
wire format. On macOS and Linux this command samples getrusage(RUSAGE_SELF)
immediately before and after the instrumented interpreter evaluation.
The CPU counters are deltas in microseconds, excluding snapshot loading
and compilation, but including instrumentation and sampling overhead.
The peak resident memory counters are process-wide lifetime high-water
marks in bytes (macOS bytes, Linux KiB converted to bytes). They include
the process runtime, snapshot loading and compilation; they are neither
current RSS nor a separate interval peak or heap allocation count.
A zero CPU delta can be legitimate for short evaluations.

After the hot_node records and before the result/error and status lines,
the extended report adds:

    BINA-PROCESS-USAGE 1
    platform macos|linux
    cpu_user_us N
    cpu_system_us N
    peak_rss_before_bytes N
    peak_rss_after_bytes N

The checked interpreter result and failure semantics remain the same.
Unsupported operating systems fail before running the program; no
estimated or synthetic counters are substituted. No shell commands,
sampling subprocesses, native package execution or program edits occur.
This does not measure child processes, allocator-level attribution,
memory leaks, exact instantaneous CPU percentage or uninstrumented
benchmark performance. Linux implementation is present but has not
yet been executed on Linux; Windows system profiling is not implemented.
The legacy logical profile remains available on other platforms.
Acceptance on macOS arm64: actual OS counters, monotonically increasing
RSS high-water marks, normal/overflow reports, exact snapshot identity,
unchanged source bytes, and preserved legacy wire format.

For a declared app using typed host imports, the interactive pure-program
protocol remains unchanged and is not a hosted debugger. The normal app
invocation now provides [first-runtime-fault source locations and a real
call chain](SOURCE-DIAGNOSTICS.md#runtime-diagnostics-for-a-declared-local-app)
without pausing, replaying, or exposing lexical values.
