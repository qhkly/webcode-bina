# Bina 大集合单点操作试验 · 2026-12-27

## 结论

500 台设备的 V1→V2→V3 原地升级现在可以完成**真实业务闭环**，不是只有结构升级。1000 台的单点读写也通过，原有边数和调用限制未扩大。这里解决的是单点操作，不声称全集合查询已经可以任意扩展。

## 原因与最小解

旧运行时在每个操作开始时遍历声明范围内的所有集合成员，展开每个字段，即使请求只涉及一个设备。原 500 设备借用操作在写入前报告 `property query edge budget`；WAL 没有变化。这对 `find/count/select` 等全集合操作有意义，不应自动改成只看输入对象。

新增明确的单点操作声明：

```text
op borrow borrow.bina Device,Borrower unheld borrowers:r,equipment:w - 1 result=0:unavailable,1:borrowed,2:already-held
point borrow
```

直接查询已有图的 root→owner 成员边，只有明确输入/常量且实际属于集合的节点才成为属性 owner；仍走原字段类型、值、读写及原子提交验证。通过字段取得的值不自动获得其属性访问。仅允许既有 typed refs.input/named/get/set；禁止全集合枚举以及构造器、value domain、发布接口和复用完整集合 authority。没有新的权限模型、没有隐藏降级，也不改原有不带 point 声明的完整集合语义。现有 app 可用一次 `app-evolve` 只追加 point，不需要改类、不复制数据；反向移除 marker 会扩大访问范围，所以在加法演进中拒绝。

## 实际验收

- 500 设备：旧借用失败并确认 WAL 不变；直接对原 Store 加 point 后借用成功，再升级状态与地点关系、保留借用/损坏状态、抽查默认地点、读取新地点区域、迁移设备、原 WAL 前缀不变、重复升级不重新提交。
- 普通 count 仍查完整集合；point 误调用 count 被明确拒绝；未选择成员的 named、集合外显式输入以及只读写入均拒绝，WAL 不变。
- 最终 CLI 演进 7 项、原应用/服务/属性/图效果 49 项、引用 6 项、存储 15 项，**合计 77 通过、0 失败、1 原有辅助用例忽略**。

同机 debug 版本，独立合成 Store；每次启动新的 CLI 进程，读取为 3 次中位数，借用为单次实际提交：

| 设备 | 原完整集合读取 | point 读取 | point 借用 |
|---:|---:|---:|---:|
| 100 | 17.82 ms | 16.68 ms | 24.22 ms |
| 500 | 52.51 ms 后预算拒绝 | 42.41 ms | 51.66 ms |
| 1000 | 未重复已知大集合完整路径 | 82.95 ms | 91.63 ms |

仍有随图规模上涨的开销（包括 Store 全量重开和共享节点的关系检查），没有证明常量时间。下一步才是权威图内的选择性关系索引与按谓词/入边角色的访问，及真正全集合聚合的成本；不要把 point 当通用查询优化。

验收命令：`cargo test -p binary-grammar-exp --test app_evolution --offline --locked -j 1 -- --test-threads=1`。相关本地日志 `target/point-evolution-final.log`、`target/point-old-regression.log`、`target/point-reference-regression.log`、`target/point-storage-regression.log`。Mac ARM64，单任务离线缓存；临时数据由夹具清理，未改 main 或真实生产数据。
