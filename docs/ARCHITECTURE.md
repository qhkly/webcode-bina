# Architecture and open-source boundary / 架构与开闭源边界

## Network is the program

The persisted binary graph is the authoritative program. Its only structural primitives remain Node and unlabeled directed Link. Text and visual editors are views/importers. The graph can be operated independently of the execution engine, through an open SDK and MCP. Deterministic validation is required before running or compiling it.

```text
Human / AI Studio IDE          AI / MCP
         |                    |
         +--- graph SDK ------+
                   |
        isolated persisted networks
        (program + dependencies)
             |           |
        Bina runtime   compiler
             |           |
        execution     native artifact
```

Each project has an independent graph. Public or shared knowledge may be referenced using explicit network identity, revision and permission. No global graph loaded into memory by default, no merging by label alone, no implicit cross-project access. Distinguish program revisions from live application state; runtime writes must not silently change program logic.

## Public repository

Open the graph kernel, versioned persistence, load/unload, SDK, network query/edit/import/export, explicit versioned composition, language specification, validation, runtime, compiler, standard library, packages, CLI, MCP, test/debug and IDE protocols. A user must be able to develop and deploy without AI Studio. Share the same graph kernel with Memory through a documented compatible dependency, not duplicated implementations or required access to private memory.

Two release modes:
- Network distribution: immutable program snapshot and dependency lock, loaded by Bina runtime. Network format public; source disclosure is the publisher's choice.
- Native distribution: executable plus necessary runtime libraries/assets; no requirement to distribute the full original program graph. Application state remains separate. This is not a guarantee against reverse engineering.

## Closed AI Studio integration

AI Studio is a manager/editor, not the language runtime. It uses open graph SDK and MCP to select, mount, inspect, edit, compare, validate and unload project networks. Human GUI, advanced AI orchestration, multi-model collaboration, semantic discovery/merging assistance, visualization and UX can remain proprietary. Public Memory and project graphs are distinct authorities with explicit sharing. No private implementation/history/data in the public repository.

## Implementation order

1. Independently executable order demo and open project graph operations (see MCP.md).
2. Stable project/revision IDs, structured paged graph queries, bounded batch patches, conflict detection, immutable snapshots, transaction/rollback, dependency lock and lazy mount/unmount.
3. AI Studio real project integration using the same public interface. Keep old Memory UI intact. Test two projects, switching, authorization, unload, edit/validate/execute.
4. Complete order-to-mall acceptance (MALL-ACCEPTANCE.md): typed data, errors/state machine, durable transactions, composition, real local web app with synthetic payments, tests.
5. Both release modes, cross-platform fresh installs and benchmark evidence. No AI Studio or private Memory dependency.
6. Maintain a reliable Rust-hosted toolchain and preserve checked Bina compiler components. Further migration is optional, justified by concrete use or measured benefit; no Rust-free rebuild gate for the mall. See [compiler boundary](decision/compiler-boundary.md) and [bootstrap evidence](BOOTSTRAP.md).

Current preview is local stdio MCP, one explicitly supplied trusted directory and independent snapshots. It reloads a graph per command; not yet a managed in-memory cache or a production multi-user service. Edits limited to integer literal facts, no general arbitrary graph patches or cross-network composition yet. Node is only the MCP transport adapter, not required to execute Bina programs. Do not enable untrusted users or concurrent external directory modifications; no production sandbox claim.
