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
