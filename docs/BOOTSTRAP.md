# Bina: progressive self-hosting / 渐进自举

Status: Rust-hosted compiler, experimental. The graph is authoritative after import. The Rust host is a starting point, not a required implementation language forever.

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
