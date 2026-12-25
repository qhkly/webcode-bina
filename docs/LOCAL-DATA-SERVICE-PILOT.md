# Independent local Bina data service / 独立本地数据服务试验

This is the first independent process proof under the [deployment boundary](decision/bina-optimization-units.md), not a new database, query language, network protocol standard, or high-availability service. Existing `App::execute` is the in-process Rust library contract. The local transport merely selects a bounded named read operation and returns the same JSON value, using the existing typed Bina source, authorization, VM fuel and graph access budgets and Store. The fixture uses the real existing `mall.bapp` stock operation (not the BOU `mall-bou.bapp` session-only variant); no business code changed. The independent process owns the exclusive Store lock and persists the same authoritative binary relationship graph. Clients do not open the Store or receive process-local handles.

## Reproduce (Mac/Linux)

Use an isolated fresh pilot directory, not an existing production store:

```sh
cargo build -p binary-grammar-exp --bin bina --offline
BINA=target/debug/bina
APP=examples/order-system/mall.bapp
PILOT=$(mktemp -d /tmp/bina-data.XXXXXX) # private by default; chmod 700 explicitly
chmod 700 "$PILOT"
"$BINA" app "$APP" "$PILOT/store" init
"$BINA" app "$APP" "$PILOT/store" reserve tea req-a
"$BINA" app "$APP" "$PILOT/store" stock tea # {"stock":1}
"$BINA" app-serve-local "$APP" "$PILOT/store" "$PILOT/data.sock" stock
```

In another terminal, after selecting the same `$PILOT`:

```sh
"$BINA" app-query-local "$PILOT/data.sock" status
"$BINA" app-query-local "$PILOT/data.sock" stock tea # {"stock":1}
"$BINA" app-query-local "$PILOT/data.sock" orders # denied
"$BINA" app-query-local "$PILOT/data.sock" reserve tea req-b # denied
```

Stop the service; a client gets `data service unavailable`, not a fabricated local result. Restart the same service command; it safely reclaims its stale socket and opens the existing Store. Stock remains 1. Direct local reads resume only when the service releases its Store lock. The pilot does not implement remote writes or live writes via another process.

## Boundary and security

- Mac/Linux Unix-domain socket only (no TCP listener); an existing directory owned by the service effective uid with no group/other permissions is required, socket mode 0600. Both peers verify the kernel-reported uid using a safe `nix` socket/credential API, not a user-supplied identity. This is one local OS principal: all processes with that uid are trusted for the explicit operation allowlist. It is not per-account, multi-user or cross-machine authentication. Windows adapter is not yet implemented.
- Operator supplies 1–64 unique named operations; reject write grants, create grant, nonzero write budget, unknown names, and reserved commands. `status` is a fixed authenticated read-only operation. Existing Bina declaration grants/type validation are enforced again for every authorized query. Same uid administrators are already trusted to operate Store/source/files; the daemon does not protect against a malicious administrator.
- A single request/connection, max 4096-byte request and response, two-second cumulative frame-read deadline (prevents indefinite partial-frame waits), bounded socket write timeout, existing Bina typed graph 16384-edge/4096-host-call bounds and existing VM fuel; sequential service. Unavailable service, closed connection, malformed or oversized frame, rejected query, or rejected operation gives an explicit error, no retries and no guessed local fallback. Connection backlog/OS scheduling and execution wall time are not an end-to-end production deadline; no resilience/HA or arbitrary concurrency claim. Store revision must not change during a read operation; invariant breach stops service rather than hiding a write.
- Structured stderr audit records OS uid, known operation or categorical denied/invalid, and outcome; no arguments, results, secrets or private graph content. Host supervisor may capture/rotate it. Durable audit retention, cross-user authentication, standard remote gRPC, concurrent scheduling and remote write transaction semantics are future separate deployment work only when needed.
- Socket parent and path live under trusted local OS authority; reject public parent/non-owned non-socket path and do not unlink arbitrary existing file. Only an owned stale refused socket is reclaimed after Store lock is acquired. Same uid malicious filesystem manipulation is outside this local trust boundary.

## Acceptance / 验收

`cargo test -p binary-grammar-exp --test local_data_service --offline` uses actual separate CLI processes on an isolated mall. It asserts same prior committed stock for direct and service reads; client killed while another connection is incomplete, disconnect, oversized frame, silent client deadline, and rejected typed input do not stop the service; unauthorized orders/reserve rejected, read-only Store lock excludes direct competing access; killing service yields a transport error and restarting restores identical revision/value, direct read after stop still gives the same result. A non-readonly allowlist, public socket parent and existing non-socket path are rejected. Audit contains accepted/rejected categories without private arguments. Cross-uid denial is enforced with kernel credentials but is not tested by creating another OS account in this pilot.

这次证明的是同一 Bina 商城业务与持久图，可以嵌入同进程调用，也能由一个真正独立的数据进程通过本机 IPC 向客户端提供只读查询。客户端退出/被杀不导致数据服务退出。服务崩溃后客户明确失败，重启读取原数据而非重建业务。权限来自原 Bina 规则与只读操作白名单，安全边界先限定同一个操作系统身份。不是公网服务、分布式事务或高可用，不为了部署而重写业务。

Final acceptance on native Mac ARM64, code commit `ddad377`: targeted service tests 2/2 including silent-client deadline; complete `cargo test --workspace --offline --quiet` exit 0, **318 passed, 0 failed, 8 ignored**; Node actual compiler cold-bundle check (`node --test tools/tests/agent-check.test.mjs`) exit 0, 1/1. Linux code uses the respective safe kernel credential API but was not executed in this acceptance. Existing BOU/native optimization and rollback regression remain intact. No release, host deployment or public listener was created.

## Standard HTTP adapter (loopback-only) / 标准 HTTP 接口试验

The next slice adds HTTP/1.1, not gRPC, because no HTTP/gRPC framework was already used by Bina; the single sequential Store owner does not need a large asynchronous server stack yet. `httparse` 1.10.1 handles request-header syntax, `form_urlencoded` 1.2.2 handles standard form bodies, `subtle` 2.6.1 handles constant-time bearer comparison. The first two are MIT OR Apache-2.0, the third BSD-3-Clause (local crate manifest/license evidence; transitive `percent-encoding` is MIT OR Apache-2.0); source and version are recorded in Cargo.lock. An attempted serde JSON input dependency was rejected by the offline resolver because the only cached serde version was yanked; it is not used. Output is the same existing Bina JSON, and URL-encoded form input is standard and sufficient for the current named typed operation contract. The two transports now share `ReadService` (same explicit read allowlist, same Store ownership, same `App::execute` and revision invariant); direct library calls keep their existing contract. This is an alternative listener/process to Unix IPC, not an HTTP proxy or an additional database.

- Run `bina app-serve-http-local <app.bapp> <store> <port> <readonly-operation>...`; port `0` selects an OS-assigned port reported as `BINA_HTTP_READY address=127.0.0.1:...`. Bind address cannot be configured to anything other than IPv4 loopback. No default listener. Use only a fresh short-term, 32-byte cryptographically random token encoded as 64 hex characters, pass via the child process `BINA_QUERY_TOKEN` environment (not argv/URL/shell logs); token valid for 15 minutes from service startup, restart to change it. No automatic credential generation, persistence, public use, or per-user account management claim. A local same-OS-user process may inspect the environment, which is part of the trusted local boundary. Use a fresh isolated Store only for pilots.
- `GET /v1/status` with `Authorization: Bearer <token>` returns identical ready/revision JSON. `POST /v1/query`, `Content-Type: application/x-www-form-urlencoded`, body `operation=stock&arg=tea` (repeated `arg` fields preserve order), returns the **same** `{"stock":1}` after the fixture's committed reservation. Required `Host` is the exact `127.0.0.1:<port>`. HTTP status + JSON error category for invalid/unauthenticated/forbidden/not found/request timeout/request budget/unsupported content type. No client guesses or retry after connection failure. A standard Python `urllib.request` client was independently exercised against the real listener: status HTTP 200 revision 2; query HTTP 200 stock 1. Credentials were generated using Python `secrets`, not recorded in shell arguments or logs.
- Per connection: one request/response, 4096-byte headers (at most 32 header fields), 4096-byte body and response, two-second cumulative header+body read deadline, bounded write timeout, sequential execution (at most one active request; OS backlog can queue connections). No transfer-encoding/chunked, duplicate length/auth/host/content-type, upgrade, Expect, Origin or pipelining. This restricted HTTP/1.1 profile intentionally rejects browser-origin requests, not a general-purpose HTTP gateway. Existing graph edge/call/VM fuel budgets remain. There is no rate limiter or whole-request queue deadline, TLS, distributed transaction, HA, or production public authentication. Reject remote writes regardless of token; API never accepts source, files, raw IDs/pointers or commands. Audits label configured token or unverified, known operation or categorical rejection, outcome only; no token, input argument, result, or raw HTTP header/body. Host supervisor handles logs. Loopback HTTP credentials are plaintext locally and trust the OS; never port-forward or expose this listener as a network service.
- Before real cross-machine deployment, separately prove transport TLS and server identity (and mTLS or scoped expiring application credentials), authorization/rotation/revocation per principal, request/concurrency/rate limits and deadline behavior, durable protected audit, certificate/secret handling and threat review. Prefer hardened standard HTTP/gRPC library/service infrastructure if those requirements actually arise; retain this same read operation contract. Mac ARM64 tested; the HTTP implementation uses portable std TCP, but Windows/Linux execution has not been validated in this acceptance, and Unix IPC remains platform-scoped.

Integration tests run direct, Unix IPC and loopback HTTP in sequence over the same committed Store, check actual values and revision, auth absence/wrong/old identity, denied operations, wrong typed input, ambiguous headers, body limits, malformed/slow/disconnected clients, audit redaction, service death/transport failure and restart with new ephemeral key. A separate actual socket parser test simulates elapsed token expiry instead of waiting 15 minutes. No remote write, no external endpoint, no changes to the mall semantics. Production authentication and external network publication deliberately deferred.

同一 Bina 业务契约现在既可直接嵌入、走本机 Unix IPC，也可由标准 HTTP/1.1 客户端查询。只监听 127.0.0.1，短期随机身份凭据，独立白名单、原权限与预算不变；这只是本机网络闭环，不默认开放网络，不承诺公网安全。跨机之前须分别验收安全连接、身份、授权、限流、审计等，业务不重写。

HTTP final acceptance, code commit `4ab9f7b`, Mac ARM64: combined Unix/HTTP process integration tests 4/4, actual socket simulated-expiry test 1/1, `cargo test --workspace --offline --quiet` exit 0 (**321 passed, 0 failed, 8 ignored**), Node actual compiler cold-bundle check exit 0, 1/1. No new native internal call protocol code was started; the future target is documented separately. No public listener, release or deployment.
