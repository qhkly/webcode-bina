//! 层1–层2：结构词汇、事实形状、严格解码与世界校验。
//!
//! 本模块是实验语法的**唯一书写点**（与 `binary-pattern::statement` 在原仓库中
//! 的角色相同）：写入走 [`World::assert_fact`]，读回走 [`decode_fact`]，
//! 结构体检走 [`validate`]。任何形状偏差都是显式错误，绝不静默跳过 ——
//! 这是对现有 `decode_statement` "坏绑定静默 continue、同角色静默覆盖"
//! 两个歧义源的修正。

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use binary_core::{Graph, NodeId};
use binary_pattern::kernel;

/// 复用内核角色/标记常量，并对本 crate 使用者公开。
pub use binary_pattern::kernel::{
    MARKER_DERIVED, MARKER_FORGOTTEN, MARKER_RULE, MARKER_STATEMENT, MARKER_VARIABLE,
    ROLE_CONDITION, ROLE_OBJECT, ROLE_PREDICATE, ROLE_SOURCE, ROLE_SUBJECT, ROLE_SUPERSEDES,
    ROLE_TIME,
};
use binary_pattern::time::TimeSpec;
use binary_symbol::SymbolTable;

/// 实验保留节点：地点角色。普通节点，id 沿用内核"append-only"约定排在 16 之后。
pub const ROLE_PLACE: NodeId = NodeId(17);

/// 实验保留节点：作用域角色（第 16 轮：scope 与逻辑条件分轴，见
/// `docs/decision/wml-scope-vs-condition-r16.md`）。普通节点，id 沿用 append-only 约定。
/// **不是安全边界**：它只是本实验内的检索纪律；真实 ACL 由宿主/存储层另管。
pub const ROLE_SCOPE: NodeId = NodeId(24);

/// 元谓词（层3）：它们的声明本身是普通事实 `(X, META_*, Y)`。
pub const META_NEGATES: NodeId = NodeId(18);
pub const META_ALIAS: NodeId = NodeId(19);
pub const META_SYMMETRIC: NodeId = NodeId(20);
pub const META_TRANSITIVE: NodeId = NodeId(21);
pub const META_SINGLE_VALUED: NodeId = NodeId(22);
pub const META_BEFORE: NodeId = NodeId(23);

/// 实验结构节点的最高保留 id（含内核 1–16）。
pub const EXPERIMENT_RESERVED_MAX: u64 = 24;

/// 绑定节点角色侧允许出现的全部角色节点。
pub const STRUCTURAL_ROLES: &[NodeId] = &[
    ROLE_SUBJECT,
    ROLE_PREDICATE,
    ROLE_OBJECT,
    ROLE_TIME,
    ROLE_PLACE,
    ROLE_SOURCE,
    ROLE_CONDITION,
    ROLE_SCOPE,
    ROLE_SUPERSEDES,
];

/// 元谓词集合：以它们为谓词的语句是元声明，不是世界事实。
pub const META_PREDICATES: &[NodeId] = &[
    META_NEGATES,
    META_ALIAS,
    META_SYMMETRIC,
    META_TRANSITIVE,
    META_SINGLE_VALUED,
    META_BEFORE,
];

pub fn is_experiment_kernel(node: NodeId) -> bool {
    node.0 >= 1 && node.0 <= EXPERIMENT_RESERVED_MAX
}

pub fn is_structural_role(node: NodeId) -> bool {
    STRUCTURAL_ROLES.contains(&node)
}

pub fn is_meta_predicate(node: NodeId) -> bool {
    META_PREDICATES.contains(&node)
}

/// 策略声明谓词：`(P, P, META_X)` / `(¬P, META_NEGATES, P)` 这类"关于谓词性质"
/// 的语句。它们是政策，不是世界实体间的关系，遍历世界事实时必须跳过。
/// （META_ALIAS / META_BEFORE 虽也是元谓词，但它们的语句是数据：别名边、先后边。）
pub fn is_policy_meta(node: NodeId) -> bool {
    matches!(
        node,
        META_NEGATES | META_SYMMETRIC | META_TRANSITIVE | META_SINGLE_VALUED
    )
}

/// 一个待写入的事实。`negated` 用谓词的否定形节点表达，不是缺边。
#[derive(Debug, Clone, Default)]
pub struct FactSpec {
    pub subject: NodeId,
    pub predicate: NodeId,
    pub object: NodeId,
    pub negated: bool,
    pub time: Option<NodeId>,
    pub place: Option<NodeId>,
    pub conditions: Vec<NodeId>,
    /// 作用域（可见性分区），与 `conditions` 是不同的轴、不能互当
    /// （`docs/decision/wml-scope-vs-condition-r16.md`）。不是安全边界。
    pub scopes: Vec<NodeId>,
    pub sources: Vec<NodeId>,
    pub supersedes: Vec<NodeId>,
}

impl FactSpec {
    pub fn new(subject: NodeId, predicate: NodeId, object: NodeId) -> Self {
        FactSpec {
            subject,
            predicate,
            object,
            ..Default::default()
        }
    }

    pub fn negated(mut self) -> Self {
        self.negated = true;
        self
    }

    pub fn at_time(mut self, t: NodeId) -> Self {
        self.time = Some(t);
        self
    }

    pub fn at_place(mut self, p: NodeId) -> Self {
        self.place = Some(p);
        self
    }

    pub fn given(mut self, c: NodeId) -> Self {
        self.conditions.push(c);
        self
    }

    pub fn in_scope(mut self, s: NodeId) -> Self {
        self.scopes.push(s);
        self
    }

    pub fn from_source(mut self, s: NodeId) -> Self {
        self.sources.push(s);
        self
    }

    pub fn superseding(mut self, old: NodeId) -> Self {
        self.supersedes.push(old);
        self
    }
}

/// 读回的事实视图（运行期透镜，不是存储类型）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactView {
    pub node: NodeId,
    pub subject: NodeId,
    /// 谓词节点原样；否定形时它是否定形节点。
    pub predicate: NodeId,
    /// 否定形谓词指向的基谓词；肯定形时为 `None`。
    pub negates: Option<NodeId>,
    pub object: NodeId,
    pub time: Option<NodeId>,
    pub place: Option<NodeId>,
    pub conditions: Vec<NodeId>,
    /// 作用域（可见性分区），与 `conditions` 是不同的轴、不能互当
    /// （`docs/decision/wml-scope-vs-condition-r16.md`）。不是安全边界。
    pub scopes: Vec<NodeId>,
    pub sources: Vec<NodeId>,
    pub supersedes: Vec<NodeId>,
    pub forgotten: bool,
}

impl FactView {
    /// 肯定时即 `predicate` 本身。
    pub fn base_predicate(&self) -> NodeId {
        self.negates.unwrap_or(self.predicate)
    }

    pub fn is_negated(&self) -> bool {
        self.negates.is_some()
    }
}

/// [`AssertResult`]：去重结果分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssertOutcome {
    /// 新建了权威事实节点。
    Created,
    /// 命中已有权威事实，仅补挂了来源绑定（数量见 `attached_sources`）。
    Deduplicated { attached_sources: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssertResult {
    pub statement: NodeId,
    pub outcome: AssertOutcome,
}

/// 结构错误。语法不允许"长得像但不对"的子图静默存在。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrammarError {
    pub node: NodeId,
    pub reason: String,
}

impl std::fmt::Display for GrammarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{}: {}", self.node, self.reason)
    }
}

/// 世界 = 图 + 符号索引。索引可丢，图自足。
#[derive(Debug, Default)]
pub struct World {
    pub graph: Graph,
    pub symbols: SymbolTable,
    /// 标签 → 节点集：同名多节点 = 刻意的歧义，供消歧，不合并。
    labels: HashMap<String, BTreeSet<NodeId>>,
    /// 时间节点 → 时刻（编解码索引，排序语义仍以 META_BEFORE 边为准）。
    times: BTreeMap<NodeId, TimeSpec>,
    time_keys: HashMap<String, NodeId>,
    /// 只读解码视图缓存（M2 实验，默认关闭）。图是唯一权威；缓存随时可弃。
    view_cache: RefCell<ViewCache>,
}

/// 语句解码视图缓存：`stmt → Ok(FactView)`。
///
/// 只缓存成功解码（错误路径每次走 [`decode_fact`] 原价重验，保证结构校验
/// 永不缓存逃逸）。失效策略是**整表清除**：任何 `World` 层写入都会触发；
/// 直接操作公开字段 `World::graph` 绕过本层 —— 调用方必须显式
/// [`World::invalidate_view_cache`]。图本身始终是权威：缓存可整体丢弃，
/// 语义不变，只是回到原价解码。
#[derive(Debug, Default)]
pub struct ViewCache {
    enabled: bool,
    map: HashMap<NodeId, FactView>,
    hits: u64,
    misses: u64,
    invalidations: u64,
}

impl ViewCache {
    /// 缓存近似额外内存：每条 = 键 8B + FactView 本体 + HashMap 桶/控制开销 ~48B。
    pub fn approx_bytes(&self) -> usize {
        self.map.len() * (8 + std::mem::size_of::<FactView>() + 48)
    }
}

impl World {
    /// 从一份已持久化的图 + 符号索引重建世界（第 17 轮，`persist` 适配层用）。
    /// 约定不变："图 + 符号索引；索引可丢，图自足"——`labels` 与时间索引从
    /// 符号表重建，语义（`status`/冲突/现行性/别名/时间先后）全部由图边自证。
    ///
    /// 同名异实体：符号表每标签单值，多值性由适配层的**限定符绑定**携带
    /// （`"<显示形>\u{1f}<node-id>"`，[`crate::persist::HOMONYM_SEP`]）；这里把
    /// 限定符条目展开回多值标签索引，使其不成为任何节点的显示标签。
    /// 时间节点约定标签 `"T<iso>"`（[`World::time_node`] 写入）：能解析成时刻的
    /// `T` 标签恢复时间身份归一索引；不认识 `T` 前缀的普通标签不受影响。
    pub fn from_parts(graph: Graph, symbols: SymbolTable) -> World {
        let mut w = World {
            graph,
            symbols,
            labels: HashMap::new(),
            times: BTreeMap::new(),
            time_keys: HashMap::new(),
            view_cache: RefCell::new(ViewCache::default()),
        };
        for (label, node) in w.symbols.entries() {
            if let Some((display, id)) = crate::persist::split_homonym_binding(&label) {
                if id == node && w.graph.node_exists(node) {
                    w.labels.entry(binary_symbol::normalize(&display)).or_default().insert(node);
                }
                continue; // 限定符条目不是显示标签，也不是时间标签
            }
            let key = binary_symbol::normalize(&label);
            w.labels.entry(key).or_default().insert(node);
            if let Some(iso) = label.strip_prefix('T') {
                if let Some(spec) = TimeSpec::parse(iso) {
                    w.time_keys.insert(spec.to_iso(), node);
                    w.times.insert(node, spec);
                }
            }
        }
        w
    }

    /// 引导内核与实验结构节点。id 固定，可重放。
    pub fn new() -> Self {
        let mut w = World::default();
        for (id, _) in kernel::KERNEL_NODES {
            w.graph.create_node_with_id(*id).expect("kernel ids are fresh");
        }
        for (id, _) in kernel::KERNEL_NODES.iter().skip(1) {
            w.graph.connect(kernel::KERNEL_ROOT, *id).expect("kernel root link");
        }
        for id in [ROLE_PLACE, META_NEGATES, META_ALIAS, META_SYMMETRIC, META_TRANSITIVE, META_SINGLE_VALUED, META_BEFORE, ROLE_SCOPE] {
            w.graph.create_node_with_id(id).expect("experiment ids are fresh");
            w.graph.connect(kernel::KERNEL_ROOT, id).expect("experiment nodes hang off kernel root");
        }
        // 引导期元声明：别名 = 对称 + 传递；先后 = 传递。
        w.declare(META_ALIAS, META_ALIAS, META_SYMMETRIC);
        w.declare(META_ALIAS, META_ALIAS, META_TRANSITIVE);
        w.declare(META_BEFORE, META_BEFORE, META_TRANSITIVE);
        w
    }

    /// 写一条元声明 `(subject, predicate, object)`；`find_plain` 保证幂等。
    fn declare(&mut self, subject: NodeId, predicate: NodeId, object: NodeId) -> NodeId {
        if let Some(existing) = self.find_plain(subject, predicate, object) {
            return existing;
        }
        let stmt = self.graph.create_node();
        self.graph.connect(stmt, MARKER_STATEMENT).expect("fresh node");
        self.bind(stmt, ROLE_SUBJECT, subject);
        self.bind(stmt, ROLE_PREDICATE, predicate);
        self.bind(stmt, ROLE_OBJECT, object);
        self.dirty();
        stmt
    }

    /// 最简三元声明查找（用于元声明的幂等）。只认**现行**语句：
    /// 被取代的声明不算"已存在"，撤销后可重新声明（审查缺陷 B1 的配套修复）。
    fn find_plain(&self, subject: NodeId, predicate: NodeId, object: NodeId) -> Option<NodeId> {
        for stmt in self.statements_with_role(subject, ROLE_SUBJECT) {
            if let Ok(v) = decode_fact(&self.graph, stmt) {
                if v.predicate == predicate && v.object == object && crate::semantics::is_current(self, stmt) {
                    return Some(stmt);
                }
            }
        }
        None
    }

    /// `owner → b, b → role, b → value`。三连边，无字段。
    fn bind(&mut self, owner: NodeId, role: NodeId, value: NodeId) -> NodeId {
        let b = self.graph.create_node();
        self.graph.connect(owner, b).expect("fresh binding");
        self.graph.connect(b, role).expect("fresh binding");
        self.graph.connect(b, value).expect("fresh binding");
        b
    }

    // ------------------------------------------------------------- 词汇表

    /// 唯一标签 → 节点。标签已被多个节点占用（同名不同人）时，写入确定性地
    /// 落到最小 id 节点 —— 调用方应当先用 [`World::resolve`] 消歧；歧义本身
    /// 始终可由 [`World::resolve`] 显式观察到，绝不静默合并身份。
    pub fn intern(&mut self, label: &str) -> NodeId {
        let key = binary_symbol::normalize(label);
        match self.labels.get(&key) {
            Some(set) => *set.iter().next().expect("non-empty set"),
            None => {
                let n = self.graph.create_node();
                self.attach_label(n, label);
                n
            }
        }
    }

    /// 给节点挂显示标签；允许多节点共享同一标签（同名歧义显式保留）。
    pub fn name(&mut self, node: NodeId, label: &str) {
        self.attach_label(node, label);
    }

    fn attach_label(&mut self, node: NodeId, label: &str) {
        let key = binary_symbol::normalize(label);
        if key.is_empty() {
            return;
        }
        self.labels.entry(key).or_default().insert(node);
        self.symbols.bind(label, node);
    }

    /// 全部标签绑定 `(normalized key, node)`，**含同名多实体**（第 17 轮持久化用）。
    /// [`SymbolTable`] 每标签单值（后绑者收走前者的标签），同名的多值性只存在
    /// 本索引里；持久化适配层据此写出限定符绑定（见 `persist`）。
    pub fn label_bindings(&self) -> Vec<(String, NodeId)> {
        let mut out = Vec::new();
        for (key, set) in &self.labels {
            for n in set {
                out.push((key.clone(), *n));
            }
        }
        out.sort();
        out
    }

    /// 一个 normalized 标签的显示形：任一成员节点上归一后等于该键的原始标签。
    pub fn label_display(&self, key: &str) -> Option<String> {
        let set = self.labels.get(key)?;
        for n in set {
            for l in self.symbols.labels_of(*n) {
                if binary_symbol::normalize(l) == key {
                    return Some(l.clone());
                }
            }
        }
        None
    }

    /// 标签解析：唯一 / 歧义（返回全部候选）/ 未知。
    pub fn resolve(&self, label: &str) -> Resolution {
        match self.labels.get(&binary_symbol::normalize(label)) {
            None => Resolution::Unknown,
            Some(set) if set.len() == 1 => Resolution::Unique(*set.iter().next().expect("len == 1")),
            Some(set) => Resolution::Ambiguous(set.iter().copied().collect()),
        }
    }

    /// 时刻节点：同一时刻（精确到秒）共享一个节点 —— 时间身份归一。
    pub fn time_node(&mut self, spec: TimeSpec) -> NodeId {
        let key = spec.to_iso();
        if let Some(n) = self.time_keys.get(&key) {
            return *n;
        }
        let n = self.graph.create_node();
        self.time_keys.insert(key.clone(), n);
        self.times.insert(n, spec);
        self.attach_label(n, &format!("T{}", key));
        n
    }

    pub fn time_of(&self, node: NodeId) -> Option<TimeSpec> {
        self.times.get(&node).copied()
    }

    /// 否定形谓词：`¬P` 是独立节点，并由元声明 `(¬P, META_NEGATES, P)` 解码。
    /// 已有**现行**声明时复用其否定形节点（M3.3：被遗忘/被取代的旧声明不算
    /// "已有"，会重建 —— 撤销后 `negative_of` 得到新节点，用
    /// [`World::declare_negates`] 指回旧节点即可恢复旧数据的否定解读）。
    pub fn negative_of(&mut self, base: NodeId) -> NodeId {
        if let Some(neg) = internals::negation_form_of_graph(&self.graph, base) {
            return neg;
        }
        let base_label = self.symbols.label_of(base).map(str::to_owned).unwrap_or_else(|| format!("#{}", base.0));
        let neg = self.graph.create_node();
        self.attach_label(neg, &format!("¬{base_label}"));
        self.declare(neg, META_NEGATES, base);
        neg
    }

    /// 显式声明 `neg` 是 `base` 的否定形（用于"殴打⁻ 也是 打⁻"这类归一）。
    /// 返回声明语句（find_plain 幂等：已有现行声明时复用原语句）。
    pub fn declare_negates(&mut self, neg: NodeId, base: NodeId) -> NodeId {
        self.declare(neg, META_NEGATES, base)
    }

    pub fn declare_alias(&mut self, alias: NodeId, canonical: NodeId) {
        self.declare(alias, META_ALIAS, canonical);
    }

    pub fn declare_symmetric(&mut self, p: NodeId) {
        self.declare(p, p, META_SYMMETRIC);
    }

    pub fn declare_transitive(&mut self, p: NodeId) {
        self.declare(p, p, META_TRANSITIVE);
    }

    pub fn declare_single_valued(&mut self, p: NodeId) -> NodeId {
        self.declare(p, p, META_SINGLE_VALUED)
    }

    /// 先后声明：`(Ta, META_BEFORE, Tb)`，图上普通语句（META_BEFORE 已声明传递）。
    pub fn declare_before(&mut self, a: NodeId, b: NodeId) -> NodeId {
        self.declare(a, META_BEFORE, b)
    }    // ------------------------------------------------------------- 写入

    /// 写入事实。语义相同的重述（别名归一后同 主语/基谓词/宾语/时间/地点/条件集/scope 集）
    /// 折叠到同一权威节点，只补挂新来源；`supersedes`/否定形照常。
    /// 写一条事实（带归一去重）。去重键 = (canonical 主语, 基谓词, 极性,
    /// canonical 宾语, 时间, 地点, 排序条件集, 排序 scope 集)，**不含来源与取代**：
    /// 同命题重述折叠并补挂来源；携带 `superseding` 的同命题重述同样被折叠
    /// （取代信息丢弃）—— 携带取代的修订必须换命题（新宾语/新上下文），
    /// 见 tests/grammar.rs 的取代用例。已知限制，实验内不改。
    /// scope 与条件是不同的键成分：`scope S` 与 `if S` 不互相折叠
    /// （第 16 轮，`docs/decision/wml-scope-vs-condition-r16.md`）。
    pub fn assert_fact(&mut self, spec: FactSpec) -> AssertResult {
        let subject = crate::semantics::canonical(self, spec.subject);
        let base_pred = if spec.negated {
            let base = crate::semantics::canonical(self, spec.predicate);
            self.negative_of(base)
        } else {
            crate::semantics::canonical(self, spec.predicate)
        };
        let object = crate::semantics::canonical(self, spec.object);

        let mut conditions: Vec<NodeId> =
            spec.conditions.iter().map(|c| crate::semantics::canonical(self, *c)).collect();
        conditions.sort();
        conditions.dedup();

        let mut scopes: Vec<NodeId> =
            spec.scopes.iter().map(|s| crate::semantics::canonical(self, *s)).collect();
        scopes.sort();
        scopes.dedup();

        if let Some(existing) = self.find_key(
            subject,
            base_pred,
            spec.negated,
            object,
            spec.time,
            spec.place,
            &conditions,
            &scopes,
        ) {
            let mut attached = 0;
            for src in &spec.sources {
                if self.attach_source(existing, *src) {
                    attached += 1;
                }
            }
            if attached > 0 {
                self.dirty();
            }
            return AssertResult { statement: existing, outcome: AssertOutcome::Deduplicated { attached_sources: attached } };
        }

        let stmt = self.graph.create_node();
        self.graph.connect(stmt, MARKER_STATEMENT).expect("fresh statement");
        self.bind(stmt, ROLE_SUBJECT, subject);
        self.bind(stmt, ROLE_PREDICATE, base_pred);
        self.bind(stmt, ROLE_OBJECT, object);
        if let Some(t) = spec.time {
            self.bind(stmt, ROLE_TIME, t);
        }
        if let Some(p) = spec.place {
            self.bind(stmt, ROLE_PLACE, p);
        }
        for c in &conditions {
            self.bind(stmt, ROLE_CONDITION, *c);
        }
        for s in &scopes {
            self.bind(stmt, ROLE_SCOPE, *s);
        }
        for s in &spec.sources {
            self.bind(stmt, ROLE_SOURCE, *s);
        }
        for old in &spec.supersedes {
            self.bind(stmt, ROLE_SUPERSEDES, *old);
        }
        self.dirty();
        AssertResult { statement: stmt, outcome: AssertOutcome::Created }
    }

    /// 与 [`World::assert_fact`] 相同的形状，但**不去重**：每次调用都新建语句。
    /// 仅用于压缩率对照实验。
    pub fn assert_fact_raw(&mut self, spec: FactSpec) -> NodeId {
        let base_pred = if spec.negated {
            self.negative_of(crate::semantics::canonical(self, spec.predicate))
        } else {
            crate::semantics::canonical(self, spec.predicate)
        };
        let stmt = self.graph.create_node();
        self.graph.connect(stmt, MARKER_STATEMENT).expect("fresh statement");
        self.bind(stmt, ROLE_SUBJECT, spec.subject);
        self.bind(stmt, ROLE_PREDICATE, base_pred);
        self.bind(stmt, ROLE_OBJECT, spec.object);
        if let Some(t) = spec.time {
            self.bind(stmt, ROLE_TIME, t);
        }
        if let Some(p) = spec.place {
            self.bind(stmt, ROLE_PLACE, p);
        }
        for c in &spec.conditions {
            self.bind(stmt, ROLE_CONDITION, *c);
        }
        for s in &spec.scopes {
            self.bind(stmt, ROLE_SCOPE, *s);
        }
        for s in &spec.sources {
            self.bind(stmt, ROLE_SOURCE, *s);
        }
        for old in &spec.supersedes {
            self.bind(stmt, ROLE_SUPERSEDES, *old);
        }
        self.dirty();
        stmt
    }

    /// 给既有事实补来源；同源重复返回 false（折叠，不增长）。
    fn attach_source(&mut self, stmt: NodeId, src: NodeId) -> bool {
        for b in self.graph.outgoing(stmt) {
            if self.graph.exists(b, ROLE_SOURCE) && self.binding_value(b) == Some(src) {
                return false;
            }
        }
        self.bind(stmt, ROLE_SOURCE, src);
        self.dirty();
        true
    }

    fn binding_value(&self, b: NodeId) -> Option<NodeId> {
        self.graph.outgoing(b).into_iter().find(|t| !is_structural_role(*t))
    }

    /// 标记遗忘：退出常规检索，但边仍在图中（不是删除）。
    pub fn forget(&mut self, stmt: NodeId) {
        self.graph.connect(stmt, MARKER_FORGOTTEN).expect("statement exists");
        self.dirty();
    }

    // ------------------------------------------------------------- 视图缓存（M2 只读优化实验）

    /// 开/关解码视图缓存（默认关闭）。关闭不清空已缓存内容，
    /// 但不再命中也不再增长。
    pub fn enable_view_cache(&mut self, on: bool) {
        self.view_cache.borrow_mut().enabled = on;
    }

    /// 清空缓存。`World` 层写入自动触发；直接操作 [`World::graph`]
    /// 的调用方必须在读回前手动调用本方法。
    pub fn invalidate_view_cache(&self) {
        let mut c = self.view_cache.borrow_mut();
        if !c.map.is_empty() {
            c.invalidations += 1;
        }
        c.map.clear();
    }

    fn dirty(&self) {
        if self.view_cache.borrow().enabled && !self.view_cache.borrow().map.is_empty() {
            self.invalidate_view_cache();
        }
    }

    /// 带缓存的语句解码。与 [`decode_fact`](`Self::graph` 上的裸解码) 语义
    /// 完全一致：命中返回缓存视图的克隆；未命中原价解码，成功才入缓存，
    /// 失败（结构违规）永不缓存。
    pub fn cached_fact(&self, stmt: NodeId) -> Result<FactView, GrammarError> {
        let hit = {
            let c = self.view_cache.borrow();
            if c.enabled { c.map.get(&stmt).cloned() } else { None }
        };
        if let Some(v) = hit {
            self.view_cache.borrow_mut().hits += 1;
            return Ok(v);
        }
        let r = decode_fact(&self.graph, stmt);
        if let Ok(v) = &r {
            let mut c = self.view_cache.borrow_mut();
            if c.enabled {
                c.misses += 1;
                c.map.insert(stmt, v.clone());
            }
        }
        r
    }

    /// 缓存统计：(hits, misses, invalidations, 已缓存条数, 近似额外字节)。
    pub fn view_cache_stats(&self) -> (u64, u64, u64, usize, usize) {
        let c = self.view_cache.borrow();
        (c.hits, c.misses, c.invalidations, c.map.len(), c.approx_bytes())
    }

    // ------------------------------------------------------------- 检索原语

    /// 值为 `value`、角色为 `role` 的绑定所在的全部语句。
    ///
    /// M6 F2 修复：结构角色节点永远不是绑定的**值**（绑定 = 恰一角色边 + 恰一
    /// 非角色值边，见 [`decode_fact`]）。`value` 为结构角色时，`incoming(value)`
    /// 里全是同角色绑定的**角色边**，`exists(b, role)` 在 `value == role`
    /// （如 #4/#4）时被角色边自身满足，旧实现会返回全部带该角色绑定的语句，
    /// 并经 `status`/`closure`/`neighbors_along` 等不复查值的调用方外溢。
    /// 按边定义结果恒为空：O(1) 早退，普通值节点路径不变。
    pub fn statements_with_role(&self, value: NodeId, role: NodeId) -> Vec<NodeId> {
        if is_structural_role(value) {
            return Vec::new();
        }
        // M5：去重用有序集合（原 `Vec::contains` 在高扇入节点上是 O(k²)）。
        // 输出本来就是升序去重，行为不变。
        let mut out = BTreeSet::new();
        for b in self.graph.incoming(value) {
            if !self.graph.exists(b, role) {
                continue;
            }
            for owner in self.graph.incoming(b) {
                if is_statement(&self.graph, owner) {
                    out.insert(owner);
                }
            }
        }
        out.into_iter().collect()
    }

    pub fn statements_touching(&self, node: NodeId) -> Vec<NodeId> {
        let mut out = self.statements_with_role(node, ROLE_SUBJECT);
        for role in [ROLE_OBJECT, ROLE_TIME, ROLE_PLACE, ROLE_SOURCE, ROLE_CONDITION] {
            for s in self.statements_with_role(node, role) {
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        out.sort();
        out
    }

    pub fn all_statements(&self) -> Vec<NodeId> {
        let mut out: Vec<NodeId> = self
            .graph
            .incoming(MARKER_STATEMENT)
            .into_iter()
            .filter(|n| is_statement(&self.graph, *n))
            .collect();
        out.sort();
        out
    }

    /// 去重键查找（否定形谓词参与匹配）。
    fn find_key(
        &self,
        subject: NodeId,
        predicate: NodeId,
        negated: bool,
        object: NodeId,
        time: Option<NodeId>,
        place: Option<NodeId>,
        conditions: &[NodeId],
        scopes: &[NodeId],
    ) -> Option<NodeId> {
        for stmt in self.statements_with_role(subject, ROLE_SUBJECT) {
            let Ok(v) = decode_fact(&self.graph, stmt) else { continue };
            // 遗忘已退出常规检索（forget 文档语义）：重述不得折叠进已遗忘语句，
            // 否则"撤回后再次确认"会命中遗忘语句、永远查不到（M4 对抗测试 D2）。
            // 与 find_plain（只认现行）和 status（过滤 forgotten）同一取向。
            if v.forgotten {
                continue;
            }
            // `predicate` 传入的是**存储谓词节点**（否定事实是否定形 ¬p），
            // 与语句的原始谓词节点比较 —— 审查缺陷 B3：此前用 base_predicate()
            //（¬p 会映射回 p）比较，否定事实永不匹配、从不折叠。
            if v.predicate != predicate
                || v.is_negated() != negated
                || v.object != object
                || v.time != time
                || v.place != place
            {
                continue;
            }
            let mut have: Vec<NodeId> = v.conditions.clone();
            have.sort();
            if have != conditions {
                continue;
            }
            let mut have_scopes: Vec<NodeId> = v.scopes.clone();
            have_scopes.sort();
            if have_scopes != scopes {
                continue;
            }
            return Some(stmt);
        }
        None
    }
}

/// 标签解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Unique(NodeId),
    Ambiguous(Vec<NodeId>),
    Unknown,
}

/// 节点是否站在事实/元声明的形状中心。
pub fn is_statement(graph: &Graph, node: NodeId) -> bool {
    !is_experiment_kernel(node) && graph.exists(node, MARKER_STATEMENT)
}

/// 严格解码：形状有任何偏差即 `Err`，不做静默修补。
pub fn decode_fact(graph: &Graph, node: NodeId) -> Result<FactView, GrammarError> {
    let err = |reason: String| GrammarError { node, reason };
    if !is_statement(graph, node) {
        return Err(err("not a statement (missing MARKER_STATEMENT link)".into()));
    }

    // 单趟收集：每个绑定只做一次出边扫描，就地分类角色/值。
    // 旧实现每绑定建 2 个中间 Vec、每角色 1 个 BTreeMap 槽 + 1 次 clone，
    // 这些堆分配占解码常数的大头（M3.1 无缓存优化，语义与错误不变）。
    let mut subject: Option<NodeId> = None;
    let mut predicate: Option<NodeId> = None;
    let mut object: Option<NodeId> = None;
    let mut time: Option<NodeId> = None;
    let mut place: Option<NodeId> = None;
    let mut subject_n = 0usize;
    let mut predicate_n = 0usize;
    let mut object_n = 0usize;
    let mut time_n = 0usize;
    let mut place_n = 0usize;
    let mut conditions = Vec::new();
    let mut scopes = Vec::new();
    let mut sources = Vec::new();
    let mut supersedes = Vec::new();

    for cand in graph.outgoing(node) {
        if cand == MARKER_FORGOTTEN {
            continue;
        }
        if is_experiment_kernel(cand) {
            continue; // MARKER_STATEMENT 等标记
        }
        // 绑定节点：恰两条出边 —— 一条角色、一条值。
        let outs = graph.outgoing(cand);
        let mut role = None;
        let mut value = None;
        let mut role_n = 0usize;
        for t in outs.iter().copied() {
            if is_structural_role(t) {
                role_n += 1;
                role = Some(t);
            } else {
                value = Some(t);
            }
        }
        // outs.len()==2 且恰一角色 ⇒ 恰一值；其余组合按原格式报错
        //（错误路径才建 Vec，热路径零额外分配）。
        if outs.len() != 2 || role_n != 1 {
            let roles: Vec<NodeId> = outs.iter().copied().filter(|t| is_structural_role(*t)).collect();
            let values: Vec<NodeId> = outs.iter().copied().filter(|t| !is_structural_role(*t)).collect();
            return Err(err(format!(
                "binding #{cand} must have exactly one role edge and one value edge, got {roles:?}/{values:?}"
            )));
        }
        let value = value.unwrap();
        match role.unwrap() {
            ROLE_SUBJECT => { subject_n += 1; subject = Some(value); }
            ROLE_PREDICATE => { predicate_n += 1; predicate = Some(value); }
            ROLE_OBJECT => { object_n += 1; object = Some(value); }
            ROLE_TIME => { time_n += 1; time = Some(value); }
            ROLE_PLACE => { place_n += 1; place = Some(value); }
            ROLE_CONDITION => conditions.push(value),
            ROLE_SCOPE => scopes.push(value),
            ROLE_SOURCE => sources.push(value),
            ROLE_SUPERSEDES => supersedes.push(value),
            _ => unreachable!("is_structural_role 只含上述 9 角色"),
        }
    }

    // 单值角色超限检查：与旧 `exactly` 同序（subject→predicate→object→time→place），
    // 扫描完成后统一判，保证多缺陷语句报出同一条错误。
    for (n, name) in [
        (subject_n, "subject"),
        (predicate_n, "predicate"),
        (object_n, "object"),
        (time_n, "time"),
        (place_n, "place"),
    ] {
        if n > 1 {
            return Err(GrammarError {
                node,
                reason: format!("{name} allows at most 1 binding(s), got {n}"),
            });
        }
    }

    let (Some(subject), Some(predicate), Some(object)) = (subject, predicate, object) else {
        return Err(err("statement requires exactly one subject, predicate and object".into()));
    };

    let negates = internals::base_of_negation(graph, predicate);

    Ok(FactView {
        node,
        subject,
        predicate,
        negates,
        object,
        time,
        place,
        conditions,
        scopes,
        sources,
        supersedes,
        forgotten: graph.exists(node, MARKER_FORGOTTEN),
    })
}

/// 世界结构体检：所有语句严格解码，所有绑定节点归属清晰。
/// 返回统计；失败时列出全部错误（聚合，而非遇错即停）。
pub fn validate(world: &World) -> Result<WorldStats, Vec<GrammarError>> {
    let mut errors = Vec::new();
    let mut stats = WorldStats::default();
    let graph = &world.graph;

    for n in graph.nodes() {
        if is_experiment_kernel(n) {
            continue;
        }
        let touches_role = graph.outgoing(n).iter().any(|t| is_structural_role(*t));
        if graph.exists(n, MARKER_STATEMENT) {
            match decode_fact(graph, n) {
                Ok(v) => {
                    stats.statements += 1;
                    if v.is_negated() {
                        stats.negated += 1;
                    }
                    if v.forgotten {
                        stats.forgotten += 1;
                    }
                    if !v.sources.is_empty() {
                        stats.sourced += 1;
                    }
                    stats.bindings += graph.outgoing(n).len();
                }
                Err(e) => errors.push(e),
            }
        } else if touches_role {
            // 绑定节点：必须被恰好一个语句持有。
            let owners: Vec<NodeId> =
                graph.incoming(n).into_iter().filter(|o| is_statement(graph, *o)).collect();
            if owners.is_empty() {
                errors.push(GrammarError { node: n, reason: "binding-like node has no statement owner".into() });
            } else if owners.len() > 1 {
                errors.push(GrammarError { node: n, reason: format!("binding-like node claimed by {} statements", owners.len()) });
            }
        }
    }
    stats.nodes = graph.node_count();
    stats.links = graph.link_count();
    if errors.is_empty() {
        Ok(stats)
    } else {
        errors.sort_by(|a, b| a.node.cmp(&b.node));
        Err(errors)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorldStats {
    pub nodes: usize,
    pub links: u64,
    pub statements: usize,
    pub bindings: usize,
    pub negated: usize,
    pub forgotten: usize,
    pub sourced: usize,
}

pub(crate) mod internals {
    //! 查询/推理所需的图上原语。对外主入口在 [`crate::semantics`]，
    //! 这里放 [`super::World`] 与裸 [`Graph`] 两个层面的共享实现。
    //!
    //! 注意：本模块**不得**在扫描否定声明时用 [`decode_fact`] 读声明语句本身
    //! —— 那会互递归（声明的 subject/predicate 又是声明语句的检索键）。
    //! 声明三元组一律走 [`read_decl_triple`]；声明的**现行性**走
    //! [`is_current_graph`]（它 decode 的是声明语句的**取代者**，不是声明
    //! 本身，配合 `NEGATION_RESOLVING` 守卫终止自指图）。

    use super::*;

    thread_local! {
        /// 正在解析"是否否定形"的谓词（本线程）。自指声明图（声明语句的取代者
        /// 又使用该否定形谓词）会让 decode_fact ↔ 声明现行性检查互递归；
        /// 再入同一谓词按环开放处理：嵌套层退回直读、不做现行性过滤
        ///（与 is_current 对取代环的"开放"处理同一取向）。正常图永不触发。
        static NEGATION_RESOLVING: RefCell<BTreeSet<NodeId>> = const { RefCell::new(BTreeSet::new()) };
    }

    /// 图级的语句现行性判定：未遗忘，且没有现行的取代者（取代环按开放处理）。
    /// 与语义层 [`crate::semantics::is_current`] 同一定义 —— 那里只是这里的委托。
    ///
    /// **迭代实现**（2026-11-01 授权迭代化）：与原递归版严格等价 —— 同样的
    /// DFS 顺序、共享单调 `seen`、环开放短路；深链不再消耗调用方栈
    /// （实测：默认栈 100k 深链通过，见 `p0_deep_chain_stack`）。
    pub fn is_current_graph(graph: &Graph, stmt: NodeId) -> bool {
        let mut seen = BTreeSet::new();
        is_current_walk_graph(graph, stmt, &mut seen)
    }

    /// 显式栈的 walk。与原递归版逐点等价：
    /// - 入口先 `seen.insert`，重复出现 → `true`（环开放）；
    /// - decode 失败或已遗忘 → `false`；
    /// - 否则 `!has_current_superseder(stmt)`，取代者扫描按
    ///   `incoming(stmt)` 的绑定序、每绑定 `incoming(b)` 的属主序推进，
    ///   子 walk 为真即整扫描真（短路）。
    fn is_current_walk_graph(graph: &Graph, stmt: NodeId, seen: &mut BTreeSet<NodeId>) -> bool {
        /// 挂起帧：`Scan` 是 `has_current_superseder(stmt)` 的进行时
        ///（绑定表 + 属主表 + 各自游标）。
        enum Frame {
            Walk(NodeId),
            Scan { stmt: NodeId, binders: Vec<NodeId>, bi: usize, owners: Vec<NodeId>, oi: usize },
        }
        let mut stack: Vec<Frame> = vec![Frame::Walk(stmt)];
        // 刚完成的子任务的返回值；None = 尚无（父帧正等子帧）。
        let mut child: Option<bool> = None;
        loop {
            let Some(frame) = stack.last_mut() else {
                return child.expect("bottom walk must produce a value");
            };
            match frame {
                Frame::Walk(stmt) => {
                    let stmt = *stmt;
                    stack.pop();
                    if !seen.insert(stmt) {
                        child = Some(true); // 取代环按开放处理
                        continue;
                    }
                    let Ok(v) = decode_fact(graph, stmt) else {
                        child = Some(false);
                        continue;
                    };
                    if v.forgotten {
                        child = Some(false);
                        continue;
                    }
                    // walk 值 = !scan 值，由 Scan 完成时取反回填。
                    let binders: Vec<NodeId> = graph
                        .incoming(stmt)
                        .into_iter()
                        .filter(|&b| graph.exists(b, ROLE_SUPERSEDES))
                        .collect();
                    stack.push(Frame::Scan { stmt, binders, bi: 0, owners: Vec::new(), oi: 0 });
                    child = None;
                }
                Frame::Scan { stmt, binders, bi, owners, oi } => {
                    if child == Some(true) {
                        // 任一属主现行 → 扫描真 → 所属 walk 假（!true）。
                        stack.pop();
                        child = Some(false);
                        continue;
                    }
                    // child==Some(false) 或 None：推进属主/绑定游标。
                    if *oi < owners.len() {
                        let owner = owners[*oi];
                        *oi += 1;
                        stack.push(Frame::Walk(owner));
                        child = None;
                        continue;
                    }
                    let stmt = *stmt;
                    loop {
                        if *bi >= binders.len() {
                            stack.pop();
                            child = Some(true); // 扫描假 → walk 真（!false）
                            break;
                        }
                        let b = binders[*bi];
                        *bi += 1;
                        let own: Vec<NodeId> =
                            graph.incoming(b).into_iter().filter(|&o| o != stmt).collect();
                        if !own.is_empty() {
                            *owners = own;
                            *oi = 0;
                            break;
                        }
                    }
                }
            }
        }
    }

    /// 是否存在现行的取代者：ROLE_SUPERSEDES 指向 `stmt` 的现行语句。
    /// 属主逐个走迭代版 walk（共享 `seen`，DFS 序与原递归一致）。
    fn has_current_superseder(graph: &Graph, stmt: NodeId, seen: &mut BTreeSet<NodeId>) -> bool {
        for b in graph.incoming(stmt) {
            if !graph.exists(b, ROLE_SUPERSEDES) {
                continue;
            }
            for owner in graph.incoming(b) {
                if owner == stmt {
                    continue;
                }
                if is_current_walk_graph(graph, owner, seen) {
                    return true;
                }
            }
        }
        false
    }

    /// 否定**声明语句**是否现行：未遗忘，且没有现行的取代者。
    /// 与 [`is_current_graph`] 的差别：声明三元组已在调用方经 [`read_decl_triple`]
    /// 直读，这里不再整条 decode（省一次否定扫描），只补遗忘标记与取代链。
    /// 每条声明**独立**起一次走查（seen 不跨声明共享 —— 别的声明的走查中间
    /// 节点留在此集合里，会被这里的环开放短路误判为"现行"）。
    fn declaration_current(graph: &Graph, decl: NodeId) -> bool {
        !graph.exists(decl, MARKER_FORGOTTEN)
            && !has_current_superseder(graph, decl, &mut BTreeSet::new())
    }

    /// 非递归直读语句的三元组 (subject, predicate, object)。
    /// 只认最简形状：三个绑定、各一角色值对；其余返回 `None`。
    /// 直读声明三元组 (subject, predicate, object)，**忽略**（而非拒绝）取代/
    /// 时间/地点/条件/来源绑定。否定声明的"修订版"（
    /// `(¬P, META_NEGATES, P).superseding(旧声明)`）携带取代绑定，
    /// [`read_triple`] 的严格三绑定形状会把它们整条读丢（M3.4 对抗测试
    /// 抓到的真缺陷：被修订的声明从扫描中消失）。其余未知角色仍拒绝。
    pub fn read_decl_triple(graph: &Graph, stmt: NodeId) -> Option<(NodeId, NodeId, NodeId)> {
        let mut s = None;
        let mut p = None;
        let mut o = None;
        for b in graph.outgoing(stmt) {
            if is_experiment_kernel(b) {
                continue;
            }
            let outs = graph.outgoing(b);
            if outs.len() != 2 {
                return None;
            }
            let role = outs.iter().copied().find(|t| is_structural_role(*t))?;
            let value = outs.iter().copied().find(|t| !is_structural_role(*t))?;
            match role {
                ROLE_SUBJECT if s.is_none() => s = Some(value),
                ROLE_PREDICATE if p.is_none() => p = Some(value),
                ROLE_OBJECT if o.is_none() => o = Some(value),
                ROLE_SUPERSEDES | ROLE_TIME | ROLE_PLACE | ROLE_CONDITION | ROLE_SOURCE => {}
                _ => return None,
            }
        }
        Some((s?, p?, o?))
    }

    pub fn read_triple(graph: &Graph, stmt: NodeId) -> Option<(NodeId, NodeId, NodeId)> {
        let mut s = None;
        let mut p = None;
        let mut o = None;
        for b in graph.outgoing(stmt) {
            if is_experiment_kernel(b) {
                continue;
            }
            let outs = graph.outgoing(b);
            if outs.len() != 2 {
                return None;
            }
            let role = outs.iter().copied().find(|t| is_structural_role(*t))?;
            let value = outs.iter().copied().find(|t| !is_structural_role(*t))?;
            match role {
                ROLE_SUBJECT if s.is_none() => s = Some(value),
                ROLE_PREDICATE if p.is_none() => p = Some(value),
                ROLE_OBJECT if o.is_none() => o = Some(value),
                _ => return None,
            }
        }
        Some((s?, p?, o?))
    }

    /// `base` 的否定形 `¬base`：找**现行**声明 `(¬base, META_NEGATES, base)`。
    ///
    /// 扫描方向（M3.1b）：否定声明的谓词侧绑定都指向 `META_NEGATES`，其数量
    /// 只与否定声明条数相关、与语料规模无关。旧实现扫 `incoming(base)`（= base
    /// 的全部使用点，随语料线性增长），实测为解码 O(N) 分量的来源；两版对同一
    /// 声明集合做同样的 min 归约，结果逐条等价。
    ///
    /// 现行性过滤（M3.3，D1 修复）：被遗忘或被现行语句取代的声明不再生效
    /// —— 历史声明语句保留在图上（证据可查），但事实查询只认现行声明。
    pub fn negation_form_of_graph(graph: &Graph, base: NodeId) -> Option<NodeId> {
        let mut found: Option<NodeId> = None;
        for b in graph.incoming(META_NEGATES) {
            if !graph.exists(b, ROLE_PREDICATE) {
                continue;
            }
            for owner in graph.incoming(b) {
                if !is_statement(graph, owner) {
                    continue;
                }
                if let Some((s, p, o)) = read_decl_triple(graph, owner) {
                    if p == META_NEGATES && o == base && declaration_current(graph, owner) {
                        found = Some(match found {
                            Some(x) => x.min(s),
                            None => s,
                        });
                    }
                }
            }
        }
        found
    }

    /// 谓词 `p` 的基形：若 `p` 是否定形，找它声明的**现行** `(p, META_NEGATES, base)`；
    /// 肯定形谓词返回 `None`。方向与 [`negation_form_of_graph`] 相反，不可混用。
    ///
    /// 扫描方向（M3.1b）：候选绑定的谓词侧都指向 `META_NEGATES`（数量 = 否定声明
    /// 条数，与语料规模无关），再按 `s == p` 过滤 —— 与旧实现（扫 `incoming(p)`，
    /// 随 p 的使用点数线性增长）对同一声明集合做同样的 min 归约，结果逐条等价。
    /// 这是解码 O(N) 分量的修复：stub 实测该函数占 10k 解码 ~97%
    /// （174958ns → 4417ns）。
    ///
    /// 现行性过滤（M3.3，D1 修复）：被遗忘或被现行语句取代的声明不再影响解码。
    /// 自指声明图（取代者又使用该否定形谓词）会经 [`is_current_graph`] ↔
    /// [`super::decode_fact`] 互递归 —— 守卫再入同一谓词时退回直读（环开放），
    /// 终止且不改变正常图的语义。
    pub fn base_of_negation(graph: &Graph, p: NodeId) -> Option<NodeId> {
        let fresh = NEGATION_RESOLVING.with(|g| g.borrow_mut().insert(p));
        let found = if fresh {
            let mut found: Option<NodeId> = None;
            for b in graph.incoming(META_NEGATES) {
                if !graph.exists(b, ROLE_PREDICATE) {
                    continue;
                }
                for owner in graph.incoming(b) {
                    if !is_statement(graph, owner) {
                        continue;
                    }
                    if let Some((s, pred, o)) = read_decl_triple(graph, owner) {
                        if pred == META_NEGATES
                            && s == p
                            && declaration_current(graph, owner)
                        {
                            found = Some(match found {
                                Some(x) => x.min(o),
                                None => o,
                            });
                        }
                    }
                }
            }
            found
        } else {
            // 再入（自指声明图）：环开放，直读不过滤。
            let mut found: Option<NodeId> = None;
            for b in graph.incoming(META_NEGATES) {
                if !graph.exists(b, ROLE_PREDICATE) {
                    continue;
                }
                for owner in graph.incoming(b) {
                    if !is_statement(graph, owner) {
                        continue;
                    }
                    if let Some((s, pred, o)) = read_decl_triple(graph, owner) {
                        if pred == META_NEGATES && s == p {
                            found = Some(match found {
                                Some(x) => x.min(o),
                                None => o,
                            });
                        }
                    }
                }
            }
            found
        };
        if fresh {
            NEGATION_RESOLVING.with(|g| {
                g.borrow_mut().remove(&p);
            });
        }
        found
    }
}
