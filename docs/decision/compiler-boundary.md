# Compiler implementation boundary / 编译器实现边界

**Accepted direction · 2026-12-24**

## 决策

Bina 的核心是对象、属性、类、方法、事件以同一权威二元网络表达，以及程序与持久化数据按明确规则共同演化。Rust 可以长期承担通用编译器、执行、存储、内存、系统调用与安全边界；物理表示和实现语言不改变 Bina 的逻辑语义。不得以 Rust 中单独实现业务规则来替代语言缺失的能力，也不得在宿主中维护与权威图冲突的第二份语义定义。

保留现有已验证的 Bina 编译器模块、对照实现和回归用例。完整脱离 Rust 的连续三代重建降为可选研究，不阻塞语言、商城、IDE、持久化或发布。仅当新迁移解决明确问题或可实证地降低整体成本时，才继续迁移。既有自举成果不因目标改变而删除；尚未验证的分支继续保留，按独立验收决定是否集成。

## 为什么

原有渐进自举有助于发现语言、IO、引用、类型及原生编译缺失能力，但完整替换宿主可能增加工具链、适配、调试和维护成本。更简单的可行替代方案是使用现有 Rust 实现完成同一语义，保留独立 Bina 模块用于确有收益的场景。实现语言本身并不决定对象、类、属性是否统一，也不保证执行性能、自省或增量编译。没有实测的收益均为假设。

## 验收与下一步

1. 优先以真实订单到商城和 AI Studio/MCP 的可用闭环为验收：类、属性、个体各自具有稳定身份，并共享同一身份与二元关系机制，属性定义及约束只维护一次，类型检查、持久化、查询与迁移一致。
2. 先验证已持久化订单添加可选属性、默认值及不兼容改动：保留原身份和值；拒绝无效改动；验证事务、回滚及重启恢复，比较解释执行与原生执行。
3. 验证 AI 可通过有限语义查询定位影响范围、提交可审查的批量变更；直接比较任务耗时、上下文、维护步骤和错误率。编译、运行、内存及存储指标与现有实现作对照。
4. 对候选 Bina 编译器模块先冻结输入输出语义与正反例，再比较实现复杂度、维护难度和实际端到端成本；存在收益且通过独立测试才迁移。保留独立语义对照。自举实验继续使用可复现的严格多代测试，未通过不能称为完全自举，但不影响主产品发布。
5. 衔接旧工作树时，核对提交祖先关系、未提交改动和验证记录；先保存并验证已有代码，再合入兼容的文档与独立成果。不得重置、删除或覆盖尚未验收的工作。

现有 [自举记录](../BOOTSTRAP.md) 是历史证据；以上验收属于修订后的研发目标，不代表当前已实现。参考 [北极星](../NORTH-STAR.zh-CN.md)、[路线图](../../ROADMAP.md)、[商城验收](../MALL-ACCEPTANCE.md)。 本次历史工作树衔接见 [研发接续记录](2026-12-24-worktree-integration.md)。

## English summary

Rust is a supported long-term implementation language for generic compiler, runtime, storage and system services. Bina's authoritative binary graph and unified semantics—not the compiler's implementation language—are required. Keep verified Bina-authored compiler components and independent regression coverage. Continue self-hosting only when an identified capability or measured engineering benefit justifies it. Rust-free multi-generation rebuilding remains an optional research test, not a release gate. Prioritize observable semantic parity, persistent object/schema evolution, real application acceptance and bounded AI development workflows. Preserve unmerged work and integrate only after independent validation.
