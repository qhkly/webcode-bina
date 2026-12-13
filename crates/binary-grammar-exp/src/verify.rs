//! P0 §4 `verify_stated` —— 边证书验证器（**实验层，未接入任何业务路径**）。
//!
//! 合同定义见 `docs/decision/p0-semantic-evidence-contract-rfc.md` §4：
//! P1–P3 的任何"1"边都必须带一个可重放的**已陈述（Stated）证书**
//! `cert = (S, crate_tag)`，验证器只读当前图、重新核验全部条件：
//!
//! 1. `Statement(S)`；未遗忘；不是规则模式；不是 `MARKER_DERIVED`（N6/D-N6：
//!    推导结论在决策前不得当作 Stated 证书）；不是注释（主语是语句）。
//! 2. 主/谓/宾各**恰好一个**严格绑定；时间/地点至多一个；来源/条件/取代
//!    可多条。本条不依赖 `decode_statement` 的宽松行为 —— 验证器自己扫绑定。
//! 3. 方向：输出边 `(subject → object)` 只按绑定角色取得；端点是图中
//!    **原始绑定值**，且不是内核/角色等结构节点。
//! 4. 现行性按**证书标注的 crate** 定义判定（N3 未统一）：`Pattern` 用
//!    `binary_pattern::is_current`（非递归），`GrammarExp` 用本 crate 的
//!    递归"撤销修订"定义（迭代实现，见 grammar::is_current_graph）。跨 crate 证书不可复用。
//! 5. 别名：验证器**永不**展开别名类；任何别名推导必须另附别名语句自己的
//!    证书链。输出端点若与别名展开结果一致，只是巧合，不是本证书授予的。
//!
//! 拒绝 ≠ 假：verify 失败只表示"不能作为事实输出"，不写图、无副作用。
//! 激活值/注意力权重/排序在本模型中不存在，也永远不会出现在证书里
//! （北极星原则 4/6：激活不等于真值）。

use binary_core::{Graph, NodeId};

use crate::grammar::{
    internals, is_experiment_kernel, is_policy_meta, is_structural_role, META_BEFORE,
    META_NEGATES, ROLE_PLACE, ROLE_SCOPE,
};
use binary_pattern::{
    is_kernel, is_role, is_rule_pattern, is_statement, VisitLog,
    kernel::{
        MARKER_DERIVED, MARKER_FORGOTTEN, ROLE_CONDITION, ROLE_OBJECT, ROLE_PREDICATE,
        ROLE_SOURCE, ROLE_SUBJECT, ROLE_SUPERSEDES, ROLE_TIME,
    },
};

/// Pattern 词汇的单值角色（主/谓/宾/时/源）。来源在 `StatementView` 是
/// `Option`，故单值；条件/后果/地点在 kernel v1 词汇里不存在或不作事实角色。
const PATTERN_SINGLE: &[NodeId] =
    &[ROLE_SUBJECT, ROLE_PREDICATE, ROLE_OBJECT, ROLE_TIME, ROLE_SOURCE];
/// Pattern 词汇的多值角色：只有取代。
const PATTERN_MULTI: &[NodeId] = &[ROLE_SUPERSEDES];
/// GrammarExp 词汇的单值角色（主/谓/宾/时/地；与 `decode_fact` 一致，
/// 来源/条件/取代不限个数）。
const GE_SINGLE: &[NodeId] =
    &[ROLE_SUBJECT, ROLE_PREDICATE, ROLE_OBJECT, ROLE_TIME, ROLE_PLACE];
/// GrammarExp 词汇的多值角色：来源、条件、取代。
const GE_MULTI: &[NodeId] = &[ROLE_SOURCE, ROLE_CONDITION, ROLE_SCOPE, ROLE_SUPERSEDES];
/// GrammarExp 词汇的元谓词区间（#18–#23）：作为谓词端点时先放行结构检查，
/// 再由后置判定分类 —— 数据元谓词（META_ALIAS/META_BEFORE，别名边/先后边）
/// 放行，策略元谓词（NEGATES/SYMMETRIC/TRANSITIVE/SINGLE_VALUED）以
/// `PolicyDeclaration` 拒绝。
const GE_META_MIN: u64 = META_NEGATES.raw();
const GE_META_MAX: u64 = META_BEFORE.raw();

/// 证书的现行性/角色词汇**固定**到哪个 crate 的定义。
///
/// 同一张图，两个 crate 的现行性（N3）与角色词汇（`ROLE_PLACE`、元谓词、
/// 来源多值）都可能不同；证书必须显式携带本字段，跨 crate 复用是 NO-GO
/// （P0 RFC D-N3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CrateTag {
    /// `binary_pattern::is_current`：非递归，直接取代者全部遗忘才现行。
    Pattern,
    /// `binary_grammar_exp` 内部递归定义（迭代实现）：取代 = 撤销修订，交替恢复，环开放。
    GrammarExp,
}

/// P1 实验唯一使用的现行性/词汇标签（D-N3 已采纳，2026-11-01）：
/// P1 合成实验的世界由本 crate 的 `World` 构建（`ROLE_PLACE`、来源多值等
/// GrammarExp 词汇），所以固定为 `GrammarExp`；P1 内任何证书都不得换用
/// `Pattern` 标签，跨标签的现行性判断不共享、不缓存。
pub const P1_CRATE_TAG: CrateTag = CrateTag::GrammarExp;

impl CrateTag {
    /// 所属 crate 名（进日志/评审用，不做任何语义判断）。
    pub fn crate_name(self) -> &'static str {
        match self {
            CrateTag::Pattern => "binary-pattern",
            CrateTag::GrammarExp => "binary-grammar-exp",
        }
    }
}

/// 一个**已陈述**边证书：只想用语句 `stmt` 作为事实边时携带它。
/// 证书不含任何权重、激活值或排序；作答时对当前图重新核验（M6 INV-2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StatedCert {
    pub stmt: NodeId,
    pub tag: CrateTag,
}

impl StatedCert {
    pub fn new(stmt: NodeId, tag: CrateTag) -> Self {
        StatedCert { stmt, tag }
    }
}

/// 验证通过后的输出边：端点是**图中原始绑定值**，方向固定 `subject → object`。
/// 没有分数、没有权重 —— 是否"值得选择"是 P1 的事，本层只回答"是否可作事实"。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatedEdge {
    pub stmt: NodeId,
    pub tag: CrateTag,
    pub subject: NodeId,
    pub predicate: NodeId,
    pub object: NodeId,
    pub time: Option<NodeId>,
    /// 仅 `GrammarExp` 词汇存在；`Pattern` 证书永远为 `None`。
    pub place: Option<NodeId>,
    /// 原始来源绑定值（不做去重/计数；证据计数是 P2 的事）。
    pub sources: Vec<NodeId>,
    /// 仅 `GrammarExp` 词汇存在；`Pattern` 证书永远为空。
    pub conditions: Vec<NodeId>,
    /// 仅 `GrammarExp` 词汇存在；`Pattern` 证书永远为空（第 16 轮：ROLE_SCOPE 轴）。
    pub scopes: Vec<NodeId>,
    /// 语句自己声明取代的语句（原始绑定值，未做现行性过滤）。
    pub supersedes: Vec<NodeId>,
}

impl StatedEdge {
    /// 有向事实边 `(subject, predicate, object)`。方向只来自绑定角色。
    pub fn triple(&self) -> (NodeId, NodeId, NodeId) {
        (self.subject, self.predicate, self.object)
    }
}

/// verify 失败的原因。**拒绝不是断言"假"**：0 仅表示本次不能作为事实输出。
///
/// 判定顺序（oracle 与实现一致，测试逐项钉住）：
/// `NotStatement → Forgotten → DerivedNotStated → RulePattern → 绑定扫描
/// （MalformedBinding / UnknownRole / IllegalEndpoint）→ RoleCount
/// → Annotation → PolicyDeclaration → NotCurrent`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    /// `S` 不是语句：id ≤ 16（内核）或缺 `MARKER_STATEMENT` 边。
    NotStatement(NodeId),
    /// 语句带 `MARKER_FORGOTTEN`。
    Forgotten(NodeId),
    /// 语句带 `MARKER_DERIVED`：推导结论不是已陈述事实（N6/D-N6 未裁决）。
    DerivedNotStated(NodeId),
    /// 语句被某条规则的 CONDITION/CONSEQUENCE 绑定引用，是模式不是世界事实。
    RulePattern(NodeId),
    /// 语句的直接子节点不是合法严格绑定（出边数 ≠ 2，或角色/值数不对）。
    MalformedBinding { stmt: NodeId, binding: NodeId },
    /// 绑定角色不在该 crate 词汇允许的集合内（跨 crate 词汇不同）。
    UnknownRole { stmt: NodeId, binding: NodeId, role: NodeId },
    /// 单值角色的值是结构节点（内核角色/标记；`GrammarExp` 词汇含 #17–#23）。
    /// 结构节点不指称世界实体，不能作事实端点。
    IllegalEndpoint { stmt: NodeId, role: NodeId, value: NodeId },
    /// 主/谓/宾缺绑定（`count == 0`）或单值角色多绑定（`count > 1`）。
    /// 多绑定正是 N2 错误归属的根源：宽松解码会"后者覆盖"，本合同拒绝。
    RoleCount { stmt: NodeId, role: NodeId, count: usize },
    /// 主语本身是语句：这是注释（状态/证据/时间标注），不是世界事实。
    Annotation(NodeId),
    /// 谓词是策略元谓词（`META_NEGATES/SYMMETRIC/TRANSITIVE/SINGLE_VALUED`）：
    /// 这是关于谓词性质的政策声明，不是世界实体间的关系。仅 `GrammarExp`
    /// 词汇检查；`META_ALIAS/META_BEFORE` 是数据（别名边/先后边），允许。
    PolicyDeclaration(NodeId),
    /// 按证书标注 crate 的现行性定义，该语句不现行（被未遗忘的语句取代）。
    NotCurrent { stmt: NodeId, tag: CrateTag },
}

/// 该证书标签下，`n` 是否是结构节点（不能作事实端点，也不能是绑定节点）。
fn tag_structural(tag: CrateTag, n: NodeId) -> bool {
    match tag {
        CrateTag::Pattern => is_kernel(n),
        CrateTag::GrammarExp => is_experiment_kernel(n),
    }
}

/// 该证书标签下，`n` 是否可以是绑定的角色侧。
fn tag_is_role(tag: CrateTag, n: NodeId) -> bool {
    match tag {
        CrateTag::Pattern => is_role(n),
        CrateTag::GrammarExp => is_structural_role(n),
    }
}

fn tag_vocab(tag: CrateTag) -> (&'static [NodeId], &'static [NodeId]) {
    match tag {
        CrateTag::Pattern => (PATTERN_SINGLE, PATTERN_MULTI),
        CrateTag::GrammarExp => (GE_SINGLE, GE_MULTI),
    }
}

/// 验证一个已陈述证书。只读图，无副作用，结果确定（同图同证书必同结果）。
///
/// 判定顺序（与模块文档、测试 oracle 一致）：`NotStatement → Forgotten →
/// DerivedNotStated → RulePattern → 绑定扫描 → RoleCount → Annotation →
/// PolicyDeclaration → NotCurrent`。
pub fn verify_stated(graph: &Graph, cert: &StatedCert) -> Result<StatedEdge, VerifyError> {
    let s = cert.stmt;
    let tag = cert.tag;

    // §4.1 —— 语句存在且是结构意义上的语句。
    if !is_statement(graph, s) {
        return Err(VerifyError::NotStatement(s));
    }
    if graph.exists(s, MARKER_FORGOTTEN) {
        return Err(VerifyError::Forgotten(s));
    }
    // N6/D-N6：MARKER_DERIVED 语句不是已陈述事实；推导需要 Derived 证书
    //（本阶段未实现，见 RFC §4 —— 推导证书不持久化为事实）。
    if graph.exists(s, MARKER_DERIVED) {
        return Err(VerifyError::DerivedNotStated(s));
    }
    // 规则模式 "?X uses ?Y" 与事实同形 —— 查询与验证都必须过滤。
    if is_rule_pattern(graph, s) {
        return Err(VerifyError::RulePattern(s));
    }

    // §4.2 —— 验证器自己扫绑定，不经过宽松的 decode_statement。
    let (single, multi) = tag_vocab(tag);
    let mut singles: Vec<(NodeId, Vec<NodeId>)> = Vec::new();
    let mut sources: Vec<NodeId> = Vec::new();
    let mut conditions: Vec<NodeId> = Vec::new();
    let mut scopes: Vec<NodeId> = Vec::new();
    let mut supersedes: Vec<NodeId> = Vec::new();

    for child in graph.outgoing(s) {
        if is_kernel(child) {
            continue; // MARKER_STATEMENT 等标记边
        }
        let outs = graph.outgoing(child);
        let roles: Vec<NodeId> = outs.iter().copied().filter(|t| tag_is_role(tag, *t)).collect();
        let values: Vec<NodeId> = outs.iter().copied().filter(|t| !tag_is_role(tag, *t)).collect();
        if outs.len() != 2 || roles.len() != 1 || values.len() != 1 {
            // 坏形状不是绑定：宽松解码会静默跳过，验证器必须拒绝整条语句
            //（语义唯一：无法解释的子结构 = 无法承诺唯一含义）。
            return Err(VerifyError::MalformedBinding { stmt: s, binding: child });
        }
        let (role, value) = (roles[0], values[0]);
        if single.contains(&role) {
            // §4.2/§4.3 —— 结构节点不指称世界实体，不能作端点。例外：
            // GrammarExp 词汇的谓词可为元谓词节点（#18–#23）：数据元谓词
            // （别名边/先后边）放行，策略元谓词稍后以 PolicyDeclaration 拒绝。
            let meta_pred = tag == CrateTag::GrammarExp
                && role == ROLE_PREDICATE
                && value.raw() >= GE_META_MIN
                && value.raw() <= GE_META_MAX;
            if !meta_pred && tag_structural(tag, value) {
                return Err(VerifyError::IllegalEndpoint { stmt: s, role, value });
            }
            match singles.iter_mut().find(|(r, _)| *r == role) {
                Some((_, v)) => v.push(value),
                None => singles.push((role, vec![value])),
            }
        } else if multi.contains(&role) {
            match role {
                r if r == ROLE_SOURCE => sources.push(value),
                r if r == ROLE_CONDITION => conditions.push(value),
                r if r == ROLE_SCOPE => scopes.push(value),
                r if r == ROLE_SUPERSEDES => supersedes.push(value),
                _ => unreachable!("multi 词汇只有 SOURCE/CONDITION/SCOPE/SUPERSEDES"),
            }
        } else {
            return Err(VerifyError::UnknownRole { stmt: s, binding: child, role });
        }
    }

    let count = |role: NodeId| -> usize {
        singles.iter().find(|(r, _)| *r == role).map(|(_, v)| v.len()).unwrap_or(0)
    };
    let one = |role: NodeId| -> Option<NodeId> {
        singles.iter().find(|(r, _)| *r == role).and_then(|(_, v)| v.first().copied())
    };
    // 主/谓/宾恰一个；词汇内其余单值角色（时/地/源）至多一个。
    // Pattern 词汇的来源是单值（StatementView.source 是 Option），
    // GrammarExp 词汇的来源是多值 —— 由各自 `single` 集合决定。
    for role in [ROLE_SUBJECT, ROLE_PREDICATE, ROLE_OBJECT] {
        let n = count(role);
        if n != 1 {
            return Err(VerifyError::RoleCount { stmt: s, role, count: n });
        }
    }
    for role in single {
        let n = count(*role);
        if n > 1 {
            return Err(VerifyError::RoleCount { stmt: s, role: *role, count: n });
        }
    }

    let subject = one(ROLE_SUBJECT).expect("subject count checked == 1");
    let predicate = one(ROLE_PREDICATE).expect("predicate count checked == 1");
    let object = one(ROLE_OBJECT).expect("object count checked == 1");

    // 注释（状态/证据/时间标注）不是世界事实 —— 输出为事实时拒绝。
    if is_statement(graph, subject) {
        return Err(VerifyError::Annotation(s));
    }
    // 策略元谓词是关于谓词性质的政策声明（仅 GrammarExp 词汇有此概念）。
    if tag == CrateTag::GrammarExp && is_policy_meta(predicate) {
        return Err(VerifyError::PolicyDeclaration(s));
    }

    // §4.4 —— 现行性按证书标注的 crate 定义判定；跨 crate 不可复用（N3）。
    let current = match tag {
        CrateTag::Pattern => binary_pattern::is_current(graph, s, &mut VisitLog::new()),
        // 本 crate 的递归定义（迭代实现）：取代 = 撤销修订，交替恢复，环开放。
        CrateTag::GrammarExp => internals::is_current_graph(graph, s),
    };
    if !current {
        return Err(VerifyError::NotCurrent { stmt: s, tag });
    }

    // §4.3/§4.5 —— 端点是原始绑定值；方向固定 subject → object；
    // 别名类不在本层展开。无任何权重/激活值进入输出。
    Ok(StatedEdge {
        stmt: s,
        tag,
        subject,
        predicate,
        object,
        time: one(ROLE_TIME),
        place: one(ROLE_PLACE),
        sources,
        conditions,
        scopes,
        supersedes,
    })
}
