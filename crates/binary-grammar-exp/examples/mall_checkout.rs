//! Local, single-product checkout experiment. Bina owns all business choices.
//! The host adapts integers to a small, inspectable graph and commits one batch.
//! Use a private test directory. No real customer, shipment or payment service.
use binary_core::{Graph, NodeId};
use binary_grammar_exp::{
    compiler::{self, Bytes, HostImports, Import, Program, Ty, Val},
    host_io::StreamEffects,
    persist,
    graph_io::GraphTransaction,
};
use binary_storage::{ChangeSetBuilder, Store};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;
const RULES: &str = include_str!("../../../examples/order-system/order.bina");

// The basis is a chain of 63 self-linked nodes in bit order. Every record is
// a chain of cells. A cell links to each set bit and optionally its successor.
// No labels, node numbers, serialized objects or extra database are needed.
#[derive(Clone, Copy)]
struct Cell {
    id: NodeId,
    value: i64,
}
struct Records {
    bits: Vec<NodeId>,
    rows: BTreeMap<i64, Vec<Cell>>,
}

fn set_cell(b: &mut ChangeSetBuilder, bits: &[NodeId], cell: Cell, value: i64) -> ResultOf<()> {
    if value < 0 {
        return Err("negative unsigned cell".into());
    }
    for (index, &bit) in bits.iter().enumerate() {
        let mask = 1_i64 << index;
        if (cell.value ^ value) & mask != 0 {
            if value & mask != 0 {
                b.connect(cell.id, bit);
            } else {
                b.disconnect(cell.id, bit);
            }
        }
    }
    Ok(())
}
fn append(b: &mut ChangeSetBuilder, bits: &[NodeId], values: &[i64]) -> ResultOf<()> {
    let mut last = None;
    for &value in values {
        let id = b.create_node();
        if let Some(n) = last {
            b.connect(n, id);
        }
        set_cell(b, bits, Cell { id, value: 0 }, value)?;
        last = Some(id);
    }
    Ok(())
}
fn stage_cell(tx: &mut GraphTransaction<'_>, p: &Program, bits: &[NodeId], cell: NodeId, value: i64) -> ResultOf<()> {
    let pairs: Vec<_> = bits.iter().map(|&bit| (cell,bit)).collect();
    let before = tx.read_links(&pairs)?;
    let plan = bytes(p.call_export("cell_plan", &[Val::Bytes(Bytes::new(&before)?),Val::Int(value)])?)?;
    let data = plan.as_slice();
    if data.first() != Some(&1) { return Err("invalid cell plan".into()); }
    let after = tx.apply_links(&pairs,&data[1..])?;
    let actual = after.iter().enumerate().fold(0_i64, |n,(i,&bit)| n | (i64::from(bit) << i));
    if actual != value { return Err("cell plan does not produce requested value".into()); }
    Ok(())
}

fn initialize(store: &mut Store, initial: i64) -> ResultOf<()> {
    let mut b = store.builder();
    let bits: Vec<_> = (0..63).map(|_| b.create_node()).collect();
    for &id in &bits {
        b.connect(id, id);
    }
    for w in bits.windows(2) {
        b.connect(w[0], w[1]);
    }
    append(&mut b, &bits, &[0, initial])?;
    store.commit(&b.build())?;
    Ok(())
}
impl Records {
    fn read(g: &Graph) -> ResultOf<Self> {
        let marked = |n: NodeId| g.exists(n, n);
        let starts: Vec<_> = g
            .nodes()
            .filter(|&n| marked(n) && !g.incoming(n).iter().any(|&v| v != n && marked(v)))
            .collect();
        let [head] = starts.as_slice() else {
            return Err("missing or ambiguous basis".into());
        };
        let mut bits = Vec::new();
        let mut index = BTreeMap::new();
        let mut n = *head;
        loop {
            if bits.len() >= 63 || !marked(n) || index.insert(n, bits.len()).is_some() {
                return Err("bad basis".into());
            }
            bits.push(n);
            let next: Vec<_> = g.outgoing(n).into_iter().filter(|&v| v != n).collect();
            match next.as_slice() {
                [] => break,
                [child] => n = *child,
                _ => return Err("forked basis".into()),
            }
        }
        if bits.len() != 63 {
            return Err("incomplete basis".into());
        }
        let mut rows = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for root in g.nodes().filter(|&id| g.in_degree(id) == 0) {
            let mut id = root;
            let mut cells = vec![];
            loop {
                if !seen.insert(id) || marked(id) {
                    return Err("shared or cyclic row".into());
                }
                let mut value = 0;
                let mut next = None;
                for v in g.outgoing(id) {
                    if let Some(&bit) = index.get(&v) {
                        value |= 1_i64 << bit;
                    } else if next.replace(v).is_some() {
                        return Err("forked row".into());
                    }
                }
                cells.push(Cell { id, value });
                match next {
                    Some(child) => id = child,
                    None => break,
                }
            }
            if rows.insert(cells[0].value, cells).is_some() {
                return Err("duplicate key".into());
            }
        }
        if seen.len() + bits.len() != g.node_count() {
            return Err("unreachable cells".into());
        }
        Ok(Self { bits, rows })
    }
    fn put_scoped(&self, tx: &mut GraphTransaction<'_>, p: &Program, key: i64, values: &[i64]) -> ResultOf<()> {
        if let Some(row) = self.rows.get(&key) {
            if row.len() != values.len()+1 { return Err("incompatible record".into()); }
            for (&cell,&value) in row[1..].iter().zip(values) {
                stage_cell(tx,p,&self.bits,cell.id,value)?;
            }
        } else {
            let mut last = None;
            for value in std::iter::once(key).chain(values.iter().copied()) {
                let id = tx.create_node()?;
                if let Some(previous) = last {
                    tx.apply_links(&[(previous,id)],&[1,0])?;
                }
                stage_cell(tx,p,&self.bits,id,value)?;
                last = Some(id);
            }
        }
        Ok(())
    }
    #[cfg(test)]
    fn put(&self, b: &mut ChangeSetBuilder, key: i64, values: &[i64]) -> ResultOf<()> {
        if let Some(row) = self.rows.get(&key) {
            if row.len() != values.len() + 1 {
                return Err("incompatible record".into());
            }
            for (&cell, &v) in row[1..].iter().zip(values) {
                set_cell(b, &self.bits, cell, v)?;
            }
        } else {
            let all: Vec<_> = std::iter::once(key).chain(values.iter().copied()).collect();
            append(b, &self.bits, &all)?;
        }
        Ok(())
    }
}

fn number(p: &Program, name: &str, values: &[i64]) -> ResultOf<i64> {
    let args: Vec<_> = values.iter().copied().map(Val::Int).collect();
    match p.call_export(name, &args)? {
        Val::Int(n) => Ok(n),
        _ => Err("expected integer".into()),
    }
}

// Only the two frontend programs are seeded with the Rust parser. Orders
// and HTTP must pass the Bina grammar without a reference production.
fn strict_graph(source: &str) -> ResultOf<String> {
    use std::sync::OnceLock;
    static FRONTEND: OnceLock<Result<(Program, Program), String>> = OnceLock::new();
    let (lexer, parser) = FRONTEND
        .get_or_init(|| {
            let defs = |src: &'static str| src.rsplit_once("\nfn main(").expect("lexer entry").0;
            let scanner = format!(
                "{}\n{}\n{}",
                defs(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
                defs(include_str!("../../../examples/bootstrap/utf8.bina")),
                include_str!("../../../examples/bootstrap/lexer_tokens.bina")
            );
            Ok((
                compiler::check_source(&scanner)?,
                compiler::check_source(include_str!(
                    "../../../examples/bootstrap/parser_stream.bina"
                ))?,
            ))
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let (wml, _) = compiler::source_to_graph_with_bina_audit(source, lexer, parser, true)?;
    Ok(wml)
}

// Source seeds the rule graph once. Retain the graph next to the mutable
// business store, never inside an inventory/order transaction.
fn validate_rules(p: Program) -> ResultOf<Program> {
    use compiler::Ty;
    let exports = p.exports();
    for (name, parameters, returns) in [
        ("transition", vec![Ty::Int; 7], Ty::Bytes),
        ("cell_plan", vec![Ty::Bytes,Ty::Int], Ty::Bytes),
        ("opening_stock", vec![], Ty::Int),
        ("unit_price", vec![], Ty::Int),
    ] {
        if !exports.iter().any(|f| f.name == name && f.parameters == parameters && f.returns == returns) {
            return Err(format!("incompatible order rules: missing or wrong signature for {name}; rebuild the program artifact, preserve orders").into());
        }
    }
    Ok(p)
}
fn rules(dir: &Path) -> ResultOf<Program> {
    validate_rules(load_program(&dir.join("rules.bnet"), RULES)?)
}
fn load_program(path: &Path, source: &str) -> ResultOf<Program> {
    if !path.try_exists()? {
        let world = compiler::parse_graph(&strict_graph(source)?)?;
        compiler::check_world(&world)?;
        let mut s = Store::in_memory();
        persist::install(&mut s, &world)?;
        s.save_final_state_if_unchanged(path, None)?;
    }
    let s = Store::open_final_state(path)?;
    Ok(compiler::check_world(&persist::load(&s)?)?)
}

// The compiled deployment is explicit and has no seed compiler fallback.
fn load_checked_program(path: &Path) -> ResultOf<Program> {
    use std::io::Read;
    const LIMIT: u64 = 64 * 1024;
    if !std::fs::metadata(path)?.is_file() {
        return Err("expected regular checked package".into());
    }
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("expected regular checked package".into());
    }
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err("mall checked package exceeds byte budget".into());
    }
    Ok(compiler::load_compiled_package(&data)?)
}
fn load_checked_artifact(path: &Path) -> ResultOf<Program> {
    let program = load_checked_program(path)?;
    program.require_linked()?;
    Ok(program)
}
fn runtime_rules(dir: &Path, artifacts: Option<&Path>) -> ResultOf<Program> {
    match artifacts {
        Some(root) => validate_rules(load_checked_artifact(&root.join("order.bpk"))?),
        None => rules(dir),
    }
}
fn validate_wire(p: Program) -> ResultOf<Program> {
    use compiler::Ty;
    let exports = p.exports();
    for (name, parameters, returns) in [
        ("receive_step", vec![Ty::Bytes, Ty::Int], Ty::Int),
        ("command", vec![Ty::Bytes, Ty::Int], Ty::Int),
        ("homepage", vec![Ty::Bytes], Ty::Bytes),
        ("failure", vec![Ty::Int], Ty::Bytes),
        ("receipt", vec![Ty::Bytes, Ty::Int, Ty::Int, Ty::Int, Ty::Int, Ty::Int, Ty::Int], Ty::Bytes),
    ] {
        if !exports.iter().any(|f| f.name == name && f.parameters == parameters && f.returns == returns) {
            return Err(format!("incompatible HTTP protocol: missing or wrong signature for {name}; rebuild HTTP artifact, preserve orders").into());
        }
    }
    Ok(p)
}
fn runtime_wire(dir: &Path, artifacts: Option<&Path>) -> ResultOf<Program> {
    validate_wire(match artifacts {
        Some(root) => load_checked_artifact(&root.join("http.bpk"))?,
        None => load_program(&dir.join("http.bnet"), WIRE)?,
    })
}

struct Reply {
    code: i64,
    stock: i64,
    state: i64,
    quantity: i64,
    total: i64,
    revision: u64,
}
// Transient ABI only: a commit flag, result code, and four unsigned
// 63-bit cells in big-endian order. The graph remains authoritative.
fn transition(p: &Program, id: i64, event: i64, input: i64, old: [i64; 4]) -> ResultOf<(bool, i64, [i64; 4])> {
    let [stock, state, quantity, total] = old;
    let args = [event, id, input, stock, state, quantity, total].map(Val::Int);
    let result = bytes(p.call_export("transition", &args)?)?;
    let row = result.as_slice();
    if row.len() != 34 || row[0] > 1 {
        return Err("invalid transaction result framing".into());
    }
    let mut fields = [0; 4];
    for (field, chunk) in fields.iter_mut().zip(row[2..].chunks_exact(8)) {
        *field = i64::from_be_bytes(chunk.try_into()?);
        if *field < 0 {
            return Err("negative transaction cell".into());
        }
    }
    let commit = row[0] == 1;
    let code = i64::from(row[1]);
    if (commit && code != 0) || (!commit && fields != old) {
        return Err("inconsistent transaction result".into());
    }
    Ok((commit, code, fields))
}

fn perform(s: &mut Store, p: &Program, id: i64, event: i64, input: i64) -> ResultOf<Reply> {
    if s.graph().node_count() == 0 {
        initialize(s, number(p, "opening_stock", &[])?)?;
    }
    if s.stats().symbols != 0 {
        return Err("unexpected labelled data".into());
    }
    let view = Records::read(s.graph())?;
    let stock = match view.rows.get(&0).map(Vec::as_slice) {
        Some([_, value]) => value.value,
        _ => return Err("invalid shared state".into()),
    };
    let (state, qty, total) = match view.rows.get(&id).map(Vec::as_slice) {
        None => (0, 0, 0),
        Some([_, a, b, c]) => (a.value, b.value, c.value),
        _ => return Err("invalid item record".into()),
    };
    let (commit, code, fields) = transition(p, id, event, input, [stock, state, qty, total])?;
    if commit {
        let revision = s.commits();
        let mut tx = GraphTransaction::begin(s,revision,4,512)?;
        view.put_scoped(&mut tx,p,0,&fields[..1])?;
        view.put_scoped(&mut tx,p,id,&fields[1..])?;
        tx.commit()?;
    }
    let [stock, state, quantity, total] = fields;
    Ok(Reply {
        code,
        stock,
        state,
        quantity,
        total,
        revision: s.commits(),
    })
}

const WIRE: &str = include_str!("../../../examples/mall/http.bina");
const HOME: &[u8] = include_bytes!("../../../examples/mall/index.html");

fn bytes(v: Val) -> ResultOf<Bytes> {
    match v {
        Val::Bytes(b) => Ok(b),
        _ => Err("expected bytes".into()),
    }
}
fn receive(wire: &Program, raw: &[u8]) -> ResultOf<(Val, i64)> {
    let data = Val::Bytes(Bytes::new(raw)?);
    let Val::Int(kind) = wire.call_export("receive", std::slice::from_ref(&data))? else {
        return Err("expected frame status".into());
    };
    Ok((data, kind))
}
fn receive_step(wire: &Program, raw: &[u8], reads: i64) -> ResultOf<(Val, i64)> {
    let data = Val::Bytes(Bytes::new(raw)?);
    let Val::Int(kind) = wire.call_export("receive_step", &[data.clone(), Val::Int(reads)])? else {
        return Err("expected frame status".into());
    };
    Ok((data, kind))
}
fn dispatch(
    wire: &Program,
    p: &Program,
    store: &mut Store,
    raw: Val,
    kind: i64,
) -> ResultOf<Bytes> {
    match kind {
        1 => bytes(wire.call_export("homepage", &[Val::Bytes(Bytes::new(HOME)?)])?),
        2 => {
            let part = |i| -> ResultOf<i64> {
                match wire.call_export("command", &[raw.clone(), Val::Int(i)])? {
                    Val::Int(n) => Ok(n),
                    _ => Err("expected command argument".into()),
                }
            };
            let r = perform(store, p, part(1)?, part(0)?, part(2)?)?;
            let unit = number(p, "unit_price", &[])?;
            bytes(wire.call_export(
                "receipt",
                &[
                    raw,
                    Val::Int(r.code),
                    Val::Int(r.stock),
                    Val::Int(r.state),
                    Val::Int(r.quantity),
                    Val::Int(unit),
                    Val::Int(r.total),
                ],
            )?)
        }
        _ => bytes(wire.call_export("failure", &[Val::Int(kind)])?),
    }
}
fn mall_import(import: &Import) -> bool {
    if import.alias != "mall" { return false; }
    match import.name.as_str() {
        "frame" => import.parameters == [Ty::Bytes,Ty::Int] && import.returns == Ty::Int,
        "home" => import.parameters.is_empty() && import.returns == Ty::Bytes,
        "checkout" => import.parameters == [Ty::Bytes] && import.returns == Ty::Bytes,
        "failure" => import.parameters == [Ty::Int] && import.returns == Ty::Bytes,
        _ => false,
    }
}

struct SessionEffects<'a,'b> {
    streams: StreamEffects<'a>,
    wire: &'b Program,
    rules: &'b Program,
    store: &'b mut Store,
    response_ready: bool,
    backend_failed: bool,
}
impl HostImports for SessionEffects<'_,'_> {
    fn supports(&self, import: &Import) -> bool {
        mall_import(import) || self.streams.supports(import)
    }
    fn invoke(&mut self, import: &Import, args: &[Val]) -> Result<Val,String> {
        if !self.supports(import) { return Err("ungranted mall capability".into()); }
        if import.alias == "io" {
            if import.name == "write" && !self.response_ready { return Err("response not ready".into()); }
            return self.streams.invoke(import,args);
        }
        if self.response_ready { return Err("response already prepared".into()); }
        let result: ResultOf<Val> = (|| {
            match (import.name.as_str(),args) {
                ("frame",[Val::Bytes(data),Val::Int(reads)]) => {
                    Ok(Val::Int(receive_step(self.wire,data.as_slice(),*reads)?.1))
                }
                ("home",[]) => Ok(Val::Bytes(dispatch(self.wire,self.rules,self.store,Val::Int(0),1)?)),
                ("failure",[Val::Int(kind)]) if *kind == -1 || *kind == -2 => {
                    Ok(Val::Bytes(dispatch(self.wire,self.rules,self.store,Val::Int(0),*kind)?))
                }
                ("checkout",[Val::Bytes(data)]) => {
                    let (raw,kind) = receive(self.wire,data.as_slice())?;
                    if kind != 2 { return Err("checkout requires a complete validated request".into()); }
                    Ok(Val::Bytes(dispatch(self.wire,self.rules,self.store,raw,2)?))
                }
                _ => Err("invalid mall capability arguments".into()),
            }
        })();
        match result {
            Ok(value) => {
                if import.name != "frame" { self.response_ready = true; }
                Ok(value)
            }
            Err(e) => {
                self.backend_failed = true;
                Err(e.to_string())
            }
        }
    }
}

fn validate_session(p: Program) -> ResultOf<Program> {
    let mut input=std::io::empty();
    let mut output=std::io::sink();
    let streams=StreamEffects::new(Some(&mut input),Some(&mut output),0,0);
    if p.ty() != Ty::Int || p.imports().iter().any(|i| !mall_import(i) && !streams.supports(i)) {
        return Err("incompatible mall session artifact".into());
    }
    Ok(p)
}

struct DeadlineReader {
    stream: std::net::TcpStream,
    deadline: std::time::Instant,
}
impl std::io::Read for DeadlineReader {
    fn read(&mut self, data: &mut [u8]) -> std::io::Result<usize> {
        let wait=self.deadline.saturating_duration_since(std::time::Instant::now());
        if wait.is_zero() {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut,"request deadline"));
        }
        self.stream.set_read_timeout(Some(wait))?;
        self.stream.read(data)
    }
}

fn run_session(session: &Program, wire: &Program, rules: &Program, store: &mut Store,
    reader: &mut dyn std::io::Read, writer: &mut dyn std::io::Write) -> (Result<Val,String>,bool) {
    let mut effects=SessionEffects {
        streams: StreamEffects::new(Some(reader),Some(writer),64*1024,128),
        wire,rules,store,response_ready:false,backend_failed:false,
    };
    let result=session.run_with_host(&mut effects);
    (result,effects.backend_failed)
}

fn serve(dir: &Path, port: u16, artifacts: Option<&Path>) -> ResultOf<()> {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    let session = artifacts.map(|root| load_checked_program(&root.join("session.bpk")).and_then(validate_session)).transpose()?;
    let (mut store, p, wire) = if artifacts.is_some() {
        let p = runtime_rules(dir, artifacts)?;
        let wire = runtime_wire(dir, artifacts)?;
        (Store::open(dir.join("orders"))?, p, wire)
    } else {
        let store = Store::open(dir.join("orders"))?;
        (store, rules(dir)?, runtime_wire(dir, None)?)
    };
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    println!("http://{}/", listener.local_addr()?);
    std::io::stdout().flush()?;
    for stream in listener.incoming() {
        let mut stream = stream?;
        let deadline = Instant::now() + Duration::from_secs(3);
        if let Some(session) = &session {
            let mut reader=DeadlineReader { stream: stream.try_clone()?, deadline };
            stream.set_write_timeout(Some(Duration::from_secs(2)))?;
            let (result,backend_failed)=run_session(session,&wire,&p,&mut store,&mut reader,&mut stream);
            if let Err(error)=result {
                if backend_failed { return Err(error.into()); }
                // A disconnected client cannot undo a committed checkout.
                eprintln!("mall session ended: {error}");
            }
            continue;
        }
        let mut buf = [0u8; 2048];
        let mut used = 0;
        let mut reads = 0;
        loop {
            let Some(wait) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if wait.is_zero() {
                break;
            }
            stream.set_read_timeout(Some(wait))?;
            match stream.read(&mut buf[used..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => used += n,
            }
            reads += 1;
            let (raw, kind) = match receive_step(&wire, &buf[..used], reads) {
                Ok((_, 0)) => continue,
                Ok(pair) => pair,
                Err(_) => (Val::Int(0), -1),
            };
            let reply = dispatch(&wire, &p, &mut store, raw, kind)?;
            stream.set_write_timeout(Some(Duration::from_secs(2)))?;
            // An interrupted reply never repeats an acknowledged transition.
            let _ = stream.write_all(reply.as_slice());
            break;
        }
    }
    Ok(())
}

fn main() -> ResultOf<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (artifacts, args) = match args.as_slice() {
        [flag, path, rest @ ..] if flag == "--compiled" => (Some(Path::new(path)), rest),
        [flag, ..] if flag == "--compiled" => return Err("missing compiled package directory".into()),
        other => (None, other),
    };
    if let [dir, action, port] = args {
        if action == "serve" {
            return serve(Path::new(dir), port.parse()?, artifacts);
        }
    }
    let [dir, action, key, tail @ ..] = args else {
        return Err("usage: mall_checkout [--compiled PACKAGE_DIR] DATA_DIR serve PORT | get|place|pay|cancel|ship ID [VALUE]".into());
    };
    let id = key.parse::<i64>()?;
    if id <= 0 {
        return Err("positive order id required".into());
    }
    let (event, input) = match (action.as_str(), tail) {
        ("get", []) => (0, 0),
        ("place", [n]) => (1, n.parse()?),
        ("pay", [n]) => (2, n.parse()?),
        ("cancel", []) => (3, 0),
        ("ship", []) => (4, 0),
        _ => return Err("unknown command or wrong argument count".into()),
    };
    let dir = Path::new(dir);
    let (mut store, p) = if artifacts.is_some() {
        let p = runtime_rules(dir, artifacts)?;
        (Store::open(dir.join("orders"))?, p)
    } else {
        let store = Store::open(dir.join("orders"))?;
        (store, rules(dir)?)
    };
    let unit = number(&p, "unit_price", &[])?;
    let r = perform(&mut store, &p, id, event, input)?;
    println!("{{\"id\":{},\"code\":{},\"unit\":{},\"stock\":{},\"state\":{},\"quantity\":{},\"total\":{},\"revision\":{}}}",id,r.code,unit,r.stock,r.state,r.quantity,r.total,r.revision);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    #[test]
    fn scoped_cell_plans_preserve_bits_and_abort_invalid_writes() -> ResultOf<()> {
        let seed = compiler::check_source(RULES)?;
        let loaded = compiler::load_compiled_package(&compiler::compile_package(&seed)?)?;
        let mut store = Store::in_memory();
        initialize(&mut store,10)?;
        for p in [&seed,&loaded] {
            for value in [0,1,127,128,255,256,65535,65536,1_i64<<56,i64::MAX,0,10] {
                let view=Records::read(store.graph())?;
                let cell=view.rows[&0][1];
                let revision=store.commits();
                let mut tx=GraphTransaction::begin(&mut store,revision,0,63)?;
                stage_cell(&mut tx,p,&view.bits,cell.id,value)?;
                if cell.value!=value { tx.commit()?; } else { drop(tx); }
                assert_eq!(Records::read(store.graph())?.rows[&0][1].value,value);
            }
            assert_eq!(p.call_export("cell_plan",&[Val::Bytes(Bytes::new(&[2;63])?),Val::Int(0)])?,Val::Bytes(Bytes::new(&[])?));
            assert_eq!(p.call_export("cell_plan",&[Val::Bytes(Bytes::new(&[0;63])?),Val::Int(-1)])?,Val::Bytes(Bytes::new(&[])?));
        }
        perform(&mut store,&seed,17,1,1)?;
        let before=store.export_checkpoint()?;
        let view=Records::read(store.graph())?;
        let cell=view.rows[&0][1];
        for malformed in ["01013f","0102000200","010300","0101","01"] {
            let bad=compiler::check_source(&format!("pub fn cell_plan(s:Bytes,v:Int)->Bytes{{bytes(0x{malformed})}} fn main()->Int{{0}}"))?;
            let revision=store.commits();
            let mut tx=GraphTransaction::begin(&mut store,revision,4,512)?;
            stage_cell(&mut tx,&seed,&view.bits,cell.id,8)?;
            assert!(stage_cell(&mut tx,&bad,&view.bits,view.rows[&17][1].id,2).is_err(),"{malformed}");
            drop(tx);
            assert_eq!(store.export_checkpoint()?,before);
        }
        Ok(())
    }

    #[test]
    fn transition_preserves_existing_policy_and_integer_range() -> ResultOf<()> {
        let seed = compiler::check_source(RULES)?;
        let restored = compiler::load_compiled_package(&compiler::compile_package(&seed)?)?;
        for p in [&seed, &restored] {
            for (id, event, input, old) in [
                (1, 0, 0, [i64::MAX, 4, 1 << 56, i64::MAX]),
                (1, 0, 0, [0, 0, 0, 0]),
                (1, 0, 0, [255, 256, 65535, 65536]),
                (1, 0, 0, [1 << 32, 1 << 40, 1 << 48, 1 << 56]),
                (1, 1, 3, [10, 0, 0, 0]),
                (1, 1, 3, [7, 1, 3, 5997]),
                (1, 1, 2, [7, 1, 3, 5997]),
                (1, 1, i64::MAX, [7, 0, 0, 0]),
                (1, 2, 5996, [7, 1, 3, 5997]),
                (1, 2, 5997, [7, 1, 3, 5997]),
                (1, 3, 0, [7, 1, 3, 5997]),
                (1, 4, 0, [7, 2, 3, 5997]),
                (1, 4, 0, [7, 4, 3, 5997]),
                (0, 1, 1, [10, 0, 0, 0]),
                (1, 99, 0, [7, 1, 3, 5997]),
            ] {
                let [stock,state,quantity,total] = old;
                let code = if event == 0 { 0 } else {
                    number(p, "decide", &[event,id,input,stock,state,quantity,total])?
                };
                let commit = event != 0 && code == 0;
                let mut expected = old;
                if commit {
                    for (i,v) in expected.iter_mut().enumerate() {
                        *v = number(p,"project",&[i as i64,event,input,stock,quantity,total])?;
                    }
                }
                assert_eq!(transition(p,id,event,input,old)?,(commit,code,expected));
            }
            assert!(transition(p,1,0,0,[-1,0,0,0]).is_err());
        }
        Ok(())
    }

    #[test]
    fn malformed_transition_cannot_change_existing_graph() -> ResultOf<()> {
        let mut store = Store::in_memory();
        let p = compiler::check_source(RULES)?;
        perform(&mut store,&p,1,1,3)?;
        let before = store.export_checkpoint()?;
        for result in [
            vec![],
            vec![2;34],
            [vec![0,0],vec![0;32]].concat(),
            [vec![1,7],vec![0;32]].concat(),
            [vec![1,0,128],vec![0;31]].concat(),
        ] {
            let literal = |data: &[u8]| format!("bytes(0x{})",data.iter().map(|v|format!("{v:02x}")).collect::<String>());
            let mid = result.len().min(17);
            let expr = format!("byte_concat({},{})",literal(&result[..mid]),literal(&result[mid..]));
            let source = format!("pub fn transition(e:Int,i:Int,v:Int,s:Int,t:Int,q:Int,n:Int)->Bytes{{{expr}}} fn main()->Int{{0}}");
            let bad = compiler::check_source(&source)?;
            assert!(perform(&mut store,&bad,1,2,5997).is_err());
            assert_eq!(store.export_checkpoint()?,before);
        }
        assert!(validate_rules(compiler::check_source("fn main()->Int{0}")?).is_err());
        Ok(())
    }

    #[test]
    fn storefront_loads_with_no_reference_productions() -> ResultOf<()> {
        for src in [RULES, WIRE] {
            assert_eq!(strict_graph(src)?, compiler::source_to_graph(src)?);
        }
        // An unsupported input cannot succeed via the seed parser.
        let external = "import plugin.read()->Int; fn main()->Int{plugin.read()}";
        assert!(compiler::source_to_graph(external).is_ok());
        assert!(strict_graph(external)
            .unwrap_err()
            .to_string()
            .contains("strict bootstrap"));
        Ok(())
    }
    const HEADER: &str = "POST /checkout HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/octet-stream\r\nContent-Length: 8\r\n\r\n";
    const PLACE: [u8; 8] = [1, 1, 0, 255, 13, 10, 0, 3];

    #[test]
    fn session_owns_io_and_enforces_commit_order() -> ResultOf<()> {
        use std::io::{self, Cursor, Read, Write};
        struct Chunked<R>(R);
        impl<R: Read> Read for Chunked<R> {
            fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
                let n=data.len().min(9);
                self.0.read(&mut data[..n])
            }
        }
        struct Short(Vec<u8>);
        impl Write for Short {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                let n=data.len().min(11);
                self.0.extend_from_slice(&data[..n]);
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> { Ok(()) }
        }
        struct Disconnected;
        impl Write for Disconnected {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe,"test disconnect"))
            }
            fn flush(&mut self) -> io::Result<()> { Ok(()) }
        }
        let session=validate_session(compiler::check_source(include_str!("../../../examples/mall/session.bina"))?)?;
        let wire=compiler::check_source(WIRE)?;
        let rules=compiler::check_source(RULES)?;
        let mut store=Store::in_memory();
        let request=[HEADER.as_bytes(),&PLACE].concat();
        let mut short=Short(Vec::new());
        let (result,failed)=run_session(&session,&wire,&rules,&mut store,
            &mut Chunked(Cursor::new(&request[..request.len()-1])),&mut short);
        assert_eq!(result?,Val::Int(0));
        assert!(!failed && short.0.is_empty() && store.commits()==0);

        let early=compiler::check_source("import io.write(b:Bytes)->Int; fn main()->Int{io.write(bytes(0x01))}")?;
        let (result,failed)=run_session(&early,&wire,&rules,&mut store,&mut io::empty(),&mut short);
        assert!(result.unwrap_err().contains("response not ready"));
        assert!(!failed && short.0.is_empty() && store.commits()==0);

        // A failed socket write occurs after a successful durable checkout.
        let (result,failed)=run_session(&session,&wire,&rules,&mut store,
            &mut Chunked(Cursor::new(&request)),&mut Disconnected);
        assert!(result.is_err() && !failed);
        assert_eq!(store.commits(),2);
        let saved=store.export_checkpoint()?;
        let (result,failed)=run_session(&session,&wire,&rules,&mut store,
            &mut Chunked(Cursor::new(&request)),&mut short);
        assert_eq!(result?,Val::Int(short.0.len() as i64));
        assert!(!failed);
        assert!(short.0.ends_with(&[1,1,1,7,3,7,207,23,109,0,255,13,10]));
        assert_eq!(store.export_checkpoint()?,saved);

        let repeated=compiler::check_source("import io.read(n:Int)->Bytes; import mall.checkout(d:Bytes)->Bytes; fn main()->Int{let d:Bytes=io.read(2048);let r:Bytes=mall.checkout(d);byte_len(mall.checkout(d))}")?;
        let (result,failed)=run_session(&repeated,&wire,&rules,&mut store,
            &mut Cursor::new(&request),&mut io::sink());
        assert!(result.unwrap_err().contains("response already prepared"));
        assert!(!failed);
        assert_eq!(store.export_checkpoint()?,saved);
        assert!(validate_session(compiler::check_source("import io.open(n:Int)->Int; fn main()->Int{io.open(1)}")?).is_err());
        Ok(())
    }

    #[test]
    fn incomplete_requests_wait_and_replay_cannot_charge_twice() -> ResultOf<()> {
        let wire = compiler::check_source(WIRE)?;
        let rules = compiler::check_source(RULES)?;
        let mut store = Store::in_memory();
        let request = [HEADER.as_bytes(), &PLACE].concat();
        for i in 0..request.len() {
            assert_eq!(receive(&wire, &request[..i])?.1, 0, "prefix {i}");
        }
        for code in [0, 1] {
            let (raw, kind) = receive(&wire, &request)?;
            assert_eq!(kind, 2);
            let response = dispatch(&wire, &rules, &mut store, raw, kind)?;
            assert!(response.as_slice().starts_with(b"HTTP/1.0 200 OK\r\n"));
            assert!(response
                .as_slice()
                .ends_with(&[1, code, 1, 7, 3, 7, 207, 23, 109, 0, 255, 13, 10]));
            assert_eq!(store.commits(), 2, "initialization and one order only");
        }
        Ok(())
    }

    #[test]
    fn framing_budget_is_owned_by_bina() -> ResultOf<()> {
        let wire = validate_wire(compiler::check_source(WIRE)?)?;
        assert!(validate_wire(compiler::check_source("fn main()->Int{0}")?).is_err());
        assert_eq!(receive_step(&wire, b"GET /", 31)?.1, 0);
        assert_eq!(receive_step(&wire, b"GET /", 32)?.1, -1);
        assert_eq!(receive_step(&wire, &vec![b'x'; 2048], 1)?.1, -1);
        assert_eq!(receive_step(&wire, b"GET / HTTP/1.1\r\n\r\n", 32)?.1, 1);
        let request = [HEADER.as_bytes(), &PLACE].concat();
        assert_eq!(receive_step(&wire, &request, 32)?.1, 2);
        Ok(())
    }

    #[test]
    fn rejected_requests_never_open_an_order() -> ResultOf<()> {
        let wire = compiler::check_source(WIRE)?;
        let rules = compiler::check_source(RULES)?;
        let mut store = Store::in_memory();
        let mut invalid = Vec::new();
        for h in [
            HEADER.replace("Length: 8", "Length: 9"),
            HEADER.replace("Length: 8", "Length: 8\r\ncontent-length: 8"),
            HEADER.replace("Length: 8", "Length: 8\r\nTransfer-Encoding: chunked"),
            HEADER.replace("application/octet-stream", "text/plain"),
            HEADER.replace("Content-Length: 8\r\n", ""),
            HEADER.replace("Content-Type:", "Content-Type :"),
        ] {
            invalid.push([h.as_bytes(), &PLACE].concat());
        }
        for body in [
            &[2, 1, 0, 0, 0, 1, 0, 1][..],
            &[1, 1, 0, 0, 0, 0, 0, 1],
            &[1, 5, 0, 0, 0, 1, 0, 1],
            &[1, 1, 0, 0, 0, 1, 0, 1, 0],
        ] {
            invalid.push([HEADER.as_bytes(), body].concat());
        }
        invalid.push(vec![0; 2049]);
        for (i, request) in invalid.iter().enumerate() {
            let (raw, kind) = receive(&wire, request)?;
            assert_eq!(kind, -1, "case {i}");
            let response = dispatch(&wire, &rules, &mut store, raw, kind)?;
            assert!(response.as_slice().starts_with(b"HTTP/1.0 400 "));
            assert_eq!(store.commits(), 0);
        }
        Ok(())
    }

    #[test]
    fn unsigned_wire_values_match_native_bytes_at_boundaries() -> ResultOf<()> {
        let wire = compiler::check_source(WIRE)?;
        for n in [0_u16, 1, 255, 256, 5997, 32768, 65535] {
            let encoded = wire.call_export("write_u16", &[Val::Int(n.into())])?;
            assert_eq!(bytes(encoded.clone())?.as_slice(), n.to_be_bytes());
            assert_eq!(
                wire.call_export("read_u16", &[encoded, Val::Int(0)])?,
                Val::Int(n.into())
            );
        }
        for n in [-1, 65536] {
            let result = wire.call_export("write_u16", &[Val::Int(n)])?;
            assert!(bytes(result)?.as_slice().is_empty());
        }
        for id in [1_u32, 0xff0d0a, 0x80000000, u32::MAX] {
            let mut msg = PLACE;
            msg[2..6].copy_from_slice(&id.to_be_bytes());
            let (raw, kind) = receive(&wire, &[HEADER.as_bytes(), &msg].concat())?;
            assert_eq!(kind, 2);
            assert_eq!(
                wire.call_export("command", &[raw, Val::Int(1)])?,
                Val::Int(id.into())
            );
        }
        Ok(())
    }

    #[test]
    fn checkout_survives_restart_and_retries() -> ResultOf<()> {
        let path = std::env::temp_dir().join(format!(
            "bina-cart-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        std::fs::create_dir(&path)?;
        let mut previous = 0;
        for (id, event, input, code, stock, state, qty, total) in [
            (1, 1, 3, 0, 7, 1, 3, 5997),
            (1, 1, 3, 1, 7, 1, 3, 5997),
            (1, 1, 1, 5, 7, 1, 3, 5997),
            (1, 2, 5996, 7, 7, 1, 3, 5997),
            (1, 4, 0, 8, 7, 1, 3, 5997),
            (1, 2, 5997, 0, 7, 2, 3, 5997),
            (1, 2, 5997, 1, 7, 2, 3, 5997),
            (1, 3, 0, 8, 7, 2, 3, 5997),
            (1, 4, 0, 0, 7, 4, 3, 5997),
            (1, 4, 0, 1, 7, 4, 3, 5997),
            (2, 1, i64::MAX, 4, 7, 0, 0, 0),
            (2, 1, 0, 3, 7, 0, 0, 0),
            (2, 1, 7, 0, 0, 1, 7, 13993),
            (3, 1, 1, 4, 0, 0, 0, 0),
            (2, 3, 0, 0, 7, 3, 7, 13993),
            (2, 3, 0, 1, 7, 3, 7, 13993),
            (2, 2, 13993, 8, 7, 3, 7, 13993),
            (1, 0, 0, 0, 7, 4, 3, 5997),
        ] {
            let mut s = Store::open(path.join("orders"))?;
            assert!(Store::open(path.join("orders")).is_err());
            let p = rules(&path)?;
            let r = perform(&mut s, &p, id, event, input)?;
            assert_eq!(
                (r.code, r.stock, r.state, r.quantity, r.total),
                (code, stock, state, qty, total)
            );
            if previous > 0 {
                assert_eq!(r.revision, previous + u64::from(code == 0 && event != 0));
            }
            previous = r.revision;
            assert_eq!(s.stats().symbols, 0);
        }
        std::fs::remove_dir_all(path)?;
        Ok(())
    }
    #[test]
    fn same_graph_survives_repricing_without_changing_old_orders() -> ResultOf<()> {
        let mut s = Store::in_memory();
        let original = compiler::check_source(RULES)?;
        let change = RULES.replace(
            "fn unit_price() -> Int { 1999 }",
            "fn unit_price() -> Int { 2099 }",
        );
        let updated = compiler::check_source(&change)?;
        assert_eq!(perform(&mut s, &original, 1, 1, 1)?.total, 1999);
        let mut reloaded = Store::from_checkpoint(&s.export_checkpoint()?)?;
        assert_eq!(perform(&mut reloaded, &updated, 2, 1, 1)?.total, 2099);
        let paid = perform(&mut reloaded, &updated, 1, 2, 1999)?;
        assert_eq!(
            (paid.code, paid.total, paid.state, paid.stock),
            (0, 1999, 2, 8)
        );
        Ok(())
    }

    #[test]
    fn failed_write_does_not_partially_update_inventory() -> ResultOf<()> {
        let mut s = Store::in_memory();
        let p = compiler::check_source(RULES)?;
        perform(&mut s, &p, 17, 1, 1)?;
        let before = s.export_checkpoint()?;
        let view = Records::read(s.graph())?;
        let mut b = s.builder();
        view.put(&mut b, 0, &[0])?;
        assert!(view.put(&mut b, 17, &[1, 0, -1]).is_err());
        drop(b);
        assert_eq!(s.export_checkpoint()?, before);
        Ok(())
    }
}
