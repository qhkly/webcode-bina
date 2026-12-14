//! Portable binary IR format v1. All decoded expressions are re-typechecked.
//! No original graph, labels, statement IDs or source text are serialized.
use super::{
    ir::{Bytes, Executable, Expr, Function, Import, Op, Ty, Val},
    COMPILED_MAGIC, R,
};
use binary_core::NodeId;
use std::collections::BTreeMap;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_FUNCTIONS: usize = 65536;
const MAX_EXPRS: usize = 100_000;
type Sig = (Vec<Ty>, Ty);

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && (s.as_bytes()[0].is_ascii_alphabetic() || s.as_bytes()[0] == b'_')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn ty(t: Ty) -> u8 {
    match t {
        Ty::Int => 0,
        Ty::Bool => 1,
        Ty::Bytes => 2,
    }
}
fn op(o: Op) -> u8 {
    match o {
        Op::Add => 0,
        Op::Sub => 1,
        Op::Mul => 2,
        Op::Eq => 3,
        Op::Ne => 4,
        Op::Lt => 5,
        Op::Le => 6,
        Op::Gt => 7,
        Op::Ge => 8,
        Op::And => 9,
        Op::Or => 10,
        Op::ByteAt => 11,
        Op::ByteConcat => 12,
        Op::BytePush => 13,
    }
}
struct Writer(Vec<u8>);
impl Writer {
    fn u8(&mut self, n: u8) {
        self.0.push(n)
    }
    fn u32(&mut self, n: usize) -> R<()> {
        self.0.extend(
            u32::try_from(n)
                .map_err(|_| "IR count overflow")?
                .to_le_bytes(),
        );
        Ok(())
    }
    fn id(&mut self, n: NodeId) {
        self.0.extend(n.0.to_le_bytes())
    }
    fn name(&mut self, s: &str) -> R<()> {
        if !valid_name(s) {
            return Err("invalid IR name".into());
        }
        self.u8(s.len() as u8);
        self.0.extend(s.as_bytes());
        Ok(())
    }
    fn sig(&mut self, s: &Sig) -> R<()> {
        if s.0.len() > 32 {
            return Err("IR argument limit".into());
        }
        self.u8(s.0.len() as u8);
        for t in &s.0 {
            self.u8(ty(*t))
        }
        self.u8(ty(s.1));
        Ok(())
    }
    fn expr(&mut self, e: &Expr, depth: usize, budget: &mut usize) -> R<()> {
        if let Expr::Located(_, expr) = e {
            return self.expr(expr, depth, budget);
        }
        if depth > 128 || *budget == 0 {
            return Err("IR expression budget".into());
        }
        *budget -= 1;
        match e {
            Expr::Located(..) => unreachable!("locations stripped before encoding"),
            Expr::Lit(Val::Int(n)) => {
                self.u8(0);
                self.0.extend(n.to_le_bytes());
            }
            Expr::Lit(Val::Bool(v)) => {
                self.u8(1);
                self.u8(*v as u8);
            }
            Expr::Lit(Val::Bytes(b)) => {
                self.u8(7);
                self.u32(b.as_slice().len())?;
                self.0.extend_from_slice(b.as_slice());
            }
            Expr::ByteLen(a) => {
                self.u8(8);
                self.expr(a, depth + 1, budget)?;
            }
            Expr::ByteSlice(a, b, c) => {
                self.u8(10);
                self.expr(a, depth + 1, budget)?;
                self.expr(b, depth + 1, budget)?;
                self.expr(c, depth + 1, budget)?;
            }
            Expr::Ref(id, t) => {
                self.u8(2);
                self.id(*id);
                self.u8(ty(*t));
            }
            Expr::Call(id, t, args) => {
                self.u8(3);
                self.id(*id);
                self.u8(ty(*t));
                if args.len() > 32 {
                    return Err("IR argument limit".into());
                }
                self.u8(args.len() as u8);
                for a in args {
                    self.expr(a, depth + 1, budget)?;
                }
            }
            Expr::Let(id, a, b) => {
                self.u8(4);
                self.id(*id);
                self.expr(a, depth + 1, budget)?;
                self.expr(b, depth + 1, budget)?;
            }
            Expr::Bin(o, a, b) => {
                self.u8(5);
                self.u8(op(*o));
                self.expr(a, depth + 1, budget)?;
                self.expr(b, depth + 1, budget)?;
            }
            Expr::While(id, init, condition, step) => {
                self.u8(9);
                self.id(*id);
                self.expr(init, depth + 1, budget)?;
                self.expr(condition, depth + 1, budget)?;
                self.expr(step, depth + 1, budget)?;
            }
            Expr::If(c, a, b) => {
                self.u8(6);
                self.expr(c, depth + 1, budget)?;
                self.expr(a, depth + 1, budget)?;
                self.expr(b, depth + 1, budget)?;
            }
        }
        Ok(())
    }
}
pub(super) fn encode(p: &Executable) -> R<Vec<u8>> {
    if p.functions.len() + p.imports.len() > MAX_FUNCTIONS {
        return Err("IR function limit".into());
    }
    // Normalize call IDs so the compiled artifact does not expose graph IDs.
    let mut p = p.clone();
    let ids: BTreeMap<_, _> = p
        .functions
        .keys()
        .chain(p.imports.keys())
        .enumerate()
        .map(|(i, id)| (*id, NodeId(i as u64 + 1)))
        .collect();
    p.main.remap_calls(&ids)?;
    p.functions = std::mem::take(&mut p.functions)
        .into_iter()
        .map(|(id, mut f)| {
            f.body.remap_calls(&ids)?;
            Ok((ids[&id], f))
        })
        .collect::<R<_>>()?;
    p.imports = std::mem::take(&mut p.imports)
        .into_iter()
        .map(|(id, i)| (ids[&id], i))
        .collect();
    for id in p.exports.values_mut() {
        *id = ids[id];
    }
    // Lexical identities are private to each function. Normalize them too.
    fn normalize(e: &mut Expr, env: &mut BTreeMap<NodeId, NodeId>, next: &mut u64) -> R<()> {
        match e {
            Expr::Located(_, expr) => normalize(expr, env, next)?,
            Expr::Ref(id, _) => *id = *env.get(id).ok_or("missing lexical binding")?,
            Expr::Call(_, _, args) => {
                for a in args {
                    normalize(a, env, next)?;
                }
            }
            Expr::Let(id, a, b) => {
                normalize(a, env, next)?;
                let old = *id;
                *id = NodeId(*next);
                *next += 1;
                env.insert(old, *id);
                normalize(b, env, next)?;
                env.remove(&old);
            }
            Expr::While(id, init, condition, step) => {
                normalize(init, env, next)?;
                let old = *id;
                *id = NodeId(*next);
                *next += 1;
                env.insert(old, *id);
                normalize(condition, env, next)?;
                normalize(step, env, next)?;
                env.remove(&old);
            }
            Expr::Bin(_, a, b) => {
                normalize(a, env, next)?;
                normalize(b, env, next)?;
            }
            Expr::If(c, a, b) | Expr::ByteSlice(c, a, b) => {
                normalize(c, env, next)?;
                normalize(a, env, next)?;
                normalize(b, env, next)?;
            }
            Expr::ByteLen(a) => normalize(a, env, next)?,
            Expr::Lit(_) => {}
        }
        Ok(())
    }
    normalize(&mut p.main, &mut BTreeMap::new(), &mut 1)?;
    for f in p.functions.values_mut() {
        let mut env = BTreeMap::new();
        let mut next = 1;
        for (id, _) in &mut f.params {
            let old = *id;
            *id = NodeId(next);
            next += 1;
            env.insert(old, *id);
        }
        normalize(&mut f.body, &mut env, &mut next)?;
    }
    let mut w = Writer(COMPILED_MAGIC.to_vec());
    w.u32(p.functions.len())?;
    w.u32(p.imports.len())?;
    w.u32(p.exports.len())?;
    for (id, f) in &p.functions {
        w.id(*id);
        w.sig(&(f.params.iter().map(|(_, t)| *t).collect(), f.body.ty()))?;
        for (id, _) in &f.params {
            w.id(*id);
        }
    }
    for (id, i) in &p.imports {
        w.id(*id);
        w.name(&i.alias)?;
        w.name(&i.name)?;
        w.sig(&(i.parameters.clone(), i.returns))?;
    }
    for (name, id) in &p.exports {
        w.name(name)?;
        w.id(*id);
    }
    let mut budget = MAX_EXPRS;
    for f in p.functions.values() {
        w.expr(&f.body, 0, &mut budget)?;
    }
    w.expr(&p.main, 0, &mut budget)?;
    if w.0.len() > MAX_BYTES {
        return Err("IR byte limit".into());
    }
    Ok(w.0)
}
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    budget: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or("IR length overflow")?;
        let b = self
            .bytes
            .get(self.pos..end)
            .ok_or("truncated compiled IR")?;
        self.pos = end;
        Ok(b)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    fn count(&mut self) -> R<usize> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize)
    }
    fn id(&mut self) -> R<NodeId> {
        let n = u64::from_le_bytes(self.take(8)?.try_into().unwrap());
        if n == 0 {
            return Err("invalid IR identity".into());
        }
        Ok(NodeId(n))
    }
    fn name(&mut self) -> R<String> {
        let n = self.u8()? as usize;
        let s = std::str::from_utf8(self.take(n)?).map_err(|_| "invalid IR name")?;
        if !valid_name(s) {
            return Err("invalid IR name".into());
        }
        Ok(s.into())
    }
    fn ty(&mut self) -> R<Ty> {
        match self.u8()? {
            0 => Ok(Ty::Int),
            1 => Ok(Ty::Bool),
            2 => Ok(Ty::Bytes),
            _ => Err("invalid IR type".into()),
        }
    }
    fn arity(&mut self) -> R<usize> {
        let n = self.u8()? as usize;
        if n > 32 {
            return Err("IR argument limit".into());
        }
        Ok(n)
    }
    fn sig(&mut self) -> R<Sig> {
        let n = self.arity()?;
        let mut ts = Vec::new();
        for _ in 0..n {
            ts.push(self.ty()?)
        }
        Ok((ts, self.ty()?))
    }
    fn expr(
        &mut self,
        env: &mut BTreeMap<NodeId, Ty>,
        sigs: &BTreeMap<NodeId, Sig>,
        depth: usize,
    ) -> R<Expr> {
        if depth > 128 || self.budget == 0 {
            return Err("IR expression budget".into());
        }
        self.budget -= 1;
        let e = match self.u8()? {
            0 => Expr::Lit(Val::Int(i64::from_le_bytes(
                self.take(8)?.try_into().unwrap(),
            ))),
            1 => Expr::Lit(Val::Bool(match self.u8()? {
                0 => false,
                1 => true,
                _ => return Err("invalid IR boolean".into()),
            })),
            2 => {
                let id = self.id()?;
                let t = self.ty()?;
                if env.get(&id) != Some(&t) {
                    return Err("invalid IR lexical reference".into());
                }
                Expr::Ref(id, t)
            }
            3 => {
                let id = self.id()?;
                let t = self.ty()?;
                let n = self.arity()?;
                let sig = sigs.get(&id).ok_or("unknown IR call")?;
                if n != sig.0.len() || t != sig.1 {
                    return Err("invalid IR call signature".into());
                }
                let mut args = Vec::new();
                for expected in &sig.0 {
                    let a = self.expr(env, sigs, depth + 1)?;
                    if a.ty() != *expected {
                        return Err("invalid IR argument type".into());
                    }
                    args.push(a);
                }
                Expr::Call(id, t, args)
            }
            4 => {
                let id = self.id()?;
                let a = self.expr(env, sigs, depth + 1)?;
                if env.contains_key(&id) {
                    return Err("duplicate IR binding".into());
                }
                env.insert(id, a.ty());
                let b = self.expr(env, sigs, depth + 1)?;
                env.remove(&id);
                Expr::Let(id, Box::new(a), Box::new(b))
            }
            5 => {
                let o = match self.u8()? {
                    0 => Op::Add,
                    1 => Op::Sub,
                    2 => Op::Mul,
                    3 => Op::Eq,
                    4 => Op::Ne,
                    5 => Op::Lt,
                    6 => Op::Le,
                    7 => Op::Gt,
                    8 => Op::Ge,
                    9 => Op::And,
                    10 => Op::Or,
                    11 => Op::ByteAt,
                    12 => Op::ByteConcat,
                    13 => Op::BytePush,

                    _ => return Err("invalid IR operator".into()),
                };
                let a = self.expr(env, sigs, depth + 1)?;
                let b = self.expr(env, sigs, depth + 1)?;
                let valid = match o {
                    Op::Eq | Op::Ne => a.ty() == b.ty(),
                    Op::And | Op::Or => a.ty() == Ty::Bool && b.ty() == Ty::Bool,
                    Op::ByteAt | Op::BytePush => a.ty() == Ty::Bytes && b.ty() == Ty::Int,
                    Op::ByteConcat => a.ty() == Ty::Bytes && b.ty() == Ty::Bytes,
                    _ => a.ty() == Ty::Int && b.ty() == Ty::Int,
                };
                if !valid {
                    return Err("invalid IR operand types".into());
                }
                Expr::Bin(o, Box::new(a), Box::new(b))
            }
            6 => {
                let c = self.expr(env, sigs, depth + 1)?;
                let a = self.expr(env, sigs, depth + 1)?;
                let b = self.expr(env, sigs, depth + 1)?;
                if c.ty() != Ty::Bool || a.ty() != b.ty() {
                    return Err("invalid IR branch types".into());
                }
                Expr::If(Box::new(c), Box::new(a), Box::new(b))
            }
            7 => {
                let n = self.count()?;
                if n > Bytes::MAX_LEN {
                    return Err("byte array limit exceeded".into());
                }
                Expr::Lit(Val::Bytes(Bytes::new(self.take(n)?)?))
            }
            8 => {
                let a = self.expr(env, sigs, depth + 1)?;
                if a.ty() != Ty::Bytes {
                    return Err("expected Bytes in IR length".into());
                }
                Expr::ByteLen(Box::new(a))
            }
            9 => {
                let id = self.id()?;
                let init = self.expr(env, sigs, depth + 1)?;
                if env.contains_key(&id) { return Err("duplicate IR binding".into()); }
                env.insert(id, init.ty());
                let condition = self.expr(env, sigs, depth + 1)?;
                let step = self.expr(env, sigs, depth + 1)?;
                env.remove(&id);
                if condition.ty() != Ty::Bool || step.ty() != init.ty() {
                    return Err("invalid IR loop types".into());
                }
                Expr::While(id, Box::new(init), Box::new(condition), Box::new(step))
            }
            10 => {
                let a = self.expr(env, sigs, depth + 1)?;
                let b = self.expr(env, sigs, depth + 1)?;
                let c = self.expr(env, sigs, depth + 1)?;
                if a.ty() != Ty::Bytes || b.ty() != Ty::Int || c.ty() != Ty::Int {
                    return Err("invalid IR byte slice types".into());
                }
                Expr::ByteSlice(Box::new(a), Box::new(b), Box::new(c))
            }
            _ => return Err("unknown IR opcode".into()),
        };
        Ok(e)
    }
}
pub(super) fn decode(bytes: &[u8]) -> R<Executable> {
    if bytes.len() > MAX_BYTES || !bytes.starts_with(COMPILED_MAGIC) {
        return Err("invalid compiled IR header".into());
    }
    let mut r = Reader {
        bytes,
        pos: 8,
        budget: MAX_EXPRS,
    };
    let nf = r.count()?;
    let ni = r.count()?;
    let ne = r.count()?;
    if nf > MAX_FUNCTIONS || ni > MAX_FUNCTIONS - nf || ne > nf {
        return Err("IR table limit".into());
    }
    let mut sigs = BTreeMap::new();
    let mut params = BTreeMap::new();
    for _ in 0..nf {
        let id = r.id()?;
        let sig = r.sig()?;
        let mut env = BTreeMap::new();
        let mut ps = Vec::new();
        for t in &sig.0 {
            let n = r.id()?;
            if env.insert(n, *t).is_some() {
                return Err("duplicate IR parameter".into());
            }
            ps.push((n, *t));
        }
        if sigs.insert(id, sig).is_some() {
            return Err("duplicate IR function".into());
        }
        params.insert(id, ps);
    }
    let mut imports = BTreeMap::new();
    for _ in 0..ni {
        let id = r.id()?;
        let alias = r.name()?;
        let name = r.name()?;
        let sig = r.sig()?;
        if name == "main" || sigs.insert(id, sig.clone()).is_some() {
            return Err("invalid IR import".into());
        }
        imports.insert(
            id,
            Import {
                alias,
                name,
                parameters: sig.0,
                returns: sig.1,
            },
        );
    }
    let mut exports = BTreeMap::new();
    for _ in 0..ne {
        let name = r.name()?;
        let id = r.id()?;
        if name == "main" || !params.contains_key(&id) || exports.insert(name, id).is_some() {
            return Err("invalid IR export".into());
        }
    }
    let mut functions = BTreeMap::new();
    for (id, ps) in params {
        let mut env = ps.iter().copied().collect();
        let body = r.expr(&mut env, &sigs, 0)?;
        if body.ty() != sigs[&id].1 {
            return Err("invalid IR return type".into());
        }
        functions.insert(id, Function { params: ps, body });
    }
    let main = r.expr(&mut BTreeMap::new(), &sigs, 0)?;
    if r.pos != bytes.len() {
        return Err("trailing compiled IR bytes".into());
    }
    Ok(Executable {
        main,
        functions,
        exports,
        imports,
    })
}
