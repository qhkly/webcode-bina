# Bina: progressive self-hosting / 渐进自举

**Direction updated 2026-12-24:** preserve this document as evidence and a reference for optional compiler research. Rust is a supported long-term host. Do not treat the historical next steps or Stage 3 as mandatory milestones. Maintain tested components, compare behavior and pursue further migration only for concrete capability or measurable benefit. The authoritative graph and deterministic semantics remain requirements; Rust-free multi-generation rebuilding does not. See [compiler boundary decision](decision/compiler-boundary.md).

Historical status at the start of this experiment: Rust-hosted compiler, experimental. The graph is authoritative after import.

## Stage 0 — Rust host
Build a usable and precisely specified language first. The shared compiler API separates surface syntax -> WML graph -> checked IR -> execution or native backend. The CLI owns filesystem and rustc process access. The graph kernel and persistent storage may remain in Rust as trusted primitives.

## Stage 1 — sufficient language
Implement first-class functions, recursive calls with explicit bounded frames, closures, strings, collections, tagged data and pattern matching, modules, effects and typed capability interfaces. Freeze interpreter/AOT equivalence and deterministic errors; measure compile/runtime costs. Current development supports a derived function table and bounded recursive frames with matching interpreter/AOT call limits. Performance and full runtime resource isolation still require measurement and validation.

## Stage 2 — Bina-hosted components
Write small pure standard-library functions and then tokenizer/parser, validator and lowering passes in Bina. Keep versioned input/output contracts so each Rust implementation can be independently replaced. Compare Rust and Bina results against independent positive/negative fixtures. The compiler definitions must also be persistable and executable as graph fragments. No AI-generated code at runtime.

## Stage 3 — self-hosted compiler
A trusted previous compiler (stage 0) builds the Bina compiler (stage 1); that compiler builds itself (stage 2), and stage 2 builds itself again (stage 3). Compare equivalent checked IR, diagnostic semantics and, with controlled reproducible toolchains, artifacts. Test on fresh environments without access to private state. A self-interpreter alone does not prove self-hosting.

## Trust boundary
Retain a small audited host for storage, memory management, OS, FFI, resource budgets and backend interfaces as needed. Self-hosting need not eliminate Rust. Never equate language type checking with capability authorization or sandbox security. No automatic execution of untrusted graphs.


## First Bina-hosted compiler component

The four character predicates in examples/bootstrap/lexer_chars.bina are implemented in Bina and tested against the stage-0 Rust lexer, both directly and after compilation and package reload. An opt-in compiler API now runs those Bina predicates during real source-to-graph compilation. Tests compare full graphs, diagnostics and token limits against stage 0. Rust still assembles tokens and parses them; this is not a complete tokenizer or self-hosted compiler.

The stage-0 host also provides bounded byte transfers on explicitly supplied, already-opened streams. Tests cover real files and loopback TCP. The host module is not a language intrinsic, permission grant, or time limit.

Next gate: graph-backed byte arrays and UTF-8 strings; then token assembly, typed and bounded host effects, parser and checker. Compare complete results and errors with stage 0. Finally verify successive compiler generations and canonical outputs. HTTP and database libraries are not prerequisites.


## First language-level byte values

The current stage-0 compiler accepts bounded immutable Bytes values (up to
65536 bytes in the host API), hexadecimal literals via bytes(0x...), byte_len
and zero-based byte_at. The graph stores the literal as a symbol-bound
value node; the checked interpreter shares its immutable payload, and the
checked IR codec supports byte values. Source syntax has its own existing
64 KiB limit. This representation is a first-stage literal encoding, not
a general mutable graph array or a distinct UTF-8 String type.

Acceptance: byte values containing the UTF-8 bytes of Chinese text plus
NUL and 255 pass through exported functions and checked IR reload;
length, individual bytes, invalid indices, argument types and allocation
limit are checked. A persisted graph runs after its text source is removed;
a standalone AOT executable runs after the graph is removed. Both return
263. Native library ABI remains Int/Bool-only; no claim of native package
Bytes interoperability, language-level I/O effects, or completed lexer.
The byte-value and legacy suites passed 82 Rust tests and 2 MCP tests.

Next gate: validated UTF-8 and sequence construction/concatenation with
explicit bounds, then actual Bina token assembly, preserving deterministic
stage-0 diagnostics. Connect typed host stream effects after the value
and lifetime contracts are established.


## Bina scanner integrated into the compiler

The opt-in source_to_graph_with_bina_scanner and check_source_with_bina_scanner
APIs use the Bina-authored UTF-8 and token-span scanner with the existing
stage-0 parser and checker. The Rust host still drives iteration and validates
and slices the returned spans. The default compiler path is unchanged.
Three generations of the scanner's checked IR are byte-identical: stage 0
builds it, the reloaded scanner participates in rebuilding itself, and the
newly reloaded scanner repeats the rebuild. Tests compare full graphs, checked
IR, actual execution results and lexical, syntax and type errors across
both compiler paths, including the shipping example and byte literals.
This is a reproducible partial bootstrap, not a self-hosted compiler.
The scanner's bounded transitions are checked by the host; only trusted
scanner programs should be used. Next: move a small parser production into
Bina with a typed token interface, preserving diagnostic compatibility.


## Bina operator production integrated into expression parsing

The opt-in source_to_graph_with_bina_frontend/check_source_with_bina_frontend
APIs combine the Bina UTF-8 scanner with parser_ops.bina. Its operator_rule
returns 0 for a non-operator, or precedence * 16 + operation ID for the
eleven binary operators. The host checks the integer, decodes only fixed
graph operation IDs, and refuses a rule that would consume EOF. The
original Rust compiler remains the reference path. Parser recursion,
token consumption, graph construction, type checking and lowering are
still hosted in Rust; this is a partial bootstrap, not a complete parser.

Acceptance: all ASCII operator pairs, valid and invalid programs, canonical
graphs, checked IR and runtime results agree; the combined scanner and
operator production rebuild byte-identically across three generations.
An intentionally altered trusted operator program changes 2+3*4 from
14 to 20, demonstrating that the Bina rule controls actual parsing.
Invalid rule codes and non-integer results fail closed. The opt-in
programs must be trusted; this is not an arbitrary plugin sandbox.

Next: implement an entire expression production in Bina, beginning with
a bounded expression-only token stream and explicit AST representation.
Keep the reference parser until full graph and diagnostic parity holds.


## Bina-owned arithmetic expression production

`examples/bootstrap/parser_arithmetic.bina` parses an entire bounded
arithmetic token stream into a postfix AST (original token indexes).
The host adapter encodes each nonnegative integer literal as L and
preserves +, -, *, (, ). Bina selects the rightmost least-precedence
operator outside parentheses, recursively parses both operands, and
returns their postorder followed by the operator index. Thus grouping,
precedence, left associativity and syntax acceptance are computed in
Bina, not supplied by the host. Parentheses are not AST nodes.
An empty result indicates invalid or unsupported input; max 15 tokens
keeps recursion inside the existing interpreter limits.

The real regression runs the source interpreter and reloaded checked
IR. It tests explicit postfix indexes, precedence/associativity,
35 valid arithmetic expressions per engine (including overflow and
the token boundary), and malformed/oversized streams. The Rust adapter
reconstructs a fully parenthesized expression from the Bina AST and
compares the complete canonical graph and runtime result against the
reference frontend. This verifies a full small expression production,
not yet direct graph construction by Bina or the default parser.
Unary minus, arbitrary expression types, calls, bindings and longer
streams are outside this initial grammar; the old frontend is unchanged.

Next: use this validated AST directly for graph emission in an opt-in
compiler path, broaden grammar and token representation incrementally,
and retain reference compiler tests. Avoid pretending this subset
constitutes complete compiler self-hosting.

### Direct arithmetic AST emission

The opt-in compiler API source_to_graph_with_bina_arithmetic (and its
checked counterpart) uses the Bina scanner and Bina arithmetic
production. At eligible expression boundaries the host encodes a
complete window of at most 15 arithmetic tokens. For a nonempty Bina
postfix result, it validates length, unique in-range token indexes,
token kinds, stack arity and single root, and emits the graph directly.
It no longer reconstructs source text or calls the reference parser for
that accepted production. The trusted production determines AST shape;
an alternative result makes 2+3*4 evaluate to 20 instead of 14.

The default compiler is unchanged. Unsupported windows, an empty
production result and depth/budget boundaries use the reference parser
to retain syntax coverage and diagnostics. Malformed nonempty output
or a wrong return type fails closed. The adapter validates structural
integrity, not equivalence to the reference grammar; the Bina parser
must be trusted. This is not a fully Bina-owned frontend or a sandbox.

Tests compare the entire graph, checked package bytes, execution and
diagnostics against the reference compiler, with both source-compiled
and reloaded arithmetic programs; they also reject invalid AST indexes,
duplicate indexes, missing nodes and stack underflow.

### Bounded general expression production

The separate parser_expression.bina production extends the arithmetic
grammar to all eleven binary operators, Boolean literals, lexical
binding references, and signed integer literals. Its postfix AST uses
ordinary token indexes and indexes with bit 7 set for a minus followed
by a numeric literal. Bina decides whether minus is unary or binary,
and determines the complete expression tree and precedence. The host
validates both consumed indexes for signed literals, exact token
coverage and stack shape before graph output; it resolves binding IDs
and parses i64 values, including the minimum signed integer.

The opt-in source_to_graph_with_bina_expression and checked counterpart
preserve the existing arithmetic API and default compiler. Calls,
control flow and binding declarations still use the host grammar;
known variable references inside eligible expression windows are
handled by the new production. Unsupported windows, malformed syntax
and expressions exceeding 15 tokens retain the stage-zero fallback.
This is a trusted production, not a replacement for type checking or
a complete self-hosting parser.

Differential tests exercise every pair of the eleven binary operators,
signed limits, shadowed lexical bindings, short circuiting, invalid
types and syntax, using source-compiled and reloaded Bina parsers.
Direct postfix expectations and an intentionally changed Boolean tree
demonstrate that the Bina production is active. Invalid signed-literal
markers are rejected.


### Function call expression production

The Bina expression production now also parses unqualified user
function calls, including zero arguments, ordered argument lists,
trailing commas, nested calls and calls used as operator operands.
It distinguishes commas within nested parentheses from separators at
the current call depth. Its postfix format adds a start marker
(16 + callee index), argument separator (32 + comma index) and end
marker (64 + callee index); signed literals retain their previous
encoding. The host validates balanced call frames, argument stack
boundaries, marker kinds and complete non-parenthesis token coverage.
It emits argument lists and call nodes directly without reparsing the
accepted expression. Function lookup and type checking remain in the
host compiler.

The opt-in API and 15-token limit are unchanged. Qualified calls,
built-in intrinsics, control flow and declarations remain with stage
zero; unsupported or syntactically invalid windows retain the
reference fallback. The parser is trusted, not a security boundary.
Tests cover direct postfix expectations, full graph and checked-package
equality, execution and error diagnostics, for both source and
reloaded Bina programs. An alternate trusted production reverses the
arguments to f(10,3) and changes the result from 7 to -7, proving
argument ordering comes from Bina. Malformed call markers are rejected.

Independent acceptance, 2026-12-14: `git diff --check` and `cargo test --workspace --quiet` exited 0 (94 tests). Reference: Robert Nystrom, Crafting Interpreters, chapter 24, https://github.com/munificent/craftinginterpreters/blob/master/book/calls-and-functions.md (master, accessed 2026-12-14). The separate argument-list production and explicit arity bound motivate checking nested call boundaries and ordered arguments. Existing differential and malformed-marker tests exercise this mechanism; no upstream code imported or upstream benchmark reproduced. Bina retains its own trailing-comma semantics and 15-token budget. The alternate-production test demonstrates real graph emission, not full self-hosting. Next: migrate bounded if/else productions with direct graph/diagnostic comparison, retaining the reference fallback. No change to Node + directed Link storage or Memory security gates.


### Conditional expression production

The bounded expression parser now accepts a complete if/else expression
at an eligible expression boundary. Bina finds the condition and the
two brace-delimited branches, verifies the else keyword and closing
boundary, parses each subexpression and emits postfix condition, then,
else-marker, else-value and conditional-root indexes. The host consumes
the else token, checks token coverage and operand stack arity, and
directly emits the existing ifop graph with condition, then_role and
else_role edges. Runtime short circuiting and type checking remain
unchanged. The producer is trusted; structural validation does not
establish equivalence to the reference grammar.

The opt-in API retains its 15-token limit. Larger, compound or nested
conditional windows outside that subset and malformed syntax retain
stage-zero fallback. In particular, conditional operands embedded in
larger expressions may still be parsed by the host. This does not
implement let bindings or complete function declarations in Bina.
Tests compare canonical graphs, checked package bytes, runtime
behavior and diagnostics, including direct postfix checks and a
deliberately swapped branch production (7 becomes 3), for both source
and reloaded Bina parsers. Invalid postfix coverage and conditional
operand arity are rejected.

### Lexical binding expression production

Bina parses a leading typed let declaration and its body, including
chains of declarations. It validates the header (DV:Y=), finds the
top-level semicolon, parses the initializer and body, then emits
initializer, separator index, 48 + declaration index (scope start),
body and declaration index (scope end). The host validates token
coverage and scope stack boundaries, emits the binding only after
the initializer, pushes the binding for body references and removes
it at scope end. This preserves graph order, initializer visibility
and lexical shadowing. Name resolution and type checking remain
host responsibilities.

The opt-in path retains the 15-token budget and reference fallback
for unsupported windows. Tests compare direct postfix, canonical
graphs, checked packages, execution and diagnostics for source and
reloaded parsers. They cover shadowing, outer initializer references,
unbound names, type mismatches and malformed declarations. A trusted
alternate AST changes x-3 to 3-x (-1 to 1); malformed scope markers
are rejected. This is not complete parser self-hosting.


### Function signature production

The Bina parser now exports parse_signature, which parses ordinary
function headers and optional pub, including zero to eight typed
parameters, trailing commas and the return type. The token alphabet
distinguishes keywords, names, types, punctuation and the return
arrow. Its result lists the function name index, ordered parameter
name/type index pairs and return type index. The host validates index
coverage, token kinds and parameter/type pairing, then creates
parameter graph nodes in the reported order without running the
reference parameter grammar. Existing function identity, visibility,
duplicate-name checks and body handling remain in the host.

This optional production is discovered by export name, preserving
compatibility with older Bina expression parsers. Imports, headers
outside its 40-token/eight-parameter budget and unsupported syntax
use the reference path; the existing 15-token expression budget
is unchanged. The AST is trusted, not a security boundary. Tests
compare canonical graphs, checked package bytes, execution and
diagnostics with source and reloaded Bina parsers. A deliberately
reordered signature changes f(10,3) from 7 to -7, establishing actual
control of parameter ordering; invalid indexes and pairings fail.
This is incremental bootstrap, not full compiler self-hosting.


### Wider expression AST and signature budget

parse_expression_v2 emits explicit two-byte records (kind, token
index), with kinds 0 ordinary, 1 call start, 2 argument separator,
3 scope activation, 4 call end and 5 signed literal. Unlike the legacy
packed byte, the index no longer overlaps the marker bits. The compiler
detects the v2 export, checks record width, kind, range, coverage and
the existing operand/scope/call stack invariants, and retains support
for earlier parsers. The old parse_expression export preserves its
15-token contract via conversion of v2 records.

The v2 window increases to 31 tokens. Split scanning processes four
state transitions per recursive step; the state stores position,
parenthesis depth, best index, rank and operand expectation. The
existing VM call-depth and fuel safeguards remain unchanged. Explicit
call-budget exhaustion, unsupported syntax or larger windows still
use the reference parser. The signature production now accepts up
to 24 parameters and 104 tokens (previously eight and 40). These are
incremental bounded capacities, not removal of all limits.

Tests exercise direct 31-token postfix output, 24 typed parameters,
legacy compatibility, longer source graph/package/runtime parity,
bad record widths/kinds/indexes and a deliberately changed long AST
whose execution differs from the reference. The actual parser source
is recompiled twice through the mixed frontend with identical graph
and checked package bytes. This is not full self-hosting: fallback,
host graph construction, name resolution and type checking remain.
The VM resource limits were not increased.


### Observable frontend fallback gate

source_to_graph_with_bina_audit returns the graph and a
BootstrapFrontendReport, counting successful Bina signature and
expression productions, reference signature and expression invocations,
and individual fallback events with production, token position, token
and reason. Strict mode rejects the first reference invocation before
entering its parsing logic. check_source_with_bina_strict applies the
same gate before host graph validation/lowering. Ordinary compiler
APIs retain their existing behavior. Malformed nonempty ASTs remain
errors; no fallback disguises them. Reports are available on successful
audited compilation, and counts are production invocations, not
percentages of tokens or functions implemented.

Measured on the actual parser_expression.bina source at this revision
using the reloaded Bina program and Bina scanner, with the entire
canonical graph equal to stage zero:

- Bina signatures 22, reference signatures 0.
- Bina expressions 283, reference expression invocations 318.
- Fallback reasons: byte_at 55, byte_concat 13, byte_len 29,
  byte_push 13, bytes 64, raw 0x literal 10; expression token budget
  48; reference precedence recursion 74; if 2; let 10.
- Strict compilation rejects at token 10 (if), expression token budget.

The strict tests verify zero-reference compilation of several small
programs and reject an import, byte intrinsic and oversized expression
without silently using stage zero. Source and reloaded parsers are
tested. This gate covers the optional production boundaries; the host
still checks function identity, names/types and emits graphs. It is
not full compiler self-hosting. Next: implement Bina byte intrinsic
and byte literal productions, then remeasure and address long and
composed expression parsing.


### Byte literal and intrinsic productions

parse_expression_v3 extends the explicit AST records with kind 6 for
a byte literal; the Bina grammar recognizes B(H), U(expression) and
W(expression, expression). B denotes bytes, H denotes the raw hex
payload, U denotes byte_len and W denotes byte_at, byte_concat or
byte_push. The Bina parser chooses the structure, checks arity and
emits the corresponding AST records. The host checks record coverage,
literal shape and intrinsic operand arity, decodes hex, and emits
existing graph operations. Byte runtime semantics remain primitives.
The previous entry points remain available for older integrations.

Strict tests cover byte values, nested operations, typed bindings,
branches, calls and runtime errors without reference parsing.
Malformed syntax, invalid hexadecimal values and invalid types
preserve reference diagnostics. An alternate trusted AST reverses
byte_concat operands and changes the result from 0102 to 0201.
Malformed AST records are rejected.

Audit of the expanded parser_expression.bina with a reloaded parser:
24 Bina signatures, zero reference signatures, 241 Bina expression
productions and 135 reference expression invocations. Remaining
fallbacks: token budget 98, reference precedence recursion 7,
unsupported if 2 and let 28. The previous 184 byte-related
fallbacks are no longer present. The source changed, so these counts
measure invocation counts on the respective revisions, not a fixed
benchmark or a self-hosting completion percentage. First strict
failure remains the token budget at token 10. The next target is
long and composed expressions, with unchanged VM safety limits.


### Longer expression windows and delimiter scanning

parse_expression_v4 raises the bounded expression window from 31
to 63 tokens, retaining the explicit AST record format and byte
grammar. Earlier entry points retain their respective window limits.
A shared Bina delimiter state machine handles comma, first opening
brace, closing brace and let separator scans in four-step batches.
This reduces recursive scan depth without raising VM call-depth or
fuel limits. Host syntax-depth protection uses the actual encoded
window length rather than reserving the maximum for every expression.

Strict tests check the exact AST for a balanced 63-token expression
and zero-reference compilation of that expression, a long conditional
and a long let body. Canonical graphs, checked package bytes and
execution match stage zero for original and reloaded Bina parsers.
The v3 export still rejects the 63-token input; v4 rejects 64 tokens.
The limits are still bounded; deeply recursive or oversized inputs
can fall back in ordinary mode and are rejected in strict mode.

Audit on the expanded parser_expression.bina source: 28 Bina
signatures and zero reference signatures, 188 Bina expression
productions and 99 reference expression invocations. Remaining
fallbacks: expression token budget 52, unsupported let 45 and
unsupported if 2. The previous reference precedence recursion
category is absent. First strict failure remains token 10 (if),
expression token budget. The source changed between revisions, so
counts are not a fixed benchmark or a completion percentage.
Next: remove context-dependent token classification of embedded
let/if and redesign expression traversal for large composed bodies
with a bounded explicit parser state.


### Bootstrap foundation: bounded local state loops

Freeze the mixed frontend baseline at 1e6a518 (101 passing tests).
Rather than raising parser token limits again, add the smallest
control-flow primitive needed for scanning and explicit parser state.
The contextual while expression is:

    while state: Int = initial; condition { next_state }

The initializer is evaluated once in the enclosing scope. The typed
local state is visible in the Boolean condition and update expression;
each successful iteration replaces the state with a value of its
declared type. When the condition becomes false, the state is returned.
The state is not visible outside the loop. Int, Bool and Bytes work.
No general mutable globals, garbage collector or external store is
introduced. Existing uses of while as a function or binding name remain
valid.

The graph uses the while operation with binding, init, condition and
body edges in the same Node/Link model. Checked IR opcode 9 validates
types and binding scope on load. Interpreter and native output share
the existing fuel counter; each successful iteration consumes one unit.
The call-depth guard and fuel limit remain unchanged. Older programs
retain their original graph and compiled opcode layout; older readers
reject the new opcode rather than treating it as a previous operation.

examples/bootstrap/loop_scan.bina demonstrates actual byte scanning,
including stopping on a delimiter or at end of input. Tests cover
2,048 iterations without recursive call-stack growth, zero iterations,
scope shadowing, nested loops, byte state, package roundtrip, invalid
types and shared budget exhaustion. Standalone native builds and
budget failure are verified. The test also exposed and fixed an
existing Rust codegen cast-parenthesization defect in byte_len
comparisons.

The new syntax is currently parsed by the seed Rust compiler, not
the strict Bina frontend. This is a deliberate foundation change,
not additional self-hosting coverage. Next: use this primitive to
replace recursive scanning in the Bina parser and design an explicit
parser work stack with bounded state; then add minimal graph and IO
interfaces for the compiler pipeline. Preserve the strict audit.


### Loop-based parser scans

Following the fuel-bounded local state loop primitive, split_scan and
delimiter_scan in the actual Bina expression parser now use while
expressions carrying their existing Bytes state. Each iteration runs
four existing transition steps. These two scan drivers no longer
consume recursive call depth as input length increases; recursive
expression tree traversal and other parser limits remain unchanged.
The loop and scan use the existing shared execution fuel, without
relaxing safeguards. The seed compiler still parses while; strict
bootstrap support for the new grammar is a separate task.

The real parser passes existing exact AST, canonical graph, package
roundtrip, source/reloaded parser and strict long-window tests.
On the changed parser source the audit reports 28 Bina signatures,
zero reference signatures, 184 Bina expression productions and 97
reference expression invocations (52 token budget, 41 unsupported
let, 2 unsupported if, 2 unsupported while). These invocation counts
are not a fixed benchmark; no complete self-hosting is claimed.
Next: support while in the Bina parser and design explicit parser
stack traversal; measure depth and fuel on representative long inputs.


### Self-hosted local state loop production

parse_expression_v5 recognizes the typed local state while expression.
It shares the let binding header and initializer production, activates
the lexical binding after the initializer, emits the condition and step,
then closes the binding scope. The host directly emits whileop with
the existing graph roles; the condition and step remain subject to
the checked IR's type and execution fuel checks. The spelling while
remains usable as an ordinary function or variable name when not
followed by a binding header.

A loop body can contain a nested binding without consuming the
already-emitted loop condition. The scope stack retains its operand
base and verifies the expected arity on exit. A leading while
initializer is scanned past its own condition separator and closing
brace before locating the enclosing declaration separator.
The shared binding production keeps the parser source within the
unchanged 4096-token source limit; VM limits and 63-token expression
window are unchanged. More general composed expressions still require
a parser traversal redesign; this is not a generalized scope-stack
or complete self-hosting implementation.

Strict tests cover Int, Bool and Bytes loop state, zero iterations,
budget exhaustion, nested loops and declarations, shadowing, a loop
initializer, conditionals, ordinary while identifiers, graph and
checked package parity, changed AST behavior and malformed records.
Source and reloaded Bina parsers pass. Full workspace: 106 tests.
Current parser source audit: 30 Bina signatures, zero reference
signatures, 203 Bina expression productions and 108 reference
expression invocations (59 token budget, 47 let, 2 if, zero while).
The source differs from the previous revision; these invocation
counts are not a fixed benchmark. Strict first failure remains
token 10, expression token budget. Next: explicit parser stack and
composed expression grammar, without raising VM safeguards.

### Strict parsing of the stack parser source

The Bina scanner and parser_expression.bina now read the full
parser_stack.bina file using strict mode. Small helpers separate
operator ranking, stack access, reduction and iteration. Each body
fits the existing v5 window. byte_slice uses ordinary call records,
with three arguments checked before emitting the slice node.

The bootstrap_stack integration test compares the graph and compiled
package against the Rust reference, reloads that package and runs a
precedence example. It also rejects two- and four-argument slices.

The two parsers are distinct. The stack parser still accepts a subset
of expressions. Rust still coordinates parsing, validates records,
builds the graph and checks and compiles it. Long compound bodies
remain a separate goal. Test them directly without splitting the input
source or relaxing the existing v5 contract.

## Resumable expression grammar and strict checkout

Run `cargo test --offline --locked -p binary-grammar-exp --test bootstrap_stream --example mall_checkout -- --nocapture`.

The Bina scanner and `examples/bootstrap/parser_stream.bina` handle whole function bodies. The experimental v6 export accepts encoded tokens and the previous continuation, starting with an empty byte sequence. Bina chooses precedence, calls, grouping, nested declaration scopes, conditions, loops and byte operations. Each round advances about 24 tokens, finishing the current token group before yielding. The old v5 contract stays at 63 tokens. The source limit of 4,096 tokens, maximum syntax depth of 100 and VM limits per call are unchanged. The host bounds the number of resumptions and requires forward progress.

The continuation starts with mode (0 operand or 1 operator), frame count and a big-endian 16-bit position. A five-byte frame holds the production or precedence, its origin and a second position for a deferred comma. Modes 40, 67, 85 and 87 represent grouping, calls and unary and binary byte operations. Tags 68/74 and 100/106/107 track declaration and loop phases. Tags 73/105/101 track conditional phases. Tag 119 stores the second byte argument. Three-byte output records carry the existing AST kind and a 16-bit position. A reply beginning with 2 holds completed records. Empty replies decline the production. Strict mode rejects declines.

On the same inputs the old mixed parser invoked Rust expression parsing 2 times for order rules, 33 for HTTP, 38 for the graph evaluator and 108 for the original parser. The new strict path uses zero reference signature or expression invocations for all four, for the scanner and for the resumable parser itself. The tests also compare full graphs and compiled packages with the original compiler. Three successive scanner and parser rebuilds reload the previous pair of packages, produce byte-identical packages, then parse the storefront.

These tests cover grammar only. Rust still seeds the first pair, drives the scanner and continuation, prepares token codes, resolves names, emits and validates graphs, produces checked packages and provides the runtime. The normal CLI retains its previous default compiler. The checkout example opts in on a fresh import. Full independent self-compilation remains open.


### Bina-owned name lookup and call targets

The resumable parser exports resolve_binding(name, table). Names are
serialized in lexical order as raw name bytes followed by a big-endian
u16 length; the Bina loop searches backwards and returns the starting
offset of the newest exact match or -1. Rust only maps validated offsets
to existing node identities. Duplicate parameters and function
declarations, lexical references, missing main and global call
resolution use the same Bina lookup. Call edges are patched to the
selected global identity after declarations have been collected, so
forward calls work without a reference name search.

source_to_graph_with_bina_names_strict requires the resolver export,
rejects reference grammar productions and checks the independent
reference binding/function counters. The previous grammar-only gate
retains compatibility with old parsers. Shadowing, scope exit, duplicate
names, forward references, malformed offsets and missing names are
tested, including source and restored compiled parser packages.
Deliberately changing Bina's selected lexical and global targets changes
real compiled behavior; no reference lookup silently corrects the
selection. The scanner, parser, order and HTTP source graphs match the
seed compiler without reference name lookup.

Rust still prepares token codes, maintains the active binding/declaration
tables, validates AST records and emits graph structures, performs
semantic type checks, lowering and package generation. This is not an
independent self-hosting compiler. The raw byte table format is a bounded
internal transport, not a second persistent graph model.


### Bina-owned semantic type predicates

The optional strict source path now takes a trusted Bina type policy
(type_rules.bina) in addition to the scanner and parser/resolver.
check_source_with_bina_types_strict requires all three components.
Types use stable transport bytes 0 Int, 1 Bool, 2 Bytes. type_rule
selects rules 0 through 19 for signature equality, branches, loops,
byte operations, arithmetic, comparisons, logic and arity. The host
passes actual and expected type sequences and lazily selects its old
predicate only when no policy was supplied. The strict path never
selects that predicate and returns the number of Bina checks.
Unknown rules or unknown type bytes are rejected.

The reference graph traversal still resolves operation/declared type
identities, constructs checked IR and obtains child result types from
Expr::ty. The Bina predicates are not a complete Bina inference,
lowering or code-generation implementation. The policy is trusted
compiler code, not an untrusted user extension or security boundary.
Runtime checks and package validation retain their existing safeguards.

Tests exhaust all 126 binary operator/type combinations, compare
malformed and valid source against the seed compiler, check scanner,
parser, order, HTTP, graph emitter and graph evaluator source, reload
the policy package and intentionally change its rule to reject valid
addition. Three generations rebuild scanner, parser and type policy
packages through the strict path and compare package bytes, then
execute the order and HTTP examples. This is a stronger mixed-compiler
bootstrap checkpoint, not independent compiler self-hosting.


### Bina-owned expression result types

The strict type policy also exports result_type(rule, actual, expected).
Rules 1 through 18 compute the result of validated operators and
control expressions; rules 20 through 25 cover literals, references,
let bodies and calls. The result is a type byte (0 Int, 1 Bool, 2
Bytes); other results are rejected. Each lowered expression carries
its inferred type separately from the host IR, and parents consume
that type directly. The strict path requires the result_type export
and never calls Expr::ty to infer a child's result. The grammar
report includes bina_result_types; the legacy reference compiler is
unchanged in behavior. Type policy code is trusted, not a user-provided
sandbox.

The strict policy now supplies both semantic predicates and expression
result types. Rust still decodes graph identities and annotations,
manages lexical bindings, traverses graphs, constructs the executable
IR and implements runtime/compiled-package structural validation and
code generation. Expr::ty remains in these latter host components.

Tests compare every binary rule's result and legality, other result
rules and invalid codes, all previous real source/diagnostic/package
comparisons, and three generations of the mixed frontend and policy.
A deliberately altered addition result (Bool instead of Int) causes
the parent let initializer check to reject the program. A missing
export and malformed result are rejected. This does not yet establish
independent Bina compiler self-hosting.


### Bina-owned canonical compiler identities

compile_package_with_bina_ids uses the trusted canonical_ids.bina
policy instead of reference identity allocation and lookup in actual
checked package generation. The policy receives an eight-byte opaque
original ID, a bounded state (next 64-bit little-endian ID followed
by 16-byte old/new binding pairs), and an enter/lookup/leave event.
It returns the selected ID and updated state, or rejects the event.
The host checks response framing and nonzero identities, detects
global identity collisions, and preserves existing resource limits.
The Bina path has its own bounded byte-state/VM budget; exceeding it
is an error rather than a reference fallback.

Bina chooses canonical IDs for functions/imports/exports, call
targets, parameters and lexical declarations/references. Scope exit
does not recycle canonical identities. Full-width source IDs are
opaque bytes, avoiding signed integer truncation. The reference
package encoder retains its original numbering behavior; both paths
share the host structural traversal and BINAIR01 byte writer.

Tests cover nested scopes, missing/duplicate identities, invalid
state, 64-bit carry and overflow, real packages with imports and
exports, and package reload. A changed Bina allocator changes
actual artifact bytes while preserving execution. Three generations
rebuild the scanner, parser, type policy and identity policy, compare
packages with the reference and previous generation, and run the
order/HTTP examples from reloaded packages. Host graph construction,
structural traversal, type annotations, IR layout/serialization and
native code generation remain; this is not complete self-hosting.


### Bina-owned checked package record encoding

compile_package_with_bina_writer composes the Bina canonical identity
policy with package_writer.bina. The host supplies semantic records
and raw values (big-endian integer/identity transport, names, type
sequences, and operation rule IDs), not pre-encoded BINAIR01 bytes.
Bina selects instruction tags, byte order, count and length fields,
name/signature framing, and the package header. The host concatenates
the returned records and independently decodes the completed package
to reject malformed output. A missing or rejected writer is an error,
never a fallback to the reference writer. The writer is trusted
compiler code, not a security boundary for untrusted policy code.

Tests cover all record kinds, signed 64-bit boundaries, empty and
maximum-size byte payloads, malformed names/types/IDs/arities, real
packages with imports, exports and nested control flow, and package
reload. A modified Bina literal rule changes the compiled program's
result from 42 to 43. Three mixed rebuild generations now include
scanner, parser/resolver, type policy, canonical ID policy and
package writer; each package matches the independent reference
encoder and its previous generation.

The host still selects semantic records, traverses and constructs
the typed IR, orders function sections, concatenates chunks, validates
packages, and generates native code. Transport framing and result
type annotations are still host-supported. Independent compilation
of the compiler itself without host graph/lowering rules remains
the self-hosting acceptance gate.


### Bina-owned expression emission traversal

The checked package writer now requires package_walk(pending, children).
The host supplies the current expression record and the immediate
ordered child handles (opaque 32-bit transport indices), without
recursively selecting the emission order. Bina advances the pending
work stack. The host checks the exact pending count, one visit per
handle, depth, argument and expression budgets, and rejects missing,
duplicate or malformed visits. The structural reader independently
validates the finished package. A changed Bina walk that swaps binary
children changes the real result of 40-2 to -38; malformed walks fail.

This removes the recursive Rust emission traversal on this optional
path, not all host traversal: graph lowering, canonicalization,
semantic node extraction and function-section ordering still run in
Rust. Bina still needs an independent path from source/AST through
typed IR to the complete artifact to meet the self-hosting gate.


### Direct source-to-checked-package compiler

compile_body.bina is a first bounded vertical compiler, linked against
the existing Bina scanner, resumable parser, result-type policy and
package-record writer. compile_source accepts a complete source
program with one parameterless main returning Int or Bool.
compile_body accepts just its expression and an expected type.
The Bina scanner driver owns token selection, decimal magnitude
conversion (including signed i64 boundaries) and token payloads.
The Bina compiler lowers the parser's postfix records using its own
typed expression stack, emits prefix checked IR and the BINAIR01
header, and rejects unsupported or ill-typed expressions. The input
program never passes through Rust's source graph builder, Lower,
canonicalization or package writer on this path. Rust builds and
links the initial compiler components; the runtime executes them.

The current subset includes signed integer and Boolean literals,
all eleven scalar binary operators, grouping and nested conditionals.
The driver is bounded to 512 source bytes and 64 tokens, with existing
VM limits unchanged. There are no references, declarations, state
loops, byte-valued expressions, parameters, additional functions or
imports in the input subset. The token table and typed stack are
temporary compiler transport, not a replacement persistent graph
model. This direct artifact path has not yet replaced the general
source-to-graph compiler and does not compile itself.

Tests compare complete direct packages byte-for-byte with the seed,
execute them after loading, reject malformed or out-of-subset input,
and repeat using the reloaded linked compiler package. A native
linked executable generates the expected checked package for a fixed
sample source after its source graphs, lock and package cache are
removed. This demonstrates native execution of the bounded compiler,
not an independent general-purpose compiler or language-level file
IO. The next milestones are lexical bindings, state loops, bytes,
complete function/module declarations, graph construction and actual
same-source compiler generations using this direct path.


### Direct compiler lexical bindings and state loops

The direct compiler is split into a scanner/parser driver
(compile_body.bina) and a linked typed lowering module
(compile_lower.bina), each within the unchanged seed source budget.
The scanner records identifier source spans. Lowering resolves exact
name bytes against the active lexical frames, assigns canonical
binding identities after compiling the initializer, and emits actual
reference, let and while records. The frame also records its operand
stack boundary; scope exit checks the correct number of results.
Loop conditions and updates are checked by the Bina type policy.
Neither name resolution nor these lowering decisions invoke Rust's
reference compiler. The scope table is temporary compiler state,
not a new persistent data model.

The supported input subset is now a single parameterless main with
Int/Bool literals, binary operators, conditionals, typed lexical
bindings, references and state loops. Reserved keyword names,
Bytes values, general functions and imports remain outside this
direct subset. The 512-byte source and 64-token bounds remain;
VM budgets are unchanged. Tests compare actual packages, including
nested initializer scopes, shadowing, nested loops, zero iterations,
invalid references and type errors, against the independent seed.
The standalone linked compiler's fixed source sample now contains
both a binding and a loop and is compiled after deleting its source
graphs and cache. This is not yet an independent general compiler
or three generations of compiler self-compilation.


### Direct compilation of Bytes

The direct Bina compiler now accepts Bytes as a main return type,
lexical binding type and loop state type. It decodes lowercase hex
byte literals itself from exact source spans (including empty
literals), rejects malformed hex, and emits byte literal records
through the existing Bina package writer.

The scanner maps intrinsic names to the existing parser's unary,
binary and call productions, retaining distinct semantic tags in
the token table. Bina lowering uses the shared type policy and
package writer to emit byte_len, byte_at, byte_concat, byte_push
and byte_slice. A temporary operand-stack boundary marks a slice
call, enforcing three arguments, including nested calls; trailing
commas are rejected for the intrinsic, as in the seed grammar.
This is temporary compiler state, not another persistent data model.

Differential tests exercise empty/UTF-8/binary literals, all five
intrinsics, nested calls, Bytes comparison, lexical scope, loop
state, branches, invalid arity and types, invalid literals and
runtime failures. Direct Bina output matches the complete seed
package and execution result, for both original and reloaded
compiler. A standalone native compiler builds a fixed Bytes loop
sample after removal of all six source graphs and the package
store. The existing 512-byte/64-token source bounds and VM resource
guards are unchanged. Multi-function declarations, imports, general
calls, authorized file IO and independent compiler self-compilation
remain outstanding.


### Direct compilation of multi-function modules

The direct compiler now performs a two-pass module compilation:
compile_module.bina identifies function declarations, uses the
Bina signature parser, checks unique global names and assigns
canonical function identities before compiling any body. It
constructs typed parameter bindings with canonical local IDs,
checks parameter uniqueness, and collects function headers and
bodies in source declaration order, placing the entry body last.
The module requires exactly one parameterless main.

compile_calls.bina resolves calls against the complete module
signature table and checks argument count, order and types.
A temporary operand-stack marker separates call arguments from
surrounding expressions; the Bina package writer emits the call
record and the body compiler emits argument expressions. This
supports forward references, recursion, nested calls, parameter
shadowing and the existing Int/Bool/Bytes operations. Ordinary
function trailing commas remain compatible with the seed grammar,
whereas intrinsic slice trailing commas are rejected. All module
and call decisions are made in Bina, not by the reference compiler.

The compiler was split into linked modules rather than raising
the seed parser's 4096-token per-module limit. The direct source
bounds of 512 bytes and 64 tokens, and the existing VM guards,
remain unchanged. The native standalone compiler compiles a
multi-function Bytes loop sample after removal of all eight
source graphs, cache and lock. Differential tests compare exact
checked package bytes and runtime behavior with stage zero,
including invalid names, types and arities. The direct compiler
still does not accept imports or exports, and its source bounds
are too small to compile the compiler modules themselves.
Full independent self-compilation has not yet been achieved.


### Direct compilation of public exports

The direct Bina module compiler accepts pub fn declarations, rejects
exporting main and records public visibility with the function
descriptor. compile_exports.bina produces the canonical export table
in bytewise lexical name order, independent of declaration order,
using the existing package name and ID record writers. Private
functions remain internal. The compiler is linked as nine source
modules, with the seed and direct source/resource budgets unchanged.

Differential tests compare whole compiled package bytes, public
signatures and execution in the original and reloaded direct
compiler. They cover differently ordered exports, common name
prefixes, upper/lowercase ordering, private helpers and invalid
declarations. A Bina-produced checked package is published into a
temporary content-addressed store and linked with a seed-compiled
consumer through the existing lock protocol; the original package
files are removed and the linked consumer returns 42. This
demonstrates a real usable export, not merely a serialized record.
Direct import syntax, import call resolution and independent
compiler self-compilation remain outstanding. The reference seed
also has an existing ambiguous-symbol issue for declarations whose
names differ only by case; full parity for this edge is not claimed.


### Direct compilation of imports and qualified calls

The Bina scanner recognizes import and dot, and combines qualified
names into a temporary token containing two precise source spans.
Whitespace around the dot does not affect name identity.
compile_declarations.bina recognizes imported signatures and
assigns canonical IDs to local functions first, imports second.
The complete signature table supports local and qualified calls
through the same Bina lowering path. Package assembly emits local
headers, import headers, sorted exports, function bodies and entry
in the existing canonical format. The declarations module is
separated to preserve the seed compiler's resource guards.

Differential tests compare full checked package bytes and import
and export signatures for forward imports, interleaved declarations,
same-name functions in different namespaces, typed nested calls,
and invalid declarations. Both provider and consumer checked
packages are generated by Bina, published into a temporary
content-addressed package store and linked after removing the
original files. The consumer returns 42; wrong import types and
missing export names fail linking. The standalone native compiler
also emits a sample package containing an import, public function
and Bytes loop, after deleting all ten source graphs and cache.
The existing package linker and checked reader are trusted runtime
components, not reference compilation.

The direct compiler remains limited to 512 source bytes and 64
tokens per invocation; larger inputs must be addressed by
resumable compilation, not by claiming full compiler self-hosting.
The ten compiler modules have not yet been compiled from their
own source by the direct compiler. Authorized file IO and independent
stage1 -> stage2 -> stage3 self-compilation remain outstanding.


### Resumable direct compiler scanning

The direct compiler exposes scan_resume(source, previous) and
qualify_resume(raw_table, previous). An empty previous value starts
the corresponding phase; an empty result signals failure. Otherwise
scan state contains a big-endian 16-bit source cursor, a pending word
start (65535 means none), and the accumulated nine-byte token records.
Completion is cursor == source length with no pending word.
Qualification state contains a 16-bit raw-table cursor and accumulated
qualified records; completion is cursor == raw-table length.

Each scan invocation advances through at most sixteen source-byte
positions before stopping (a word chunk may cross the stop boundary).
Qualification advances through at most sixteen record positions before
stopping (a qualified name can consume three records). These transitions
use Bina's existing lexer and token encodings, with the original VM
fuel and depth guards. Offset encoding now uses eight bounded tests
rather than a quotient loop proportional to the offset. The resumable
scan accepts up to 65,534 source bytes and 4,096 raw tokens, within the
existing Bytes capacity and seed token guard. State is an opaque
continuation for a trusted caller, not an authenticated checkpoint
or a general untrusted-state decoder; the same immutable source/table
must be supplied at every step.

Tests exercise real type_rules (575 tokens), parser_stream (2,520),
compile_lower (3,810) and compile_body source files, including exact
token counts and identifier/hex spans against the seed-hosted lexer,
qualified names across resume boundaries, long identifiers and invalid
syntax. Both original and reloaded compiler packages pass. Short
inputs produce the same token table as the previous one-shot scanner.
This does not yet remove the 512-byte/64-token limit of compile_source:
the next stages need wider declaration indices and resumable
declaration collection, per-function lowering and package assembly.
The existing Node/Link and checked package formats are unchanged.


### Resumable wide declaration index

compile_index.bina adds a Bina-owned index_resume entry point over
the qualified nine-byte token table. Its opaque continuation is
a 13-byte header (cursor, declaration start, opening brace or
65535, brace depth, local count, import count, main count) followed
by eleven-byte descriptors: name token index, body start, body
end, arity, return type, visibility/import flag, and identity.
All token positions and identities in the descriptors are 16-bit.
Import identities are ordinal within imports; the final canonical
identity is local count plus import ordinal.

Each invocation advances at most sixteen tokens. Nested brace
tracking is resumed rather than restarting at the declaration
start; complete headers use the existing Bina signature parser.
Exactly one parameterless, nonpublic main is required. The stage
rejects incomplete declarations, missing or duplicate main and
qualified parameter names. Duplicate non-entry symbols and body
semantics belong to later compiler stages. Continuations are for
the same immutable qualified table, not an untrusted checkpoint
format. The original lexer, Bytes, VM and seed token limits remain.

The original and reloaded direct compiler index real type_rules
(575 qualified tokens, 4 declarations), parser_stream (2520, 22),
compile_lower (3766, 37) and compile_body (3045, 31) sources.
An independent walk of the seed lexer tokens verifies each
descriptor's boundaries, signature, kind, and identity ordinal.
The largest tested index takes 236 bounded steps. This stage
does not yet lower or assemble those modules. The old compile_source
entry point still has its original short-source limit. Next:
consume wide descriptors in resumable global resolution and
per-function lowering, and assemble canonical packages. The
full compiler self-compilation gate remains outstanding.


### Three generations of the direct checked-package compiler

The resumable compiler now consumes the wide declaration index,
collects a complete global signature table with 16-bit identities,
parses and lowers each function incrementally, and assembles the
canonical checked package in Bina. Global collection compares at
most sixteen records per invocation; function processing retains
token normalization, parser and typed lowering continuations.
Assembly emits local and import headers, sorted export records,
function bodies and main in canonical order. The host test harness
only schedules the exported stages and publishes/links artifacts;
it does not supply compiler decisions or seed-generated records.

The direct_compiler_three_generations regression starts with the
seed-linked compiler (stage zero). For each of three successive
generations it compiles all fourteen actual compiler modules from
the same source, publishes the resulting checked packages to a
separate content-addressed store, deletes the original artifact
files and links only those packages as the next compiler.
Generation one matches the seed's checked packages byte for byte;
generations two and three match their predecessors byte for byte.
Each rebuilt compiler compiles and runs integer, recursion,
Bytes-loop and short-circuit samples and rejects invalid type,
missing function, duplicate function and incomplete source samples.
The dedicated three-generation test completed successfully.

This establishes compiler self-hosting at the checked-package
level for the exercised compiler source and language subset.
The existing Rust checked reader, execution engine, package linker,
and trusted stage scheduler remain the bootstrap/runtime boundary.
Native machine-code generation, general authorized file IO, a
standalone resumable compiler CLI, wider language coverage and
diagnostics remain separate work. The old compile_source entry
point is still limited to short sources; the new resumable stages
use the existing 65,534 source-byte/4,096-token and Bytes capacity
guards. Continuations require trusted callers and immutable inputs.
No new persistent representation or relaxation of VM guards is
introduced. This result does not claim arbitrary-source compilation,
a self-hosted native backend, or a production-ready toolchain.


### Public direct compiler API and CLI

The pure API compiler::compile_source_direct(policy, source) schedules
the Bina compiler's resumable stages. It accepts a trusted linked
compiler program, validates continuation framing and progress, limits
the total number of stage calls to 100,000 and the function calls to
2,000 per declaration, and validates the completed checked package
with the existing checked reader. No Rust source compiler fallback
is available. The three-generation regression uses this production API.

Given an existing content-addressed compiler cache and lock:

    bina package-compile-direct CACHE LOCK app source.bina new.bpk

The command links the exact selected compiler, reads one explicit
regular UTF-8 source file of at most 65,534 bytes and atomically creates
a new checked package using the existing no-overwrite publisher.
It does not invoke the reference source compiler or resolve additional
source paths on behalf of the Bina program. This is explicit host file
access, not general language-level IO or an adversarial filesystem
sandbox. The compiler cache and lock must be trusted.

The regression invokes the actual CLI with only third-generation
Bina-produced packages, compiles the real type_rules module, compares
the result byte for byte, and verifies that invalid source, oversized
or non-UTF-8 input, a directory and existing output are rejected.
This provides an operational checked-package compiler entry point;
native code generation, general language IO and a distribution-ready
self-hosting build workflow remain outstanding.


### Reproducible compiler directories

The public CLI can construct a complete checked compiler distribution.
From the repository root, build the host executable once:

    cargo build -p binary-grammar-exp --bin bina

Then create the seed explicitly and rebuild it three times:

    target/debug/bina bootstrap-seed examples/bootstrap stage-0
    target/debug/bina bootstrap-rebuild examples/bootstrap stage-0 stage-1
    target/debug/bina bootstrap-rebuild examples/bootstrap stage-1 stage-2
    target/debug/bina bootstrap-rebuild examples/bootstrap stage-2 stage-3

Every directory contains a content-addressed cache and bina.lock.
The seed command alone uses the reference compiler; rebuild uses
the previous directory's linked Bina compiler and the production
resumable direct API without reference compilation. The builder
loads fourteen compiler modules from the supplied source directory,
including the composed lexer, using bounded regular UTF-8 file reads.
It links and probes the new compiler before writing its lock.

Use the resulting compiler with:

    target/debug/bina package-compile-direct stage-3/cache stage-3/bina.lock app source.bina result.bpk

Each output directory must be new. A failed or interrupted build
may leave a partial directory without a completion lock; choose
a new directory for retry. No existing compiler directory is
replaced. These commands are local, not a registry publication
or system-wide installer, and require trusted source and compiler
directories. The host executable and checked runtime are still
required; there is no self-hosted native-code backend yet.

The three-generation regression now invokes the actual CLI to
create the seed and each subsequent generation, compares all
fourteen artifact byte sequences and canonical locks, deletes the
previous generation's directory, and exercises valid and invalid
programs on each linked compiler. It also rejects attempts to
overwrite an existing compiler directory and confirms that a
failed rebuild does not publish a completion lock or alter the
previous compiler.


### Authorized language-level stream effects

Bina uses existing typed imports for explicit interpreter capabilities:

    import io.read(n: Int) -> Bytes;
    import io.write(data: Bytes) -> Int;

Program::run_with_host binds a trusted HostImports implementation for
one invocation. It checks every declared import before executing any
guest expression, including imports in branches that are not taken.
Each call consumes the existing execution fuel and validates the
argument and return types. The default run(), call_export(), debug
and native paths retain their unresolved-import rejection. There is no
automatic package or host resolution fallback.

StreamEffects grants already-opened reader and writer objects only.
It accepts the exact io.read and io.write signatures, enforces a shared
transfer byte budget and a separate call budget, and returns actual
short read/write counts (empty read means EOF). A guest cannot open
arbitrary files or sockets, select paths, obtain raw handles or expand
its granted stream scope. Network timeouts and endpoint authorization
are the trusted host's responsibility. Direct stream effects are
not rollbackable; atomic publication requires a staged writer.

The explicit file CLI uses a checked package:

    bina run-io program.bpk input-file new-output-file

It grants only one regular input file and a bounded staged output,
with a shared 128 KiB transfer budget and 1024 calls. It publishes
the new output only after successful guest execution using the
existing atomic no-overwrite writer. The host supplies paths; the
guest does not see them. This is not a hostile-filesystem sandbox.

examples/io/copy.bina is a pure Bina program that handles short
writes and reads to EOF. The three-generation regression compiles
it with the third-generation compiler, copies a real 40,000-byte
file through the public CLI and checks exact bytes and refusal
to overwrite. Other tests exercise missing grants, exact signature
matching, wrong return types, call and byte limits, staged failure,
partial transfers and a real loopback TCP stream.

The interpreter and operating-system adapters remain trusted Rust
runtime code. Native code generation for host imports and general
language-level graph effects are not implemented by this change.

### Scoped graph imports

A checked guest can import `graph.read()->Bytes` and
`graph.apply(p:Bytes)->Bytes` through the host's `run_graph` API.
The host supplies the revision, directed link slots, operation and call
budgets. One plan is allowed per invocation, using the existing pairs
of opcode and slot bytes. Reads after applying a plan see its projected
state. The host commits only after successful execution; failed runs
discard staged changes, and read-only runs do not create a commit.
Node allocation remains host-controlled. The third-generation compiler
regression exercises these imports without a reference compiler fallback.

The combined `run_graph_with_streams` entry also accepts explicitly granted
stream capabilities, sharing a total host-call budget while retaining each
resource's byte/operation limits. All typed imports are preflighted before
any guest code executes. The graph remains atomic on guest failure, but
external stream reads and writes (including TCP sends) are not reversible.
A guest must not treat an emitted response as proof that the graph commit
has succeeded; applications requiring this ordering should publish only
after the host confirms commit. Mixed execution does not grant ambient
file paths, network endpoints or node identifiers.


## Experimental self-hosted ARM64 machine-code backend

The native backend is implemented in five Bina modules:
native_arm64.bina (module assembly), native_arm64_scan.bina (prefix IR
scanning), native_arm64_body.bina (expression lowering),
native_arm64_bytes.bina (byte operations and memory), and
native_arm64_abi.bina (typed external entry and output copying). The compiler links
these as checked packages by exact content hash. It consumes canonical
BINAIR01 and emits position-independent ARM64 machine code for a closed
Int-result entry, with local Int, Bool and Bytes functions and bindings.
Imports and exports in the input module are rejected.

Supported operations include signed 64-bit literals, checked addition,
subtraction, multiplication, scalar comparisons, locals, conditionals,
lazy &&/||, while expressions, local calls, recursion, mutual recursion,
Bytes literals, length, indexing, slicing, concatenation, appending and
content equality/inequality. There is no Rust code-generation fallback.

The emitter scans prefix IR and reduces bounded expression records into
typed code fragments, calculating branch offsets and a compact function
offset table. Arguments evaluate left to right, then the call checks
the shared fuel and recursion depth. Each callee saves the caller's
local-frame pointer and return address, uses its own 512-byte local
frame, and copies up to eight arguments from aligned temporary stack
slots. Canonical local IDs 1..64 map to eight-byte slots.

A native Bytes value is a pointer to immutable storage containing an
eight-byte length followed by the bytes. Literals are stored in inline
read-only code data with position-independent addresses; control flow
skips over that data. Constructed byte values in ordinary native exports use a single 64 KiB
stack-backed arena, reserved and touched in 4 KiB steps on entry.
Objects are aligned to eight bytes; concatenation, append and slice
allocate and copy without changing their operands.

Scoped reclamation uses the language's pure expression semantics.
Byte operations, let expressions and calls save the current arena cursor
on the aligned evaluation stack. A scalar result releases that scope's
temporary allocations. A Bytes result referencing an older object or
literal leaves that object unchanged and releases the scope; a result
allocated inside the scope is copied forward to the checkpoint (safe
for overlapping ranges) and the cursor is moved just past that result.
This preserves immutable outer aliases and returned callee values.
A while expression retains a checkpoint across iterations, discards
condition temporaries, and compacts each new state to the checkpoint.
Thus obsolete loop state and step temporaries no longer accumulate.
Reference records preserve checked Bytes type information, including
for comparisons and loop state. The arena and all frames are reclaimed
on return or failure. No garbage collector or heap allocation is needed.

The ordinary arena deliberately imposes an additional native resource bound:
allocation can still fail when simultaneous live operands and a new
result exceed 64 KiB, even if the interpreter's individual 65536-byte
value limit is not exceeded. Dynamic arena growth is not implemented. The dedicated compiler runner
can reserve a separate fixed 1 MiB arena, as described below. Length/index/slice bounds, byte values
0..255, arena capacity and arithmetic overflow are checked before
access or writes. Equality compares byte content, not addresses.

A shared fuel register starts at 4096. Each call consumes one unit after
evaluating arguments, and each loop update consumes one after its
condition; recursive calls are limited to depth 32. The code restores
the original caller's SP and return address even on nested failure.
Success stores the Int and returns status 0; overflow, bounds, memory
capacity, fuel or depth exhaustion return status 1 without changing
the caller's result (C ABI: int function(int64_t *out), with a non-null
writable out required). Only volatile registers are used. The caller
must have sufficient native stack space for the arena and frames.

compiler::emit_arm64_subset independently checks IR and invokes a trusted
linked Bina emitter policy. It is a raw-code generator, not a verifier
or sandbox for arbitrary native code. The subset limits the input to
2048 bytes, 24 functions, four parameters per function, 512 records
per expression body, and 4096 output bytes; the policy also remains
subject to interpreter fuel. The original rustc-based native package
backend is unchanged.

Tests compile all five emitter modules and the sample programs using the
third-generation Bina compiler, link the emitter packages by exact
content hash, and pass the generated bytes unchanged to an assembly
.byte section. Clang only assembles/links those bytes and a C test
harness. On ARM64 macOS/Linux, 96 cases execute on the CPU and verify
checked-IR semantics, caller ABI preservation, byte alias independence,
nested calls, content comparisons, negative bounds, scoped compaction,
outer alias preservation, 4096 iterations of temporary allocation,
long Bytes growth and failure without output modification. A capacity
case tests the native arena limit against successful interpreter execution. Other
platforms test generation and rejection only.

This remains a bounded native subset, not a fully self-hosted native
compiler. Dynamic arena capacity, cross-module native linking and imported effects,
object-file generation and a standalone native runtime
remain to be implemented.

### Native execution of an actual compiler component

The unchanged bootstrap UTF-8 decoder (utf8.bina) can now execute
natively with runtime inputs. The checked-package export API
compiler::emit_arm64_bytes_int_export validates a closed module and a
named export of signature (Bytes, Int) -> Int. The generated ABI is
int function(int64_t *out, const uint64_t *bytes, int64_t offset).
The caller supplies a readable aligned immutable buffer containing an
eight-byte length followed by its bytes and keeps that buffer alive
throughout the call. A null buffer or length above 65536 is rejected;
the caller is responsible for pointer validity and sufficient stack.
The result cannot be a borrowed pointer. Status 1 leaves out unchanged.
This is a specialized borrowed-input ABI, not a general native package
or effects ABI.

Bina prepares the checked module, scans and lowers each function in
resumable batches of at most sixteen prefix records, then assembles the
selected export entry and function table. The host validates the export
signature and schedules at most 254 functions, each with at most 32
scan batches and 32 lowering batches, without a Rust code-generation
fallback. Each batch retains the ordinary interpreter fuel limit.
Offset division uses fixed binary digit decisions rather than repeated
subtraction. Export mode accepts up to 65534 input bytes, 254 functions, 512 KiB
of total machine code, and 512 prefix records per body, with a
16384-byte per-body lowering-state bound. Each Bina lowering call
returns one machine-code fragment and its checked next cursor.
The host retains only the cursor and a bounded length list as Bina
continuation data, concatenating the already emitted fragments in host
storage. Bina computes the prefix, entry stub and full 32-bit relative
function-offset table from the lengths. This allows machine-code units
larger than the language's 64 KiB Bytes value limit without increasing
that limit or using host machine-code generation. Complex inputs may
still exhaust these budgets. The original scalar closed-root
API retains its 2048-byte input and 4096-byte output ceilings.
The native execution call/loop budget, depth, frame and arena limits
are unchanged.

The 2001-byte UTF-8 checked package produces 6404-byte native code for
each of its scalar and width exports. Both seed and third-generation
compiler regressions compare 264 runtime invocations against checked-IR
results, including valid one- through four-byte UTF-8, malformed and
truncated sequences, boundaries and offsets. The generated executable
contains no interpreter and receives actual input through the C ABI.
The existing 96 native execution cases also remain green. This is a
first real compiler component running natively, not full native
self-hosting.

### Native lexer and package writer with typed export ABI

compiler::emit_arm64_export accepts a checked closed module and selects
one named export with zero to eight Int, Bool or Bytes parameters and
an Int, Bool or Bytes result. The generated entry is
int function(uint64_t *out, uint64_t capacity, const uint64_t *args).
The caller provides aligned, valid, immutable borrowed inputs and a
separate, writable output buffer. Each input slot stores an Int bit
pattern, canonical Bool, or pointer to an eight-byte length followed by
byte data. Capacity is measured in bytes. Output is an eight-byte
scalar or the length and byte contents copied into caller-owned storage.
No internal arena pointer escapes. Null or misaligned required pointers,
noncanonical Bool values, lengths above 65536, insufficient output
capacity, and guest execution traps return status 1 before writing
output. The caller remains responsible for the actual size, lifetime,
and non-overlap of buffers. This is not a sandbox for arbitrary code.
The specialized borrowed-input ABI and original scalar entry remain
available.

The same source composition used by bootstrap.rs (lexer_chars.bina,
utf8.bina and lexer_tokens.bina, without duplicate main declarations)
produces a 4173-byte checked package and a 13096-byte native scan
export. Its word-chunk continuation protocol is unchanged. The original
package_writer.bina produces a 2760-byte checked package and native
package_record and package_walk exports of 14844 and 14884 bytes.
Neither compiler component is rewritten in Rust or C.

Both seed and third-generation compiler acceptance runs execute 422
lexer calls across source text, offsets, continuation states, whitespace,
symbols and malformed UTF-8, and 214 package-writer calls across record
kinds, data and traversal states. Expected results are independently
obtained from the checked IR interpreter; the resulting executables
call only emitted machine code. Additional tests cover four mixed
arguments, an eight-argument call with reordered arguments, a 24-function
call chain, 64- and 128-function units with calls across slot 64,
rejection of a ninth parameter or 129th
function, an 88,412-byte machine-code unit with calls on both sides of
the 64 KiB offset boundary, a large
conditional branch spanning more than 8 KiB, a zero-argument Bool export,
insufficient output capacity
for every result, invalid input metadata and unchanged output on
failure. The previous 96 native cases and 264 UTF-8 calls remain green.

### Native modules and fully native direct compiler execution

On ARM64 macOS and Linux, native_compiler::NativeCompiler::build
accepts the trusted Bina emitter, compiler package store and lock, root
alias, explicitly selected reachable module instances, and a trusted
scratch directory. The native selection must be dependency closed.
The ordinary package linker resolves every import against its exact
locked instance and validates signatures. Every selected instance,
including dependencies used only by native code, must be an exact
checked-IR BPK.

Partial selections omit the root; selected module bodies are removed
from the interpreted program and only calls from interpreted modules
to selected native modules become typed host imports. The previous
mixed mode remains supported and is regression tested.

Selecting the root requires selecting every reachable dependency.
All seven direct-compiler root exports are validated for exact Bytes
parameter/result signatures, and the checked linker resolves their
dependency closures. The host scheduler dispatches scan_resume,
qualify_resume, index_resume, globals_resume, function_resume,
assemble_step and assemble_result directly to native entries.
The native-root mode retains no interpreted Program and cannot
fall back to its bodies. The same bounded scheduler checks continuation
framing, progress, total steps, source and token limits, and independently
validates the final BPK. Grammar, typing and emission decisions remain
in the Bina code. The Rust host still provides package loading, linking,
scheduling and I/O.

For a selected module with dependencies, each external entry is sliced
to the functions reachable through its checked call graph, including
lazy branches and recursive calls. The closed IR unit is serialized
as a canonical BPK and independently checked again. The unused sample
main is replaced with a constant. Calls between modules in that unit
are local native calls, not host callbacks. Distinct locked instances
retain distinct function identities. The implementation may duplicate
a dependency's machine code across different external entry units.
Closed leaf modules use their original exact BPK directly.

The Bina emitter generates each required export's machine instructions.
Clang assembles and links these bytes with a small fixed C ABI
marshalling runner in a private scratch directory. The native process
is kept alive across invocations and communicates through bounded
binary stdin/stdout messages. It accepts only prepared export indices
and typed arguments, returns scalar or copied Bytes values, and is
terminated on a native trap or transport error. The Rust host uses safe
I/O only. The runner is not an OS security sandbox; the caller must trust
the compiler packages, emitter, toolchain and scratch parent.

A native-root invocation reserves a dedicated fixed 1 MiB stack-backed
arena (256 pages of 4096 bytes, touched on entry), because the real
compiler manipulates live source, token and IR buffers together. This
does not change the 65536-byte language value limit, the existing
per-invocation fuel or recursion bounds, or the ordinary 64 KiB native
arena. The child must have sufficient stack space; failure does not
trigger an interpreted fallback. Both modes retain a one-million
boundary-call limit per compilation. The default interpreter-only
API is unchanged. This is an experimental library API, not yet the
public CLI.

The third-generation acceptance test selects all fourteen locked
compiler instances. All seven direct compiler stages run as native
machine code. It recompiles all fourteen actual compiler sources plus
four samples; all eighteen packages are byte-identical to the ordinary
direct compiler's outputs. The root boundary counts are 4,760
scan_resume, 1,548 qualify_resume, 1,537 index_resume, 189
globals_resume, 5,105 function_resume, 258 assemble_step and 18
assemble_result calls. All calls inside these entries are native.
The active resumable pipeline, including the root driver, has exercised
eleven modules; the legacy module, exports and declarations compatibility
paths are selected and validated but are not executed by this workload.

Invalid sources are rejected. A deliberately trapping lexer propagates
a native trap at driver.scan_resume. Deliberately trapping
parse_signature and result_type in exact locked dependencies propagate
native traps at driver.index_resume and driver.function_resume.
The failed runner refuses subsequent compilation. Missing selections,
incomplete dependency closures and an incomplete native root are
rejected. The partial native selection also recompiles a sample
byte-identically, with native lexer and function compiler boundary calls.

### Native machine-code emitter self-rebuild

NativeEmitter::build starts from the trusted, linked checked Bina
machine-code emitter. It verifies five exact stage signatures, slices
each export's checked dependency closure, and uses the ordinary Bina
emitter once to prepare a native runner. The five native entry points
are emit_export_begin, emit_export_scan, emit_export_lower,
emit_export_fragment and emit_export_prefix. Subsequent emission
dispatches directly to that runner through the existing checked
scheduler. It does not retain an interpreted emitter, and neither
instruction selection nor branch/table generation is implemented in
the host. Checked package input validation, continuation limits,
fragment framing and the total machine-code size limit are unchanged.

NativeEmitter::rebuild constructs a new runner for its own canonical
checked units using only the preceding native emitter. Rebuild_policy
also accepts newly linked checked emitter packages. The new program is
inspected and linked but not interpreted. NativeCompiler's
build_with_native_emitter uses this native generator for all selected
compiler entry units. The original preparation mode remains available
for bootstrapping and comparison.

On the tested ARM64 macOS host, the five entries produce 236496 bytes
of machine code, identical across three native generations. The
previous runners are dropped between generations. The third native
emitter prepares all seven active compiler stages, which compile the
fourteen real compiler modules and four samples byte-identically.
The resulting native compiler then rebuilds all five actual emitter
modules from Bina source in a fresh package store. Their checked
packages and generated machine instructions are byte-identical to
the original artifacts. The source-rebuilt emitter prepares another
native compiler which compiles a program returning 42. Invalid
checked input and missing exports are rejected before native dispatch;
a deliberately trapping native emitter is terminated and cannot be
reused. No interpreter fallback is permitted.

This closes the native source-to-checked-package-to-machine-code
bootstrap cycle for the active compiler pipeline on the tested
architecture. It is not yet a standalone, distributable compiler
toolchain: the initial trusted seed, Rust checked loader/linker and
bounded scheduler, C ABI marshalling runner, and clang assembly/link
step remain. The three legacy compatibility modules are not executed
in this workload. Standalone native CLI integration, independent persisted
native machine-code generations, shared code across entry units, other architectures,
native host effects and the standalone runtime remain future work.

### Persisted compiler and emitter CLI (ARM64 preview)

A checked compiler distribution can now produce a separately persisted
ARM64 emitter distribution. Both distributions consist of a content-addressed
cache and a lock file, which is published only after the emitter probe passes.

```sh
bina bootstrap-seed examples/bootstrap stage-0
bina bootstrap-rebuild examples/bootstrap stage-0 stage-1
bina bootstrap-emitter examples/bootstrap stage-1 emitter
mkdir scratch
bina bootstrap-native-compile stage-1 emitter scratch sample.bina sample.bpk
```

The final command takes only the two checked distributions, an existing
scratch directory and the application source; it needs neither compiler
nor emitter source files. It prepares native entry units with the checked
Bina emitter and uses native execution for every active compiler stage.
It refuses existing output files and never silently falls back to interpreted
compiler stages. The resulting .bpk remains a checked package, not a standalone
executable. The initial emitter preparation, Rust loader and bounded
scheduler, and clang are still trusted host dependencies. The native
compile command is restricted to ARM64 macOS/Linux; Linux requires
independent platform verification.

### Native successor distributions across processes

```sh
bina bootstrap-native-rebuild examples/bootstrap stage-1 emitter scratch native-1
bina bootstrap-native-rebuild examples/bootstrap native-1/compiler native-1/emitter scratch native-2
bina bootstrap-native-compile native-2/compiler native-2/emitter scratch sample.bina sample.bpk
```

Each rebuild compiles all 14 compiler modules and all five emitter
modules using the previous native compiler. It prepares the successor
emitter through the previous native emitter, then prepares the new
native compiler and checks an executable probe before publishing
either checked distribution's lock. A new process can load the pair
without consulting older distributions. The destination must be new;
a failed build may leave incomplete files, not a validated pair.

These are independently persisted **checked packages**, not persisted
machine-code runners. Each new CLI process still performs initial
emitter preparation and trusted host scheduling. The original Clang
linking path is superseded by the native image loader below.

### Prepared native compiler executable (trusted local ARM64)

```sh
bina bootstrap-native-prepare native-2/compiler native-2/emitter scratch prepared
bina bootstrap-native-compile-prepared --trust-native native-2/compiler prepared scratch sample.bina sample.bpk
```

The preparation command prepares and probes the native compiler once and
persists the trusted OS runner as runner.native and Bina-generated machine
code as runner.image. Its native.lock binds both digests, the canonical
checked compiler lock, platform, and runner protocol. The compile-prepared command validates the checked
compiler packages and manifest, copies the verified executable into
private scratch storage, and executes it without Clang, the Bina emitter
distribution, or compiler source. No automatic fallback is allowed.

Only execute a trusted local bundle. The digest detects corruption or
mismatched inputs, not an attacker who can replace both the executable
and its manifest; it is neither a signature nor a sandbox. The Rust host scheduler and checked loader remain.
The result is a checked BPK, not a standalone application executable.

### Clang-free native compiler preparation (ARM64)

Install both host binaries together (`cargo build --locked -p binary-grammar-exp --bins`
or `cargo install --locked --path crates/binary-grammar-exp --bins`).
The native compiler no longer generates C or assembly source, nor invokes
Clang to link each emitter or compiler generation. Instead, the Bina emitter
generates a bounded BNIMG001 image containing machine instructions and typed
entry signatures. A fixed, separately built Rust host executable
(bina-native-runner) loads the image in an isolated process, maps it writable
for initialization then read/execute for execution, and marshals the existing ABI.
The helper is resolved adjacent to the host executable (including Cargo's
test layout), not on PATH. Missing helper, invalid image or mapping failure
is an error; there is no compiler fallback.

Prepared bundles now use native.lock version 2, with a separate runner.image.
Version 1 bundles must be regenerated. Both artifacts are trusted local
native code, not a sandbox. This removes Clang from native compiler
preparation, rebuild and execution, not from building the Rust host itself
or from the separate legacy application-native linking path.
ARM64 macOS is the tested platform; Linux still needs independent validation.

### Standalone macOS ARM64 applications (experimental)

```sh
bina bootstrap-native-compile compiler-dir emitter-dir scratch-dir app.bina app.bpk
bina bootstrap-native-app-image emitter-dir scratch-dir app.bpk app app.image
bina bootstrap-native-app-executable --trust-native app.image app
./app
echo $?
```

Use a closed checked module with a zero-argument exported function such as
`pub fn app()->Int{40+2}` and a normal `fn main()->Int{app()}`.
The native Bina emitter produces the machine instructions. The Mach-O header, load commands, entry trampoline and layout sizes are
generated by `examples/bootstrap/macho_header.bina`. The ad-hoc signature
structure is generated by `examples/bootstrap/macho_signature.bina`. Both
policies are invoked by the Rust host through the checked interpreter.
The host provides file publication and dispatches the page hashes. No rustc, clang, ld or codesign is invoked.
The resulting executable needs macOS and its system dynamic loader, not the
Bina CLI, Rust runner, source, checked package or image. The OS exit status
is the low eight bits of the scalar result (native failure uses 125). A zero-argument Bytes export instead writes its binary result directly to stdout using the macOS write syscall, then exits with status zero. The output trampoline handles partial writes, rejects lengths above 65536, and exits with 125 on native or write failure.
This is not a general-purpose application ABI, an external distribution
signature, a sandbox, or a fully self-hosted compiler. Only trusted local
images may be packaged. Other export signatures and output replacement
are rejected.

The CLI regression compiles real Bina source with an internal function call,
emits its native image and packages it with an empty PATH; after moving
only the executable to an empty directory and deleting the image, the
OS process returns exit status 42. The header policy is compared byte for
byte with the former Rust implementation across six code sizes, including
page boundaries and the maximum supported unit. The self-hosted compiler
also compiles the policy and its native ARM64 execution produces identical
header bytes. Remaining host logic, file I/O, full application entry points and other
platforms remain separate acceptance gates.

Format references: Apple's Mach-O loader definitions
(https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/loader.h);
macOS 26 minimal dyld/16 KiB layout observations
(https://github.com/badoriie/arm64-macho-from-scratch).
The implementation was independently written and verified against a local
Apple linker fixture and real process execution.

### Native image metadata validation

The optional native runner metadata policy is generated from
`examples/bootstrap/native_image_format.bina`:

```sh
bina bootstrap-native-compile <compiler-dir> <emitter-dir> <scratch-dir> examples/bootstrap/native_image_format.bina metadata.bpk
bina bootstrap-native-metadata-image <emitter-dir> <scratch-dir> metadata.bpk metadata.image
bina-native-runner --trusted-image app.image --metadata-image metadata.image
```

Both images must be trusted local compiler output. The native policy checks
the magic, entry count, type tags, arity and code size before mapping the
target image. The Rust loader still reads the seed metadata image, enforces
physical bounds and safe ABI limits, and performs OS memory mapping and
dispatch. This is an incremental migration, not a security sandbox or an
independent compiler.

### Native call protocol validation

The optional call protocol policy is generated from
`examples/bootstrap/native_call_protocol.bina`:

```sh
bina bootstrap-native-compile <compiler-dir> <emitter-dir> <scratch-dir> examples/bootstrap/native_call_protocol.bina protocol.bpk
bina bootstrap-native-protocol-image <emitter-dir> <scratch-dir> protocol.bpk protocol.image
bina-native-runner --trusted-image app.image --metadata-image metadata.image --protocol-image protocol.image
```

The Bina machine code validates entry indexes, argument words and result
words. The loader retains its physical memory bounds and OS I/O. Both
optional policy images are explicitly trusted, and the legacy runner
invocation remains available. The tests cover malformed entry indexes,
oversized byte lengths and mismatched policy ABIs with both policies
enabled simultaneously.

### Native SHA-256 signing

The SHA-256 initial state, message padding, schedule, compression rounds and
state accumulation are implemented in `examples/bootstrap/sha256.bina`.
The ARM64 native compiler and emitter build the four-entry SHA-256 image:

```sh
bina bootstrap-native-compile <compiler-dir> <emitter-dir> <scratch-dir> examples/bootstrap/sha256.bina sha256.bpk
bina bootstrap-native-sha256-image <emitter-dir> <scratch-dir> sha256.bpk sha256.image
bina bootstrap-native-app-executable --trust-native app.image app --sha256-image sha256.image
```

The signing runner ABI uses the ordered exports schedule_chunk, rounds_chunk,
finish and setup. Earlier three-entry experimental images must be rebuilt.
Use only locally generated trusted images. The host validates the entry
signatures, marshals byte buffers and dispatches the compression steps;
it does not compute the SHA-256 algorithm on this path. Omitting
`--sha256-image` preserves the original Rust hashing path. Tests compare
all padding residues across two block lengths, the upper length boundary,
native hashes, and the generated executable bytes against the reference.
The signed executable runs after relocation with its input images removed.

### Native Mach-O construction policies

The optional full-native construction path executes the Bina-generated
header, signature structure and SHA-256 machine code instead of invoking
the checked interpreter or Rust SHA-256. Starting with the compiler and
emitter distributions and the SHA-256 image described above:

```sh
bina bootstrap-native-compile <compiler-dir> <emitter-dir> <scratch-dir> examples/bootstrap/macho_header.bina header.bpk
bina bootstrap-native-macho-policy-image <emitter-dir> <scratch-dir> header.bpk header header.image
bina bootstrap-native-compile <compiler-dir> <emitter-dir> <scratch-dir> examples/bootstrap/macho_signature.bina signature.bpk
bina bootstrap-native-macho-policy-image <emitter-dir> <scratch-dir> signature.bpk signature signature.image
bina bootstrap-native-app-executable-full-native --trust-native app.image app sha256.image header.image signature.image
```

All images must be trusted local compiler output. The host still handles
ABI dispatch, byte-buffer assembly, padding the executable layout, and
file publication. The original paths remain available. The end-to-end
regression verifies byte equality, rejects swapped policy images, removes
the source images, relocates the executable and checks exit status 42.
The header policy now includes eight exports (scalar, stdout, stdin/stdout filter, and framed multi-argument stage size/prefix); rebuild earlier header images. The stdout regression compares the native and reference executable bytes, then runs the relocated output program without the source or images and verifies exact binary stdout.
This does not yet constitute a standalone self-hosted compiler.

### Standalone binary filters

An exported `Bytes -> Bytes` function can run as a standalone macOS ARM64
program: it reads raw stdin until EOF, invokes the native Bina function
with that byte sequence and writes the returned bytes to stdout.

```bina
pub fn filter(input:Bytes)->Bytes { input }
fn main()->Int { 0 }
```

Compile the checked package, emit the `filter` entry and package its image
using either standalone executable command above. The optional full-native
packaging path requires the eight-entry header image. Input and output are
each bounded to 65536 bytes; an extra input byte is detected and rejected
with exit status 125 before invoking the application. Read/write errors or
native failure also exit with 125. The trampoline performs macOS read,
write and exit system calls directly; no Bina runner or interpreter is
required at runtime. The assembly reference for the embedded trampoline
is `examples/bootstrap/macho_filter_arm64.s` (not needed at runtime).

The end-to-end test compares the full-native and reference executable
bytes, deletes the source and images, relocates the executable, and checks
binary round trips for 0, 1, 4097 and 65536 bytes plus rejection of 65537
bytes. This is a bounded input/output primitive, not yet a standalone
compiler or general filesystem API.

### Standalone native compiler stages

The seven direct compiler stages can now run as individual macOS ARM64
executables. Starting with the trusted compiler image created by
`bootstrap-native-prepare`:

```sh
bina bootstrap-native-compile-stages --trust-native prepared/runner.image scratch-dir source.bina output.bpk
```

The transitional Rust driver packages each entry into a standalone Mach-O
executable and sends each call as a frame: for every Bytes argument, an
eight-byte little-endian length followed by exactly that many bytes.
An executable supports two through eight such arguments, each bounded
to 65536 bytes, followed by EOF. Its returned Bytes are raw stdout.
Truncated, oversized or trailing input exits with status 125.
The assembly reference is `examples/bootstrap/macho_stage_arm64.s`.

The direct compiler stages run without a Rust native runner or checked
interpreter. The current driver still performs packaging, compiler-stage
orchestration and final checked package validation; it is not a standalone
self-hosted compiler. The image must be trusted local output with the
seven entries in the documented direct-stage order. This path does not
authenticate or sandbox machine code.

### Independent source-to-BPK compiler

```sh
bina bootstrap-native-pipeline compiler-dir emitter-dir scratch-dir examples/bootstrap/compile_pipeline.bina compiler.native
./compiler.native < source.bina > source.bpk
bina bootstrap-native-pipeline-rebuild --trust-native examples/bootstrap ./compiler.native scratch-dir compiler-next.native
```

The compiler controller, lexical analysis, parsing, type checking, lowering and
package assembly run in one ARM64 macOS executable. No Rust runtime, checked
interpreter or helper executable is needed for source-to-BPK compilation.
An empty result denotes rejected source; callers must check it before publishing.
The native emitter accepts at most 254 functions (the one-byte table branch
requires n+1 <= 255). The compiler-arena variant uses a bounded 1,048,576-call
fuel budget; normal applications retain 4096 calls. The per-continuation
limits and 65536-byte value bounds remain enforced.

The two-generation regression deletes the seed compiler/emitter distributions,
rebuilds twice using the preceding executable for every source module, compares
the three executables byte-for-byte, relocates the last executable and checks
its output against the reference checked packages. Rebuild still uses the
Rust host for package linking, preparation of the emitter and Mach-O
publication; autonomous native executable regeneration without that host
is the remaining self-hosting gate.

### Independent compiler and emitter pair

The five ARM64 generation stages also execute in a single standalone
Mach-O program, built from `native_emitter_dispatch.bina` and its linked
emitter dependencies.

```sh
bina bootstrap-standalone-emitter --trust-native emitter-dir compiler.native examples/bootstrap/native_emitter_dispatch.bina scratch-dir emitter.native
bina bootstrap-standalone-emit --trust-native emitter.native scratch-dir source.bpk answer answer.image
bina bootstrap-standalone-rebuild --trust-native examples/bootstrap compiler.native emitter.native scratch-dir next
```

The emitter receives five length-prefixed Bytes arguments. Its first argument
is a three-byte operation, entry ID and compiler-arena flag. Operations 0–4
select the header, scan, lowering, fragment and prefix stages respectively.
Each invocation returns raw bounded Bytes. Larger native units are assembled
from multiple fragments by the host. The executable contains the five stages,
not a Rust native runner, and can be executed without the original packages.

The paired rebuild compiles every compiler and emitter source module using
the previous compiler executable and generates both new executable bodies
using the previous emitter executable. It requires no seed compiler,
seed emitter, interpreted compiler policy or native runner. The regression
rebuilds two generations after deleting the seeds and earlier executables,
compares both binaries across three generations, then compiles and executes
a standalone application. The current Rust host still links checked modules,
schedules emitter calls, assembles the fragments and packages the Mach-O files.
The paired rebuild is therefore not yet an autonomous native toolchain rebuild.

### Emitter-owned continuation scheduling (BEMIT2)

The independent emitter supports operation 6 for protocol identification
(`BEMIT2`) and operation 5 for one complete machine-code fragment. Arguments
are the checked package, export signature, and previous continuation;
the fourth payload is empty. The emitter itself performs the bounded scan
and lowering loops and records each fragment length in its continuation.
The response is a two-byte big-endian continuation length, continuation
bytes, and machine code. An empty continuation marks the final prefix;
an empty response rejects the request. The host now only transfers frames,
checks bounded progress, and concatenates the final prefix and fragments.
Earlier emitters remain usable through the original stage protocol.
The paired rebuild verifies that the new emitter regenerates both toolchain
binaries byte-for-byte. Module linking and final packaging remain host work.

### Native call relocation (BEMIT3)

Operation 7 relocates a single encoded BINAIR01 expression body. The
second payload contains old/new eight-byte little-endian ID pairs.
The Bina linker walks the prefix expression records, replaces call
targets, preserves lexical IDs and literal payloads, and rejects missing
targets, truncated records or incomplete expressions. The host provides
the resolved mapping from the checked dependency graph and rechecks the
returned expression against linked signatures and lexical types.

The paired rebuild uses this operation for both compiler and emitter
modules whenever the preceding emitter identifies itself as BEMIT3.
BEMIT2 and older executables retain their original linking path.
The three-generation test checks identical output binaries with this
native relocation path enabled and directly checks malformed mappings,
truncated input and literal preservation. Dependency resolution, global
ID allocation, reachability pruning and final package encoding remain
host work; this is not yet a complete standalone linker.

### Native symbol resolution and reachability (BEMIT4)

The independent emitter additionally implements three linker operations:
operation 8 assigns consecutive global IDs to the sorted local function
IDs of a module, returning old/new eight-byte little-endian ID pairs.
The starting ID is a four-byte little-endian integer; the last assigned
ID cannot exceed 65536. Operation 10 resolves a name and complete typed
signature against a module's export table, returning the matching
eight-byte ID and rejecting absent, ambiguous or truncated records.
Operation 9 computes the transitive closure of an entry in a directed
call graph, using four-byte big-endian source/target edge records and a
four-byte node-count/root request. It returns one selection byte per
node, retaining cycles only when reachable. This bounded bootstrap
path supports up to 4096 nodes and 16384 edges, subject to native fuel
and value budgets.

Both linked toolchain units use these operations with BEMIT4. The host
still verifies the allocation, symbol match and closure and retains
the checked dependency lock, package cache, IR serialization and final
executable assembly. BEMIT3 retains native expression relocation;
older emitters retain the previous compatibility path. Regression tests
check the 65536 ID boundary, incompatible signatures, duplicate symbols,
truncated tables, reversed edges and disconnected cycles, as well as
byte-identical compiler/emitter binaries across three generations.

### Reference type support

The Bina type-policy, package-writer and standalone compiler stages
now share the existing checked package reference tag 3. The standalone
compiler can emit a checked package for a program importing the typed
reference capabilities, without invoking the Rust seed compiler for
that source. The third-generation native compiler is tested on
`examples/order-system/reference-typed.bina` and must produce the same
bytes as the seed; invalid scalar/reference combinations are rejected.
See [reference semantics](REFERENCES.md#self-hosted-compiler-support-for-ref).
Native execution of reference effects and standalone quoted-text
lexing are separate remaining milestones.

### Native opaque reference computation

The ARM64 emitter, native image metadata and typed call protocol now
carry Ref identities through closed native functions. Actual CPU tests
compare selection, equality and loop/function forwarding with the
interpreter. The isolated runner rejects zero and Ref outputs not
among its reference inputs. See
[closed reference computation](REFERENCES.md#native-closed-reference-computation).
Graph effects and their transaction host remain to be migrated.

### Native graph contract policy

The Bina compiler and emitter now build a native target-selection policy
used by the real typed graph transaction adapter. The policy determines
eligible values for both object construction and field assignment, with
identical durable checkpoints to the reference implementation.
See [Bina-owned target contract selection](REFERENCES.md#bina-owned-target-contract-selection).
Native execution of the entire graph transaction is not yet supported.

The reference contract image now includes a second export,
`replacement_plan`, compiled and emitted by the Bina toolchain.
It generates bounded binary-relation replacement plans from the
existing transaction overlay. The host validates the plan and commits
it atomically. See [replacement plans](REFERENCES.md#bina-owned-replacement-plans).
Regenerate older single-export policy images before using the new adapter.

The native reference policy also generates the complete constructor
allocation and fact-link layout, reusing the existing graph grammar.
The host checks and applies the bounded plan atomically. See
[constructor layout](REFERENCES.md#bina-owned-constructor-layout).
The three-export policy replaces older one- and two-export images.

The native reference policy also decodes bounded batches of ordinary
binary-relation facts into their semantic role/value endpoints.
The existing graph reader validates each returned endpoint and
supports direct read-only inspection through the same policy.
See [semantic fact decoding](REFERENCES.md#bina-owned-semantic-fact-decoding).
The reference policy image now contains four exports; older images
need regeneration. Physical adjacency access and durability remain
host responsibilities.

The five-export reference policy now generates canonical graph
operation encodings used by the real transaction commit path.
The storage host verifies exact operation equivalence before writing
the existing WAL or portable delta format. See
[transaction encoding](REFERENCES.md#bina-owned-transaction-encoding).

### Bounded package record batches

The Bina package writer accepts a bounded batch of semantic records through
`package_batch`: each record is a one-byte kind, a two-byte big-endian payload
length, and the payload. A leading result byte of 1 indicates success;
an empty result rejects the entire frame. Frames are limited to 256 bytes
to preserve interpreter fuel bounds. The existing checked writer uses this
interface when present, flushes before larger records, and retains the
single-record path for older policies and large byte literals. Structural
package validation remains mandatory. This prepares a transport suitable
for a native process boundary, subsequently connected in BEMIT5 below.

### Canonical identity allocation after native reachability

The BEMIT4 linked export path now invokes the existing native allocation
operation again after pruning unreachable functions. Its checked mapping
assigns contiguous canonical IDs to the surviving functions rather than
reallocating them in the Rust encoder. Missing, truncated, incorrect or
duplicate mappings fail closed; legacy emitters retain the reference path.
The encoder still normalizes lexical identities and serializes the IR in
Rust. A regression test exercises the Bina allocator source, sparse
function identities, byte-identical output and a callable result of 42.

### Native linked package serialization (BEMIT5)

The standalone emitter links the existing Bina package writer as a private
dependency, compiled by the previous standalone compiler. It exposes
operation 11 (the bounded semantic record batch, including an empty probe)
and 12 (one record, including large byte literals). The checked linked
export encoder uses both operations for its actual canonical package
output when the previous emitter advertises BEMIT5; earlier emitters
retain their compatible Rust serialization path. Bina owns header,
signature, identity, name and expression record byte layout. Rust still
traverses the typed IR, normalizes lexical IDs, batches records, validates
the result and manages package storage and executable assembly. No
complete host independence is claimed. The pair-rebuild test exercises
native operations directly, rejects malformed frames, and verifies
byte-identical compiler/emitter generations after removal of earlier
generations.

### Native executable layout and signature structure (BEMIT6)

The standalone emitter now links the existing Mach-O header and signature
policies, compiled by the preceding standalone compiler. Operation 13
returns the executable text size, signature size and entry prefix for
a bounded machine-code length and Bytes entry arity. Operation 14
returns the signature structure from the page hashes. The actual pair
rebuild uses these native operations rather than interpreting the layout
and signature Bina sources in Rust. Older emitter protocols retain their
previous packaging path. The host still computes page hashes, joins the
machine code and padding, validates dimensions, links packages and
publishes files; autonomous host-free rebuild remains open.

The pair-rebuild regression exercises the native operations directly,
rejects malformed dimensions and hash frames, and verifies byte-identical
compiler/emitter binaries across three generations on ARM64 macOS.

### Native signing page hashing (BEMIT7)

The previous standalone emitter now also provides SHA-256 setup (operation
16) and bounded compression (operation 15, 32-byte state and one to four
complete 64-byte blocks). The actual pair rebuild obtains every Mach-O
signing page hash through these native operations, with no Rust SHA-256
calculation on this path. Older BEMIT6 emitters retain their compatibility
path. A full-page single-call experiment exceeded the working execution
budget; bounded compression succeeds without increasing resource limits.

The three-generation pair regression verifies native page hashing against
SHA-256, rejects malformed input, and verifies byte-identical executables.
The complete signing path took approximately 79 seconds in the targeted
pair-rebuild test, compared with 43 seconds before enabling it. This is
a functional migration, not a performance improvement. The host still
handles package identity hashes, package loading/link orchestration,
machine-code joining, chunk dispatch and file publication. Reuse the
existing native algorithms and reduce process overhead before expanding
this path; do not equate native signing with host-free toolchain rebuild.

### Native export request decoding (BEMIT8)

Operation 17 reads a named export directly from the canonical closed
BINAIR01 package and returns function count, canonical entry ID and
parameter/result type tags. It reuses the emitter's function-header
validation and export record boundaries, rejects missing or repeated
matching names, invalid IDs, imports and truncated headers. The
standalone emitter uses this operation instead of deserializing the
entire checked program again in Rust to recover the export request.
Existing protocols retain their earlier behavior.

This is a decoder for the already checked native export unit, not a
general package verifier. The external image entry and linked-unit
builder still check the complete package before emission. The
three-generation pair test exercises actual native decoding, mixed
parameter signatures and malformed headers, and verifies deterministic
executables and application execution. The targeted test passed in
approximately 85 seconds; independent linking and rebuild orchestration
remain open.

### Fresh pair rebuild without a package cache

The standalone pair rebuild now links checked source-compiler outputs
directly in memory using the explicit bootstrap module manifests.
The installed-distribution paths still enforce their content-addressed
locks. Fresh pair rebuild no longer creates two temporary package
stores, hashes every package, constructs transient locks, or copies
packages into another cache before linking. It follows actual imports,
rejects missing or duplicate dependency declarations, and preserves
the original deterministic package ordering and native linker policies.
The three-generation pair regression verifies byte-identical compiler
and emitter outputs and application execution on this path.

This removes storage machinery from the standalone rebuild's critical
path, not the Rust host itself. Checked package decoding, dependency
closure, link orchestration, and process/file IO remain hosted.

### Native executable page assembly (BEMIT9)

Operation 18 assembles a 4096-byte executable page from two byte slices and
zero padding, rejecting oversized input. The standalone emitter uses it for
all executable pages, retaining the BEMIT6–8 compatibility path. Page
assembly, layout, SHA-256 compression and signature construction now execute
in Bina; the Rust host still dispatches operations, concatenates results,
links modules and publishes files. This is not autonomous host-free rebuild.
The ARM64 macOS three-generation pair regression passed (78.65s), including
byte-identical binaries, application execution and direct page boundary tests.

### Native module import tables (BEMIT10)

Operation 19 reads length-prefixed import aliases from a bounded BINAIR01
package. The fresh-pair module graph uses this result, cross-checked against
the checked Rust IR. Empty imports return a success marker, distinct from
rejection. The actual ARM64 macOS three-generation pair regression passed
in 82.77 seconds, including malformed-input tests, binary equality and
application execution. The parser lives in the existing package writer
module to keep the controller within self-compiler limits. This is a
migration of metadata extraction, not yet a general native IR verifier or
an autonomous linker; the checked Rust decoder remains required.

### Native expression call graph extraction (BEMIT11)

Operation 20 walks a bounded serialized checked IR expression and returns
its call targets, with a success marker distinguishing an empty call list
from rejection. The native export linker uses these targets for its actual
reachability graph and cross-checks them against the Rust checked AST.
Nested calls, empty call lists, truncation and trailing data are tested.
The ARM64 macOS three-generation pair regression passed in 89.98 seconds
with byte-identical binaries and application execution. This migrates
call-edge extraction, but full checked package decoding, linker control
and process/file IO still require the host. Earlier emitters retain the
existing call graph path.

### Native export symbol table extraction (BEMIT12)

Operation 21 extracts export names, parameter and return types, and local
function identities from bounded BINAIR01 packages. Fresh-pair linking
uses these tables for native symbol resolution, cross-checked against the
Rust checked IR. Older emitters retain the existing symbol table path.
The ARM64 macOS three-generation regression passed in 89.73 seconds,
including binary equality, application execution and malformed table tests.
Full package verification and link orchestration remain hosted; this does
not yet establish autonomous native rebuild.

### Encoded package linker (BEMIT13)

Operation 22 walks canonical BINAIR01 packages and returns bounded function
header and body ranges. The fresh-pair linker resolves imports, extracts
call edges directly from serialized expressions, computes reachability,
and relocates the selected encoded bodies using native Bina operations.
It assembles the closed package without the previous Rust AST relocation
and canonical reserialization path. The original Rust checked decoder
still validates input and output, and the host still owns module manifest
parsing, identity maps, output assembly, and process/file IO. The new
ranges module shares package writer helpers to fit the existing compiler
and emitter input limits. The ARM64 macOS paired rebuild passed three
generations with byte-identical executables in 89.64 seconds.

### Encoded import records (BEMIT14)

Operation 22 with mode byte 1 returns the original bounded import records
from BINAIR01, including identities, module aliases, names and signatures.
The raw linker uses these records for symbol resolution rather than reading
import fields from the checked AST. Empty mode retains function ranges;
BEMIT13 retains its previous import fallback. The paired three-generation
regression passed in 91.73 seconds after consolidating dispatch to fit the
self-compiler budget. Rust still checks packages, decodes the returned
record frames, manages identity maps and orchestrates the rebuild.

### Native-link acceptance without compatibility fallback

Run the paired rebuild with `bootstrap-standalone-rebuild --trust-native
<sources> <compiler.native> <emitter.native> <scratch> <new-directory>
--require-native-link` to make the raw native linker mandatory. This rejects
an older emitter or an unavailable native linker operation instead of taking
a Rust compatibility route. The existing command remains compatible with
older locally trusted artifacts when the flag is omitted. The ARM64 paired
rebuild regression uses this mode for its second and third generations and
compares both binaries byte for byte. This gate does not remove the Rust
host's file/process I/O, package checks, or orchestration.


The paired rebuild now looks up the two native entry points using their
fixed Bytes ABIs and the emitter's existing typed symbol-table operation.
Missing, ambiguous, and ABI-incompatible entries fail; no new bytecode is
added to the emitter. Strict acceptance requires this native lookup. The
host still prepares files and schedules the overall rebuild.

The raw linker now sends its linked headers, export, and already-relocated
body fragments through the existing native package writer. Bina writes the
canonical record stream, including the final zero expression; Rust supplies
the sequence and validates the result independently. Large raw fragments
use bounded chunks, and the writer batches small records rather than
starting an emitter call for every identity. This does not make the
file/process orchestration self-hosted.

Before compiling the fresh source pair, current emitters select the source
modules reachable from each root using the same native graph policy used by
the linker. The host checks the declared graph is closed under the returned
selection and then verifies the compiled modules' actual imports, so an
incomplete plan cannot silently omit a dependency. Older emitters still
compile every listed source. This moves module selection, not file I/O or
process execution, to Bina.

Source recipes are enumerated without opening files. The current native
plan limits which recipes the host reads and compiles, including the
multi-file lexer recipe. A deliberately missing unused recipe is covered
by a regression check. Seed builds and legacy emitters retain eager
selection; the host still performs the necessary bounded reads.

Standalone compiler and emitter calls now send an input frame straight to
stdin and concurrently drain bounded stdout. They no longer create or
reread a scratch file for every invocation. The host still starts the
trusted child and checks its exit, and scratch directories are retained as
working directories. The pipe regression covers a full 64 KiB binary frame
and rejects oversized output.

A paired rebuild probes the emitter protocol once per trusted emitter
instance. Later linker and packager decisions reuse the version rather
than starting another process just to rediscover it; a changed executable
invalidates the cached identity and stops the rebuild. This changes
transport overhead, not native artifact bytes or the host boundary.

Paired standalone publication uses the entry signature already returned by
the native emitter to pick the executable wrapper's argument count. The
host no longer repeats the compiler and emitter arities as separate build
constants. The wrapper still rejects zero or more than eight parameters,
non-Bytes parameters and non-Bytes results; older emitter protocols derive
the same signature from checked IR. This does not move the build order or
filesystem publication out of the host.

For a paired rebuild the preceding Bina emitter now returns the order of the
two independent targets in two trailing bytes of its BEMIT14 descriptor. It chooses
emitter then compiler; both consume the previous generation. The host checks
that the reply orders both targets exactly once and follows it for rebuilding
and emitting the images. Earlier emitters can still use the old
compiler-first order if the descriptor has no order bytes. There is no second
source manifest. The host still maps the two target IDs to checked recipes,
performs file and process operations, and publishes validated outputs.

During native paired rebuild, standalone source files are passed as opened
stdin descriptors instead of being copied into Rust strings and written
back through a pipe. The host still opens each selected path, rejects
non-regular or oversized files, and validates each compiler output. The
native filter bounds bytes read and its lexer rejects invalid UTF-8. The
composite lexer still uses the host's source assembly and the existing pipe.
This removes redundant source copying, not host file-open/process duties.

The ARM64 macOS native compiler can now open one explicit regular source
path itself: `compiler.native path/to/source.bina > source.bpk`. Without
a path it still reads stdin. The native launcher rejects non-regular
paths, failed opens, and inputs exceeding its read bound. The paired
acceptance compares the two invocation modes using the third-generation
compiler. Paired rebuild recognizes the path-capable compiler itself and
passes paths for normal source files. Older compilers keep the descriptor
route, and the combined lexer still uses piped stdin. An error opening a
source on the native route is reported, not retried through the host.
The host still selects the requested path, launches the compiler, and
validates the returned package.

On macOS ARM64, `compiler.native --handoff-compiler /path/to/trusted/compiler.native source.bina`
replaces the running process with the explicitly selected next compiler. It
forwards a single input path, no extra options and an empty environment,
with no shell. It requires an executable you already trust and does not
confer any additional authority. The paired acceptance tries this between
two native generations and compares the compiled sample against
direct invocation. The complete rebuild still uses the Rust coordinator.

New BEMIT14 descriptors provide a four-step paired build plan instead of a
target order alone. Bina now orders compilation/linking and image emission
separately. The current plan finishes the emitter image before building the
compiler image; both still depend only on the preceding generation. The
coordinator rejects unknown or repeated steps and emission before linking;
it publishes only once both images have been checked. Legacy descriptors
retain their former order. The host still owns process I/O and executes each
planned action rather than choosing the order.

Use `bootstrap-standalone-rebuild --trust-native ... --require-native-plan`
to require both native linking and an explicit four-step native phase plan.
Older target-order descriptors or a missing plan cannot silently pass this
mode; the ordinary and `--require-native-link` modes retain compatibility.
The three-generation regression requires the strict plan in both rebuilds,
including one via the CLI. A passing strict plan does not remove the host's
remaining process and filesystem effects.

BEMIT15 also resumes its plan from the completed step prefix. After each
successful action the adapter sends the acknowledged prefix and asks Bina
for exactly one next step. The adapter checks that it matches the validated
plan, and publishes only after Bina confirms completion. Wrong, repeated or
too-long progress is rejected by the native emitter. BEMIT14 keeps the
previous static-plan path. BEMIT15 exposes only the already-used chunked
emission operation (5); individual legacy stage requests remain usable
through older emitters. Rust still executes each action, including the
underlying I/O; this is a request/acknowledgment boundary, not host-free
rebuild.

On macOS ARM64, `compiler.native source.bina new-package.bpk` writes its
compiled package from the native program, without stdout redirection.
It opens the destination exclusively only after compilation produces a
nonempty package; it refuses existing destinations and attempts cleanup
if the write or close fails. This is not the paired release publication
transaction, which remains in the host. Acceptance compares native output
with stdout and checks both the overwrite and malformed-source cases.

The ARM64 macOS paired rebuild can ask the previous generated compiler to
write each finished Mach-O executable directly into a private staging
directory. The writer reads a bounded (1 MiB) stream, requires Mach-O magic,
creates the destination exclusively with owner-only executable permissions,
and writes no file for invalid or oversized input. The host synchronizes the staged files and asks a supported previous
compiler to publish them with one no-replace directory rename.
Older trusted compilers without the writer marker keep the previous host
writer; a failure from a supported native writer is never retried in Rust.
The intermediate writer ABI continues to use the legacy host rename; the
newer ABI invokes the native rename and never retries it in the host. The
host still launches processes, assembles the final executable image and
coordinates staging and synchronization; this is not a host-free rebuild.

Generated macOS ARM64 compilers also expose
`compiler.native run-compiler /path/to/trusted/compiler.native source.bina [output.bpk]`.
Unlike the replacement handoff, this mode starts the child and waits for it.
The child receives its executable path, source path and optional package
destination, with inherited standard streams and an empty environment.
Provide the package destination for checked compilation: invalid source or
an existing destination fails without writing an output file. A normal exit code is returned
unchanged; spawn errors and signal termination return 125. This primitive
does not yet run the full paired rebuild.

The ARM64 macOS paired rebuild uses native batches for selected ordinary
source files. One native supervisor starts and waits for the compiler for
each source/output pair (up to 64 per batch) and stops on the first failure.
The host supplies paths derived from the existing source recipes and Bina's
dependency selection; there is no new manifest. Packages are checked in
private scratch and discarded on failure. The lexer uses three ordinary source modules with declared imports, so
it runs in the same native batches instead of being synthesized in Rust.
Rust still coordinates the outer link and emission phases.

The seed emitter can now process a checked linked IR package larger than
65,534 bytes. The host validates the complete package once and indexes its
encoded bodies. The Bina scanner and lowering stages receive one bounded body
window at a time, retaining the original function order and call IDs. The
prefix stage receives the original tables and main body, and uses the
fragment lengths for its offset table. Input-window, single-function, total
machine-code and other existing limits remain enforced. The regression
recreates the 65,597-byte linked emitter and runs the resulting executable.
BEMIT16 also exposes the individual emitter stages so a standalone paired
rebuild can use the same validated function windows. Small packages keep
the existing combined chunk operation; older standalone emitters still
reject oversized inputs explicitly. The oversized regression rebuilds both
executables after deleting the seed directories and compares them byte for byte.

The standalone regression also exercises the BEMIT16 path on the same
enlarged source fixture. With the window capability withheld, the resulting
standalone linked unit is rejected at 66,400 bytes; with it enabled, the
regression rebuilds both executables and checks exact equality. The internal
`emitter_windows.bina` module keeps emission separate from dispatch and
uses the existing driver through a declared dependency.

BEMIT17 combines page assembly and its first 512 bytes of SHA-256 processing
in one bounded native request, then accepts up to 512 bytes per follow-up
request. Older emitters use the existing 256-byte requests. Apart from the
shared hash setup, this reduces the per-page requests from 18 to 9 without
altering the executable bytes or the standard digest. The native regression
compares a complete digest with the reference and rebuilds both executables.
Rust still advances the page requests and assembles the final file.

New macOS ARM64 stage executables support a resident session as an alternative
to the original one-request command. The caller starts the emitter once, sends
a bounded request at a time, and reads a length-prefixed reply. EOF between
requests ends the session cleanly; malformed or truncated requests fail closed.
The paired rebuild uses this mode when the trusted emitter carries the session
marker. Older emitters still use one process per request. Rust still starts the
emitter once and coordinates the other rebuild effects.

The transitional `bootstrap-standalone-phase --trust-native` worker performs
only one numbered paired-rebuild operation in a private workspace with an
existing `ready` directory. Link operations write bounded checked packages;
emit operations require the corresponding package and stage the resulting
executable in `ready`. No invocation chooses the next operation or publishes
the pair. This isolates the Rust effect worker; it does not yet replace it
with a host-free native rebuild.

On macOS ARM64, the generated emitter also accepts
`rebuild-phases <trusted-worker> <sources> <previous-compiler> <workspace> [output]`.
It asks the Bina continuation for each phase, starts the explicit worker
without a shell, waits for success, and confirms that the plan is complete
after four distinct operations. It stops immediately on worker failure. With an output path it publishes
`workspace/ready` with one exclusive rename after all four phases succeed.
The strict rebuild CLI selects that path for capable emitters and retains
the old strict loop for compatibility. The worker currently performs the underlying effects in Rust; the native
supervisor owns the outer loop but this is not yet Rust-free self-hosting.

A capable native emitter also supports `package-machine`: stdin contains
a little-endian 32-bit machine-code length and arity, followed by exactly
that many instruction bytes. A successful reply is the completed Mach-O
image. The native stage chooses its layout, consumes code one page at a
time, gets each standard page digest from the existing Bina operations,
and emits the ad-hoc signature. The adapter discards replies from failed
processes; the native phase worker still links and lowers the checked IR
before packaging, and the existing staging rules still protect publication.

The native `emit-machine` entry accepts one checked package of at most
65,534 bytes and an export name. It asks the Bina emitter for the export's
signature and advances its existing chunk state internally, returning the
signature followed by complete machine code. The native entry bounds the
returned machine code and rejects malformed or truncated requests. A
capable normal rebuild uses this path instead of iterating emitter chunks
in Rust. Larger linked packages still use the checked per-function window
adapter; removing that adapter and the linking work are separate tasks.

On stage ABI 7, `emitter.native emit-machine <linked-package-file> <export>`
accepts the raw contents of a regular linked-package file (at most 65,534
bytes) without the framed stdin adapter. It emits the same signature and
machine code as the ordinary `emit-machine` request. This is the bounded
machine-emission interface for trusted local build artifacts, not a replacement
for full package semantic validation or a single-command executable builder.
The existing `package-machine` interface still packages that machine code
separately. The framed/windowed path remains available for oversized input.

On stage ABI 8, `emitter.native emit-executable <linked-package-file> <export>`
combines bounded file emission with the existing packager for the same
Bytes-only export shapes as `package-machine`. It writes the complete Mach-O
image to stdout only after generation and packaging succeed. There is no
intermediate file. This command still takes trusted regular linked files of
at most 65,534 bytes; it does not run the linker or replace semantic validation.

Stage ABI 9 accepts a final `--arena` on `emit-executable`, selecting
the same input arena as the existing strict rebuild. The transitional phase
worker passes a private linked file directly to this command when it fits;
old emitters and oversized input retain the existing path. If the selected
native command fails, the worker reports its failure without falling back or
creating a staged executable.

Stage ABI 10 lets the rebuild supervisor run an ordinary emit phase
without the Rust worker. After checking a regular linked file fits the
bounded file mode, it invokes Bina to generate, exclusively create, and
sync the complete staged executable. Existing files are not overwritten
and a failed emit is not retried through Rust. Only after both tools are
ready does the supervisor publish the pair. Link phases and oversized
packages retain their existing worker.

Stage ABI 11 adds `emitter.native scan-linked-window <linked-package-file>`.
The request on stdin is an eight-byte little-endian offset followed by one
mode byte: 3 for the directory boundary, or 2 for complete expression ends
in the current window. The emitter opens the regular file, seeks, and reads
at most 65,533 bytes before calling the existing Bina scanner. Output matches
the corresponding in-memory scan; a body-window reply of just byte 2 means
no complete expression fits. For a private staged oversized package, the
rebuild worker uses this entry for the directory boundary on ABI 11 or later
and fails if that scan is invalid. The worker still validates the full
program and streams the emission frame. On ABI 12, scan mode 5 also reads
checked body windows directly from disk. Its offset and mode are followed
by the window length and call-table length as little-endian u16 values,
then the table. It uses the same Bina call/signature checks as the earlier
in-memory scanner. Rust still chooses window offsets and sizes and
performs full semantic validation.

The linker writes a Bina-generated function directory directly into the
linked output after the package counts. It does not send the completed
directory back through the record writer as a raw byte record. Older
linkers still use the existing per-record path.

Stage ABI 13 adds `emit-machine-windows <linked-package-file>`. Its input
keeps the existing root and export frame, then carries the first body
offset and the ordered body lengths instead of the body contents. The
emitter opens and reads those functions directly from the staged file;
Rust still validates the package and supplies the root and window plan.

Stage ABI 14 sends the directory length before the entry function bytes
instead of sending the directory and then seeking past it. The emitter
reads the directory and then the function bodies from one staged file
cursor. Rust still supplies the entry body and window plan and runs the
complete semantic checks. ABI 13 keeps its original request format.

Compiler writer ABI 5 adds a bounded package mode (`write-executable p <file>`) for staged
linked packages. When supported, the linker worker writes via the previous
native compiler and atomically installs the staged file without overwriting.
Older compilers and packages beyond the 1 MiB raw writer limit retain the
host writer; a selected native write failure is not retried through Rust.

Stage ABI 15 replaces the entry bytes with their file offset. The
emitter reads the entry before preparing emission, then seeks back to
the first body. The emission request contains only metadata and the
export name; all package bytes come from the staged file. Rust still
validates the package and provides the ordered body lengths.

The next native stage ABI also accepts oversized linked input for
`emit-machine`. The checked adapter indexes the original IR once and
streams the unchanged header/main and ordered length-prefixed bodies in
one request. The emitter advances function windows, collects fragments,
and emits the original function table layout itself. It checks that each
window is consumed exactly and that the stream ends after the declared
function count. Previous emitters retain their existing function-window
adapter. The checked host still validates and indexes the input before
launching this mode.


### Rust-free rebuild acceptance

On macOS ARM64, run:

```sh
BINA_VERIFY_RUST_FREE=1 cargo test --locked -p binary-grammar-exp \
  --test bootstrap_pipeline -- --ignored --nocapture
```

This opt-in check prepares the ordinary and unchanged oversized seed pairs,
then runs their native supervisor with an empty environment and a worker
that records and refuses every phase request instead of running Rust. Each
fixture must produce three generations of byte-identical compiler/emitter
pairs. Failure reports the first rejected phase; the gate must pass before
claiming Rust-free self-hosting. The default regression suite still exercises
the compatible Rust-backed path. The standalone compiler/emitter pair and
oversized emitter fixtures are separate opt-in research checks. As of
2026-12-24, both fail the bounded 512 KiB ARM64 machine-code unit limit
(BEMIT17). Run them without the environment variable to diagnose the
Rust-backed standalone build; run the command above for the strict Rust-free
gate. Neither failure is waived or counted as a pass. Do not raise the limit
without coordinating image validation, native transport, Mach-O layout and
signature bounds. See [the current compiler boundary](decision/compiler-boundary.md).


`link_target_plan.bina` is an independently compiled and executed prototype
for the bounded local/import target table. It is not included in the emitter
image. The previous Bina compiler compiles it in the same native batch as
the selected modules when batch compilation is available. The worker uses
its output for module target tables of up to 254 records. Older snapshots
without the source or file-emission capability, and larger tables, retain
the existing path. Once the helper is selected, rejection does not fall back. Eligible module
tables are processed in bounded batches, and a malformed table rejects the
whole batch rather than yielding partial bindings.
The helper also computes reachable functions and their dense numbering
together for graphs within its input window. The worker validates the
returned numbering and closure before use; large graphs keep the previous
emitter path. The helper also rewrites target IDs in bounded function bodies;
a missing target or malformed body is rejected. When a whole link job fits
the input and output windows, the helper rewrites all bodies and assembles
the final package in one call, with no partial results. Dense jobs send the
numbering table once; Bina derives each function's relocation map itself. If the complete linked
package fits the native output window, the helper assembles it in a single
request, including its directory and deterministic root. When only the
framing fits, the helper emits the prefix and root trailer and the host
inserts the previously relocated bodies without re-encoding them. Older
workers and larger directories retain the chunked writer. Rust still
orchestrates the link and fully validates the assembled packages.


The fresh raw linker requests initial function ordinals from the native
allocator in bounded batches. Module identities can coincide across source
files; the host preserves module ordering, verifies returned IDs and
associates each native ordinal with its originating module and function.


The independent module-material reader consumes ordinary compiled source
packages directly. It returns function identities, directory and body ranges,
and raw import records together. The host checks the result against its
semantic loader while the link orchestrator is migrated. Earlier source
snapshots without the reader retain the established emitter scanner.


For bounded fresh modules, the independent binding planner accepts the raw
imports, declared alias-to-module edges, and checked export tables. It
resolves every typed import itself and returns the concrete target module
and function identity. The host retains package verification and checks
the reply's declared dependency and identities; unsupported larger frames
and older snapshots retain the existing per-target lookup path.

The independent Bina import binder also accepts a bounded whole-unit batch: one shared export table followed by each selected module’s raw imports and declared alias rows. Any malformed module rejects the entire batch; oversized frames retain the checked per-module path. This is native import binding, not a Rust-free rebuild-phase driver.

The bounded whole-link job transfers all function rows, bodies and native bound call records, including unreachable ones, to the standalone Bina whole-link planner. This planner constructs the reachability request (0xfff8), then turns the native dense result into the selected relocation and assembly job (0xfff7). The existing target linker performs dense reachability, relocation and assembly; the host only transfers these frames. Separate executable sources preserve the compiler token budget without duplicating graph or assembly algorithms. Host-side collection and full semantic verification remain; larger units continue through the checked windowed path.

Current standalone rebuilds use the explicit rebuild_compiler.plan and rebuild_emitter.plan source recipes. The previous Bina compiler and emitter build rebuild_recipe_plan.bina, which parses the target recipe into bounded length-prefixed records before the source batch runs. The host still verifies names, file paths, dependency integrity, and the link result. Old source bundles without this helper retain the legacy recipe. These manifests give a future Rust-free phase driver the same declared graph without depending on host hard-coded tables.

The BINAWR06 filter supports load-compiler-plan: a regular file containing a one-byte job count (1–64) followed by NUL-terminated absolute source/output pairs, bounded to 65536 bytes. The native supervisor validates the entire frame before spawning any child; it then uses its existing sequential spawn/wait path, rejecting failures and preserving exclusive output creation. The current rebuild uses this native file-driven batch for supported preceding compilers and retains the older argv interface for older versions/oversized plans. The full Rust-free link-phase worker remains unfinished.
