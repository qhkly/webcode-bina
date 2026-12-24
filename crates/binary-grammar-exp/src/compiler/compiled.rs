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
pub(super) fn ty(t: Ty) -> u8 {
    match t {
        Ty::Int => 0,
        Ty::Bool => 1,
        Ty::Bytes => 2,
        Ty::Ref => 3,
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
        Op::Div => 14,
        Op::Rem => 15,
        Op::BitAnd => 16,
        Op::BitOr => 17,
        Op::BitXor => 18,
        Op::Shl => 19,
        Op::Shr => 20,
        Op::Assert => 21,

    }
}
#[cfg(test)]
#[test]
fn stable_compiled_operator_tags() {
    let tags = [Op::Add, Op::Sub, Op::Mul, Op::Eq, Op::Ne, Op::Lt, Op::Le,
        Op::Gt, Op::Ge, Op::And, Op::Or, Op::ByteAt, Op::ByteConcat,
        Op::BytePush, Op::Div, Op::Rem, Op::BitAnd, Op::BitOr, Op::BitXor, Op::Shl, Op::Shr, Op::Assert];
    for (expected, operator) in tags.into_iter().enumerate() {
        assert_eq!(op(operator), expected as u8);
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
            Expr::Lit(Val::Ref(_)) => return Err("reference literal forbidden".into()),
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
            Expr::ArrayFold(fold_ids,source,init,step) => {
                self.u8(11);
                for id in fold_ids.iter() { self.id(*id); }
                self.expr(source,depth+1,budget)?;
                self.expr(init,depth+1,budget)?;
                self.expr(step,depth+1,budget)?;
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
// A semantic record stream, not preencoded BINAIR01 bytes. Bina decides
// tags, lengths, endian order, signature and name layouts. The host only
// supplies typed payloads and traverses the existing structural IR.
enum RecordPolicy<'a, 'b> {
    Checked(&'a super::Program),
    Native(&'a mut super::LinkPolicy<'b>),
}
struct BinaWriter<'a, 'b> {
    bytes: Vec<u8>,
    policy: RecordPolicy<'a, 'b>,
    batch: Option<Vec<u8>>,
}
impl BinaWriter<'_, '_> {
    fn flush(&mut self) -> R<()> {
        let Some(batch) = self.batch.as_mut() else { return Ok(()); };
        if batch.is_empty() { return Ok(()); }
        let result = match &mut self.policy {
            RecordPolicy::Checked(policy) => {
                let result = policy.call_export("package_batch", &[
                    Val::Bytes(super::Bytes::new(batch.as_slice())?),
                ])?;
                let Val::Bytes(result) = result else { return Err("invalid Bina package batch".into()); };
                result.as_slice().to_vec()
            }
            RecordPolicy::Native(policy) => policy(11, batch, &[])?
                .ok_or("missing native package batch writer")?,
        };
        let Some((&1, payload)) = result.as_slice().split_first() else {
            return Err("Bina package batch rejected".into());
        };
        batch.clear();
        self.append(payload)
    }
    fn append(&mut self, data: &[u8]) -> R<()> {
        if self.bytes.len().checked_add(data.len()).is_none_or(|n| n > MAX_BYTES) {
            return Err("IR byte limit".into());
        }
        self.bytes.extend_from_slice(data);
        Ok(())
    }
    fn record(&mut self, kind: i64, data: &[u8]) -> R<()> {
        if self.batch.is_some() && data.len() <= 253 {
            if self.batch.as_ref().unwrap().len() + 3 + data.len() > 256 {
                self.flush()?;
            }
            let batch = self.batch.as_mut().unwrap();
            batch.push(kind as u8);
            batch.extend_from_slice(&(data.len() as u16).to_be_bytes());
            batch.extend_from_slice(data);
            return Ok(());
        }
        self.flush()?;
        let result = match &mut self.policy {
            RecordPolicy::Checked(policy) => {
                let result = policy.call_export("package_record", &[
                    Val::Int(kind), Val::Bytes(super::Bytes::new(data)?),
                ])?;
                let Val::Bytes(result) = result else { return Err("invalid Bina package record".into()); };
                result.as_slice().to_vec()
            }
            RecordPolicy::Native(policy) => policy(12, data, &[kind as u8])?
                .ok_or("missing native package record writer")?,
        };
        if result.as_slice().is_empty() && !(kind == 7 && data.is_empty()) {
            return Err("Bina package record rejected".into());
        }
        self.append(result.as_slice())
    }
    fn id(&mut self, id: NodeId) -> R<()> { self.record(1, &id.0.to_be_bytes()) }
    fn name(&mut self, name: &str) -> R<()> { self.record(2, name.as_bytes()) }
    fn sig(&mut self, params: impl Iterator<Item=Ty>, ret: Ty) -> R<()> {
        let data: Vec<_> = params.chain(std::iter::once(ret)).map(ty).collect();
        self.record(3, &data)
    }
    // Expose only the current expression's semantic record and immediate
    // edges. Bina schedules the next visit; the host never recurses over
    // those edges to determine the serialization order.
    fn record_node<'e>(&mut self, e: &'e Expr) -> R<Vec<&'e Expr>> {
        let mut e = e;
        while let Expr::Located(_, inner) = e { e = inner; }
        Ok(match e {
            Expr::Located(..) => unreachable!(),
            Expr::Lit(Val::Ref(_)) => return Err("reference literal forbidden".into()),
            Expr::Lit(Val::Int(n)) => { self.record(4,&n.to_be_bytes())?; vec![] }
            Expr::Lit(Val::Bool(v)) => { self.record(5,&[*v as u8])?; vec![] }
            Expr::Lit(Val::Bytes(v)) => {
                let len = u32::try_from(v.as_slice().len()).map_err(|_| "IR count overflow")?;
                self.record(6,&len.to_be_bytes())?;
                self.record(7,v.as_slice())?;
                vec![]
            }
            Expr::Ref(id,t) => {
                let mut data = id.0.to_be_bytes().to_vec();
                data.push(ty(*t));
                self.record(8,&data)?;
                vec![]
            }
            Expr::Call(id,t,args) => {
                let mut data = id.0.to_be_bytes().to_vec();
                data.push(ty(*t));
                data.push(u8::try_from(args.len()).map_err(|_| "IR argument limit")?);
                self.record(9,&data)?;
                args.iter().collect()
            }
            Expr::Let(id,a,b) => {
                self.record(10,&id.0.to_be_bytes())?;
                vec![a,b]
            }
            Expr::Bin(o,a,b) => {
                let rule = match o {
                    Op::Add => 5, Op::Sub => 6, Op::Mul => 7, Op::Eq => 8, Op::Ne => 9,
                    Op::Lt => 10, Op::Le => 11, Op::Gt => 12, Op::Ge => 13,
                    Op::And => 14, Op::Or => 15, Op::ByteAt => 16, Op::ByteConcat => 17,
                    Op::BytePush => 18,
                    Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr => return Err("strict Bina record writer does not support bitwise operations yet".into()),
                    Op::Assert => return Err("strict Bina record writer does not support assert yet".into()),
                    Op::Div | Op::Rem => return Err("strict Bina record writer does not support integer division/remainder yet".into()),
                };
                self.record(11,&[rule])?;
                vec![a,b]
            }
            Expr::If(c,a,b) => { self.record(12,&[])?; vec![c,a,b] }
            Expr::ByteLen(a) => { self.record(13,&[])?; vec![a] }
            Expr::ArrayFold(..) => return Err("strict Bina record writer does not support array fold".into()),
            Expr::While(id,init,c,step) => {
                self.record(14,&id.0.to_be_bytes())?;
                vec![init,c,step]
            }
            Expr::ByteSlice(a,b,c) => { self.record(15,&[])?; vec![a,b,c] }
        })
    }
    fn expr(&mut self, e: &Expr, depth: usize, budget: &mut usize) -> R<()> {
        let mut nodes = vec![Some((e,depth))];
        let mut pending = super::Bytes::new(&0u32.to_be_bytes())?;
        let mut remaining = 1usize;
        while remaining != 0 {
            let bytes = pending.as_slice();
            if bytes.len() != remaining * 4 { return Err("invalid Bina traversal state".into()); }
            let index = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
            let (node,depth) = nodes.get_mut(index).and_then(Option::take)
                .ok_or("invalid or repeated Bina traversal identity")?;
            if depth > 128 || *budget == 0 { return Err("IR expression budget".into()); }
            *budget -= 1;
            let children = self.record_node(node)?;
            if children.len() > 32 { return Err("IR argument limit".into()); }
            let mut edges = Vec::with_capacity(children.len()*4);
            remaining = remaining - 1 + children.len();
            if remaining > *budget { return Err("IR expression budget".into()); }
            for child in children {
                let index = u32::try_from(nodes.len()).map_err(|_| "IR expression budget")?;
                edges.extend_from_slice(&index.to_be_bytes());
                nodes.push(Some((child,depth+1)));
            }
            let next = match &mut self.policy {
                RecordPolicy::Checked(policy) => {
                    let next = policy.call_export("package_walk", &[
                        Val::Bytes(pending), Val::Bytes(super::Bytes::new(&edges)?),
                    ])?;
                    let Val::Bytes(next) = next else { return Err("invalid Bina traversal result".into()); };
                    next
                }
                // Keep traversal local to avoid one process per expression.
                // Native Bina owns the record bytes, not yet the walk.
                RecordPolicy::Native(_) => {
                    edges.extend_from_slice(&pending.as_slice()[4..]);
                    super::Bytes::new(&edges)?
                }
            };
            if next.as_slice().len() != remaining*4 { return Err("invalid Bina traversal state".into()); }
            pending = next;
        }
        if nodes.iter().any(Option::is_some) { return Err("incomplete Bina traversal".into()); }
        Ok(())
    }
}
fn write_with_bina(p: &Executable, policy: &super::Program) -> R<Vec<u8>> {
    if !policy.exports().iter().any(|f| f.name == "package_record") {
        return Err("Bina package writer unavailable".into());
    }
    if !policy.exports().iter().any(|f| f.name == "package_walk") {
        return Err("Bina package traversal unavailable".into());
    }
    let batch = policy.exports().iter().any(|f| f.name == "package_batch").then(Vec::new);
    write_records(p, BinaWriter { bytes: Vec::new(), policy: RecordPolicy::Checked(policy), batch })
}
fn write_with_native(p: &Executable, policy: &mut super::LinkPolicy<'_>) -> R<Vec<u8>> {
    write_records(p, BinaWriter {
        bytes: Vec::new(), policy: RecordPolicy::Native(policy), batch: Some(Vec::new()),
    })
}
/// Package a linked raw program using the same native record writer as the
/// checked path. Function headers and relocated expressions are already
/// canonical; record 7 lets Bina join them without interpreting them again.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(super) fn write_raw_native_link<'h>(
    function_count: usize,
    functions: impl Iterator<Item = (u64, &'h [u8])>,
    entry: &str,
    entry_id: u64,
    bodies: &[u8],
    policy: &mut super::LinkPolicy<'_>,
) -> R<Vec<u8>> {
    const RAW_CHUNK: usize = 8192;
    const ROW_MODE: &[u8] = &[0,0,0,0];
    let functions: Vec<_> = functions.collect();
    if functions.len()!=function_count {return Err("raw package function count mismatch".into());}
    let tail_len: usize = functions.iter().map(|(_, tail)| tail.len()).sum();
    let use_native_rows = (1..=254).contains(&function_count) && tail_len<=16_384
        && functions.iter().enumerate().all(|(i,(id,_))| *id==i as u64+1)
        && policy(20,&[],ROW_MODE)?.as_deref()==Some(&[5]);
    let rows = if use_native_rows {
        let mut frame=vec![function_count as u8];
        for (_,tail) in &functions {frame.extend_from_slice(tail);}
        let data=policy(20,&frame,ROW_MODE)?.ok_or("missing native linked function rows")?;
        if data.len()!=1+8*function_count+tail_len || data[0]!=5 {
            return Err("invalid native linked function rows".into());
        }
        Some(data)
    }else{None};
    let mut w = BinaWriter {
        bytes: Vec::new(),
        policy: RecordPolicy::Native(policy),
        batch: Some(Vec::new()),
    };
    let count = u32::try_from(function_count).map_err(|_| "IR count overflow")?;
    let counts = [count.to_be_bytes(), 0u32.to_be_bytes(), 1u32.to_be_bytes()].concat();
    w.record(0, &counts)?;
    if let Some(rows)=rows {
        // The native row writer already returned canonical bytes. Flush the
        // preceding counts, then consume those bytes without an identity RPC.
        w.flush()?;
        w.append(&rows[1..])?;
    }else{
        for (id,tail) in functions {
            w.id(NodeId(id))?;
            w.record(7,tail)?;
        }
    }
    w.name(entry)?;
    w.id(NodeId(entry_id))?;
    for chunk in bodies.chunks(RAW_CHUNK) {
        w.record(7, chunk)?;
    }
    // The existing paired image has a deterministic Int(0) top-level body.
    w.record(4, &0i64.to_be_bytes())?;
    w.flush()?;
    Ok(w.bytes)
}

#[cfg(all(test, target_arch = "aarch64", target_os = "macos"))]
#[test]
fn raw_native_packager_batches_semantic_records_and_bounds_raw_fragments() {
    fn encode(kind: u8, bytes: &[u8]) -> Vec<u8> {
        match kind {
            0 => {
                let mut out = COMPILED_MAGIC.to_vec();
                for n in bytes.chunks_exact(4) {
                    out.extend(n.iter().rev().copied());
                }
                out
            }
            1 => bytes.iter().rev().copied().collect(),
            2 => [vec![bytes.len() as u8], bytes.to_vec()].concat(),
            4 => [vec![0], bytes.iter().rev().copied().collect()].concat(),
            7 => bytes.to_vec(),
            _ => panic!("unexpected package record kind {kind}"),
        }
    }
    let mut calls = Vec::new();
    let mut policy = |op: u8, a: &[u8], b: &[u8]| {
        calls.push((op, a.len()));
        match op {
            11 => {
                assert!(a.len() <= 256);
                let mut data = a;
                let mut out = vec![1];
                while !data.is_empty() {
                    let len = u16::from_be_bytes([data[1], data[2]]) as usize;
                    out.extend(encode(data[0], &data[3..3 + len]));
                    data = &data[3 + len..];
                }
                Ok(Some(out))
            }
            12 => Ok(Some(encode(b[0], a))),
            _ => Err("unexpected package writer operation".into()),
        }
    };
    let bodies = vec![7; 8193];
    let tail = [1, 2];
    let output = write_raw_native_link(1, [(42, tail.as_slice())].into_iter(), "run", 42, &bodies, &mut policy).unwrap();
    let expected = [
        COMPILED_MAGIC.to_vec(), 1u32.to_le_bytes().to_vec(), 0u32.to_le_bytes().to_vec(),
        1u32.to_le_bytes().to_vec(), 42u64.to_le_bytes().to_vec(), tail.to_vec(),
        vec![3, b'r', b'u', b'n'], 42u64.to_le_bytes().to_vec(), bodies, vec![0; 9],
    ].concat();
    assert_eq!(output.len(), expected.len());
    assert!(output == expected);
    assert_eq!(calls.iter().filter(|(op,_)| *op == 12).copied().collect::<Vec<_>>(), [(12, 8192)]);
}
#[cfg(all(test, target_arch = "aarch64", target_os = "macos"))]
#[test]
fn raw_native_packager_consumes_directory_without_replaying_records() {
    let tail = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let functions = (1..=64).map(|id| (id, tail.as_slice()));
    let encode = |native_rows: bool| {
        let mut write = |op: u8, a: &[u8], _b: &[u8]| -> R<Option<Vec<u8>>> {
            if op == 20 {
                if !native_rows { return Ok(None); }
                let mut result = vec![5];
                if let Some((&n, signatures)) = a.split_first() {
                    assert_eq!(usize::from(n)*tail.len(), signatures.len());
                    for (i, sig) in signatures.chunks_exact(tail.len()).enumerate() {
                        result.extend_from_slice(&(i as u64+1).to_le_bytes());
                        result.extend_from_slice(sig);
                    }
                }
                return Ok(Some(result));
            }
            assert_eq!(op, 11, "canonical directory must not be echoed");
            let mut data=a;
            let mut out=vec![1];
            while !data.is_empty() {
                let kind=data[0];
                let len=u16::from_be_bytes([data[1],data[2]]) as usize;
                let bytes=&data[3..3+len];
                match kind {
                    0 => {
                        out.extend_from_slice(COMPILED_MAGIC);
                        for word in bytes.chunks_exact(4) {
                            out.extend(word.iter().rev());
                        }
                    }
                    1 => out.extend(bytes.iter().rev()),
                    2 => {out.push(len as u8);out.extend_from_slice(bytes);}
                    4 => {out.push(0);out.extend(bytes.iter().rev());}
                    7 => {
                        assert!(!native_rows, "native rows must not enter the record batch");
                        out.extend_from_slice(bytes);
                    }
                    _ => panic!("unexpected package record kind {kind}"),
                }
                data=&data[3+len..];
            }
            Ok(Some(out))
        };
        write_raw_native_link(64, functions.clone(), "run", 1, &[], &mut write).unwrap()
    };
    assert_eq!(encode(true),encode(false));
}

fn write_records(p: &Executable, mut w: BinaWriter<'_, '_>) -> R<Vec<u8>> {
    let mut header = Vec::new();
    for n in [p.functions.len(),p.imports.len(),p.exports.len()] {
        header.extend_from_slice(&u32::try_from(n).map_err(|_| "IR count overflow")?.to_be_bytes());
    }
    w.record(0,&header)?;
    for (id,f) in &p.functions {
        w.id(*id)?;
        w.sig(f.params.iter().map(|(_,t)| *t),f.body.ty())?;
        for (id,_) in &f.params { w.id(*id)?; }
    }
    for (id,i) in &p.imports {
        w.id(*id)?;
        w.name(&i.alias)?;
        w.name(&i.name)?;
        w.sig(i.parameters.iter().copied(),i.returns)?;
    }
    for (name,id) in &p.exports {
        w.name(name)?;
        w.id(*id)?;
    }
    let mut budget = MAX_EXPRS;
    for f in p.functions.values() { w.expr(&f.body,0,&mut budget)?; }
    w.expr(&p.main,0,&mut budget)?;
    w.flush()?;
    // Independent structural reader catches malformed trusted policy output.
    decode(&w.bytes)?;
    Ok(w.bytes)
}
// The alternate compiler owns identity allocation, lookup, and scope exit.
// Rust transports opaque 64-bit graph IDs and validates reply framing.
enum CanonicalIds<'a> {
    Reference { ids: BTreeMap<NodeId, NodeId>, next: u64 },
    Bina { policy: &'a super::Program, state: super::Bytes },
}
impl<'a> CanonicalIds<'a> {
    fn new(policy: Option<&'a super::Program>) -> R<Self> {
        Ok(match policy {
            Some(policy) => Self::Bina { policy, state: super::Bytes::new(&1u64.to_le_bytes())? },
            None => Self::Reference { ids: BTreeMap::new(), next: 1 },
        })
    }
    fn step(&mut self, kind: i64, old: NodeId) -> R<NodeId> {
        match self {
            Self::Reference { ids, next } => match kind {
                0 => {
                    let id = NodeId(*next);
                    *next = next.checked_add(1).ok_or("IR identity overflow")?;
                    if ids.insert(old,id).is_some() { return Err("duplicate IR identity".into()); }
                    Ok(id)
                }
                1 => ids.get(&old).copied().ok_or("missing canonical identity".into()),
                2 => ids.remove(&old).ok_or("missing canonical identity".into()),
                _ => Err("invalid canonical event".into()),
            },
            Self::Bina { policy, state } => {
                let result = policy.call_export("canonical_step", &[
                    Val::Int(kind),
                    Val::Bytes(super::Bytes::new(&old.0.to_le_bytes())?),
                    Val::Bytes(state.clone()),
                ])?;
                let Val::Bytes(reply) = result else { return Err("invalid Bina canonical reply".into()); };
                let reply = reply.as_slice();
                let expected = match kind {
                    0 => state.as_slice().len().checked_add(24),
                    1 => state.as_slice().len().checked_add(8),
                    2 => state.as_slice().len().checked_sub(8),
                    _ => None,
                }.ok_or("invalid Bina canonical event")?;
                if reply.len() != expected || reply.len() < 16 || (reply.len()-16)%16 != 0 {
                    return Err("invalid Bina canonical reply".into());
                }
                let id = u64::from_le_bytes(reply[..8].try_into().unwrap());
                if id == 0 { return Err("invalid Bina canonical identity".into()); }
                *state = super::Bytes::new(&reply[8..])?;
                Ok(NodeId(id))
            }
        }
    }
}
fn normalize(e: &mut Expr, globals: &mut CanonicalIds<'_>, locals: &mut CanonicalIds<'_>) -> R<()> {
    match e {
        Expr::Located(_, expr) => normalize(expr, globals, locals)?,
        Expr::Ref(id, _) => *id = locals.step(1,*id)?,
        Expr::Call(id, _, args) => {
            *id = globals.step(1,*id)?;
            for a in args { normalize(a, globals, locals)?; }
        }
        Expr::Let(id, a, b) => {
            normalize(a, globals, locals)?;
            let old = *id;
            *id = locals.step(0,old)?;
            normalize(b, globals, locals)?;
            locals.step(2,old)?;
        }
        Expr::ArrayFold(fold_ids,source,init,step) => {
            let [item,acc,len,get]=fold_ids.as_mut();
            *len=globals.step(1,*len)?; *get=globals.step(1,*get)?;
            normalize(source,globals,locals)?; normalize(init,globals,locals)?;
            let old_item=*item; let old_acc=*acc;
            *item=locals.step(0,old_item)?; *acc=locals.step(0,old_acc)?;
            normalize(step,globals,locals)?;
            locals.step(2,old_acc)?; locals.step(2,old_item)?;
        }
        Expr::While(id, init, condition, step) => {
            normalize(init, globals, locals)?;
            let old = *id;
            *id = locals.step(0,old)?;
            normalize(condition, globals, locals)?;
            normalize(step, globals, locals)?;
            locals.step(2,old)?;
        }
        Expr::Bin(_, a, b) => {
            normalize(a, globals, locals)?;
            normalize(b, globals, locals)?;
        }
        Expr::If(c, a, b) | Expr::ByteSlice(c, a, b) => {
            normalize(c, globals, locals)?;
            normalize(a, globals, locals)?;
            normalize(b, globals, locals)?;
        }
        Expr::ByteLen(a) => normalize(a, globals, locals)?,
        Expr::Lit(_) => {}
    }
    Ok(())
}
pub(super) fn encode(p: &Executable) -> R<Vec<u8>> {
    encode_with_ids(p,None)
}
pub(super) fn encode_with_ids(p: &Executable, policy: Option<&super::Program>) -> R<Vec<u8>> {
    encode_with_policies(p,policy,None)
}
pub(super) fn encode_with_policies(p: &Executable, policy: Option<&super::Program>, writer: Option<&super::Program>) -> R<Vec<u8>> {
    encode_inner(p, policy, writer, None, None)
}

pub(super) fn encode_with_link_ids(p: &Executable, policy: &mut super::LinkPolicy<'_>) -> R<Vec<u8>> {
    let count = p.functions.len() + p.imports.len();
    if count > 4096 {
        return Err("native canonical identity budget".into());
    }
    let keys: Vec<_> = p.functions.keys().chain(p.imports.keys()).copied().collect();
    let input: Vec<u8> = keys.iter().flat_map(|id| id.0.to_le_bytes()).collect();
    let bytes = policy(8, &input, &1u32.to_le_bytes())?
        .ok_or("missing native canonical identity allocation")?;
    if bytes.len() != count * 16 {
        return Err("invalid native canonical identity length".into());
    }
    let mut ids = BTreeMap::new();
    for (index, (key, record)) in keys.iter().zip(bytes.chunks_exact(16)).enumerate() {
        let old = u64::from_le_bytes(record[..8].try_into().unwrap());
        let new = u64::from_le_bytes(record[8..].try_into().unwrap());
        if old != key.0 || new != index as u64 + 1 || ids.insert(*key, NodeId(new)).is_some() {
            return Err("invalid native canonical identity allocation".into());
        }
    }
    let writer = match policy(11, &[], &[])? {
        None => None,
        Some(reply) if reply == [1] => Some(policy),
        Some(_) => return Err("invalid native package writer probe".into()),
    };
    encode_inner(p, None, None, Some(ids), writer)
}

fn encode_inner(p: &Executable, policy: Option<&super::Program>, writer: Option<&super::Program>, native_ids: Option<BTreeMap<NodeId, NodeId>>, native_writer: Option<&mut super::LinkPolicy<'_>>) -> R<Vec<u8>> {
    if p.functions.len() + p.imports.len() > MAX_FUNCTIONS {
        return Err("IR function limit".into());
    }
    if let Some(policy) = policy {
        if !policy.exports().iter().any(|f| f.name == "canonical_step") {
            return Err("Bina canonical identity policy unavailable".into());
        }
    }
    let mut p = p.clone();
    let function_count = p.functions.len();
    let import_count = p.imports.len();
    let mut globals = if let Some(ids) = native_ids {
        CanonicalIds::Reference { ids, next: (function_count + import_count) as u64 + 1 }
    } else {
        let mut ids = CanonicalIds::new(policy)?;
        for id in p.functions.keys().chain(p.imports.keys()) {
            ids.step(0,*id)?;
        }
        ids
    };
    normalize(&mut p.main, &mut globals, &mut CanonicalIds::new(policy)?)?;
    p.functions = std::mem::take(&mut p.functions)
        .into_iter()
        .map(|(id, mut f)| {
            let id = globals.step(1,id)?;
            let mut locals = CanonicalIds::new(policy)?;
            for (id, _) in &mut f.params { *id = locals.step(0,*id)?; }
            normalize(&mut f.body, &mut globals, &mut locals)?;
            Ok((id, f))
        })
        .collect::<R<_>>()?;
    p.imports = std::mem::take(&mut p.imports)
        .into_iter()
        .map(|(id, i)| Ok((globals.step(1,id)?, i)))
        .collect::<R<_>>()?;
    if p.functions.len() != function_count || p.imports.len() != import_count
        || p.functions.keys().any(|id| p.imports.contains_key(id)) {
        return Err("canonical function identity collision".into());
    }
    for id in p.exports.values_mut() { *id = globals.step(1,*id)?; }
    if let Some(writer) = writer { return write_with_bina(&p,writer); }
    if let Some(writer) = native_writer { return write_with_native(&p, writer); }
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
            3 => Ok(Ty::Ref),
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
                    14 => Op::Div,
                    15 => Op::Rem,
                    16 => Op::BitAnd,
                    17 => Op::BitOr,
                    18 => Op::BitXor,
                    19 => Op::Shl,
                    20 => Op::Shr,
                    21 => Op::Assert,


                    _ => return Err("invalid IR operator".into()),
                };
                let a = self.expr(env, sigs, depth + 1)?;
                let b = self.expr(env, sigs, depth + 1)?;
                let valid = match o {
                    Op::Eq | Op::Ne => a.ty() == b.ty(),
                    Op::And | Op::Or => a.ty() == Ty::Bool && b.ty() == Ty::Bool,
                    Op::ByteAt | Op::BytePush => a.ty() == Ty::Bytes && b.ty() == Ty::Int,
                    Op::ByteConcat => a.ty() == Ty::Bytes && b.ty() == Ty::Bytes,
                    Op::Assert => a.ty()==Ty::Bool && b.ty()==Ty::Bytes,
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
            11 => {
                let item=self.id()?; let acc=self.id()?; let len=self.id()?; let get=self.id()?;
                let source=self.expr(env,sigs,depth+1)?;
                let init=self.expr(env,sigs,depth+1)?;
                if source.ty()!=Ty::Ref || init.ty()==Ty::Ref || item==acc ||
                    env.contains_key(&item) || env.contains_key(&acc) {
                    return Err("invalid IR array fold state".into());
                }
                env.insert(item,Ty::Int); env.insert(acc,init.ty());
                let step=self.expr(env,sigs,depth+1)?;
                env.remove(&item); env.remove(&acc);
                if step.ty()!=init.ty() { return Err("invalid IR array fold step type".into()); }
                Expr::ArrayFold(Box::new([item,acc,len,get]),Box::new(source),Box::new(init),Box::new(step))
            }
            _ => return Err("unknown IR opcode".into()),
        };
        Ok(e)
    }
}
pub(super) fn decode(bytes: &[u8]) -> R<Executable> {
    decode_impl(bytes, None, None)
}

pub(super) fn decode_with_body_ranges(
    bytes: &[u8],
) -> R<(Executable, Vec<std::ops::Range<usize>>)> {
    let mut ranges = Vec::new();
    let program = decode_impl(bytes, Some(&mut ranges), None)?;
    Ok((program, ranges))
}

pub(super) fn decode_with_body_start(bytes: &[u8]) -> R<(Executable, usize)> {
    let mut start = 0;
    let program = decode_impl(bytes, None, Some(&mut start))?;
    Ok((program, start))
}

fn decode_impl(
    bytes: &[u8], mut ranges: Option<&mut Vec<std::ops::Range<usize>>>, start: Option<&mut usize>,
) -> R<Executable> {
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
    if let Some(start) = start { *start = r.pos; }
    let mut functions = BTreeMap::new();
    for (id, ps) in params {
        let mut env = ps.iter().copied().collect();
        let start = r.pos;
        let body = r.expr(&mut env, &sigs, 0)?;
        if let Some(ranges) = ranges.as_deref_mut() { ranges.push(start..r.pos); }
        if body.ty() != sigs[&id].1 {
            return Err("invalid IR return type".into());
        }
        functions.insert(id, Function { params: ps, body });
    }
    let start = r.pos;
    let main = r.expr(&mut BTreeMap::new(), &sigs, 0)?;
    if let Some(ranges) = ranges { ranges.push(start..r.pos); }
    if r.pos != bytes.len() {
        return Err("trailing compiled IR bytes".into());
    }
    main.check_fold_imports(&imports)?;
    for f in functions.values() { f.body.check_fold_imports(&imports)?; }
    Ok(Executable {
        main,
        functions,
        exports,
        imports,
    })
}

/// Serialize one checked expression for native linker operations.
pub(super) fn expression_bytes(expr: &Expr) -> R<Vec<u8>> {
    let mut writer = Writer(Vec::new());
    let mut budget = MAX_EXPRS;
    writer.expr(expr, 0, &mut budget)?;
    Ok(writer.0)
}

/// Relocate the encoded expression using the native linker policy, then
/// decode against the target signatures and original lexical environment.
pub(super) fn relocate_expression(
    expr: &Expr,
    params: &[(NodeId,Ty)],
    mapping: &BTreeMap<NodeId,NodeId>,
    sigs: &BTreeMap<NodeId,Sig>,
    relocate: &mut dyn FnMut(&[u8], &[u8]) -> R<Vec<u8>>,
) -> R<Expr> {
    let mut writer=Writer(Vec::new());
    let mut budget=MAX_EXPRS;
    writer.expr(expr,0,&mut budget)?;
    let mut map=Vec::new();
    for (old,new) in mapping {
        map.extend_from_slice(&old.0.to_le_bytes());
        map.extend_from_slice(&new.0.to_le_bytes());
    }
    let bytes=relocate(&writer.0,&map)?;
    if bytes.len()!=writer.0.len() {return Err("invalid relocated expression length".into());}
    let mut reader=Reader{bytes:&bytes,pos:0,budget:MAX_EXPRS};
    let result=reader.expr(&mut params.iter().copied().collect(),sigs,0)?;
    if reader.pos!=bytes.len() || result.ty()!=expr.ty() {return Err("invalid relocated expression".into());}
    Ok(result)
}

#[cfg(test)]
mod native_identity_tests {
    use super::*;

    #[test]
    fn checked_assertion_rejects_non_bool_or_non_bytes_operands() -> R<()> {
        for (a,b) in [
            (Val::Int(1),Val::Bytes(Bytes::new(b"message")?)),
            (Val::Bool(true),Val::Int(1)),
        ] {
            let expr=Expr::Bin(Op::Assert,Box::new(Expr::Lit(a)),Box::new(Expr::Lit(b)));
            let bytes=expression_bytes(&expr)?;
            let mut reader=Reader{bytes:&bytes,pos:0,budget:MAX_EXPRS};
            assert!(reader.expr(&mut BTreeMap::new(),&BTreeMap::new(),0).err().unwrap().contains("invalid IR operand types"));
        }
        Ok(())
    }
    #[test]
    fn checked_array_fold_rejects_forged_import_and_unproven_source() -> R<()> {
        let src="fn main()->Int{let v=vec.new();let a=array.new(3,4);for x in a with sum:Int=0{next:sum+x}}";
        let mut p=super::super::check_source(src)?;
        let good=encode(&p.0)?;
        assert!(decode(&good).is_ok());
        let import=p.0.imports.values_mut().find(|i|i.alias=="array" && i.name=="len").unwrap();
        import.alias="vec".into(); // Same signature, wrong capability.
        let forged=encode(&p.0)?;
        assert!(decode(&forged).err().unwrap().contains("exact standard array or Vec imports"));
        let mut p=super::super::check_source(src)?;
        for import in p.0.imports.values_mut().filter(|i|i.alias=="array" && matches!(i.name.as_str(),"len"|"get")){
            import.alias="vec".into(); // Valid pair, wrong source kind.
        }
        let forged=encode(&p.0)?;
        assert!(decode(&forged).err().unwrap().contains("mismatched kind"));
        let mut p=super::super::check_source(src)?;
        fn bare(e:&mut Expr)->&mut Expr {
            match e {Expr::Located(_,inner)=>bare(inner),_=>e}
        }
        let Expr::Let(vec_id,_,rest)=bare(&mut p.0.main) else {panic!("outer let")};
        let Expr::Let(_,_,rest)=bare(rest) else {panic!("inner let")};
        let Expr::ArrayFold(_,source,_,_)=bare(rest) else {panic!("fold")};
        *source=Box::new(Expr::Ref(*vec_id,Ty::Ref));
        let forged=encode(&p.0)?;
        assert!(decode(&forged).err().unwrap().contains("local fixed Array"));
        Ok(())
    }

    #[test]
    fn native_export_canonicalizes_sparse_function_ids() -> R<()> {
        let program = super::super::check_source(
            "fn unused()->Int{99} fn add(x:Int)->Int{x+2} pub fn answer()->Int{add(40)} fn main()->Int{0}",
        )?;
        let program = super::super::load_compiled_package(&super::super::compile_package(&program)?)?;
        let expected = super::super::native_export_unit(program.clone(), "answer")?;
        let source = include_str!("../../../../examples/bootstrap/native_emitter_dispatch.bina");
        let le = source.split("fn le32(").nth(1).unwrap().split("fn be16(").next().unwrap();
        let alloc = source.split("fn le_id(").nth(1).unwrap().split("fn mark(").next().unwrap();
        let source = format!("fn le32({le}fn le_id({alloc} fn main()->Int{{0}}")
            .replace("fn allocate(", "pub fn allocate(");
        let allocator = super::super::check_source(&source)?;
        let mut calls = 0;
        let mut policy = |op, input: &[u8], arg: &[u8]| -> R<Option<Vec<u8>>> {
            match op {
                9 => {
                    let count = u16::from_be_bytes(arg[..2].try_into().unwrap()) as usize;
                    let root = u16::from_be_bytes(arg[2..].try_into().unwrap()) as usize;
                    let mut flags = vec![0; count];
                    flags[root-1] = 1;
                    loop {
                        let before = flags.clone();
                        for edge in input.chunks_exact(4) {
                            let from = u16::from_be_bytes(edge[..2].try_into().unwrap()) as usize;
                            let to = u16::from_be_bytes(edge[2..].try_into().unwrap()) as usize;
                            if flags[from-1] == 1 { flags[to-1] = 1; }
                        }
                        if before == flags { break; }
                    }
                    Ok(Some(flags))
                }
                8 => {
                    calls += 1;
                    assert_eq!(input.len(), 16);
                    let Val::Bytes(bytes) = allocator.call_export("allocate", &[Val::Bytes(Bytes::new(input)?), Val::Bytes(Bytes::new(arg)?)])? else {
                        return Err("allocator returned non-bytes".into());
                    };
                    Ok(Some(bytes.as_slice().to_vec()))
                }
                11 | 20 => Ok(None),
                _ => Err("unexpected operation".into()),
            }
        };
        let actual = super::super::native_export_unit_with_policy(program, "answer", Some(&mut policy))?;
        assert_eq!(calls, 1);
        assert_eq!(expected, actual);
        assert_eq!(super::super::load_compiled_package(&actual)?.call_export("answer", &[])?, Val::Int(42));
        Ok(())
    }

    #[test]
    fn native_record_writer_is_used_and_fails_closed() -> R<()> {
        let small = super::super::check_source("pub fn answer()->Bytes{bytes(0xab)} fn main()->Int{0}")?;
        let mut expected = super::super::compile_package(&small)?;
        // Construct a large literal via the validated binary format; the
        // surface lexer bounds a single hex token.
        let literal = [7,1,0,0,0,0xab];
        let pos = expected.windows(literal.len()).position(|w| w == literal)
            .ok_or("missing fixture literal")?;
        let replacement = [&[7][..], &1024u32.to_le_bytes(), &vec![0xab;1024]].concat();
        expected.splice(pos..pos+literal.len(), replacement);
        let program = super::super::load_compiled_package(&expected)?;
        assert_eq!(super::super::compile_package(&program)?, expected);
        let writer = super::super::check_source(include_str!("../../../../examples/bootstrap/package_writer.bina"))?;
        let mut batch_calls = 0;
        let mut record_calls = 0;
        let mut invoke = |op, a: &[u8], b: &[u8]| -> R<Option<Vec<u8>>> {
            let (name,args) = match op {
                8 => return Ok(Some(a.chunks_exact(8).enumerate().flat_map(|(i,id)| {
                    [id, &(i as u64+1).to_le_bytes()].concat()
                }).collect())),
                11 => {
                    if !a.is_empty() { batch_calls += 1; }
                    ("package_batch",vec![Val::Bytes(Bytes::new(a)?)])
                }
                12 => {
                    record_calls += 1;
                    ("package_record",vec![Val::Int(i64::from(b[0])),Val::Bytes(Bytes::new(a)?)])
                }
                _ => return Err("unexpected operation".into()),
            };
            let Val::Bytes(result) = writer.call_export(name,&args)? else {
                return Err("expected writer bytes".into());
            };
            Ok(Some(result.as_slice().to_vec()))
        };
        assert_eq!(encode_with_link_ids(&program.0,&mut invoke)?,expected);
        assert!(batch_calls >= 2);
        assert_eq!(record_calls,1);

        let mut bad = |op, a: &[u8], _: &[u8]| -> R<Option<Vec<u8>>> {
            match op {
                8 => Ok(Some(a.chunks_exact(8).enumerate().flat_map(|(i,id)| {
                    [id, &(i as u64+1).to_le_bytes()].concat()
                }).collect())),
                11 if a.is_empty() => Ok(Some(vec![1])),
                11 => Ok(Some(vec![1])), // success marker with missing records
                _ => Ok(None),
            }
        };
        assert!(encode_with_link_ids(&program.0,&mut bad).is_err());
        Ok(())
    }

    #[test]
    fn native_canonicalization_rejects_invalid_mapping() -> R<()> {
        let p = super::super::check_source("pub fn answer()->Int{42} fn main()->Int{0}")?;
        let mut missing = |_:u8,_:&[u8],_:&[u8]| Ok(None);
        assert!(encode_with_link_ids(&p.0, &mut missing).is_err());
        let mut short = |_:u8,_:&[u8],_:&[u8]| Ok(Some(vec![0; 1]));
        assert!(encode_with_link_ids(&p.0, &mut short).is_err());
        let mut wrong = |_:u8,input:&[u8],_:&[u8]| {
            Ok(Some(input.chunks_exact(8).flat_map(|id| [id, &99u64.to_le_bytes()].concat()).collect()))
        };
        assert!(encode_with_link_ids(&p.0, &mut wrong).is_err());
        Ok(())
    }
}
