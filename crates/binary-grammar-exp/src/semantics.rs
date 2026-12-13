//! 层3 的读侧：别名归一、极性判定、按声明推理、冲突候选。
//!
//! 推理的唯一来源是图上**已声明**的元性质（对称/传递/别名/否定形）。
//! 没有声明就没有推理 —— 这是"防止误推断"的机制：`打` 没有声明对称，
//! 也没有声明传递，于是 `张三打李四` 推不出 `李四打张三`，也推不出传递链。

use std::collections::{BTreeSet, VecDeque};

use binary_core::NodeId;

use crate::grammar::{
    decode_fact, is_meta_predicate, is_policy_meta, internals, Resolution, World, META_ALIAS,
    META_SINGLE_VALUED, META_SYMMETRIC, META_TRANSITIVE, ROLE_SUBJECT,
};
use crate::grammar::{MARKER_FORGOTTEN, ROLE_OBJECT};

/// 别名闭包：`n` 通过 `alias-of` 边（对称+传递）可达的全部节点，含 `n` 自身。
///
/// **快路径**：别名边是结构性三元组，用 [`internals::read_triple`] 直读并只检查
/// 遗忘标记，不做完整 [`decode_fact`]/[`is_current`] —— 那会对该节点的全部触达
/// 语句逐条全量解码，使写入路径（[`canonical`]）退化为 O(图规模)。别名声明是
/// 结构词汇：本实验不支持"取代一条别名声明"（取代/遗忘的完整语义只作用于
/// 数据事实；遗忘的别名声明在此按失效处理）。
pub fn alias_class(world: &World, n: NodeId) -> BTreeSet<NodeId> {
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::new();
    seen.insert(n);
    queue.push_back(n);
    while let Some(here) = queue.pop_front() {
        // 绑定形状是 `stmt→b`、`b→ROLE_x`、`b→value`：值节点的入边才是绑定，
        // 所以两个方向的扫描都走 `incoming(here)`，靠绑定上的角色边区分。
        //
        // M6 F1 修复：`exists(b, ROLE_x)` 只是预筛，不能证明 here 是 b 的**值**
        // —— here 本身是结构角色节点（#2 ROLE_SUBJECT / #4 ROLE_OBJECT）时，
        // 全部同角色绑定的**角色边**都落进 incoming(here) 并自满足 exists，
        // 旧实现会借道所有别名语句合并不相干分量。按边定义，必须由严格三绑定
        // 读回的端点确认 `s == here`（或 `o == here`）才沿边扩展。对普通值
        // 节点该条件由预筛 + 严格形状蕴含，行为不变；结构角色节点永远不是
        // 合法绑定值，其类恒为单点。
        // here 作为主语的别名声明 (here, META_ALIAS, x)。
        for b in world.graph.incoming(here) {
            if !world.graph.exists(b, ROLE_SUBJECT) {
                continue;
            }
            for stmt in world.graph.incoming(b) {
                if let Some((s, p, o)) = internals::read_triple(&world.graph, stmt) {
                    if s == here
                        && p == META_ALIAS
                        && !world.graph.exists(stmt, MARKER_FORGOTTEN)
                        && seen.insert(o)
                    {
                        queue.push_back(o);
                    }
                }
            }
        }
        // here 作为宾语的别名声明 (y, META_ALIAS, here)（META_ALIAS 对称）。
        for b in world.graph.incoming(here) {
            if !world.graph.exists(b, ROLE_OBJECT) {
                continue;
            }
            for stmt in world.graph.incoming(b) {
                if let Some((s, p, o)) = internals::read_triple(&world.graph, stmt) {
                    if o == here
                        && p == META_ALIAS
                        && !world.graph.exists(stmt, MARKER_FORGOTTEN)
                        && seen.insert(s)
                    {
                        queue.push_back(s);
                    }
                }
            }
        }
    }
    seen
}

/// 归一身份：别名类中最小的节点 id（确定性选择，不合并节点本身）。
pub fn canonical(world: &World, n: NodeId) -> NodeId {
    *alias_class(world, n).iter().next().unwrap_or(&n)
}

/// 语句是否"现行"：未被遗忘，且没有现行的取代者。
/// 实现在 [`internals::is_current_graph`]（否定声明扫描 M3.3 也用它，保证全库
/// 只有一份"现行"定义）。
pub fn is_current(world: &World, stmt: NodeId) -> bool {
    internals::is_current_graph(&world.graph, stmt)
}

/// 谓词 `p` 是否声明了元性质 `meta`（`META_SYMMETRIC` / `META_TRANSITIVE`）。
/// 只认**现行**声明：被遗忘或被取代的声明不再生效（取代一条声明 =
/// `assert_fact_raw(FactSpec::new(p, p, meta).superseding(旧声明语句))`）。
pub fn declares(world: &World, p: NodeId, meta: NodeId) -> bool {
    for stmt in world.statements_with_role(p, ROLE_SUBJECT) {
        let Ok(v) = decode_fact(&world.graph, stmt) else { continue };
        if v.predicate == p && v.object == meta && is_current(world, stmt) {
            return true;
        }
    }
    false
}

/// 谓词 `p` 是否声明了单值基数。
pub fn is_single_valued(world: &World, p: NodeId) -> bool {
    declares(world, p, META_SINGLE_VALUED)
}

/// 从 `start` 出发沿谓词 `p` 可达的节点集合。
/// 只按已声明的性质扩展：未声明传递则不传播；未声明对称则不走反向。
pub fn closure(world: &World, p: NodeId, start: NodeId) -> BTreeSet<NodeId> {
    let transitive = declares(world, p, META_TRANSITIVE);
    let symmetric = declares(world, p, META_SYMMETRIC);
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::new();
    seen.insert(start);
    queue.push_back(start);
    while let Some(here) = queue.pop_front() {
        for next in neighbors_along(world, p, here, symmetric) {
            if seen.insert(next) && transitive {
                queue.push_back(next);
            }
        }
    }
    seen
}

/// `a` 经谓词 `p` 到达 `b` 的跳数（1 = 直接）。不可达 = `None`。
pub fn related(world: &World, p: NodeId, a: NodeId, b: NodeId) -> Option<u32> {
    let transitive = declares(world, p, META_TRANSITIVE);
    let symmetric = declares(world, p, META_SYMMETRIC);
    let mut frontier = vec![a];
    let mut hops = 0;
    let mut visited = BTreeSet::new();
    visited.insert(a);
    while !frontier.is_empty() {
        hops += 1;
        let mut next_frontier = Vec::new();
        for here in &frontier {
            for next in neighbors_along(world, p, *here, symmetric) {
                if next == b {
                    return Some(hops);
                }
                if transitive && visited.insert(next) {
                    next_frontier.push(next);
                }
            }
        }
        if !transitive {
            return None;
        }
        frontier = next_frontier;
    }
    None
}

/// 与节点 `here` 以谓词 `p` 直接相连的全部对端（按声明含反向）。
/// 只统计现行、未遗忘的语句；策略声明（对称/传递/单值/否定形声明）不是关系，跳过。
fn neighbors_along(world: &World, p: NodeId, here: NodeId, symmetric: bool) -> Vec<NodeId> {
    let mut out = Vec::new();
    for stmt in world.statements_with_role(here, ROLE_SUBJECT) {
        let Ok(v) = decode_fact(&world.graph, stmt) else { continue };
        if v.forgotten || v.predicate != p || is_policy_meta(v.predicate) {
            continue;
        }
        if is_current(world, stmt) {
            out.push(v.object);
        }
    }
    if symmetric {
        for stmt in world.statements_with_role(here, ROLE_OBJECT) {
            let Ok(v) = decode_fact(&world.graph, stmt) else { continue };
            if v.forgotten || v.predicate != p || is_policy_meta(v.predicate) {
                continue;
            }
            if is_current(world, stmt) {
                out.push(v.subject);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 否定形：`base` 的否定谓词节点（若无现成声明则 `None`）。
pub fn negation_form(world: &World, base: NodeId) -> Option<NodeId> {
    crate::grammar::internals::negation_form_of_graph(&world.graph, base)
}

/// 命题 `(s, p, o)` 在给定上下文（精确匹配时间与条件包含）下的判定。
/// 开放世界：查不到 = `Unknown`，**不是否定**。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Asserted { statement: NodeId },
    Negated { statement: NodeId },
    Disputed { positive: NodeId, negative: NodeId },
    Unknown,
}

pub fn status(
    world: &World,
    subject: NodeId,
    base_predicate: NodeId,
    object: NodeId,
    time: Option<NodeId>,
    conditions: &[NodeId],
) -> Verdict {
    status_in_context(world, subject, base_predicate, object, time, conditions, &[])
}

/// [`status`] 的带作用域版本：`scopes` 是**排序 scope 集的精确匹配**（与条件集同一
/// 纪律，第 16 轮，`docs/decision/wml-scope-vs-condition-r16.md`）。
/// - `scopes=[projX]` 只见 scoped projX 的语句；仅满足同名逻辑条件的语句不可见（U2）。
/// - 带非空 scope 的语句对 `scopes=[]` 恒不可见（[`status`] 的语义，U3）。
/// 两个角色不能互当；这不是安全边界，真实 ACL 由宿主/存储层另管。
pub fn status_in_context(
    world: &World,
    subject: NodeId,
    base_predicate: NodeId,
    object: NodeId,
    time: Option<NodeId>,
    conditions: &[NodeId],
    scopes: &[NodeId],
) -> Verdict {
    let mut pos: Option<NodeId> = None;
    let mut neg: Option<NodeId> = None;
    for stmt in world.statements_with_role(subject, ROLE_SUBJECT) {
        let Ok(v) = decode_fact(&world.graph, stmt) else { continue };
        if v.forgotten || !is_current(world, stmt) {
            continue;
        }
        if v.base_predicate() != base_predicate || v.object != object {
            continue;
        }
        // 上下文过滤：时间精确匹配；条件集精确匹配（带条件的否定不与
        // 无条件的正面相撞 —— 上下文重叠与否由 conflict_candidates 判定）；
        // scope 集同样精确匹配，且与条件集是不同的轴、不能互当。
        if v.time != time {
            continue;
        }
        let mut have = v.conditions.clone();
        have.sort();
        let mut want: Vec<NodeId> = conditions.to_vec();
        want.sort();
        if have != want {
            continue;
        }
        let mut have_scopes = v.scopes.clone();
        have_scopes.sort();
        let mut want_scopes: Vec<NodeId> = scopes.to_vec();
        want_scopes.sort();
        if have_scopes != want_scopes {
            continue;
        }
        if v.is_negated() {
            neg = Some(neg.min_or(stmt));
        } else {
            pos = Some(pos.min_or(stmt));
        }
    }
    match (pos, neg) {
        (Some(p), Some(n)) => Verdict::Disputed { positive: p, negative: n },
        (Some(p), None) => Verdict::Asserted { statement: p },
        (None, Some(n)) => Verdict::Negated { statement: n },
        (None, None) => Verdict::Unknown,
    }
}

trait MinOpt {
    fn min_or(self, other: NodeId) -> NodeId;
}
impl MinOpt for Option<NodeId> {
    fn min_or(self, other: NodeId) -> NodeId {
        match self {
            Some(x) => x.min(other),
            None => other,
        }
    }
}

/// 上下文重叠：时间相同（含同为空）；**scope 集必须相等**（双方皆空或同集 ——
/// scope 是可见性分区，不是谓词，异 scope 之间不自动判冲突，第 16 轮）；
/// 条件集照旧（双方皆空或相交非空）。
/// 否则只能算"待人工复核"，不能断言冲突。
fn ctx_overlap(a: &crate::grammar::FactView, b: &crate::grammar::FactView) -> bool {
    if a.time != b.time {
        return false;
    }
    let mut sa = a.scopes.clone();
    sa.sort();
    let mut sb = b.scopes.clone();
    sb.sort();
    if sa != sb {
        return false;
    }
    let inter: Vec<_> = a.conditions.iter().filter(|c| b.conditions.contains(c)).collect();
    (a.conditions.is_empty() && b.conditions.is_empty()) || !inter.is_empty()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConflictKind {
    /// 同一命题一正一反。
    Polarity,
    /// 单值谓词出现两个不同宾语。
    Cardinality,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictCandidate {
    pub kind: ConflictKind,
    pub subject: NodeId,
    pub base: NodeId,
    pub object: Option<NodeId>,
    pub a: NodeId,
    pub b: NodeId,
}

/// 冲突候选扫描（M2 最小版）。返回 (冲突候选, 待人工复核数)。
/// 只在**显式否定**或**显式单值声明**且上下文重叠时提出；
/// 多值谓词、不同时间、不同条件一律不报冲突。
pub fn conflict_candidates(world: &World) -> (Vec<ConflictCandidate>, usize) {
    let mut facts = Vec::new();
    for stmt in world.all_statements() {
        let Ok(v) = decode_fact(&world.graph, stmt) else { continue };
        if v.forgotten || is_meta_predicate(v.predicate) {
            continue;
        }
        if !is_current(world, stmt) {
            continue;
        }
        facts.push(v);
    }

    let mut conflicts = Vec::new();
    let mut review = 0usize;

    // 极性冲突：同 (subject, base, object) 一正一反。
    let mut by_proposition: std::collections::BTreeMap<(NodeId, NodeId, NodeId), Vec<&crate::grammar::FactView>> =
        std::collections::BTreeMap::new();
    for v in &facts {
        let key = (v.subject, v.base_predicate(), v.object);
        by_proposition.entry(key).or_default().push(v);
    }
    for ((s, p, o), group) in &by_proposition {
        let pos: Vec<&&crate::grammar::FactView> = group.iter().filter(|v| !v.is_negated()).collect();
        let neg: Vec<&&crate::grammar::FactView> = group.iter().filter(|v| v.is_negated()).collect();
        if pos.is_empty() || neg.is_empty() {
            continue;
        }
        for a in &pos {
            for b in &neg {
                if ctx_overlap(a, b) {
                    conflicts.push(ConflictCandidate {
                        kind: ConflictKind::Polarity,
                        subject: *s,
                        base: *p,
                        object: Some(*o),
                        a: a.node,
                        b: b.node,
                    });
                } else {
                    review += 1;
                }
            }
        }
    }

    // 基数冲突：单值谓词、同主语、不同宾语。
    let mut by_single: std::collections::BTreeMap<(NodeId, NodeId), Vec<&crate::grammar::FactView>> =
        std::collections::BTreeMap::new();
    for v in &facts {
        if v.is_negated() || !is_single_valued(world, v.predicate) {
            continue;
        }
        by_single.entry((v.subject, v.predicate)).or_default().push(v);
    }
    for ((s, p), group) in &by_single {
        let mut objects: Vec<(NodeId, &crate::grammar::FactView)> =
            group.iter().map(|v| (v.object, *v)).collect();
        objects.sort_by_key(|(o, v)| (*o, v.node));
        for i in 0..objects.len() {
            for j in i + 1..objects.len() {
                let (oa, va) = objects[i];
                let (ob, vb) = objects[j];
                if oa == ob {
                    continue;
                }
                if ctx_overlap(va, vb) {
                    conflicts.push(ConflictCandidate {
                        kind: ConflictKind::Cardinality,
                        subject: *s,
                        base: *p,
                        object: None,
                        a: va.node,
                        b: vb.node,
                    });
                } else {
                    review += 1;
                }
            }
        }
    }

    conflicts.sort_by_key(|c| (c.subject, c.base, c.a, c.b));
    conflicts.dedup();
    (conflicts, review)
}

/// 分页的冲突候选读取（M3.2-b 读侧最小步）。
/// 无状态、零失效：每次调用全量扫描后按**全序键** `(kind, subject, base, a, b)`
/// 稳定排序再切片 —— 图是唯一事实来源，同图同参数必得同页；不物化派生节点、
/// 不建持久化冗余表（评估结论见报告 §11）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictPage {
    /// 本页候选（稳定全序）。
    pub items: Vec<ConflictCandidate>,
    /// 调用方请求的 `offset`（原样回显；越界时 `items` 为空）。
    pub offset: usize,
    /// 全量候选总数（所有页之和，非本页长度）。
    pub total: usize,
    /// 待人工复核数（全局，与 [`conflict_candidates`] 一致，不随分页切分）。
    pub review_count: usize,
}

/// 读取一页冲突候选：`offset` 越界或 `limit == 0` 返回空页；
/// 末页可短于 `limit`。候选按 `(kind, subject, base, a, b)` 全序排列，
/// 因此"整表 = 各页按 offset 拼接"成立。
pub fn conflict_candidates_paged(world: &World, offset: usize, limit: usize) -> ConflictPage {
    let (mut items, review_count) = conflict_candidates(world);
    // conflict_candidates 的内部排序键不含 kind（历史行为，保持不动）；
    // 这里补全为全序键，保证跨 kind 的确定性拼接。
    items.sort_by_key(|c| (c.kind, c.subject, c.base, c.a, c.b));
    let total = items.len();
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    ConflictPage {
        items: items[start..end].to_vec(),
        offset,
        total,
        review_count,
    }
}

// ---------------------------------------------------------------------------
// M3.2-c：来源支持度（读取端权重，不动存储）。
//
// 置信度不进图、不加节点/边/元类型：来源的"可信度"在消费端以**独立现行来源数**
// 计 —— 写入端同源折叠保证一个来源只挂一次，这里读取端再去重以兼容 raw 写入。
// 被遗忘/被取代的语句计 0（与 is_current 语义一致）。零状态、零失效。

/// 语句的独立现行来源数。解码失败或语句不现行（被遗忘/被取代）计 0。
pub fn source_support(world: &World, stmt: NodeId) -> usize {
    let Ok(v) = decode_fact(&world.graph, stmt) else { return 0 };
    if v.forgotten || !is_current(world, stmt) {
        return 0;
    }
    v.sources.iter().copied().collect::<BTreeSet<_>>().len()
}

/// 争议双方的支持度 `(肯定, 否定)`。非 [`Verdict::Disputed`] 返回 `None` ——
/// 单方命题没有"哪边更可信"的问题，消费端不应据此弱化开放世界判定。
pub fn dispute_support(world: &World, verdict: &Verdict) -> Option<(usize, usize)> {
    match verdict {
        Verdict::Disputed { positive, negative } => {
            Some((source_support(world, *positive), source_support(world, *negative)))
        }
        _ => None,
    }
}

/// 一组语句按来源支持度**稳定降序**排名；同支持度按语句 id 升序（确定性）。
/// 返回 `(语句, 支持度)`，不改变入参顺序之外的任何图状态。
pub fn rank_by_source_support(world: &World, stmts: &[NodeId]) -> Vec<(NodeId, usize)> {
    let mut out: Vec<(NodeId, usize)> =
        stmts.iter().map(|s| (*s, source_support(world, *s))).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// 标签解析（转发 [`World::resolve`]，便于测试与上层单点调用）。
pub fn resolve_label(world: &World, label: &str) -> Resolution {
    world.resolve(label)
}
