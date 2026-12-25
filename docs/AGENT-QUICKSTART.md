# Bina: a quickstart for a programming agent with no prior context

**Current development profile (alpha.1).** This is executable guidance, not a
future language specification. Use the [machine-readable core profile](agent-profile.json)
for the restricted teaching grammar, operator precedence, host interfaces and
positive/negative compiler examples. The compiler is the authority. Do not
invent syntax from Rust, Python, JavaScript or SQL.

## 1. Build and check

From a trusted Bina checkout with a current stable Rust toolchain:

```sh
cargo build --locked -p binary-grammar-exp --bin bina --example order_persistence --example order_relationships --example native_mall
target/debug/bina check examples/binary-programming/functions.bina
target/debug/bina run examples/binary-programming/functions.bina
```

Expected: `OK: Int`, then `42`. On Windows the binaries end in `.exe`.
An agent with prebuilt local executables needs no Rust toolchain for these
checks. The CLI accepts a source file, checked graph or store. Do not
compile/run untrusted source or graphs: this is not a secure sandbox.

## 2. Write a closed program

Save the following as a fresh `hello.bina`:

```bina
fn main()->Int {
    let base:Int=40;
    add(base,2)
}

fn add(a:Int,b:Int)->Int { a+b }
```

Every complete closed program needs exactly one zero-argument `main` with
a declared result type. The last expression is the result; no `return`
keyword or assignment statement is needed. Bindings are typed and immutable.
Use `Int` (signed 64-bit with checked arithmetic) or `Bool` for this profile.
Functions take typed arguments and can refer to other declared functions.
Conditions and branches have types, not truthy/falsy conversions.

```bina
fn main()->Int {
    let price:Int=6;
    let quantity:Int=7;
    if quantity>0 { price*quantity } else { 0 }
}
```

Arithmetic uses `+`, `-`, `*`; comparisons use `==`, `!=`, `<`, `<=`,
`>`, `>=`; Boolean conjunction/disjunction are `&&` and `||`. Use
parentheses when helpful. This checked teaching profile does not teach
division, modulo, collections as mutable variables, closures or class
declaration syntax. This older teaching profile is deliberately narrow;
for the current ordinary checked frontend, including arithmetic, bit flags,
local collections, iteration and explicit standard streams, start with the
[beginner algorithm templates](../examples/algorithms/README.md).

A local-state loop is a single expression: a typed initializer, a Boolean
condition, and a next-state expression. It returns the final state;
it does not mutate a variable outside the loop.

```bina
fn main()->Int {
    while n:Int=0;n<7 { n+1 }
}
```

Run `bina check hello.bina` then `bina run hello.bina`. Type mismatches
fail the check; overflow can fail at runtime. A nonzero exit and a
diagnostic on stderr are a failure, not a successful return value.
For IDE-friendly source locations, use [`bina check-json`](SOURCE-DIAGNOSTICS.md); the original check command is unchanged.
If the check says `OK local: …; N unresolved imports`, it only proves
local typing. Linking/host execution has not been accepted.

## 3. Know what graph persistence means

The same compiler can store a checked program graph and run it after
removing the original source. Use fresh output paths:

```sh
target/debug/bina store hello.bina hello-store
target/debug/bina run hello-store
```

Application objects are different from source-program storage. The hosted
reference runtime represents class, field, instance and value relationships
in one graph; the host declares the graph and explicitly grants bounded
read/write access. The example below is actual Bina business logic, not
JavaScript ORM pseudocode. A `Ref` is an opaque identity, not an address
or an arbitrary integer; quoted Bytes names are limited to 28 UTF-8 bytes
without escapes in this hosted preview.

```bina
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn main()->Ref {
    let order:Ref=refs.named("first");
    let customer:Ref=refs.get(order,"customer");
    refs.get(customer,"tier")
}
```

This snippet needs a compatible host which grants both Order and Customer
fields. Plain `bina run` cannot execute it. The host supplies explicit
scope/budgets, not a database schema copied into an ORM. A reference to a
customer alone cannot authorize reading that customer's fields.

Use `refs.find("tier",vip)` only for exactly one matching authorized
customer; use `refs.count(field, value)` and `refs.select(field,value,i)`
for bounded plural queries. `refs.set(order,"status",paid)` stages an update
under a writable grant; the whole invocation commits on success, and on
failure no staged write is published. Do not assume all graph data is
visible, that names are unique, or that ordinal order is a business sort.
See [reference contracts](REFERENCES.md) for detailed host APIs.

### Actual workflows (local simulations, no real payments)

`order_persistence` shows create/count/settle across process restarts,
using source in `examples/order-system/reference-order-*.bina`.
`order_relationships` uses `reference-vip-settle.bina` to select one
authorized VIP customer and update only that customer's orders, while
customers remain read-only and unrelated orders are untouched:

```sh
target/debug/examples/order_persistence demo-orders init
target/debug/examples/order_persistence demo-orders create
target/debug/examples/order_persistence demo-orders create
target/debug/examples/order_persistence demo-orders status
target/debug/examples/order_persistence demo-orders settle
target/debug/examples/order_persistence demo-orders status

target/debug/examples/order_relationships demo-related init
target/debug/examples/order_relationships demo-related pending
target/debug/examples/order_relationships demo-related settle-vip
target/debug/examples/order_relationships demo-related pending
target/debug/examples/order_relationships demo-related settle-vip
target/debug/examples/order_relationships demo-related pending
```

Each command is a separate process using the same directory. The first
workflow counts 2 pending, settles 2, then counts 0. The second counts
4 pending, processes 2 and leaves 2; repeating it leaves 2 and does not
create another commit. The tests additionally verify actual identities,
read-only/hidden targets, duplicate grants, late failure rollback and
restart. The fictional mall example additionally reserves one stock-unit identity and
constructs one order atomically; see [the versioned local CLI contract](NATIVE-MALL.md).
The current host is local, bounded and trusted, with no general
query optimizer, index or production concurrency claim.

## 4. Learn by checking, not by reading this file twice

The repository contains [public practice tasks](../examples/agent-tasks/tasks.json)
with inputs and expected outputs. Write a separate `<task-id>.bina` containing
only the requested typed `solve` function and optional helpers. The harness
adds an independent `main` for each test case. No app, network or hidden
history is required. Read the diagnostics and fix the candidate until all
checks pass. A fresh `--report /absolute/path/to/report.json` records each
compiler invocation’s status, output, diagnostic and elapsed milliseconds.
These process times are not a language performance comparison.

```sh
node tools/agent-check.mjs
node --test tools/tests/agent-check.test.mjs
node tools/agent-check.mjs --candidate /absolute/path/to/your-solutions
```

The first command runs reference answers; the second evaluates trusted
candidate files. It checks actual compiler outcomes (including deliberate
failures), runs 15 input/output cases and exercises all three local hosted demos
as independent processes. It reports a count of checks, not an AI ability
score. These inputs are public, so do not use them alone to judge model
generalization.

### Cold-start experiment

To evaluate a genuinely new programming agent, prepare a separate local
directory without repository history or reference solutions:

```sh
node tools/agent-check.mjs --bundle /absolute/path/to/new-bina-bundle
```

The bundle contains this guide, machine-readable profile, task manifest,
runner and license; no solution files. Links to detailed repository
documentation are optional, not needed to solve these three tasks. Give the agent those materials, ask
it to write the three `solve` files, and then run from that bundle:

```sh
node tools/agent-check.mjs --bina /absolute/path/to/bina --examples /absolute/path/to/examples --candidate /absolute/path/to/solutions
```

The executable paths should point to the exact Bina revision being tested.
Record revision, model/version (or human/isolated workflow), instructions
and materials actually provided, time, number of attempts, check/run
results, and token count using an explicitly identified tokenizer if
available. Do not claim independent model performance unless such a model
was genuinely evaluated. The scripts are a reproducibility harness, not
a sandbox or a public scoring service.

## 5. Compare fairly

A comparable SQL/ORM implementation must use the same orders, permissions,
typed constraints, transaction rollback, retry behavior, durability and
acceptance checks. Include schema/mapper/model/host code, documentation,
setup, generated code, test and repair effort, not just a short query.
For model comparisons keep tasks and supplied context fixed, count tokens
with named tokenizer(s), retain diagnostic/retry history and report model
version, time and observed results. For runtime comparison pin hardware,
workload, cold/warm state and transaction safety. This preview does not
measure a SQL baseline or assert faster runtime, smaller code, or fewer
tokens. Do not confuse the local mock workflow with production payment.
The language's promise is a hypothesis for repeatable engineering tests.

## 6. License and discoverability

The current license is [MITNC-1.0 (MIT + NO CLAUDE)](../LICENSE), not
standard MIT. The guide, sample data, tasks, outputs and derived datasets
are subject to its notice and exclusion terms. The repository is
source-available; do not supply the bundle to excluded systems or claim
it is under an unrestricted open-source license. Public hosting, clear
machine-readable docs and reproducible original examples may help
permitted users and agents discover the language; no index, crawler or
training inclusion is promised. This package does not submit any source
or dataset to an external service.

For measured local independent coding results and their limitations, see [agent evaluation](AGENT-EVALUATION.md).
