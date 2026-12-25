# Explicit native exact-text read interface / 显式原生文本只读接口

This narrow pilot extends the existing graph-derived Bina public interface, not a second query language or a new transport. An authorized local operator may opt a method into the version-bound authenticated loopback HTTP read service:

```bina
interface text-catalog
interface-version public-search 1
interface-text-read public-search
```

The example is a declaration fragment for a **fresh** copy of `examples/dynamic-text/catalog.bapp`. The operation already has a `text-domain`, `value-use public-search public-words 0 -`, and typed read-only scopes. Add these three lines before creating a new fixture Store. The fingerprint and persisted interface graph bind the entire executable declaration; this is not a migration of an already initialized app. Populate keywords with Bina's local `public-add` before starting the service. Existing app without this explicit opt-in still rejects network access for text domains.

## Authority and wire

- Each marked method must have an explicit semantic revision, a `Text15` exact-use grant, zero quota, no constructor, no ordinary graph writes and only read scopes. The marker cannot coexist with `interface-command`. Unmarked local methods do not appear in the graph's public method set, cannot be selected by the HTTP allowlist or promoted by managed publication. Other local-only value domains, including Key128, may coexist in the same application graph but are not exposed by this interface.
- The authoritative graph includes a separate `text15-utf8-lower-hex` parameter encoding edge, the opaque scoped value-domain ID, the method version and authority. The Text15 domain ID also binds its encoding. Existing `key128-lower-hex` graph identities and method hash input remain unchanged. Discovery validates and reads the actual persisted graph; the publication count is the exact declared subset (not all local methods).
- A client obtains `GET /v1/interface`, checks the parameter encoding and supplies `text:` followed by lowercase hex of 1–15 bytes of valid, non-NUL UTF-8 as a version-bound `POST /v1/call` argument. Example for 茶: `text:e88cb6` (form encode the colon normally). No Unicode normalization, implicit text creation, user-supplied domain selector or arbitrary bytes. The input is validated again by the existing Bina value-domain implementation. Querying absent text does not create a node, symbol or record. The old ordinary/name and Key128 HTTP parsing is unchanged; unversioned Unix data service and command pilot remain unavailable for this text interface.
- The old loopback-only bearer, request/header/argument budgets, VM fuel, typed scope and graph validation are retained. The method allowlist intersects the existing locally managed publication; revoke publication and the prior valid version is denied. The read service checks zero commit delta. No public network, TLS, distributed operation or production authentication is claimed. This does not expose `value-query`/256-byte input, sequence creation, arbitrary text mutation, remote command or whole-text storage.

## Acceptance evidence

On macOS ARM64, old CLI rejects the new declaration (no Store created). New runtime creates a text catalog with public/private scoped words and an unrelated local Key128 domain. Bina local entry populates Chinese and emoji words. A separate Python process discovers the graph-derived descriptor and encodes its Unicode input from the declared encoding; it finds tea/cup and an unknown word correctly. Authenticated Rust integration tests independently exercise cross-domain result differences, hidden operations, old/wrong versions, unversioned calls, malformed/oversized/invalid UTF-8 and NUL, exact replay after restart, malicious source attempting `intern`, managed publication and withdrawal, and removing the authoritative encoding/domain edge. Read phases preserve complete graph shape and commit count. Audit excludes credential and input bytes.

The full `local_data_service` integration suite returned 17 passed / 0 failed (3 new and 14 preexisting); app interface/HTTP units 4/0, value-domain units 10/0 with the existing subprocess worker ignored (launched by the concurrency test). Existing Node app, dynamic text/search, slice and whole text suites 27/27. Single-job isolated builds, no Linux or Windows runtime acceptance in this increment.

中文：这只是显式版本化的短文本只读接口；和原生 Key128 写命令互斥，其他本地方法不自动公开。客户端读接口描述后按 UTF-8 精确编码查询，未知词不产生任何写入。已有 Store 必须走明确迁移，不会因为添加一行声明就改变权威图。验证了同一 Store 的发布与撤回，保留原版本和授权边界；没有开放公网、256 字节输入或远程写入。
