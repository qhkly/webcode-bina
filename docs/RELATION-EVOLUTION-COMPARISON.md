# Bina 关系演进三版本对照 · 2026-12-27

## 结论

这一轮首次看到了比简单新增字段更实在的优势：**新增带关系的实体、集合、旧对象指向新实体的关系，可以由新版 Bina 声明统一表达，旧对象不需要换身份或由应用代码逐行复制。** 这是本地能力证据，不是通用 ORM 优势或性能结论。

| 版本 | 业务变化 | 真实结果 |
|---|---|---|
| V1 | 相机已借给 Alice，投影仪未借 | 原数据建立并持久化 |
| V2 | 设备增加状态、默认正常，投影仪实际标为损坏 | 原借用和新状态保留 |
| V3 | 引入区域、地点（有区域关系）、地点集合，设备增加地点关系；可查询地点区域和移动设备 | 原 ID 与关系仍在；新关系可读写，重复升级无变化，断电模拟可回到 V2 |
| 独立扩展 | 单独添加一个引用原有 Tag 的地点子图，不修改旧类 | 实际成功 |

## 实验前后

旧候选 `e4226ca30f6caff3a6ab4749497ca9152ae23b87` 的已构建 Mac ARM64 CLI 实跑 V1→V2 成功；V2→V3 被 `new classes must be fieldless value types` 拒绝，拒绝前后 WAL SHA-256 一致，原借用和损坏结果仍能读取。

本候选仅扩展 `crates/binary-grammar-exp/src/app/evolution.rs` 的加法演进：同一事务安装新类的类型关系、种子事实、集合成员和旧类的默认关系。现存对象、关系、集合成员、操作签名与额度要求不改；不添加权限体系。不支持删除/重命名、改变已有种子或集合成员、构造器、发布接口、数据域与分布式迁移。原来支持范围的默认关系继续生效。

`crates/binary-grammar-exp/tests/app_evolution.rs` 增加三项实际 CLI 测试；原两项仍通过。新测试验证旧对象 ID 和原图边集合的包含关系、单次 WAL 提交、重试/旧版本拒绝、跨版本真实业务读取和写入、模拟撕裂 WAL 后新版全部新符号不可见，以及单独新增子图。第一轮新测试误把无属性枚举 Region 当成运行时集合使用，现有运行时明确拒绝；用正确的枚举值（无集合）修正夹具后通过，未放宽运行时边界。

## 与传统 SQLite 对照

V3 使用常规关系型约束、非空地点外键。实测 SQLite 也能保留原 ID、状态和借用，`foreign_key_check` 无异常。该实验选用了在外键开启时重建表的实现（不是唯一可行方案，ORM 可生成迁移）。

实际 SQL 升级核心：

```sql
BEGIN;
CREATE TABLE region(id INTEGER PRIMARY KEY,name TEXT UNIQUE);
INSERT INTO region VALUES(1,'central'),(2,'east');
CREATE TABLE depot(id INTEGER PRIMARY KEY,name TEXT UNIQUE,
                   area INTEGER NOT NULL REFERENCES region(id));
INSERT INTO depot VALUES(1,'home',1),(2,'remote',2);
CREATE TABLE device_v3(id INTEGER PRIMARY KEY,name TEXT UNIQUE,
    holder INTEGER REFERENCES borrower(id),
    condition TEXT NOT NULL DEFAULT 'normal' CHECK(condition IN ('normal','damaged')),
    location INTEGER NOT NULL REFERENCES depot(id));
INSERT INTO device_v3 SELECT id,name,holder,condition,1 FROM device;
DROP TABLE device;
ALTER TABLE device_v3 RENAME TO device;
COMMIT;
```

Bina 应用只需更新声明（省略原有声明与新增操作）：

```text
class Region
class Depot area:Region
class Device held-by:Borrower condition:DeviceCondition location:Depot
objects Region central east
object Depot home area=central
object Depot remote area=east
default Device location home
collection depots Depot home remote
```

随后 `bina app-evolve new.bapp v3.bapp store`。两边新增业务操作仍须表达和测试；Bina 避免的是手写数据拷贝步骤，不是全部开发工作。现实现仍加载整个 World 并同步新图事实，不代表大图升级已经是局部/常数成本。下一步用更大的真实持久化数据测迁移资源、旧图稳定性和独立演进，再讨论自动化与是否进一步放宽兼容边界。

## 验收记录

Mac ARM64、Rust 1.95.0；只用本地离线 Cargo 缓存的独立克隆，1 个编译任务，未改原候选或 main。最终五项 `app_evolution`（先 4/4、后新子图单测 1/1）；相关 `app_concurrency`、`local_data_service`、`typed_reference_io`、`graph_effects` 共 49 通过、1 原有辅助用例忽略；存储 lib、`final_state`、`writer_gate_lifecycle`、`lifetime` 15 通过。**合计 69 项通过，0 失败，1 原有 helper 忽略。** 无真实生产数据、无跨平台/实体断电认证。

复验：`cargo test -p binary-grammar-exp --test app_evolution --offline --locked -j 1 -- --test-threads=1`。实际本地日志位于该独立工作树 `target/schema-evolution-run.log`、`target/schema-new-subgraph.log`、`target/schema-old-regression.log`、`target/schema-storage-regression.log`；初次失败保留 `target/schema-evolution-initial.log`。

## 规模补验（同一 Debug CLI，单次样本）

使用相同三版声明，把设备种子/设备集合扩展到 100 和 500 个；创建独立临时 Store，测各次 CLI 的墙钟时间。每次操作进程重开，临时目录由测试驱动清理。两轮数据并非用户真实记录。

| 设备数 | V1 初始化 | V2 升级 | V3 升级 | V3 WAL 增量 | 重试 |
|---:|---:|---:|---:|---:|---:|
| 100 | 42.44 ms | 35.42 ms | 41.21 ms | 23,734 bytes | 18.31 ms |
| 500 | 200.14 ms | 282.51 ms | 308.22 ms | 106,134 bytes | 72.36 ms |

100 个设备验证完整业务：保留原借用和损坏状态、抽查四台默认地点、地点区域正确、旧 WAL 原字节保留且仅追加、重试无新增字节。500 个设备初始化成功，但原 V1 借用操作先失败（`property query edge budget`），所以单独重新验证结构升级；V2/V3 和重试通过，原 WAL 字节前缀保持。**500 不是端到端业务验收成功。**

明确瓶颈在既有属性查询，不在此次新关系 WAL 提交：`typed_reference_io.rs` 的 Reader 按实际入边/出边扣减预算，并在 558–597 附近启动时遍历集合成员；`app.rs` 700/711/723 传入 16,384 边、4,096 调用的固定预算。先验证选择性投影，避免请求一个对象却提前读取全部成员，而非简单增加预算。尚未动此代码，也未测 SQL 同规模吞吐。

