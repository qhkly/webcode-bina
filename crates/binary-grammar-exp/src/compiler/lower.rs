//! Deterministic graph validation and lowering.
use super::{
    ir::{Executable, Expr, Function, Import, Op, Ty, Val},
    R,
};
use crate::{
    grammar::{Resolution, World},
    semantics,
};
use binary_core::NodeId;
use std::collections::{BTreeMap, BTreeSet};
// During lowering, the result type accompanies the expression. A strict
// policy computes it once, and its parents use that value directly.
struct TypedExpr {
    expr: Expr,
    ty: Ty,
}
impl TypedExpr {
    fn ty(&self) -> Ty { self.ty }
}
pub(super) struct Lower<'a> {
    world: &'a World,
    type_policy: Option<&'a super::Program>,
    pub(super) type_checks: usize,
    pub(super) result_types: usize,
    pub(super) error_nodes: Vec<NodeId>,
    fields: BTreeMap<(NodeId, NodeId), Vec<Option<NodeId>>>,
    active: BTreeSet<NodeId>,
    bindings: BTreeMap<NodeId, Ty>,
    signatures: BTreeMap<NodeId, (Vec<(NodeId, Ty)>, Ty)>,
    budget: usize,
    labels: BTreeMap<NodeId, Vec<String>>,
}
impl<'a> Lower<'a> {
    pub(super) fn new(world: &'a World) -> R<Self> {
        let mut fields: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for stmt in world.all_statements() {
            if !semantics::is_current(world, stmt) {
                continue;
            }
            let f = world.cached_fact(stmt).map_err(|_| "malformed fact")?;
            let plain = !f.is_negated()
                && f.scopes.is_empty()
                && f.conditions.is_empty()
                && f.time.is_none()
                && f.place.is_none();
            fields
                .entry((f.subject, f.base_predicate()))
                .or_default()
                .push(plain.then_some(f.object));
        }
        let mut labels: BTreeMap<NodeId, Vec<String>> = BTreeMap::new();
        for (k, n) in world.label_bindings() {
            let s = world.label_display(&k).unwrap_or(k);
            let e = labels.entry(n).or_default();
            if !e.contains(&s) {
                e.push(s);
            }
        }
        Ok(Self {
            world,
            type_policy: None,
            type_checks: 0,
            result_types: 0,
            error_nodes: Vec::new(),
            fields,
            active: BTreeSet::new(),
            bindings: BTreeMap::new(),
            signatures: BTreeMap::new(),
            budget: 4096,
            labels,
        })
    }
    pub(super) fn use_type_policy(&mut self, policy: &'a super::Program) -> R<()> {
        if !policy.exports().iter().any(|f| f.name == "type_rule") {
            return Err("Bina type rule unavailable".into());
        }
        if !policy.exports().iter().any(|f| f.name == "result_type") {
            return Err("Bina result type unavailable".into());
        }
        self.type_policy = Some(policy);
        Ok(())
    }
    fn encode_types(types: &[Ty]) -> R<super::Bytes> {
        super::Bytes::new(&types.iter().map(|t| match t {
            Ty::Int => 0, Ty::Bool => 1, Ty::Bytes => 2, Ty::Ref => 3,
        }).collect::<Vec<_>>())
    }
    fn type_rule(&mut self, rule: i64, actual: &[Ty], expected: &[Ty], reference: impl FnOnce() -> bool) -> R<bool> {
        let Some(policy) = self.type_policy else { return Ok(reference()); };
        match policy.call_export("type_rule", &[
            Val::Int(rule), Val::Bytes(Self::encode_types(actual)?), Val::Bytes(Self::encode_types(expected)?),
        ])? {
            Val::Bool(value) => { self.type_checks += 1; Ok(value) }
            _ => Err("invalid Bina type rule result".into()),
        }
    }
    fn typed(&mut self, expr: Expr, rule: i64, actual: &[Ty], expected: &[Ty]) -> R<TypedExpr> {
        let ty = if let Some(policy) = self.type_policy {
            let result = policy.call_export("result_type", &[
                Val::Int(rule), Val::Bytes(Self::encode_types(actual)?), Val::Bytes(Self::encode_types(expected)?),
            ])?;
            self.result_types += 1;
            match result {
                Val::Int(0) => Ty::Int,
                Val::Int(1) => Ty::Bool,
                Val::Int(2) => Ty::Bytes,
                Val::Int(3) => Ty::Ref,
                _ => return Err("invalid Bina result type".into()),
            }
        } else { expr.ty() };
        Ok(TypedExpr { expr, ty })
    }
    fn resolve(&self, s: &str) -> R<NodeId> {
        match self.world.resolve(s) {
            Resolution::Unique(n) => Ok(n),
            _ => Err(format!("unknown or ambiguous symbol: {s}")),
        }
    }
    fn label(&self, n: NodeId) -> R<String> {
        match self.labels.get(&n).map(Vec::as_slice) {
            Some([s]) if self.resolve(s)? == n => Ok(s.clone()),
            _ => Err(format!("ambiguous or missing label on {n:?}")),
        }
    }
    fn get(&self, n: NodeId, p: &str) -> R<NodeId> {
        let role = self.resolve(p)?;
        match self.fields.get(&(n, role)).map(Vec::as_slice) {
            Some([Some(v)]) => Ok(*v),
            _ => Err(format!(
                "missing, conflicting or contextual field {p} on {n:?}"
            )),
        }
    }
    fn sub(&mut self, n: NodeId, p: &str, depth: usize) -> R<TypedExpr> {
        let v = self.get(n, p)?;
        self.lower(v, depth + 1)
    }
    fn lower(&mut self, n: NodeId, depth: usize) -> R<TypedExpr> {
        if self.budget == 0 || depth >= 128 {
            return Err("graph compilation budget".into());
        }
        self.budget -= 1;
        if !self.active.insert(n) {
            return Err("cycle in expression".into());
        }
        let result = self
            .inner(n, depth)
            .map(|v| TypedExpr { expr: Expr::Located(n, Box::new(v.expr)), ty: v.ty });
        self.active.remove(&n);
        if result.is_err() {
            self.error_nodes.push(n);
        }
        result
    }
    fn list(&self, mut n: NodeId) -> R<Vec<NodeId>> {
        let nil = self.resolve("empty-list")?;
        let mut seen = BTreeSet::new();
        let mut out = vec![];
        while n != nil {
            if out.len() >= 32 || !seen.insert(n) {
                return Err("invalid or cyclic argument/parameter list".into());
            }
            out.push(self.get(n, "item")?);
            n = self.get(n, "next")?;
        }
        Ok(out)
    }
    fn signature(&self, id: NodeId) -> R<(Vec<(NodeId, Ty)>, Ty)> {
        if !matches!(
            self.label(self.get(id, "op")?)?.as_str(),
            "function" | "package-import"
        ) {
            return Err("invalid function target".into());
        }
        let mut seen = BTreeSet::new();
        let mut params = vec![];
        for param in self.list(self.get(id, "parameters")?)? {
            let ty = match self.label(self.get(param, "type")?)?.as_str() {
                "IntType" => Ty::Int,
                "BoolType" => Ty::Bool,
                "BytesType" => Ty::Bytes,
                "RefType" => Ty::Ref,
                _ => return Err("unknown parameter type".into()),
            };
            if !seen.insert(param) {
                return Err("duplicate parameter identity".into());
            }
            params.push((param, ty));
        }
        let ret = match self.label(self.get(id, "returns")?)?.as_str() {
            "IntType" => Ty::Int,
            "BoolType" => Ty::Bool,
            "BytesType" => Ty::Bytes,
            "RefType" => Ty::Ref,
            _ => return Err("unknown return type".into()),
        };
        Ok((params, ret))
    }
    fn function(&mut self, id: NodeId) -> R<Function> {
        let (params, ret) = self
            .signatures
            .get(&id)
            .cloned()
            .ok_or("missing function signature")?;
        self.bindings = params.iter().copied().collect();
        let body = self.sub(id, "body", 0);
        self.bindings.clear();
        let body = body?;
        if !self.type_rule(0, &[body.ty()], &[ret], || body.ty() == ret)? {
            self.error_nodes.push(self.get(id, "body")?);
            return Err("type error: function return type".into());
        }
        Ok(Function { params, body: body.expr })
    }
    fn let_prefix(&mut self, n: NodeId, depth: usize) -> R<(NodeId, TypedExpr)> {
        let id = self.get(n, "binding")?;
        let ty = match self.label(self.get(id, "type")?)?.as_str() {
            "IntType" => Ty::Int,
            "BoolType" => Ty::Bool,
            "BytesType" => Ty::Bytes,
            "RefType" => Ty::Ref,
            _ => return Err("unknown binding type".into()),
        };
        let init = self.sub(n, "init", depth)?;
        if !self.type_rule(0, &[init.ty()], &[ty], || init.ty() == ty)? {
            self.error_nodes.push(self.get(n, "init")?);
            return Err("type error: variable initializer".into());
        }
        if self.bindings.contains_key(&id) {
            return Err("duplicate active binding identity".into());
        }
        self.bindings.insert(id, ty);
        Ok((id, init))
    }
    // Walk a sequential lexical chain without allocating one native stack
    // frame for each statement. Retain the same graph depth, node budget,
    // active-path cycle checks, scope lifetime and Located wrappers.
    fn let_chain(&mut self, root: NodeId, mut depth: usize) -> R<TypedExpr> {
        let mut active = Vec::new();
        let mut bound = Vec::new();
        let mut frames = Vec::new();
        let result = (|| -> R<TypedExpr> {
            let mut n = root;
            let mut body = loop {
                let (id, init) = self.let_prefix(n, depth)?;
                bound.push(id);
                frames.push((n, id, init));
                let next = self.get(n, "body")?;
                if !matches!(self.get(next, "op").and_then(|op| self.label(op)).as_deref(), Ok("let")) {
                    break self.lower(next, depth + 1)?;
                }
                depth += 1;
                if self.budget == 0 || depth >= 128 {
                    return Err("graph compilation budget".into());
                }
                self.budget -= 1;
                if !self.active.insert(next) {
                    return Err("cycle in expression".into());
                }
                active.push(next);
                n = next;
            };
            while let Some((n, id, init)) = frames.pop() {
                self.bindings.remove(&id);
                bound.pop();
                let actual = [body.ty()];
                body = self.typed(Expr::Let(id, Box::new(init.expr), Box::new(body.expr)), 24, &actual, &[])?;
                if n != root {
                    body = TypedExpr { expr: Expr::Located(n, Box::new(body.expr)), ty: body.ty };
                    self.active.remove(&n);
                    active.pop();
                }
            }
            Ok(body)
        })();
        for id in bound.into_iter().rev() { self.bindings.remove(&id); }
        for n in active.into_iter().rev() {
            self.active.remove(&n);
            if result.is_err() { self.error_nodes.push(n); }
        }
        result
    }
    fn inner(&mut self, n: NodeId, depth: usize) -> R<TypedExpr> {
        let op = self.label(self.get(n, "op")?)?;
        match op.as_str() {
            "bytes" => {
                let label = self.label(self.get(n, "value")?)?;
                let hex = label
                    .strip_prefix("hex_")
                    .ok_or("invalid byte literal label")?;
                self.typed(Expr::Lit(Val::Bytes(super::Bytes::from_hex(hex)?)), 22, &[], &[])
            }
            "byte_length" => {
                let a = self.sub(n, "left", depth)?;
                if !self.type_rule(3, &[a.ty()], &[], || a.ty() == Ty::Bytes)? {
                    return Err("type error: byte_len expects Bytes".into());
                }
                let actual = [a.ty()];
                self.typed(Expr::ByteLen(Box::new(a.expr)), 3, &actual, &[])
            }
            "byte_slice" => {
                let a = self.sub(n, "left", depth)?;
                let b = self.sub(n, "start", depth)?;
                let c = self.sub(n, "end", depth)?;
                if !self.type_rule(4, &[a.ty(), b.ty(), c.ty()], &[], || a.ty() == Ty::Bytes && b.ty() == Ty::Int && c.ty() == Ty::Int)? {
                    return Err("type error: byte_slice expects Bytes, Int, Int".into());
                }
                let actual = [a.ty(), b.ty(), c.ty()];
                self.typed(Expr::ByteSlice(Box::new(a.expr), Box::new(b.expr), Box::new(c.expr)), 4, &actual, &[])
            }
            "int" => self.typed(Expr::Lit(Val::Int(
                self.label(self.get(n, "value")?)?
                    .parse()
                    .map_err(|_| "invalid i64 literal")?,
            )), 20, &[], &[]),
            "bool" => self.typed(Expr::Lit(Val::Bool(
                match self.label(self.get(n, "value")?)?.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err("invalid Bool literal".into()),
                },
            )), 21, &[], &[]),
            "ref" => {
                let id = self.get(n, "binding")?;
                let ty = self
                    .bindings
                    .get(&id)
                    .copied()
                    .ok_or("reference outside lexical scope")?;
                self.typed(Expr::Ref(id, ty), 23, &[], &[ty])
            }
            "let" => self.let_chain(n, depth),
            "while" => {
                let id = self.get(n, "binding")?;
                let ty = match self.label(self.get(id, "type")?)?.as_str() {
                    "IntType" => Ty::Int,
                    "BoolType" => Ty::Bool,
                    "BytesType" => Ty::Bytes,
                    "RefType" => Ty::Ref,
                    _ => return Err("unknown binding type".into()),
                };
                let init = self.sub(n, "init", depth)?;
                if !self.type_rule(0, &[init.ty()], &[ty], || init.ty() == ty)? {
                    self.error_nodes.push(self.get(n, "init")?);
                    return Err("type error: variable initializer".into());
                }
                if self.bindings.contains_key(&id) {
                    return Err("duplicate active binding identity".into());
                }
                self.bindings.insert(id, ty);
                let parts = (|| -> R<(TypedExpr, TypedExpr)> {
                    let condition = self.sub(n, "condition", depth)?;
                    let step = self.sub(n, "body", depth)?;
                    if !self.type_rule(2, &[condition.ty(), step.ty()], &[ty], || condition.ty() == Ty::Bool && step.ty() == ty)? {
                        if condition.ty() != Ty::Bool {
                            self.error_nodes.push(self.get(n, "condition")?);
                        } else if step.ty() != ty {
                            self.error_nodes.push(self.get(n, "body")?);
                        }
                        return Err("type error: invalid while condition or state update".into());
                    }
                    Ok((condition, step))
                })();
                self.bindings.remove(&id);
                let (condition, step) = parts?;
                let actual = [condition.ty(), step.ty()];
                self.typed(Expr::While(id, Box::new(init.expr), Box::new(condition.expr), Box::new(step.expr)), 2, &actual, &[ty])
            }
            "array-fold" | "array-foreach" => {
                let foreach=op=="array-foreach";
                if self.type_policy.is_some() { return Err("strict Bina type policy does not support array fold".into()); }
                let item=self.get(n,"item")?; let acc=self.get(n,"binding")?;
                if item==acc || self.bindings.contains_key(&item)||self.bindings.contains_key(&acc){
                    return Err("duplicate active fold binding".into());
                }
                if self.label(self.get(item,"type")?)?!="IntType" { return Err("array fold item must be Int".into()); }
                let ty=match self.label(self.get(acc,"type")?)?.as_str(){
                    "IntType"=>Ty::Int,"BoolType"=>Ty::Bool,"BytesType"=>Ty::Bytes,
                    _=>return Err("array fold accumulator must be Int, Bool or Bytes".into()),
                };
                let len=self.get(n,"fold-len")?; let get=self.get(n,"fold-get")?;
                let len_label=self.label(len)?;
                let kind=crate::collections::IterationKind::ALL.into_iter()
                    .find(|k|len_label==format!("import:{}",k.len()))
                    .ok_or("iteration requires exact standard array or Vec imports")?;
                for (id,name) in [(len,kind.len()),(get,kind.get())] {
                    let expected=crate::collections::standard_import(name).ok_or("unknown array import")?;
                    let (params,ret)=self.signatures.get(&id).ok_or("missing array fold import")?;
                    if self.label(id)?!=format!("import:{name}") ||
                       self.label(self.get(id,"op")?)?!="package-import" ||
                       params.iter().map(|(_,t)|*t).collect::<Vec<_>>()!=expected.parameters || *ret!=expected.returns {
                        return Err("iteration requires exact standard array or Vec imports".into());
                    }
                }
                let source=self.sub(n,"fold-source",depth)?;
                let init=if foreach {
                    if ty!=Ty::Int { return Err("array foreach count must be Int".into()); }
                    TypedExpr{expr:Expr::Lit(Val::Int(0)),ty:Ty::Int}
                } else { self.sub(n,"init",depth)? };
                if source.ty()!=Ty::Ref || init.ty()!=ty {
                    self.error_nodes.push(self.get(n,if source.ty()!=Ty::Ref {"fold-source"} else {"init"})?);
                    return Err("invalid array fold source or initializer type".into());
                }
                let discard=if foreach {
                    let id=self.get(n,"fold-discard")?;
                    if id==item || id==acc || self.bindings.contains_key(&id) {
                        return Err("duplicate active foreach internal binding".into());
                    }
                    Some(id)
                } else { None };
                self.bindings.insert(item,Ty::Int);
                if !foreach { self.bindings.insert(acc,ty); }
                let step=self.sub(n,"body",depth);
                if !foreach { self.bindings.remove(&acc); }
                self.bindings.remove(&item);
                let step=step?;
                // Lower to the same fixed Array fold; body evaluates exactly
                // once, its scalar result is discarded, count increments.
                if let Some(id)=discard {
                    if step.ty()==Ty::Ref {
                        self.error_nodes.push(self.get(n,"body")?);
                        return Err("array foreach body must return a scalar, not Ref".into());
                    }
                    let count=Expr::Bin(Op::Add,Box::new(Expr::Ref(acc,Ty::Int)),Box::new(Expr::Lit(Val::Int(1))));
                    let step=Expr::Let(id,Box::new(step.expr),Box::new(count));
                    return Ok(TypedExpr{expr:Expr::ArrayFold(Box::new([item,acc,len,get]),Box::new(source.expr),Box::new(init.expr),Box::new(step)),ty});
                }
                if step.ty()!=ty {
                    self.error_nodes.push(self.get(n,"body")?);
                    return Err("array fold step must return the accumulator type".into());
                }
                Ok(TypedExpr{expr:Expr::ArrayFold(Box::new([item,acc,len,get]),Box::new(source.expr),Box::new(init.expr),Box::new(step.expr)),ty})
            }
            "call" => {
                let id = self.get(n, "target")?;
                if id == self.resolve("main")? {
                    return Err("main is not callable".into());
                }
                let mut args = vec![];
                for arg in self.list(self.get(n, "arguments")?)? {
                    args.push(self.lower(arg, depth + 1)?)
                }
                let (params, ret) = self.signatures.get(&id).cloned().ok_or("unknown function target")?;
                let actual: Vec<_> = args.iter().map(TypedExpr::ty).collect();
                let expected: Vec<_> = params.iter().map(|(_, ty)| *ty).collect();
                if !self.type_rule(19, &actual, &expected, || actual.len() == expected.len())? {
                    return Err("function arity mismatch".into());
                }
                if !self.type_rule(0, &actual, &expected, || actual == expected)? {
                    return Err("type error: function argument".into());
                }
                self.typed(Expr::Call(id, ret, args.into_iter().map(|a| a.expr).collect()), 25, &[], &[ret])
            }
            "if" => {
                let c = self.sub(n, "condition", depth)?;
                let a = self.sub(n, "then", depth)?;
                let b = self.sub(n, "else", depth)?;
                if !self.type_rule(1, &[c.ty(), a.ty(), b.ty()], &[], || c.ty() == Ty::Bool && a.ty() == b.ty())? {
                    return Err(format!("type error: invalid if at {n:?}"));
                }
                let actual = [c.ty(), a.ty(), b.ty()];
                self.typed(Expr::If(Box::new(c.expr), Box::new(a.expr), Box::new(b.expr)), 1, &actual, &[])
            }
            "assert" => {
                if self.type_policy.is_some() { return Err("strict Bina type policy does not support assert yet".into()); }
                let a=self.sub(n,"left",depth)?;
                let b=self.sub(n,"right",depth)?;
                if a.ty()!=Ty::Bool || b.ty()!=Ty::Bytes {
                    self.error_nodes.push(n);
                    return Err("type error: assert requires Bool and Bytes".into());
                }
                Ok(TypedExpr{expr:Expr::Bin(Op::Assert,Box::new(a.expr),Box::new(b.expr)),ty:Ty::Bool})
            }
            "add" | "sub" | "mul" | "div" | "rem" | "bit_and" | "bit_or" | "bit_xor" | "shl" | "shr" | "eq" | "ne" | "lt" | "le" | "gt" | "ge" | "and" | "or"
            | "byte_at" | "byte_concat" | "byte_push" => {
                let a = self.sub(n, "left", depth)?;
                let b = self.sub(n, "right", depth)?;
                let k = match op.as_str() {
                    "add" => Op::Add,
                    "sub" => Op::Sub,
                    "mul" => Op::Mul,
                    "div" => Op::Div,
                    "rem" => Op::Rem,
                    "bit_and" => Op::BitAnd,
                    "bit_or" => Op::BitOr,
                    "bit_xor" => Op::BitXor,
                    "shl" => Op::Shl,
                    "shr" => Op::Shr,

                    "eq" => Op::Eq,
                    "ne" => Op::Ne,
                    "lt" => Op::Lt,
                    "le" => Op::Le,
                    "gt" => Op::Gt,
                    "ge" => Op::Ge,
                    "and" => Op::And,
                    "or" => Op::Or,
                    "byte_at" => Op::ByteAt,
                    "byte_concat" => Op::ByteConcat,
                    "byte_push" => Op::BytePush,

                    _ => unreachable!(),
                };
                if matches!(k, Op::Div | Op::Rem) && self.type_policy.is_some() {
                    return Err("strict Bina type policy does not support integer division/remainder yet".into());
                }
                if matches!(k, Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr) && self.type_policy.is_some() { return Err("strict Bina type policy does not support bitwise operations yet".into()); }
                let rule = match k {
                    Op::Div => 20, Op::Rem => 21,
                    Op::BitAnd => 26, Op::BitOr => 27, Op::BitXor => 28, Op::Shl => 29, Op::Shr => 30,
                    Op::Add => 5, Op::Sub => 6, Op::Mul => 7, Op::Eq => 8, Op::Ne => 9,
                    Op::Lt => 10, Op::Le => 11, Op::Gt => 12, Op::Ge => 13,
                    Op::And => 14, Op::Or => 15, Op::ByteAt => 16, Op::ByteConcat => 17,
                    Op::BytePush => 18,
                    Op::Assert => unreachable!("assert handled by its own typed rule"),
                };
                let valid = self.type_rule(rule, &[a.ty(), b.ty()], &[], || match k {
                    Op::Eq | Op::Ne => a.ty() == b.ty(),
                    Op::And | Op::Or => a.ty() == Ty::Bool && b.ty() == Ty::Bool,
                    Op::ByteAt | Op::BytePush => a.ty() == Ty::Bytes && b.ty() == Ty::Int,
                    Op::ByteConcat => a.ty() == Ty::Bytes && b.ty() == Ty::Bytes,
                    _ => a.ty() == Ty::Int && b.ty() == Ty::Int,
                })?;
                if !valid {
                    return Err(format!("type error: {op} at {n:?}"));
                }
                let actual = [a.ty(), b.ty()];
                self.typed(Expr::Bin(k, Box::new(a.expr), Box::new(b.expr)), rule, &actual, &[])
            }
            _ => Err(format!("unknown operation: {op}")),
        }
    }
    pub(super) fn program(&mut self) -> R<Executable> {
        let main = self.resolve("main")?;
        // Legacy WML entry has no function marker. New programs check every declared function.
        if let Resolution::Unique(role) = self.world.resolve("op") {
            if self.fields.contains_key(&(main, role)) {
                let function_op = self.resolve("function")?;
                let funcs: Vec<_> = self
                    .fields
                    .iter()
                    .filter_map(|(&(id, p), v)| {
                        (p == role && v.contains(&Some(function_op))).then_some(id)
                    })
                    .collect();
                for &id in &funcs {
                    let sig = self.signature(id)?;
                    self.signatures.insert(id, sig);
                }
                let mut imports = BTreeMap::new();
                match self.world.resolve("package-import") {
                    Resolution::Unknown => {}
                    Resolution::Ambiguous(_) => return Err("ambiguous import operation".into()),
                    Resolution::Unique(import_op) => {
                        let declarations: Vec<_> = self
                            .fields
                            .iter()
                            .filter_map(|(&(id, p), v)| {
                                (p == role && v.contains(&Some(import_op))).then_some(id)
                            })
                            .collect();
                        for id in declarations {
                            let sig = self.signature(id)?;
                            if id == main || self.signatures.contains_key(&id) {
                                return Err("invalid import identity".into());
                            }
                            if let Resolution::Unique(body_role) = self.world.resolve("body") {
                                if self.fields.contains_key(&(id, body_role)) {
                                    return Err("import must not have a body".into());
                                }
                            }
                            let label = self.label(id)?;
                            let (alias, name) = label
                                .strip_prefix("import:")
                                .and_then(|s| s.split_once('.'))
                                .ok_or("invalid import label")?;
                            let valid = |s: &str| {
                                !s.is_empty()
                                    && (s.as_bytes()[0].is_ascii_alphabetic()
                                        || s.as_bytes()[0] == b'_')
                                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                            };
                            if !valid(alias) || !valid(name) || name == "main" {
                                return Err("invalid import name".into());
                            }
                            imports.insert(
                                id,
                                Import {
                                    alias: alias.into(),
                                    name: name.into(),
                                    parameters: sig.0.iter().map(|(_, t)| *t).collect(),
                                    returns: sig.1,
                                },
                            );
                            self.signatures.insert(id, sig);
                        }
                    }
                }
                let mut functions = BTreeMap::new();
                for id in funcs {
                    if id != main {
                        functions.insert(id, self.function(id)?);
                    }
                }
                let mut exports = BTreeMap::new();
                match self.world.resolve("package-export") {
                    Resolution::Unknown => {}
                    Resolution::Ambiguous(_) => return Err("ambiguous export role".into()),
                    Resolution::Unique(export_role) => {
                        let public = self.resolve("package-public")?;
                        for (&(id, role), values) in &self.fields {
                            if role != export_role {
                                continue;
                            }
                            if id == main
                                || !functions.contains_key(&id)
                                || values.as_slice() != [Some(public)]
                            {
                                return Err("invalid export declaration".into());
                            }
                            let label = self.label(id)?;
                            let name = label
                                .strip_prefix("function:")
                                .ok_or("invalid exported function label")?;
                            if name.is_empty()
                                || !name.as_bytes()[0].is_ascii_alphabetic()
                                    && name.as_bytes()[0] != b'_'
                                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                            {
                                return Err("invalid exported name".into());
                            }
                            if exports.insert(name.to_owned(), id).is_some() {
                                return Err("duplicate export".into());
                            }
                        }
                    }
                }
                let f = self.function(main)?;
                if !f.params.is_empty() {
                    return Err("main must have no parameters".into());
                }
                f.body.check_fold_imports(&imports)?;
                for f in functions.values() { f.body.check_fold_imports(&imports)?; }
                return Ok(Executable {
                    main: f.body,
                    functions,
                    exports,
                    imports,
                });
            }
        }
        if !matches!(self.world.resolve("package-import"), Resolution::Unknown) {
            return Err("legacy graph cannot import functions".into());
        }
        if !matches!(self.world.resolve("package-export"), Resolution::Unknown) {
            return Err("legacy graph cannot export functions".into());
        }
        let root = self.get(main, "body")?;
        let expr = self.lower(root, 0)?;
        if let Resolution::Unique(role) = self.world.resolve("returns") {
            if self.fields.contains_key(&(main, role)) {
                let declared = self.label(self.get(main, "returns")?)?;
                if declared != format!("{:?}Type", expr.ty()) {
                    return Err("type error: declared result differs".into());
                }
            }
        }
        expr.expr.check_fold_imports(&BTreeMap::new())?;
        Ok(Executable {
            main: expr.expr,
            functions: BTreeMap::new(),
            exports: BTreeMap::new(),
            imports: BTreeMap::new(),
        })
    }
}
