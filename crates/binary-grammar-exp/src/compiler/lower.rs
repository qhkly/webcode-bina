//! Deterministic graph validation and lowering.
use super::{
    ir::{Expr, Op, Ty, Val},
    R,
};
use crate::{
    grammar::{Resolution, World},
    semantics,
};
use binary_core::NodeId;
use std::collections::{BTreeMap, BTreeSet};
pub(super) struct Lower<'a> {
    world: &'a World,
    fields: BTreeMap<(NodeId, NodeId), Vec<Option<NodeId>>>,
    active: BTreeSet<NodeId>,
    bindings: BTreeMap<NodeId, Ty>,
    active_functions: BTreeSet<NodeId>,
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
            fields,
            active: BTreeSet::new(),
            bindings: BTreeMap::new(),
            active_functions: BTreeSet::new(),
            budget: 4096,
            labels,
        })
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
    fn sub(&mut self, n: NodeId, p: &str, depth: usize) -> R<Expr> {
        let v = self.get(n, p)?;
        self.lower(v, depth + 1)
    }
    fn lower(&mut self, n: NodeId, depth: usize) -> R<Expr> {
        if self.budget == 0 || depth >= 128 {
            return Err("graph compilation budget".into());
        }
        self.budget -= 1;
        if !self.active.insert(n) {
            return Err("cycle in expression".into());
        }
        let result = self.inner(n, depth);
        self.active.remove(&n);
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
    fn function(&mut self, id: NodeId, depth: usize) -> R<(Vec<(NodeId, Ty)>, Expr)> {
        if depth >= 128 || !self.active_functions.insert(id) {
            return Err("recursive functions not supported in this preview".into());
        }
        let saved = std::mem::take(&mut self.bindings);
        let result = (|| {
            if self.label(self.get(id, "op")?)? != "function" {
                return Err("invalid function target".into());
            }
            let mut params = vec![];
            for param in self.list(self.get(id, "parameters")?)? {
                let ty = match self.label(self.get(param, "type")?)?.as_str() {
                    "IntType" => Ty::Int,
                    "BoolType" => Ty::Bool,
                    _ => return Err("unknown parameter type".into()),
                };
                if self.bindings.insert(param, ty).is_some() {
                    return Err("duplicate parameter identity".into());
                }
                params.push((param, ty));
            }
            let body = self.sub(id, "body", depth)?;
            if self.label(self.get(id, "returns")?)? != format!("{:?}Type", body.ty()) {
                return Err("type error: function return type".into());
            }
            Ok((params, body))
        })();
        self.bindings = saved;
        self.active_functions.remove(&id);
        result
    }
    fn inner(&mut self, n: NodeId, depth: usize) -> R<Expr> {
        let op = self.label(self.get(n, "op")?)?;
        match op.as_str() {
            "int" => Ok(Expr::Lit(Val::Int(
                self.label(self.get(n, "value")?)?
                    .parse()
                    .map_err(|_| "invalid i64 literal")?,
            ))),
            "bool" => Ok(Expr::Lit(Val::Bool(
                match self.label(self.get(n, "value")?)?.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err("invalid Bool literal".into()),
                },
            ))),
            "ref" => {
                let id = self.get(n, "binding")?;
                let ty = self
                    .bindings
                    .get(&id)
                    .copied()
                    .ok_or("reference outside lexical scope")?;
                Ok(Expr::Ref(id, ty))
            }
            "let" => {
                let id = self.get(n, "binding")?;
                let ty = match self.label(self.get(id, "type")?)?.as_str() {
                    "IntType" => Ty::Int,
                    "BoolType" => Ty::Bool,
                    _ => return Err("unknown binding type".into()),
                };
                let init = self.sub(n, "init", depth)?;
                if init.ty() != ty {
                    return Err("type error: variable initializer".into());
                }
                if self.bindings.contains_key(&id) {
                    return Err("duplicate active binding identity".into());
                }
                self.bindings.insert(id, ty);
                let body = self.sub(n, "body", depth);
                self.bindings.remove(&id);
                Ok(Expr::Let(id, Box::new(init), Box::new(body?)))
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
                let (params, body) = self.function(id, depth + 1)?;
                if params.len() != args.len() {
                    return Err("function arity mismatch".into());
                }
                let mut pairs = vec![];
                for ((param, ty), arg) in params.into_iter().zip(args) {
                    if ty != arg.ty() {
                        return Err("type error: function argument".into());
                    }
                    pairs.push((param, arg));
                }
                Ok(Expr::Call(pairs, Box::new(body)))
            }
            "if" => {
                let c = self.sub(n, "condition", depth)?;
                let a = self.sub(n, "then", depth)?;
                let b = self.sub(n, "else", depth)?;
                if c.ty() != Ty::Bool || a.ty() != b.ty() {
                    return Err(format!("type error: invalid if at {n:?}"));
                }
                Ok(Expr::If(Box::new(c), Box::new(a), Box::new(b)))
            }
            "add" | "sub" | "mul" | "eq" => {
                let a = self.sub(n, "left", depth)?;
                let b = self.sub(n, "right", depth)?;
                let k = match op.as_str() {
                    "add" => Op::Add,
                    "sub" => Op::Sub,
                    "mul" => Op::Mul,
                    _ => Op::Eq,
                };
                if (matches!(k, Op::Eq) && a.ty() != b.ty())
                    || (!matches!(k, Op::Eq) && (a.ty() != Ty::Int || b.ty() != Ty::Int))
                {
                    return Err(format!("type error: {op} at {n:?}"));
                }
                Ok(Expr::Bin(k, Box::new(a), Box::new(b)))
            }
            _ => Err(format!("unknown operation: {op}")),
        }
    }
    pub(super) fn program(&mut self) -> R<Expr> {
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
                for id in funcs {
                    if id != main {
                        self.function(id, 0)?;
                    }
                }
                let (params, body) = self.function(main, 0)?;
                if !params.is_empty() {
                    return Err("main must have no parameters".into());
                }
                return Ok(body);
            }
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
        Ok(expr)
    }
}
