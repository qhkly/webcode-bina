# Local Bina network MCP (experimental)

Build the runtime and import a project into a fresh store:

```sh
cargo build --locked -p binary-grammar-exp --bin bina
mkdir -p networks
target/debug/bina store examples/order-system/order.bina networks/order
node tools/bina-mcp.mjs target/debug/bina networks
```

Configure an MCP client's stdio command as node, arguments as absolute paths to tools/bina-mcp.mjs, bina executable, and a dedicated authorized networks directory. No third-party Node packages are required. Node >=22 is recommended. This preview assumes a trusted local filesystem and local user; not a remote or multi-user service.

Tools: network_list, network_inspect (query, offset, limit), network_check, network_propose_integer (statement and expected_object decimal IDs, value, fresh candidate name), network_run. Network names are restricted and directory traversal and top-level symlink aliases rejected. Internal store files must be trusted; do not mount untrusted stores. A proposed change creates a separate checked snapshot; the original and other networks are not overwritten. IDs only identify nodes within the named snapshot, not globally. Expected-object check is not a full revision CAS; do not concurrently mutate source stores. Runtime pure subset only; no network or external side effects.

The acceptance test starts a real stdio JSON-RPC MCP server, initializes, lists tools, inspects an order literal, creates a new graph replacing payment 5997 with 5996, checks and runs both snapshots. Original returns 5997, candidate rejects with -1; separate recursion project still returns 120. Invalid path, stale edit, existing target and (Unix) symlink alias are rejected.

```sh
node --test tools/tests/mcp.test.mjs
```

Future: SDK structured fact types, persistent revision identifiers, arbitrary typed graph patches with transaction review, program and state isolation, managed lazy loading, scoped grants and AS99 integration. Do not expose this preview to remote or untrusted actors.

### Checked edits to a single-file network

For local trusted projects, `bina store-file <program> <new.bnet>` creates a
checksummed final-state file. The existing directory format remains supported.
MCP `network_inspect` returns a SHA-256 revision for a .bnet file, derived
from the exact bytes inspected. `network_commit_integer` accepts the network
name, revision, statement ID, expected object ID, and new integer as decimal
strings. The compiler checks the edited graph before it replaces the file.
The storage layer compares the full original bytes while holding its
cooperating-writer lock; a stale revision or busy writer fails without
overwriting the other edit. Reinspect after a successful commit.

Formal integer edits replace the existing object link, keeping the statement
identity and avoiding an appended supersession history. The existing proposal
tool still writes a separate candidate and never overwrites the original.
Unreferenced literal nodes are not yet garbage-collected. The transport
currently reloads for each call; persistent editing sessions, general patch
transactions, package management, and actual AS99 integration are not yet
implemented. This is not a sandbox for untrusted filesystem writers. All
writers must use the same canonical local path and guarded save API, leaving
the sidecar lock in place. Crash/power-loss durability across platforms has
not been established.
