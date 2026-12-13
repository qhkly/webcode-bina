# WebCode Bina

**Simple. Correct. Evolvable.**

A graph-native experimental programming language for humans and AI.

[中文说明](README.zh-CN.md) · [Design rationale](docs/DESIGN.md) · [Roadmap](ROADMAP.md) · [Language reference](docs/LANGUAGE.md) · [Contributing](CONTRIBUTING.md)

**First public preview: December 13, 2026 — v0.1.0-alpha.1**

Bina (suggested pronunciation: BEE-nuh) takes its name from binary relationships. The goal is to represent data, program logic, types, references and context in a common graph of nodes and unlabeled directed links, instead of treating textual source as the only source of truth.

## Why Bina?

Software describes a world that keeps changing. Yet application logic, database schemas, ORM mappings, types and documentation often evolve independently. Changing one concept can require coordinated edits across many representations. AI agents must reconstruct those relationships from files and conventions each time they work.

Bina explores a different foundation: give program elements stable identities in a graph, represent relationships explicitly, and make valid program fragments checkable and executable. Text is a human-friendly view; the persisted graph can itself be compiled. A deterministic compiler, not an AI model, decides whether a program satisfies the supported language rules.

This is a research hypothesis, not a claim that graphs solve every software problem. See [the design rationale](docs/DESIGN.md) for trade-offs.

## Try it

Install a current stable Rust toolchain. Native compilation also requires a platform linker.

```sh
git clone https://github.com/qhkly/webcode-bina.git
cd webcode-bina
cargo install --locked --path crates/binary-grammar-exp --bin bina
bina check examples/binary-programming/variables.bina
bina run examples/binary-programming/variables.bina
```

```rust
fn main() -> Int {
    let x: Int = 40;
    let y: Int = 2;
    x + y
}
```

Expected: `OK: Int` and `42`. Export the graph, persist it, then compile **from the store**, without the original source:

```sh
bina graph examples/binary-programming/variables.bina
bina store examples/binary-programming/variables.bina demo-store
bina build demo-store demo
./demo
```

On Windows use `bina build demo-store demo.exe` and `.\demo.exe`. Use a fresh store and output path. Native output is a standalone executable for the host platform; the compiler currently uses rustc as its backend.

## What works today

- Int (signed 64-bit), Bool, typed immutable lexical bindings, shadowing, arithmetic, equality and conditional expressions.
- Check, interpret, export WML graph, persist and compile from graph storage.
- Type and lexical-scope checks before execution; checked integer overflow at runtime.
- A finite graph-coded self-interpreter experiment (not a self-hosted compiler).
- No third-party Cargo dependencies in this preview.

Verified locally on macOS ARM64: six compiler integration tests and six bootstrap tests, including source removal before native compilation. Linux and Windows CI is configured; support claims depend on successful CI and independent installation checks.

## What is not ready

General functions, closures, classes, mutable state, package manager, HTTP, FFI, MCP, LSP, graph editing, incremental compilation and complete self-hosting are roadmap items. This alpha is not a production sandbox, Rust-equivalent safety guarantee or performance claim. Do not compile untrusted graphs or use it for production or sensitive data.

## Vision: a programming language with native persistence

Bina aims to unite programming and data storage: classes, properties, instances and business logic share one binary graph, with no mandatory traditional ORM or separately maintained relational schema. Programs and persisted data can evolve together through explicit type compatibility, versioned migrations and transactional validation. The same storage engine will support embedded use and an optional standalone Docker database service. Both graph distribution (runtime-loaded) and native executable distribution will retain application-data persistence.

This is a roadmap goal, not a feature claim for the current alpha. See [native persistence and evolution](docs/PERSISTENCE.md) and the [roadmap](ROADMAP.md).

## Ecosystem

Bina's language, compiler, runtime, necessary graph storage, standard library and public extension interfaces are intended to be open. WebCode AI Studio is a separate commercial IDE; using it will not be required. The current preview is MIT-licensed.

We welcome reproducible issues, small language examples and design discussion.
