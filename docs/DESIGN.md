# Why WebCode Bina exists

**North Star:** [AI-native evolution](NORTH-STAR.md) · [中文](NORTH-STAR.zh-CN.md)

## Origin
The recurring difficulty is evolution: a class changes, its database representation changes, mappings and queries must follow, and the context needed to make a correct change is spread across code, schema, documentation and people. AI can help write code but repeatedly pays the cost of reconstructing context.

Bina investigates whether a persistent, recursive network of nodes and directed binary links can be a common representation for facts, types, programs, dependencies, and eventually their history. The underlying graph does not give links labels or attributes. Semantic roles are expressed through additional nodes and ordinary links. A graph fragment with a well-defined entry, scope and computation semantics can be lowered to an executable representation.

## The separation that matters
Graph storage is the authoritative definition after import, not the per-instruction execution engine. A compiler resolves references and checks types, then builds a typed executable representation. Ordinary runtime values can remain in memory; graph persistence is not required for every instruction. Development should favor rapid checking and execution; release builds should favor ahead-of-time optimization and distributable binaries. Both must agree semantically.

## Hard problems
- Explicit scope and identity: proximity in a graph is not lexical visibility. Capture environments, parameter order and control flow need precise rules.
- Evolution without silent breakage: versioned type contracts, deterministic binding and dependency invalidation.
- Cost: graph expansion, indexing, validation and compilation are not free. Benchmark against conventional implementations; do not claim graph-native execution is automatically faster.
- Safety: reject malformed or ambiguous structures. External effects, packages, FFI and MCP must cross explicit capability and approval boundaries. The current prototype is not a security sandbox.
- Self-hosting: a finite self-interpreter is evidence for expressibility, not a self-hosted compiler. Independent stage comparisons and reproducible builds are needed.
- Human and AI interfaces: readable text, graph browsing, diagnostics and stable machine interfaces must edit the same semantic representation. Round-trip editing is not yet implemented.

## Design principles
Small trusted core; deterministic semantics; no implicit AI in execution; explicit context; one authoritative graph; indexes and compiled artifacts are derived; correctness measured by tests, not marketing. We welcome competing designs and negative experimental results.
