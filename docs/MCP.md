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
