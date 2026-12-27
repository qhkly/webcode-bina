# 本地薄商城 / Local mall browser demo

A small, actually operable browser front end for `../mall.bapp`. The client renders Bina outputs and passes a selected product/request ID to the adapter; JavaScript has no business database, stock-decrement algorithm, request receipt table or log. All these operations execute in the existing Bina app-session against one Store. The HTTP server just translates seven explicit public actions into these calls. It does not expose a generic CLI, private method access, shell, or file paths.

## Try it locally

Build Bina if needed, then from the repository root, with Node 24 or later:

```sh
D=$(mktemp -d)
BINA_CLI=target/debug/bina node examples/combined-mall/web/server.mjs --state "$D/store-demo"
```

Open the printed `http://127.0.0.1:<random-port>/` on the **same machine**. The state directory must be new, or one previously initialized by this **v2** demo; the adapter refuses other existing directories. The v2 declaration adds two public text-read methods, changing the application fingerprint. The old v1 experimental Store is not automatically migrated; use a new disposable state directory. It never overwrites an existing Store. Press Ctrl+C to close this demo. Rerun the identical command using the same state directory to inspect the persisted graph after restarting; the random port and page token will change. You can delete your *disposable* demo directory after stopping all demo processes if you no longer need its data.

1. 输入 `乌龙茶`，关联茶并点击录入，再查询；库存可用时茶卡会高亮。
2. 选择茶，点击提交预订。可用库存 5→4，出现一条真实事件，查询缓存失效后重算。
3. 保留相同请求 ID 再提交：显示重复请求，库存数量和事件序号不变。
4. 点击新 ID，再预订一件茶；此时茶售罄，目录关键词仍可查，但可用搜索没有茶。第三次预订茶显示库存不足。
5. 查看日志与独立重放、状态查询，关掉服务后重新启动，数据仍在。保留请求 ID 可跨重启查询。

## Reproducible acceptance (optional local Chrome)

```sh
BINA_CLI=target/debug/bina \
CHROME_BIN=/path/to/installed/chrome \
BINA_DEMO_SCREENSHOT=target/web-demo-proof.png \
node --test examples/combined-mall/web/web-smoke.mjs
```

This test starts a disposable Bina Store and a new temporary headless browser profile (not the user's browser), exercises the actual page DOM controls, runs unauthorized request tests, stops the adapter, reads actual persisted values through an independent Bina CLI, then starts the real Bina authenticated native read service on that exact same Store after the adapter releases its exclusive ownership. The independent client discovers the two exported search contracts and verifies the sold-out catalog still matches the keyword but the available search does not; a reserve attempt is forbidden. It verifies persisted file contents are unchanged by native reads, stops the native service and restarts the browser adapter with the same Store. It cleans up only its own temporary processes/directory. The optional screenshot is taken after a successful reservation from the actual rendered page. Verified on macOS ARM64 with Node 24.16 and installed Chrome, using the previously built identical Bina runtime. No new Rust code, npm packages, account, or payment needed.

## Scope and limitations

- It binds only to IPv4 loopback at an OS-selected port and requires the exact local Host, Origin and a fresh per-run token embedded in the page for mutation/query actions. These are local demo protections, not production identity: any local browser able to load the page can operate its public fixture. No public cross-machine service, TLS, login, account, or payment.
- The adapter validates exact action fields, canonical 32-hex request IDs, known product IDs and valid 1–15-byte UTF-8 search text; bounded 2 KiB request bodies, 16 connections, 8 outstanding calls, 8-second action budget including queue time and 4-second individual Bina operation limit. Timeout/unexpected process failure does not invent a receipt; the user is told to restart and query the original ID before retrying. Request ID idempotence is defined in Bina, not the adapter. Cache/source disagreement fails closed.
- Two fixed products, five public units, four lifetime event positions. Keyword entry is dynamic, not dynamic product creation. This is an experimental local **reservation** workflow, not a complete online store. Search is exact keyword, not general full text. Log is bounded; cache invalidation is conservative and no speedup is claimed.
- The browser HTTP transport is only a thin example adapter to an existing local Bina session, not the native remote contract. The separately launched native service exposes only the two version-bound Text15 read methods declared in `mall.bapp`. Both use the same persistent Store sequentially; concurrent access by both services is not supported or asserted. The browser adapter does not open native remote text writes or bypass the read service. The independently tested runtime and its original authorization mechanisms are unchanged.

中文：浏览器录入和预订之后先退出网页服务，交由 Bina 原生只读接口读取同一 Store；独立客户端动态发现两项搜索服务，再关闭只读服务、恢复网页操作。这个测试不是两个服务同时写同一数据库，也不是将网页适配器当成原生协议。
