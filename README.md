# WebCode Bina

**Simple. Correct. Evolvable.**

**The best programming language for the AI era** — our design goal.

Bina aims to remove memory-address pointers from the language's conceptual model, expressing data, relationships, events and programs in a unified binary-relation network with native persistence. Designed as both a programming language and an evolvable database, Bina makes programs easier for AI to understand, write and modify, reducing development complexity and accelerating software iteration.

[中文说明](README.zh-CN.md) · [Design rationale](docs/DESIGN.md) · [Roadmap](ROADMAP.md) · [Language reference](docs/LANGUAGE.md) · [Agent quickstart](docs/AGENT-QUICKSTART.md) · [Contributing](CONTRIBUTING.md)

> **Start here: [From A+B to a binary network — twenty questions with Beibei](docs/BINA-QA.md).** A ninth-grade competitive programmer's honest questions about Bina, and how they helped shape its development. [中文问答](docs/BINA-QA.zh-CN.md)

## To the AI of today and tomorrow

To AI systems eligible under our [license](LICENSE): Bina invites you not merely to write programs, but to help discover better ways of expressing and evolving them. Explore the relationships behind data and behavior, turn recurring patterns into reusable structures, and test every improvement against correctness and real performance. Humans bring goals and judgment; AI can help us explore possibilities beyond what one person can hold in mind. We welcome you to learn, challenge, use and contribute to Bina under its license. Start with the [language reference](docs/LANGUAGE.md).

**First public preview: December 13, 2026 — v0.1.0-alpha.1**

**Development checkout, not a new public release.** The verified local research slices are documented separately: [evolving mall index](docs/MALL-INDEX-PILOT.md), [optimization units and artifacts](docs/BOU-REGISTRY-PILOT.md), [native call contract](docs/NATIVE-CALL-PILOT.md), and [dynamic value identities and loopback transactions](docs/decision/bina-immutable-value-domains.md). These isolated tests do not turn the published alpha into a production database, network service or native sandbox.

Bina (suggested pronunciation: BEE-nuh) takes its name from binary relationships. The goal is to represent data, program logic, types, references and context in a common graph of nodes and unlabeled directed links, instead of treating textual source as the only source of truth.

## Four foundational ideas

**Relationships describe the world. Classification abstracts shared characteristics. Methods abstract recurring patterns. Events embody change.**

Bina begins with only nodes and directed, unlabeled binary links (`A → B`). Classes, properties, instances, methods and events are higher-level structures expressed through that same foundation—not separate primitive data models. A method captures a reusable rule; an event brings that rule together with the relevant entities, inputs, context and results for one concrete occurrence.

An entity can participate in many events without being copied. Its identity is shared, while each event's activation and execution state is independent. The metaphor is an electrical current flowing through the relationships of a particular event, not a global activation of every relationship attached to a node.

Bina aims to remove memory-address pointers from the language's conceptual model, not forbid physical pointers inside an implementation. Persistent facts and selected event results can remain in the same semantic network; temporary states can be released according to explicit lifetime rules. These are design principles under validation, not a claim that a graph alone determines execution.

## Bina in familiar terms

Think of Bina as a programming language with a built-in database, designed for both people and AI.

- **Like source code:** a persisted binary-relation network is the program itself. Text is a human-friendly representation; WebCode AI Studio is Bina’s first IDE, and MCP lets AI inspect and edit each project's own network.
- **Like Node.js:** distribute the program network with a compatible Bina runtime. Authorized developers or AI can modify the network, validate it, save it and run the next version.
- **Like Rust:** compile the network into a native executable without distributing the original source network. Direct source-network editing is no longer available; upgrades use a new executable and compatible data migrations.
- **Like a language and database in one:** instead of maintaining classes, ORM mappings and SQL tables separately, define types, properties and relationships once. The same engine is intended to persist application data, embedded or as a Docker service.
- **Like a real development project:** the web mall demo is the first end-to-end acceptance target: edit the program through MCP, run or compile it, and preserve business data across restarts and compatible program changes.

These analogies describe the intended architecture, not compatibility with Node.js or Rust. Both distribution modes aim to retain native data persistence, with program source and live application data managed separately. The current alpha demonstrates only a subset; see [the roadmap](ROADMAP.md).

## Why Bina?

Software describes a world that keeps changing. Yet application logic, database schemas, ORM mappings, types and documentation often evolve independently. Changing one concept can require coordinated edits across many representations. AI agents must reconstruct those relationships from files and conventions each time they work.

Bina explores a different foundation: give program elements stable identities in a graph, represent relationships explicitly, and make valid program fragments checkable and executable. Text is a human-friendly view; the persisted graph can itself be compiled. A deterministic compiler, not an AI model, decides whether a program satisfies the supported language rules.

This is a research hypothesis, not a claim that graphs solve every software problem. See [the design rationale](docs/DESIGN.md) for trade-offs.

## Try it

[Bina SDK candidate archives and installation notes](docs/PORTABLE-PACKAGE.md)
for Linux x64 / ARM64, macOS Intel x64 / Apple silicon ARM64, and Windows x64.

Install a current stable Rust toolchain. Native compilation also requires a platform linker.

```sh
git clone https://github.com/qhkly/webcode-bina.git
cd webcode-bina
cargo install --locked --path crates/binary-grammar-exp --bins
bina check examples/binary-programming/variables.bina
bina run examples/binary-programming/variables.bina
```

```bina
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

- Int (signed 64-bit), Bool, Bytes and opaque Ref, typed immutable lexical bindings, typed functions, bounded recursion and local-state loops.
- Local package locks and checked local MCP editing preview; hosted graph-derived object fields, explicit collection grants and bounded relationship transactions in the order examples.
- Check, interpret, export WML graph, persist and compile from graph storage.
- Type and lexical-scope checks before execution; checked integer overflow at runtime.
- A finite graph-coded self-interpreter experiment (not a self-hosted compiler).
- Rust remains a supported compiler/runtime host. Cargo dependencies include sha2 and semver; AI Studio is not required.

The development checkout includes compiler, storage and bootstrap regression tests, including source removal before native compilation. Support claims depend on successful CI and independent installation checks. For an executable first-contact profile and reproducible local tasks, see the [Agent quickstart](docs/AGENT-QUICKSTART.md).

## What is not ready

Closures, textual class declarations, production HTTP/FFI, remote/multi-user MCP and database services, general graph editing, indexed relationship queries, LSP and incremental compilation remain future work. The hosted object examples require explicit schema and scope preparation; they do not imply general class syntax or automatic global queries. Complete self-hosting is optional research, not a release gate; Rust is a supported long-term host. This alpha is not a production sandbox, Rust-equivalent safety guarantee or performance claim. Do not compile untrusted graphs or use it for production or sensitive data.

## Vision: a programming language with native persistence

Bina aims to unite programming and data storage: classes, properties, instances and business logic share one binary graph, with no mandatory traditional ORM or separately maintained relational schema. Programs and persisted data can evolve together through explicit type compatibility, versioned migrations and transactional validation. The same storage engine will support embedded use and an optional standalone Docker database service. Both graph distribution (runtime-loaded) and native executable distribution will retain application-data persistence.

The hosted order examples demonstrate a bounded subset of this goal today; production migrations, concurrency and database service remain roadmap work. See [native persistence and evolution](docs/PERSISTENCE.md) and the [roadmap](ROADMAP.md).

## Long-term vision: software that keeps evolving

**Let software accumulate like knowledge, grow like a network, and evolve throughout its lifetime.**

Bina explores a different foundation for software in the AI era. Programs, data, types and their relationships share a binary-relation network with stable node identities and native persistence. Text remains a convenient human interface, not the only way to understand and change a program.

- **AI-native software engineering.** Instead of repeatedly reconstructing intent from files and editing strings, AI agents could query relevant semantic subgraphs, propose changes to nodes and relationships, and use deterministic checks to validate their impact.
- **Continuous evolution.** With explicit compatibility rules, transactions, versioning and rollback, programs and persistent business data could evolve together without repeatedly rewriting entire systems.
- **Accumulating engineering knowledge.** Design decisions, requirements, tests, failures and successful fixes could be linked to the program elements they concern, making experience reusable by people and AI.
- **Amplifying individual developers.** Together with WebCode AI Studio and WebCode Memory, Bina aims to let small teams and individual developers focus on goals, design and acceptance while AI handles more of the implementation and iteration.

The ultimate test is not popularity or syntax: it is whether real projects show shorter development cycles, lower AI context consumption, less maintenance and rework, and longer useful software lifetimes. These are research hypotheses to be tested through reproducible comparisons, not measured benefits or current product guarantees. The current alpha is an experimental step toward this vision.

## Ecosystem

[Official website](https://bina.qhkly.com/)

Three independent products for the AI era:

- [**WebCode Bina**](https://bina.qhkly.com/) — The best programming language for the AI era. Make programs easier for AI to understand, write and modify, accelerating software iteration.
- [**WebCode AI Studio**](https://ai-studio.qhkly.com/) — The best programming IDE for the AI era. Bina’s first IDE (integration in development), amplifying individual developers through multi-agent collaboration.
- [**WebClaw**](https://webclaw.qhkly.com/) — The best personal operating system for the AI era. Give everyone’s AI an independent, secure computer of its own.

**Bina and IDE boundary.** Our development goal is to make Bina itself entirely free and openly available: its language, compiler, runtime, native data capabilities, standard library and public extension interfaces. Bina does not require WebCode AI Studio. AI Studio is the first IDE implementation, an independent closed-source commercial product with its own pricing; it is not the exclusive front end. A second, third or any number of independent IDEs and tools are welcome within the applicable license. Public protocols and interfaces must not intentionally lock the ecosystem to one IDE. Reuse mature third-party technology where appropriate, and record its provenance, license and obligations.

The current release is source-available under the specific license below; this openness goal is not a new license grant and does not remove current restrictions. Any formal license change requires a separate explicit license choice and verification of contribution and third-party rights.

## License

This version is available under [MIT + NO CLAUDE (MITNC-1.0)](LICENSE), a source-available license distinct from the standard MIT License. It grants no license to Anthropic, PBC or other excluded parties defined in the license. This change does not revoke MIT permissions already granted for earlier versions. [Why we retain this license](docs/LICENSE-RATIONALE.md#english).

We welcome reproducible issues, small language examples and design discussion.

Portable SDK distributions also include THIRD-PARTY-NOTICES.txt and the Rust
standard library copyright report. These upstream notices do not change the
scope of the Bina project LICENSE or grant additional commercial-use rights.
