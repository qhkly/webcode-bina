//! Typed executable representation. Does not depend on graph storage or CLI.
use super::R;
use binary_core::NodeId;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Int,
    Bool,
    Bytes,
    Ref,
}
/// Immutable, bounded byte sequence. Sharing does not copy its payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bytes(std::sync::Arc<[u8]>);
impl Bytes {
    pub const MAX_LEN: usize = 65536;
    pub fn new(data: &[u8]) -> R<Self> {
        if data.len() > Self::MAX_LEN {
            return Err("byte array limit exceeded".into());
        }
        Ok(Self(data.into()))
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
    pub fn from_hex(hex: &str) -> R<Self> {
        if hex.len() % 2 != 0
            || hex.len() / 2 > Self::MAX_LEN
            || !hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid byte literal".into());
        }
        let data = hex
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| {
                let nibble = |b: u8| {
                    if b.is_ascii_digit() {
                        b - b'0'
                    } else {
                        b - b'a' + 10
                    }
                };
                nibble(pair[0]) * 16 + nibble(pair[1])
            })
            .collect::<Vec<_>>();
        Self::new(&data)
    }
}
impl std::fmt::Display for Bytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "0x")?;
        for b in self.as_slice() {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Val {
    Int(i64),
    Bool(bool),
    Bytes(Bytes),
    Ref(NodeId),
}
impl std::fmt::Display for Val {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Int(v) => write!(f, "{v}"),
            Self::Bool(v) => write!(f, "{v}"),
            Self::Bytes(v) => write!(f, "{v}"),
            Self::Ref(_) => write!(f, "<ref>"),
        }
    }
}
#[derive(Clone, Debug)]
pub(super) enum Expr {
    Located(NodeId, Box<Expr>),
    Lit(Val),
    Ref(NodeId, Ty),
    Call(NodeId, Ty, Vec<Expr>),
    Let(NodeId, Box<Expr>, Box<Expr>),
    While(NodeId, Box<Expr>, Box<Expr>, Box<Expr>),
    // Heap-only fold IDs in wire order: item, accumulator, exact len/get imports.
    // Keep the ubiquitous Expr inline representation at the pre-fold size.
    ArrayFold(Box<[NodeId; 4]>, Box<Expr>, Box<Expr>, Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    ByteLen(Box<Expr>),
    ByteSlice(Box<Expr>, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Op {
    Add,
    Sub,
    Mul,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    ByteAt,
    ByteConcat,
    BytePush,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Assert,
}
/// A suspended interpreter frame. Function and binding IDs belong to the
/// checked graph snapshot, not to memory addresses or machine instructions.
#[derive(Clone, Debug)]
pub struct DebugFrame {
    pub function: Option<NodeId>,
    pub bindings: BTreeMap<NodeId, Val>,
}
pub struct DebugEvent<'a> {
    pub sequence: u64,
    pub entry: bool,
    pub expression: &'static str,
    pub node: Option<NodeId>,
    pub frames: &'a [DebugFrame],
    pub calls_remaining: usize,
}
/// First failing expression, captured before call frames unwind.
#[derive(Clone, Debug)]
pub struct DebugFault {
    pub node: NodeId,
    pub function: Option<NodeId>,
    pub depth: usize,
    pub message: String,
    /// Function identities from the entry frame to the first failing expression.
    pub stack: Vec<Option<NodeId>>,
}
pub type DebugHook<'a> = dyn for<'e> FnMut(DebugEvent<'e>) -> R<()> + 'a;
struct DebugContext<'a> {
    hook: Option<&'a mut DebugHook<'a>>,
    frames: Vec<DebugFrame>,
    sequence: u64,
    entry: bool,
    fault: Option<DebugFault>,
    hook_failed: bool,
}
impl DebugContext<'_> {
    fn enter(&mut self, function: NodeId) {
        self.frames.push(DebugFrame {
            function: Some(function),
            bindings: BTreeMap::new(),
        });
        self.entry = true;
    }
    fn leave(&mut self) {
        self.frames.pop();
        self.entry = false;
    }
    fn observe(
        &mut self,
        env: &BTreeMap<NodeId, Val>,
        expression: &'static str,
        node: Option<NodeId>,
        fuel: usize,
    ) -> R<()> {
        if self.hook.is_none() { return Ok(()); }
        if self.sequence >= 100_000 {
            return Err("debug expression budget exceeded".into());
        }
        self.sequence += 1;
        self.frames
            .last_mut()
            .ok_or("missing debug frame")?
            .bindings
            .clone_from(env);
        let entry = std::mem::take(&mut self.entry);
        let result = (self.hook.as_mut().expect("interactive hook"))(DebugEvent {
            sequence: self.sequence,
            entry,
            expression,
            node,
            frames: &self.frames,
            calls_remaining: fuel,
        });
        if result.is_err() {
            self.hook_failed = true;
        }
        result
    }
}
/// Opt-in interpreter counters. Counts logical lexical bindings, not
/// allocation bytes, native stack usage, or operating-system RSS.
#[derive(Debug, Default)]
pub struct ExecutionStats {
    pub expressions: u64,
    pub calls: u64,
    pub max_call_depth: usize,
    pub peak_live_bindings: usize,
    pub node_visits: BTreeMap<NodeId, u64>,
    suspended_bindings: usize,
}
impl ExecutionStats {
    fn observe(&mut self, node: Option<NodeId>, depth: usize, bindings: usize) -> R<()> {
        if self.expressions >= 1_000_000 {
            return Err("profile expression budget exceeded".into());
        }
        self.expressions += 1;
        self.max_call_depth = self.max_call_depth.max(depth);
        self.peak_live_bindings = self
            .peak_live_bindings
            .max(self.suspended_bindings + bindings);
        if let Some(node) = node {
            *self.node_visits.entry(node).or_default() += 1;
        }
        Ok(())
    }
}
impl Expr {
    pub(super) fn check_fold_imports(&self, imports: &BTreeMap<NodeId,Import>) -> R<()> {
        use crate::collections::IterationKind;
        fn bare(mut e:&Expr)->&Expr {
            while let Expr::Located(_,inner)=e { e=inner; }
            e
        }
        fn known_kind(e:&Expr,imports:&BTreeMap<NodeId,Import>,known:&BTreeMap<NodeId,IterationKind>)->Option<IterationKind> {
            match bare(e) {
                Expr::Ref(id,Ty::Ref)=>known.get(id).copied(),
                Expr::Call(id,Ty::Ref,_)=>IterationKind::ALL.into_iter().find(|kind|imports.get(id)==crate::collections::standard_import(kind.constructor()).as_ref()),
                _=>None,
            }
        }
        fn walk(e:&Expr,imports:&BTreeMap<NodeId,Import>,known:&mut BTreeMap<NodeId,IterationKind>)->R<()> {
            match e {
                Expr::ArrayFold(fold_ids,a,b,c) => {
                    let [_,_,len,get]=fold_ids.as_ref();
                    let kind=IterationKind::from_imports(imports.get(len),imports.get(get))
                        .ok_or("iteration requires exact standard array or Vec imports")?;
                    if !matches!(bare(a),Expr::Ref(..)) || known_kind(a,imports,known)!=Some(kind) {
                        return Err("iteration requires a local fixed Array or Vec matching its exact constructor (not unknown Ref or mismatched kind)".into());
                    }
                    walk(a,imports,known)?; walk(b,imports,known)?; walk(c,imports,known)?;
                }
                Expr::Located(_,a)|Expr::ByteLen(a) => walk(a,imports,known)?,
                Expr::Call(_,_,args) => for a in args { walk(a,imports,known)?; },
                Expr::Let(id,init,body)=>{
                    walk(init,imports,known)?;
                    let kind=known_kind(init,imports,known);
                    if let Some(kind)=kind { known.insert(*id,kind); }
                    let result=walk(body,imports,known);
                    if kind.is_some() { known.remove(id); }
                    result?;
                }
                Expr::Bin(_,a,b)=>{walk(a,imports,known)?;walk(b,imports,known)?;}
                Expr::If(a,b,c)|Expr::While(_,a,b,c)|Expr::ByteSlice(a,b,c)=>{
                    walk(a,imports,known)?; walk(b,imports,known)?; walk(c,imports,known)?;
                }
                Expr::Lit(_)|Expr::Ref(..)=>{}
            }
            Ok(())
        }
        walk(self,imports,&mut BTreeMap::new())
    }
    fn kind(&self) -> &'static str {
        match self {
            Self::Located(_, expr) => expr.kind(),
            Self::Call(..) => "call",
            Self::Ref(..) => "reference",
            Self::Let(..) => "let",
            Self::While(..) => "while",
            Self::ArrayFold(..) => "array_fold",
            Self::Lit(..) => "literal",
            Self::If(..) => "if",
            Self::Bin(..) => "binary",
            Self::ByteLen(..) => "byte_length",
            Self::ByteSlice(..) => "byte_slice",
        }
    }
    fn collect_nodes(&self, nodes: &mut BTreeMap<NodeId, &'static str>) {
        match self {
            Self::Located(id, expr) => {
                nodes.insert(*id, expr.kind());
                expr.collect_nodes(nodes);
            }
            Self::Call(_, _, args) => {
                for arg in args {
                    arg.collect_nodes(nodes);
                }
            }
            Self::Let(_, a, b) | Self::Bin(_, a, b) => {
                a.collect_nodes(nodes);
                b.collect_nodes(nodes);
            }
            Self::If(a, b, c) | Self::While(_, a, b, c) | Self::ByteSlice(a, b, c) | Self::ArrayFold(_,a,b,c) => {
                a.collect_nodes(nodes);
                b.collect_nodes(nodes);
                c.collect_nodes(nodes);
            }
            Self::ByteLen(a) => a.collect_nodes(nodes),
            Self::Lit(_) | Self::Ref(_, _) => {}
        }
    }

    /// Collect direct call targets from checked IR, including lazy branches.
    pub(super) fn call_targets(&self, out: &mut Vec<NodeId>) {
        match self {
            Self::Located(_,expr) | Self::ByteLen(expr) => expr.call_targets(out),
            Self::Call(id,_,args) => {
                out.push(*id);
                for arg in args { arg.call_targets(out); }
            }
            Self::Let(_,a,b) | Self::Bin(_,a,b) => {
                a.call_targets(out); b.call_targets(out);
            }
            Self::ArrayFold(fold_ids,a,b,c) => {
                let [_,_,len,get]=fold_ids.as_ref();
                out.extend([*len,*get]); a.call_targets(out); b.call_targets(out); c.call_targets(out);
            }
            Self::If(a,b,c) | Self::While(_,a,b,c) | Self::ByteSlice(a,b,c) => {
                a.call_targets(out); b.call_targets(out); c.call_targets(out);
            }
            Self::Lit(_) | Self::Ref(_,_) => {}
        }
    }
    pub(super) fn remap_calls(&mut self, ids: &BTreeMap<NodeId, NodeId>) -> R<()> {
        match self {
            Self::Located(_, expr) => expr.remap_calls(ids)?,
            Self::Call(id, _, args) => {
                *id = *ids.get(id).ok_or("unlinked call target")?;
                for arg in args {
                    arg.remap_calls(ids)?;
                }
            }
            Self::Let(_, a, b) | Self::Bin(_, a, b) => {
                a.remap_calls(ids)?;
                b.remap_calls(ids)?;
            }
            Self::ArrayFold(fold_ids,a,b,c) => {
                let [_,_,len,get]=fold_ids.as_mut();
                *len=*ids.get(len).ok_or("unlinked array len")?; *get=*ids.get(get).ok_or("unlinked array get")?;
                a.remap_calls(ids)?; b.remap_calls(ids)?; c.remap_calls(ids)?;
            }
            Self::If(a, b, c) | Self::While(_, a, b, c) | Self::ByteSlice(a, b, c) => {
                a.remap_calls(ids)?;
                b.remap_calls(ids)?;
                c.remap_calls(ids)?;
            }
            Self::ByteLen(a) => a.remap_calls(ids)?,
            Self::Lit(_) | Self::Ref(_, _) => {}
        }
        Ok(())
    }
    pub(super) fn ty(&self) -> Ty {
        match self {
            Self::Located(_, expr) => expr.ty(),
            Self::Ref(_, ty) => *ty,
            Self::Call(_, ty, _) => *ty,
            Self::Let(_, _, body) => body.ty(),
            Self::While(_, init, _, _) | Self::ArrayFold(_,_,init,_) => init.ty(),
            Self::Lit(Val::Int(_)) => Ty::Int,
            Self::Lit(Val::Bool(_)) => Ty::Bool,
            Self::Lit(Val::Bytes(_)) => Ty::Bytes,
            Self::Lit(Val::Ref(_)) => Ty::Ref,
            Self::ByteLen(_) => Ty::Int,
            Self::ByteSlice(..) => Ty::Bytes,
            Self::Bin(Op::ByteConcat | Op::BytePush, _, _) => Ty::Bytes,

            Self::Bin(
                Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::And | Op::Or | Op::Assert,
                _,
                _,
            ) => Ty::Bool,
            Self::Bin(_, _, _) => Ty::Int,
            Self::If(_, a, _) => a.ty(),
        }
    }
    fn eval(
        &self,
        env: &mut BTreeMap<NodeId, Val>,
        functions: &BTreeMap<NodeId, Function>,
        depth: usize,
        fuel: &mut usize,
        debug: &mut Option<DebugContext<'_>>,
        profile: &mut Option<ExecutionStats>,
        host: &mut Option<HostContext<'_>>,
    ) -> R<Val> {
        if let Self::Located(node, expr) = self {
            if let Some(stats) = profile {
                stats.observe(Some(*node), depth, env.len())?;
            }
            if let Some(observer) = debug {
                observer.observe(env, expr.kind(), Some(*node), *fuel)?;
            }
            let result = expr.eval_inner(env, functions, depth, fuel, debug, profile, host);
            if let (Err(message), Some(observer)) = (&result, debug) {
                if observer.fault.is_none() && !observer.hook_failed {
                    observer.fault = Some(DebugFault {
                        node: *node,
                        function: observer.frames.last().and_then(|f| f.function),
                        depth: observer.frames.len(),
                        message: message.clone(),
                        stack: observer.frames.iter().map(|frame| frame.function).collect(),
                    });
                }
            }
            return result;
        }
        if let Some(stats) = profile {
            stats.observe(None, depth, env.len())?;
        }
        if let Some(observer) = debug {
            observer.observe(env, self.kind(), None, *fuel)?;
        }
        self.eval_inner(env, functions, depth, fuel, debug, profile, host)
    }
    // Keep fold-only state off the recursive evaluator's common stack frame.
    // Older ordinary programs must retain their existing depth/fuel budget.
    #[inline(never)]
    fn eval_array_fold(
        &self,
        env: &mut BTreeMap<NodeId, Val>,
        functions: &BTreeMap<NodeId, Function>,
        depth: usize,
        fuel: &mut usize,
        debug: &mut Option<DebugContext<'_>>,
        profile: &mut Option<ExecutionStats>,
        host: &mut Option<HostContext<'_>>,
    ) -> R<Val> {
        let Self::ArrayFold(fold_ids, source, init, step) = self else {
            return Err("expected array fold".into());
        };
        let [item, acc, len_target, get_target] = fold_ids.as_ref();
        use crate::collections::IterationKind;
        let kind=host.as_ref().and_then(|h|IterationKind::from_imports(h.imports.get(len_target),h.imports.get(get_target)))
            .filter(|_|!functions.contains_key(len_target)&&!functions.contains_key(get_target))
            .ok_or("iteration requires exact standard array or Vec imports")?;
        let source_val = source.eval(env, functions, depth, fuel, debug, profile, host)?;
        let initial = init.eval(env, functions, depth, fuel, debug, profile, host)?;
        if item == acc || env.contains_key(item) || env.contains_key(acc) {
            return Err("duplicate active fold binding".into());
        }
        let read = |target: NodeId, args: &[Val], fuel: &mut usize, host: &mut Option<HostContext<'_>>| -> R<Val> {
            if depth >= MAX_DEPTH || *fuel == 0 { return Err("call budget exceeded".into()); }
            *fuel -= 1;
            let h=host.as_mut().ok_or("host grant absent")?;
            let import=h.imports.get(&target).ok_or("array fold import missing")?;
            let value=h.capabilities.invoke(import,args)?;
            if !value_has_type(&value,import.returns) { return Err("host result type mismatch".into()); }
            Ok(value)
        };
        // Pin structure after evaluating source and initial state. The
        // invocation-local Arena denies push/pop through all aliases.
        let pinned=kind==IterationKind::Vec;
        if pinned { host.as_mut().ok_or("host grant absent")?.capabilities.begin_vec_iteration(&source_val)?; }
        let result=(||{
            let Val::Int(len)=read(*len_target, &[source_val.clone()], fuel, host)? else { return Err("iteration length type".into()); };
            if len < 0 { return Err("invalid iteration length".into()); }
            env.insert(*acc,initial);
            for index in 0..len {
                if *fuel == 0 { return Err("loop budget exceeded".into()); }
                *fuel -= 1;
                let value=read(*get_target,&[source_val.clone(),Val::Int(index)],fuel,host)?;
                env.insert(*item,value);
                let next=step.eval(env,functions,depth,fuel,debug,profile,host)?;
                env.insert(*acc,next);
            }
            env.get(acc).cloned().ok_or("unbound fold state".into())
        })();
        env.remove(item); env.remove(acc);
        if pinned {
            let released=host.as_mut().ok_or("host grant absent")?.capabilities.end_vec_iteration(&source_val);
            if result.is_ok() { released?; }
        }
        result
    }
    fn eval_inner(
        &self,
        env: &mut BTreeMap<NodeId, Val>,
        functions: &BTreeMap<NodeId, Function>,
        depth: usize,
        fuel: &mut usize,
        debug: &mut Option<DebugContext<'_>>,
        profile: &mut Option<ExecutionStats>,
        host: &mut Option<HostContext<'_>>,
    ) -> R<Val> {
        match self {
            Self::Located(..) => unreachable!("locations handled by eval"),
            Self::Call(id, _, args) => {
                if !functions.contains_key(id) {
                    let import = host.as_ref().and_then(|h| h.imports.get(id)).cloned()
                        .ok_or("missing checked function or host grant")?;
                    if depth >= MAX_DEPTH || *fuel == 0 {
                        return Err("call budget exceeded".into());
                    }
                    *fuel -= 1;
                    if args.len() != import.parameters.len() {
                        return Err("host argument count mismatch".into());
                    }
                    let mut values = Vec::with_capacity(args.len());
                    for (arg, ty) in args.iter().zip(&import.parameters) {
                        let value = arg.eval(env, functions, depth, fuel, debug, profile, host)?;
                        if !value_has_type(&value, *ty) {
                            return Err("host argument type mismatch".into());
                        }
                        values.push(value);
                    }
                    let result = host.as_mut().ok_or("host grant absent")?
                        .capabilities.invoke(&import, &values)?;
                    if !value_has_type(&result, import.returns) {
                        return Err("host result type mismatch".into());
                    }
                    if let Some(shadow)=host.as_mut().and_then(|h|h.shadow.as_mut()) {
                        if import.alias=="cache"&&import.name=="read"{shadow.read(&values,&result);}
                    }
                    return Ok(result);
                }
                let f = functions.get(id).ok_or("missing checked function")?;
                let mut callee = BTreeMap::new();
                for ((param, _), arg) in f.params.iter().zip(args) {
                    let val = arg.eval(env, functions, depth, fuel, debug, profile, host)?;
                    callee.insert(*param, val);
                }
                if depth >= MAX_DEPTH || *fuel == 0 {
                    return Err("call budget exceeded".into());
                }
                *fuel -= 1;
                if let Some(h)=host.as_mut(){if h.shadow.is_some(){
                    if let Some(value)=native_before_call(h,*id,f,&callee,fuel){return Ok(Val::Int(value));}
                }}
                if let Some(observer) = debug {
                    // Capture the caller after argument evaluation (which may
                    // have entered nested calls), before suspending it.
                    if observer.hook.is_some() {
                        observer.frames.last_mut().ok_or("missing caller frame")?.bindings.clone_from(env);
                    }
                    observer.enter(*id);
                }
                if let Some(stats) = profile {
                    stats.calls += 1;
                    stats.suspended_bindings += env.len();
                }
                let result = f
                    .body
                    .eval(&mut callee, functions, depth + 1, fuel, debug, profile, host);
                if let Some(shadow)=host.as_mut().and_then(|h|h.shadow.as_mut()) {shadow.leave(*id,&result,*fuel);}
                if let Some(stats) = profile {
                    stats.suspended_bindings -= env.len();
                }
                if let Some(observer) = debug {
                    observer.leave();
                }
                result
            }
            Self::Ref(id, _) => env
                .get(id)
                .cloned()
                .ok_or("unbound runtime variable".into()),
            Self::Let(id, init, body) => {
                let value = init.eval(env, functions, depth, fuel, debug, profile, host)?;
                if env.contains_key(id) {
                    return Err("duplicate active binding".into());
                }
                env.insert(*id, value);
                let result = body.eval(env, functions, depth, fuel, debug, profile, host);
                env.remove(id);
                result
            }
            Self::ArrayFold(..) => self.eval_array_fold(env, functions, depth, fuel, debug, profile, host),
            Self::While(id, init, condition, step) => {
                let value = init.eval(env, functions, depth, fuel, debug, profile, host)?;
                if env.contains_key(id) {
                    return Err("duplicate active binding".into());
                }
                env.insert(*id, value);
                let result = (|| -> R<Val> {
                    loop {
                        match condition.eval(env, functions, depth, fuel, debug, profile, host)? {
                            Val::Bool(false) => return env.get(id).cloned().ok_or("unbound loop state".into()),
                            Val::Bool(true) => {}
                            _ => return Err("invalid loop condition".into()),
                        }
                        if *fuel == 0 { return Err("loop budget exceeded".into()); }
                        *fuel -= 1;
                        let next = step.eval(env, functions, depth, fuel, debug, profile, host)?;
                        env.insert(*id, next);
                    }
                })();
                env.remove(id);
                result
            }
            Self::Lit(v) => Ok(v.clone()),
            Self::ByteLen(a) => match a.eval(env, functions, depth, fuel, debug, profile, host)? {
                Val::Bytes(b) => Ok(Val::Int(b.as_slice().len() as i64)),
                _ => Err("expected Bytes".into()),
            },
            Self::ByteSlice(a, b, c) => {
                let value = a.eval(env, functions, depth, fuel, debug, profile, host)?;
                let start = b.eval(env, functions, depth, fuel, debug, profile, host)?;
                let end = c.eval(env, functions, depth, fuel, debug, profile, host)?;
                let (Val::Bytes(value), Val::Int(start), Val::Int(end)) = (value, start, end) else {
                    return Err("invalid byte slice types".into());
                };
                let start = usize::try_from(start).map_err(|_| "byte slice out of bounds")?;
                let end = usize::try_from(end).map_err(|_| "byte slice out of bounds")?;
                Ok(Val::Bytes(Bytes::new(value.as_slice().get(start..end).ok_or("byte slice out of bounds")?)?))
            }
            Self::If(c, a, b) => match c.eval(env, functions, depth, fuel, debug, profile, host)? {
                Val::Bool(true) => a.eval(env, functions, depth, fuel, debug, profile, host),
                Val::Bool(false) => b.eval(env, functions, depth, fuel, debug, profile, host),
                _ => Err("invalid condition".into()),
            },
            Self::Bin(op, a, b) => {
                let a = a.eval(env, functions, depth, fuel, debug, profile, host)?;
                // Boolean operators are short-circuiting in both backends.
                match (op, &a) {
                    (Op::And, Val::Bool(false)) => return Ok(Val::Bool(false)),
                    (Op::Or, Val::Bool(true)) => return Ok(Val::Bool(true)),
                    (Op::And | Op::Or, Val::Bool(_)) => {
                        return b.eval(env, functions, depth, fuel, debug, profile, host)
                    }
                    _ => {}
                }
                let b = b.eval(env, functions, depth, fuel, debug, profile, host)?;
                if matches!(op, Op::Assert) {
                    let (Val::Bool(condition), Val::Bytes(message)) = (a,b) else {
                        return Err("invalid assertion operand types".into());
                    };
                    return super::assertion::bina_check_assert(condition,message.as_slice()).map(Val::Bool);
                }
                if matches!(op, Op::Eq | Op::Ne) {
                    return Ok(Val::Bool(if matches!(op, Op::Eq) {
                        a == b
                    } else {
                        a != b
                    }));
                }
                if matches!(op, Op::ByteConcat | Op::BytePush) {
                    let Val::Bytes(left) = a else {
                        return Err("expected Bytes".into());
                    };
                    let right = match (op, b) {
                        (Op::ByteConcat, Val::Bytes(bytes)) => bytes,
                        (Op::BytePush, Val::Int(n)) => {
                            Bytes::new(&[u8::try_from(n).map_err(|_| "byte value out of range")?])?
                        }
                        _ => return Err("invalid byte construction operands".into()),
                    };
                    let len = left.as_slice().len() + right.as_slice().len();
                    if len > Bytes::MAX_LEN {
                        return Err("byte array limit exceeded".into());
                    }
                    let mut data = Vec::with_capacity(len);
                    data.extend_from_slice(left.as_slice());
                    data.extend_from_slice(right.as_slice());
                    return Ok(Val::Bytes(Bytes(data.into())));
                }
                if matches!(op, Op::ByteAt) {
                    let (Val::Bytes(bytes), Val::Int(index)) = (a, b) else {
                        return Err("expected Bytes and Int".into());
                    };
                    let index = usize::try_from(index).map_err(|_| "byte index out of bounds")?;
                    return bytes
                        .as_slice()
                        .get(index)
                        .map(|b| Val::Int(*b as i64))
                        .ok_or("byte index out of bounds".into());
                }
                let (Val::Int(a), Val::Int(b)) = (a, b) else {
                    return Err("expected Int".into());
                };
                if matches!(op,Op::Div | Op::Rem) && b==0 {return Err("integer division by zero".into());}
                if matches!(op, Op::Shl | Op::Shr) && !(0..64).contains(&b) {return Err("invalid shift count".into());}
                let n = match op {
                    Op::BitAnd => Some(a & b), Op::BitOr => Some(a | b), Op::BitXor => Some(a ^ b),
                    Op::Shl => Some(a.wrapping_shl(b as u32)), Op::Shr => Some(a.wrapping_shr(b as u32)),
                    Op::Div => a.checked_div(b),
                    Op::Rem => a.checked_rem(b),
                    Op::Add => a.checked_add(b),
                    Op::Sub => a.checked_sub(b),
                    Op::Mul => a.checked_mul(b),
                    Op::Lt => return Ok(Val::Bool(a < b)),
                    Op::Le => return Ok(Val::Bool(a <= b)),
                    Op::Gt => return Ok(Val::Bool(a > b)),
                    Op::Ge => return Ok(Val::Bool(a >= b)),
                    _ => return Err("invalid binary operation".into()),
                };
                n.map(Val::Int).ok_or("integer overflow".into())
            }
        }
    }
    pub(super) fn rust(&self) -> String {
        self.rust_for(false)
    }
    fn rust_for(&self, native: bool) -> String {
        match self {
            Self::Located(_, expr) => expr.rust_for(native),
            Self::Call(id, _, args) => {
                let name = format!("function_{}", id.0);
                let context = if native { "context, " } else { "" };
                if args.is_empty() {
                    format!("{name}({context}depth+1, fuel)")
                } else {
                    let values = args
                        .iter()
                        .map(|a| a.rust_for(native))
                        .collect::<Vec<_>>()
                        .join(",");
                    let fields = (0..args.len())
                        .map(|i| format!(", args.{i}"))
                        .collect::<String>();
                    format!("{{ let args = ({values},); {name}({context}depth+1, fuel{fields}) }}")
                }
            }
            Self::Ref(id, Ty::Bytes) => format!("binding_{}.clone()", id.0),
            Self::Ref(id, _) => format!("binding_{}", id.0),
            Self::Let(id, init, body) => format!(
                "{{ let binding_{} = {}; {} }}",
                id.0,
                init.rust_for(native),
                body.rust_for(native)
            ),
            Self::ArrayFold(..) => "panic!(\"array fold unsupported in native\")".into(),
            Self::While(id, init, condition, step) => format!(
                "{{ let mut binding_{0} = {1}; while {2} {{ if *fuel == 0 {{ panic!(\"loop budget exceeded\"); }} *fuel -= 1; binding_{0} = {3}; }} binding_{0} }}",
                id.0, init.rust_for(native), condition.rust_for(native), step.rust_for(native)
            ),
            Self::Lit(Val::Int(n)) => format!("({n}i64)"),
            Self::Lit(Val::Bool(n)) => n.to_string(),
            Self::Lit(Val::Ref(_))=> "panic!(\"reference literal forbidden\")".into(),
            Self::Lit(Val::Bytes(b))=>format!("BinaBytes(vec!{:?})",b.as_slice()),
            Self::ByteLen(a)=>format!("(({}).0.len() as i64)",a.rust_for(native)),
            Self::ByteSlice(a,b,c)=>format!("{{let bytes={};let start={};let end={};BinaBytes(bytes.0.get(usize::try_from(start).expect(\"byte slice out of bounds\")..usize::try_from(end).expect(\"byte slice out of bounds\")).expect(\"byte slice out of bounds\").to_vec())}}",a.rust_for(native),b.rust_for(native),c.rust_for(native)),
            Self::Bin(Op::Assert,a,b)=>format!("{{let condition={};let message={};bina_check_assert(condition,&message.0).unwrap_or_else(|err|panic!(\"{{}}\",err))}}",a.rust_for(native),b.rust_for(native)),
            Self::Bin(Op::ByteConcat,a,b)=>format!("bina_concat({}, {})",a.rust_for(native),b.rust_for(native)),
            Self::Bin(Op::BytePush,a,b)=>format!("bina_concat({}, BinaBytes(vec![u8::try_from({}).expect(\"byte value out of range\")]))",a.rust_for(native),b.rust_for(native)),
            Self::Bin(Op::ByteAt,a,b)=>format!("{{let bytes={};let index={}; *bytes.0.get(usize::try_from(index).expect(\"byte index out of bounds\")).expect(\"byte index out of bounds\") as i64}}",a.rust_for(native),b.rust_for(native)),
            Self::If(c, a, b) => format!(
                "(if {} {{ {} }} else {{ {} }})",
                c.rust_for(native),
                a.rust_for(native),
                b.rust_for(native)
            ),
            Self::Bin(
                op @ (Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::And | Op::Or),
                a,
                b,
            ) => {
                let symbol = match op {
                    Op::Eq => "==",
                    Op::Ne => "!=",
                    Op::Lt => "<",
                    Op::Le => "<=",
                    Op::Gt => ">",
                    Op::Ge => ">=",
                    Op::And => "&&",
                    Op::Or => "||",
                    _ => unreachable!(),
                };
                format!("({} {symbol} {})", a.rust_for(native), b.rust_for(native))
            }
            Self::Bin(op @ (Op::BitAnd | Op::BitOr | Op::BitXor), a, b) => format!("({} {} {})", a.rust_for(native), match op {Op::BitAnd=>"&",Op::BitOr=>"|",_=>"^"},b.rust_for(native)),
            Self::Bin(op @ (Op::Shl | Op::Shr), a, b) => format!("{{let left={};let right={};if !(0..64).contains(&right){{panic!(\"invalid shift count\");}}left.{}(right as u32)}}",a.rust_for(native),b.rust_for(native),if matches!(op,Op::Shl){"wrapping_shl"}else{"wrapping_shr"}),
            Self::Bin(op @ (Op::Div | Op::Rem), a, b) => format!(
                "{{let left={};let right={};if right==0{{panic!(\"integer division by zero\");}}left.{}(right).expect(\"integer overflow\")}}",
                a.rust_for(native),b.rust_for(native),
                if matches!(op,Op::Div) {"checked_div"} else {"checked_rem"}
            ),
            Self::Bin(op, a, b) => format!(
                "({}).{}({}).expect(\"integer overflow\")",
                a.rust_for(native),
                match op {
                    Op::Add => "checked_add",
                    Op::Sub => "checked_sub",
                    Op::Mul => "checked_mul",
                    _ => unreachable!(),
                },
                b.rust_for(native)
            ),
        }
    }
}

pub(super) const NATIVE_CONTEXT:&str = "#[repr(C)] pub struct Binding { call: unsafe extern \"C\" fn(*const Binding,usize,*mut usize,*const i64,usize)->i64, context:*const Binding }\n";
const MAX_DEPTH: usize = 32;
const MAX_CALLS: usize = 4096;

#[derive(Clone)]
pub(super) struct Function {
    pub params: Vec<(NodeId, Ty)>,
    pub body: Expr,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionSignature {
    pub name: String,
    pub parameters: Vec<Ty>,
    pub returns: Ty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub alias: String,
    pub name: String,
    pub parameters: Vec<Ty>,
    pub returns: Ty,
}

/// Explicit trusted capabilities for an interpreted invocation. Implementors
/// must match complete signatures and enforce their own resource budgets.
pub trait HostImports {
    fn supports(&self, import: &Import) -> bool;
    fn invoke(&mut self, import: &Import, args: &[Val]) -> R<Val>;
    /// Optional read-only, stable, scoped cache image; no generic graph grant.
    fn native_cache_view(&self)->Option<(u64,&[i64])>{None}
    fn native_cache_charge(&mut self,_count:usize)->bool{false}
    /// Trusted local hosts may opt in to protected Vec traversal. Hosts
    /// that do not implement the guard fail closed; no new import exists.
    fn begin_vec_iteration(&mut self, _value:&Val)->R<()> { Err("host lacks protected Vec traversal".into()) }
    fn end_vec_iteration(&mut self, _value:&Val)->R<()> { Err("host lacks protected Vec traversal".into()) }
}

struct HostContext<'a> {
    imports: &'a BTreeMap<NodeId, Import>,
    capabilities: &'a mut dyn HostImports,
    shadow: Option<&'a mut super::native_shadow::NativeShadow>,
}
// Keep the optional compiled path off the recursive interpreter frame. This
// matters for the existing wide-AST debug-stack budget even when host=None.
#[inline(never)]
fn native_before_call(h:&mut HostContext<'_>,id:NodeId,f:&Function,callee:&BTreeMap<NodeId,Val>,fuel:&mut usize)->Option<i64>{
    let shadow=h.shadow.as_mut()?;
    let values=f.params.iter().filter_map(|(p,_)|callee.get(p).cloned()).collect::<Vec<_>>();
    if let Some(value)=shadow.try_native(id,&values,fuel,h.capabilities){return Some(value);}
    shadow.enter(id,values.into_iter(),*fuel,h.capabilities.native_cache_view());None
}

fn value_has_type(value: &Val, ty: Ty) -> bool {
    matches!((value, ty), (Val::Int(_), Ty::Int) | (Val::Bool(_), Ty::Bool) | (Val::Bytes(_), Ty::Bytes) | (Val::Ref(_), Ty::Ref))
}

#[derive(Clone)]
pub(super) struct Executable {
    pub main: Expr,
    pub functions: BTreeMap<NodeId, Function>,
    pub exports: BTreeMap<String, NodeId>,
    pub imports: BTreeMap<NodeId, Import>,
}
impl Executable {
    pub fn ty(&self) -> Ty {
        self.main.ty()
    }
    pub fn run(&self) -> R<Val> {
        self.run_observer(&mut None)
    }
    pub(super) fn run_with_fault(&self)->(R<Val>,Option<DebugFault>){
        let mut debug=Some(DebugContext{
            hook:None,frames:vec![DebugFrame{function:None,bindings:BTreeMap::new()}],
            sequence:0,entry:true,fault:None,hook_failed:false,
        });
        let result=self.run_observer(&mut debug);
        (result,debug.and_then(|d|d.fault))
    }
    fn run_observer(&self,debug:&mut Option<DebugContext<'_>>) -> R<Val> {
        if !self.imports.is_empty() {
            return Err("program has unresolved package imports".into());
        }
        let mut fuel = MAX_CALLS;
        self.main.eval(
            &mut BTreeMap::new(),
            &self.functions,
            0,
            &mut fuel,
            debug,
            &mut None,
            &mut None,
        )
    }
    pub fn run_with_host(&self, capabilities: &mut dyn HostImports) -> R<Val> {
        self.run_with_host_observer(capabilities, &mut None, None)
    }
    fn run_with_host_observer(
        &self, capabilities: &mut dyn HostImports, debug: &mut Option<DebugContext<'_>>,shadow:Option<&mut super::native_shadow::NativeShadow>,
    ) -> R<Val> {
        for import in self.imports.values() {
            if !capabilities.supports(import) {
                return Err(format!("ungranted host import {}.{}", import.alias, import.name));
            }
        }
        let mut fuel = MAX_CALLS;
        self.main.eval(
            &mut BTreeMap::new(), &self.functions, 0, &mut fuel,
            debug, &mut None,
            &mut Some(HostContext { imports: &self.imports, capabilities, shadow }),
        )
    }
    /// Same checked host invocation; only the first fault and stack are kept.
    /// No variable snapshots, pauses, replay or extra evaluation are performed.
    pub(super) fn run_with_host_fault(
        &self, capabilities: &mut dyn HostImports,
    ) -> (R<Val>, Option<DebugFault>) {
        self.run_with_host_fault_shadow(capabilities,None)
    }
    pub(super) fn run_with_host_fault_shadow(
        &self,capabilities:&mut dyn HostImports,shadow:Option<&mut super::native_shadow::NativeShadow>,
    )->(R<Val>,Option<DebugFault>){
        let mut debug = Some(DebugContext {
            hook: None,
            frames: vec![DebugFrame { function: None, bindings: BTreeMap::new() }],
            sequence: 0, entry: true, fault: None, hook_failed: false,
        });
        let result = self.run_with_host_observer(capabilities, &mut debug,shadow);
        (result, debug.and_then(|d| d.fault))
    }
    pub fn profile_run(&self) -> (R<Val>, ExecutionStats) {
        if !self.imports.is_empty() {
            return (
                Err("program has unresolved package imports".into()),
                ExecutionStats::default(),
            );
        }
        let mut fuel = MAX_CALLS;
        let mut profile = Some(ExecutionStats::default());
        let result = self.main.eval(
            &mut BTreeMap::new(),
            &self.functions,
            0,
            &mut fuel,
            &mut None,
            &mut profile,
            &mut None,
        );
        (result, profile.unwrap_or_default())
    }
    pub fn debug_run<'a>(&self, hook: &'a mut DebugHook<'a>) -> R<Val> {
        self.debug_run_with_fault(hook).0
    }
    pub fn debug_run_with_fault<'a>(
        &self,
        hook: &'a mut DebugHook<'a>,
    ) -> (R<Val>, Option<DebugFault>) {
        if !self.imports.is_empty() {
            return (Err("program has unresolved package imports".into()), None);
        }
        let mut fuel = MAX_CALLS;
        let mut debug = Some(DebugContext {
            hook: Some(hook),
            frames: vec![DebugFrame {
                function: None,
                bindings: BTreeMap::new(),
            }],
            sequence: 0,
            entry: true,
            fault: None,
            hook_failed: false,
        });
        let result = self.main.eval(
            &mut BTreeMap::new(),
            &self.functions,
            0,
            &mut fuel,
            &mut debug,
            &mut None,
            &mut None,
        );
        (result, debug.and_then(|d| d.fault))
    }
    pub fn debug_nodes(&self) -> Vec<(NodeId, &'static str)> {
        let mut nodes = BTreeMap::new();
        self.main.collect_nodes(&mut nodes);
        for f in self.functions.values() {
            f.body.collect_nodes(&mut nodes);
        }
        nodes.into_iter().collect()
    }
    pub fn debug_functions(&self) -> Vec<NodeId> {
        self.functions.keys().copied().collect()
    }
    pub fn exports(&self) -> Vec<FunctionSignature> {
        self.exports
            .iter()
            .map(|(name, id)| {
                let f = &self.functions[id];
                FunctionSignature {
                    name: name.clone(),
                    parameters: f.params.iter().map(|(_, t)| *t).collect(),
                    returns: f.body.ty(),
                }
            })
            .collect()
    }
    pub fn call_export(&self, name: &str, args: &[Val]) -> R<Val> {
        if !self.imports.is_empty() {
            return Err("program has unresolved package imports".into());
        }
        self.call_export_inner(name,args,&mut None)
    }
    pub fn call_export_with_host(&self,name:&str,args:&[Val],capabilities:&mut dyn HostImports)->R<Val>{
        for import in self.imports.values(){
            if !capabilities.supports(import){
                return Err(format!("ungranted host import {}.{}",import.alias,import.name));
            }
        }
        self.call_export_inner(name,args,&mut Some(HostContext{imports:&self.imports,capabilities,shadow:None}))
    }
    fn call_export_inner(&self,name:&str,args:&[Val],host:&mut Option<HostContext<'_>>)->R<Val>{
        let id = self.exports.get(name).ok_or("function is not exported")?;
        let f = &self.functions[id];
        if f.params.len() != args.len() {
            return Err("argument count mismatch".into());
        }
        let mut env = BTreeMap::new();
        for ((param, ty), arg) in f.params.iter().zip(args) {
            if !matches!(
                (ty, arg),
                (Ty::Int, Val::Int(_)) | (Ty::Bool, Val::Bool(_)) | (Ty::Bytes, Val::Bytes(_)) | (Ty::Ref, Val::Ref(_))
            ) {
                return Err("argument type mismatch".into());
            }
            env.insert(*param, arg.clone());
        }
        let mut fuel = MAX_CALLS - 1;
        f.body.eval(
            &mut env,
            &self.functions,
            1,
            &mut fuel,
            &mut None,
            &mut None,
            host,
        )
    }
    pub(super) fn contains_division(&self) -> bool {
        fn uses(expr:&Expr)->bool {
            match expr {
                Expr::Bin(Op::Div|Op::Rem,_,_) => true,
                Expr::Located(_,a)|Expr::ByteLen(a)=>uses(a),
                Expr::Let(_,a,b)|Expr::Bin(_,a,b)=>uses(a)||uses(b),
                Expr::If(a,b,c)|Expr::While(_,a,b,c)|Expr::ByteSlice(a,b,c)|Expr::ArrayFold(_,a,b,c)=>uses(a)||uses(b)||uses(c),
                Expr::Call(_,_,args)=>args.iter().any(uses),
                Expr::Lit(_)|Expr::Ref(..)=>false,
            }
        }
        uses(&self.main)||self.functions.values().any(|f|uses(&f.body))
    }
    pub(super) fn contains_assertion(&self) -> bool {
        fn uses(expr:&Expr)->bool {
            match expr {
                Expr::Bin(Op::Assert,_,_)=>true,
                Expr::Located(_,a)|Expr::ByteLen(a)=>uses(a),
                Expr::Let(_,a,b)|Expr::Bin(_,a,b)=>uses(a)||uses(b),
                Expr::If(a,b,c)|Expr::While(_,a,b,c)|Expr::ByteSlice(a,b,c)|Expr::ArrayFold(_,a,b,c)=>uses(a)||uses(b)||uses(c),
                Expr::Call(_,_,args)=>args.iter().any(uses),
                Expr::Lit(_)|Expr::Ref(..)=>false,
            }
        }
        uses(&self.main)||self.functions.values().any(|f|uses(&f.body))
    }
    pub(super) fn contains_bitwise(&self) -> bool {
        fn uses(expr:&Expr)->bool {
            match expr {
                Expr::Bin(Op::BitAnd|Op::BitOr|Op::BitXor|Op::Shl|Op::Shr,_,_) => true,
                Expr::Located(_,a)|Expr::ByteLen(a)=>uses(a),
                Expr::Let(_,a,b)|Expr::Bin(_,a,b)=>uses(a)||uses(b),
                Expr::If(a,b,c)|Expr::While(_,a,b,c)|Expr::ByteSlice(a,b,c)|Expr::ArrayFold(_,a,b,c)=>uses(a)||uses(b)||uses(c),
                Expr::Call(_,_,args)=>args.iter().any(uses),
                Expr::Lit(_)|Expr::Ref(..)=>false,
            }
        }
        uses(&self.main)||self.functions.values().any(|f|uses(&f.body))
    }
    pub(super) fn contains_type(&self, ty:Ty) -> bool {
        fn uses(e: &Expr, ty:Ty) -> bool {
            if e.ty() == ty {
                return true;
            }
            match e {
                Expr::Located(_, a) | Expr::ByteLen(a) => uses(a,ty),
                Expr::Call(_, _, args) => args.iter().any(|a|uses(a,ty)),
                Expr::Let(_, a, b) | Expr::Bin(_, a, b) => uses(a,ty) || uses(b,ty),
                Expr::If(a, b, c) | Expr::ByteSlice(a, b, c) | Expr::While(_, a, b, c) | Expr::ArrayFold(_,a,b,c) => uses(a,ty) || uses(b,ty) || uses(c,ty),
                _ => false,
            }
        }
        uses(&self.main,ty)
            || self
                .functions
                .values()
                .any(|f| f.params.iter().any(|(_, t)| *t == ty) || uses(&f.body,ty))
            || self
                .imports
                .values()
                .any(|i| i.returns == ty || i.parameters.contains(&ty))
    }
    fn emit_rust_functions(&self) -> String {
        fn ty(t: Ty) -> &'static str {
            match t {
                Ty::Int => "i64",
                Ty::Bool => "bool",
                Ty::Bytes => "BinaBytes",
                Ty::Ref => "BinaRef",
            }
        }
        let mut out = String::from("#![allow(unused_variables, unused_parens, dead_code)]\n");
        if self.contains_assertion() { out.push_str(include_str!("assertion.rs")); }
        if self.contains_type(Ty::Bytes) {
            out.push_str(r#"#[derive(Clone, PartialEq, Eq)] struct BinaBytes(Vec<u8>);
fn bina_concat(mut a:BinaBytes,b:BinaBytes)->BinaBytes{
assert!(a.0.len()+b.0.len()<=65536,"byte array limit exceeded");
a.0.extend_from_slice(&b.0);a
}

impl std::fmt::Display for BinaBytes{
fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"0x")?;for b in &self.0{write!(f,"{b:02x}")?;}Ok(())}
}
"#);
        }
        for (id, f) in &self.functions {
            let params = f
                .params
                .iter()
                .map(|(p, t)| format!(", binding_{}: {}", p.0, ty(*t)))
                .collect::<String>();
            out.push_str(&format!("fn function_{}(depth: usize, fuel: &mut usize{params}) -> {} {{ if depth > {MAX_DEPTH} || *fuel == 0 {{ panic!(\"call budget exceeded\"); }} *fuel -= 1; {} }}\n",id.0,ty(f.body.ty()),f.body.rust()));
        }
        out
    }
    /// Emit a native library for a fully linked program. Export ordinals follow
    /// the sorted public interface; namespace must be a canonical SHA-256 digest.
    /// This is the native code generation primitive, not a BPK file format.
    pub fn emit_native_library_rust(&self, namespace: &str) -> R<String> {
        if self.contains_type(Ty::Bytes) || self.contains_type(Ty::Ref) {
            return Err(
                "native package ABI supports Int and Bool only; use checked IR for Bytes or Ref".into(),
            );
        }
        if namespace.len() != 64
            || !namespace
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("native symbol namespace must be a lowercase SHA-256 digest".into());
        }
        fn ty(t: Ty) -> &'static str {
            match t {
                Ty::Int => "i64",
                Ty::Bool => "bool",
                Ty::Bytes => "BinaBytes",
                Ty::Ref => "BinaRef",
            }
        }
        let mut out = self.emit_rust_functions();
        for (index, (_, id)) in self.exports.iter().enumerate() {
            let f = &self.functions[id];
            let params = f
                .params
                .iter()
                .enumerate()
                .map(|(i, (_, t))| format!("arg_{i}: {}", ty(*t)))
                .collect::<Vec<_>>()
                .join(", ");
            let args = f
                .params
                .iter()
                .enumerate()
                .map(|(i, _)| format!(", arg_{i}"))
                .collect::<String>();
            out.push_str(&format!("#[no_mangle] pub extern \"C\" fn bina_{namespace}_{index}({params}) -> {} {{ let mut fuel = {MAX_CALLS}usize; function_{}(1, &mut fuel{args}) }}\n", ty(f.body.ty()), id.0));
        }
        Ok(out)
    }
    /// ABI 2 uses a context-specific, immutable import table. The same
    /// native object can be linked once and used by many locked instances.
    pub(super) fn emit_native_unit(&self, namespace: &str) -> R<String> {
        if self.contains_type(Ty::Bytes) || self.contains_type(Ty::Ref) {
            return Err(
                "native package ABI supports Int and Bool only; use checked IR for Bytes or Ref".into(),
            );
        }
        if namespace.len() != 64
            || !namespace
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid native namespace".into());
        }
        let ty = |t: Ty| match t {
            Ty::Int => "i64",
            Ty::Bool => "bool",
            Ty::Bytes => "BinaBytes",
            Ty::Ref => "BinaRef",
        };
        let from_slot = |t: Ty, expr: &str| match t {
            Ty::Int => expr.to_owned(),
            Ty::Bytes | Ty::Ref => unreachable!("hosted values rejected before native ABI generation"),
            Ty::Bool => {
                format!("match {expr} {{0=>false,1=>true,_=>panic!(\"invalid ABI boolean\")}}")
            }
        };
        let mut out = String::from("#![allow(unused_variables, unused_parens, dead_code)]\n");
        out.push_str(NATIVE_CONTEXT);
        for (id, f) in &self.functions {
            let params = f
                .params
                .iter()
                .map(|(p, t)| format!(", binding_{}: {}", p.0, ty(*t)))
                .collect::<String>();
            out.push_str(&format!("fn function_{}(context:*const Binding, depth:usize, fuel:&mut usize{params})->{} {{if depth>{MAX_DEPTH} || *fuel==0 {{panic!(\"call budget exceeded\");}} *fuel-=1; {}}}\n",id.0,ty(f.body.ty()),f.body.rust_for(true)));
        }
        for (index, (id, i)) in self.imports.iter().enumerate() {
            let params = i
                .parameters
                .iter()
                .enumerate()
                .map(|(n, t)| format!(", arg_{n}: {}", ty(*t)))
                .collect::<String>();
            let slots = (0..i.parameters.len())
                .map(|n| format!("arg_{n} as i64"))
                .collect::<Vec<_>>()
                .join(",");
            let result = from_slot(i.returns, "result");
            out.push_str(&format!("fn function_{}(context:*const Binding, depth:usize, fuel:&mut usize{params})->{} {{let slots:[i64;{}]=[{slots}]; let b=unsafe{{&*context.add({index})}}; let result=unsafe{{(b.call)(b.context,depth,fuel,slots.as_ptr(),slots.len())}}; {result}}}\n",id.0,ty(i.returns),i.parameters.len()));
        }
        for (index, (_, id)) in self.exports.iter().enumerate() {
            let f = &self.functions[id];
            let args = f
                .params
                .iter()
                .enumerate()
                .map(|(n, (_, t))| {
                    format!(", {}", from_slot(*t, &format!("unsafe{{*slots.add({n})}}")))
                })
                .collect::<String>();
            out.push_str(&format!("#[no_mangle] pub unsafe extern \"C\" fn bina2_{namespace}_{index}(context:*const Binding,depth:usize,fuel:*mut usize,slots:*const i64,len:usize)->i64 {{assert_eq!(len,{}); function_{}(context,depth,unsafe{{&mut *fuel}}{args}) as i64}}\n",f.params.len(),id.0));
        }
        Ok(out)
    }
    pub(super) fn emit_native_entry(&self, setup: &str, root_context: &str) -> String {
        let expression = self.main.rust_for(true);
        format!("fn main() {{{setup} let context={root_context}; let depth=0usize; let mut budget={MAX_CALLS}usize; let fuel=&mut budget; let value={expression}; println!(\"{{}}\",value); }}")
    }
    pub fn emit_rust(&self) -> String {
        if self.contains_type(Ty::Ref) { return "compile_error!(\"Ref requires the checked host runtime\");".into(); }
        let mut out = self.emit_rust_functions();
        out.push_str(&format!("fn main() {{ let depth = 0usize; let mut budget = {MAX_CALLS}usize; let fuel = &mut budget; let value = {}; println!(\"{{}}\", value); }}",self.main.rust()));
        out
    }
}

// The 64-bit pre-fold layout was 40 bytes. A previous inline fold variant
// grew it to 64, increasing memory/stack cost for unrelated expressions.
#[cfg(all(test, target_pointer_width = "64"))]
#[test]
fn common_expression_layout_stays_within_pre_fold_budget() {
    assert!(std::mem::size_of::<Expr>() <= 40);
}
