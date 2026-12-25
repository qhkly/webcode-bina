# One Bina Store, one mall workflow / 同一张网络上的商城闭环

This fixture combines previously validated Bina operations in **one initialized and persisted Store**. It is not a suite of separate databases and introduces no new Rust code. The catalog and reservation log refer to the very same `Product` nodes (`tea`, `cup`), not matching strings in independent stores. The five public and two private stock units, event sequences, exact request identities, and dynamic keyword relations live in this graph. The Bina-derived aggregate cache is discardable session memory, never a second authoritative database.

1. Enter a previously unknown UTF-8 keyword (`乌龙茶`) in the catalog and search for it. The new `public-available-search` joins keyword relations and stock relations inside one Bina method; the client selects its actual returned product bit instead of assuming a reservation target. When tea is sold out the exact catalog still recognizes its keyword but the available search returns no match. The exact keyword is at most 15 UTF-8 bytes; no ranking or tokenization.
2. Read the cached available-unit count twice, establishing an actual cache hit; then reserve the discovered product with a new request ID. The same root transaction creates the immutable event and its request identity while changing the stock status.
3. The ordinary durable write clears session banks; after the reservation, the cache misses and recomputes 4 instead of returning the prior 5. A fresh graph scan agrees. Repeated identical reservation reports `already-reserved`; the same ID for another product conflicts.
4. Close the client and reopen the same store. The catalog relation, stock, and event receipt persist; the cache is absent and can be reconstructed. Two independent readers replay the same event without consuming it or changing persisted bytes. The replay reconstructs stock from initial units and immutable event history, not the changed stock status.
5. A late injected failure after staging the stock/event/request writes leaves the entire persisted store unchanged; restarted cache and search still agree. Competing processes with lock retry produce one event for the same ID. Unauthorized public access to private units is rejected; private tag and request identities remain independently scoped. The declared service intentionally grants separate operations to callers; this is not a multi-user login system.

Run the real integration tests with the already-built CLI:

```sh
BINA_CLI=target/debug/bina node --test tools/tests/combined-mall.test.mjs
```

Manual example (fresh disposable directory only):

```sh
D=$(mktemp -d)
B=target/debug/bina
A=examples/combined-mall/mall.bapp
$B app "$A" "$D/store" init
printf 'public-add text:e4b98ce9be99e88cb6 tea\npublic-available-search text:e4b98ce9be99e88cb6\ncached\ncached\nhits\nreserve 00000000000000000000000000000001 tea\nhits\ncached\ntotal\nstatus 00000000000000000000000000000001\nread one\nreplay tea\n' | $B app-session "$A" "$D/store"
```

The fixed catalog has two predefined products, not dynamic product creation; the dynamic input is the exact searchable name/keyword and request identity. This is a local reservation workflow, not a complete checkout/payment application. The log has four lifetime event slots per scope; a fifth operation rejects even if stock remains. `total.bina`/`cached.bina` calculate the same aggregate from graph state and use an existing cache grant; ordinary writes conservatively invalidate all banks, including ones whose source was not affected. No throughput improvement is asserted. The source files for the existing log and tag pilots are copied without semantic modifications into this self-contained example (the BApp loads local source only); the new combination is the single declaration, stock-aware search, aggregate, and integration client. The integrated declaration explicitly exports only `public-search` and `public-available-search` through Bina’s existing versioned, authenticated loopback text-read interface. This adds no graph write authority, and no other local operation is remotely discoverable. The thin browser adapter and native read service must hand off the same Store sequentially, not share it concurrently. See [web demo](web/README.md) for the real same-Store browser/native-client test. The integrated declaration has a new fingerprint; initialize a fresh disposable fixture rather than treating an earlier experimental Store as automatically migrated.

中文概览：把动态关键词、库存预订、请求幂等、原子事件、缓存和日志重放放进同一个持久 Store。可用商品搜索同时检查关键词和库存，搜索结果直接决定预订哪一个商品；售罄后只从可用搜索中消失，原关键词仍在；库存 5 变 4 后缓存失效并重新计算。退出、重启后仍能查询原关键词和事件，两个独立读者可重复查看日志。样板目前固定两种商品、公开5件库存、私有2件库存、每域4条事件，关键词最多15 UTF-8字节，不是生产商城，也不冒称有全文检索或实际支付能力。
