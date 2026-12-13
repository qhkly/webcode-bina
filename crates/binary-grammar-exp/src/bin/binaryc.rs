//! Experimental typed graph compiler. Only isolated, synthetic programs.
//! No external actions, network, FFI, production data or dynamic code loading.
#[path = "binaryc/surface.rs"]
mod surface;
use binary_core::NodeId;
use binary_grammar_exp::{
    grammar::{Resolution, World},
    persist, semantics, wml,
};
use binary_storage::Store;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::Path,
    process::Command,
};

type R<T> = Result<T, String>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ty {
    Int,
    Bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Val {
    Int(i64),
    Bool(bool),
}
impl std::fmt::Display for Val {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Int(v) => write!(f, "{v}"),
            Self::Bool(v) => write!(f, "{v}"),
        }
    }
}
#[derive(Debug)]
enum Expr {
    Lit(Val),
    Ref(NodeId, Ty),
    Let(NodeId, Box<Expr>, Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}
#[derive(Clone, Copy, Debug)]
enum Op {
    Add,
    Sub,
    Mul,
    Eq,
}
impl Expr {
    fn ty(&self) -> Ty {
        match self {
            Self::Ref(_, ty) => *ty,
            Self::Let(_, _, body) => body.ty(),
            Self::Lit(Val::Int(_)) => Ty::Int,
            Self::Lit(Val::Bool(_)) => Ty::Bool,
            Self::Bin(Op::Eq, _, _) => Ty::Bool,
            Self::Bin(_, _, _) => Ty::Int,
            Self::If(_, a, _) => a.ty(),
        }
    }
    fn run(&self) -> R<Val> {
        self.eval(&mut BTreeMap::new())
    }
    fn eval(&self, env: &mut BTreeMap<NodeId, Val>) -> R<Val> {
        match self {
            Self::Ref(id, _) => env
                .get(id)
                .copied()
                .ok_or("unbound runtime variable".into()),
            Self::Let(id, init, body) => {
                let value = init.eval(env)?;
                if env.contains_key(id) {
                    return Err("duplicate active binding".into());
                }
                env.insert(*id, value);
                let result = body.eval(env);
                env.remove(id);
                result
            }
            Self::Lit(v) => Ok(*v),
            Self::If(c, a, b) => match c.eval(env)? {
                Val::Bool(true) => a.eval(env),
                Val::Bool(false) => b.eval(env),
                _ => Err("invalid condition".into()),
            },
            Self::Bin(op, a, b) => {
                let a = a.eval(env)?;
                let b = b.eval(env)?;
                if matches!(op, Op::Eq) {
                    return Ok(Val::Bool(a == b));
                }
                let (Val::Int(a), Val::Int(b)) = (a, b) else {
                    return Err("expected Int".into());
                };
                let n = match op {
                    Op::Add => a.checked_add(b),
                    Op::Sub => a.checked_sub(b),
                    Op::Mul => a.checked_mul(b),
                    Op::Eq => None,
                };
                n.map(Val::Int).ok_or("integer overflow".into())
            }
        }
    }
    fn rust(&self) -> String {
        match self {
            Self::Ref(id, _) => format!("binding_{}", id.0),
            Self::Let(id, init, body) => format!(
                "{{ let binding_{} = {}; {} }}",
                id.0,
                init.rust(),
                body.rust()
            ),
            Self::Lit(Val::Int(n)) => format!("({n}i64)"),
            Self::Lit(Val::Bool(n)) => n.to_string(),
            Self::If(c, a, b) => format!(
                "(if {} {{ {} }} else {{ {} }})",
                c.rust(),
                a.rust(),
                b.rust()
            ),
            Self::Bin(Op::Eq, a, b) => format!("({} == {})", a.rust(), b.rust()),
            Self::Bin(op, a, b) => format!(
                "({}).{}({}).expect(\"integer overflow\")",
                a.rust(),
                match op {
                    Op::Add => "checked_add",
                    Op::Sub => "checked_sub",
                    Op::Mul => "checked_mul",
                    Op::Eq => unreachable!(),
                },
                b.rust()
            ),
        }
    }
}
struct Lower<'a> {
    world: &'a World,
    fields: BTreeMap<(NodeId, NodeId), Vec<Option<NodeId>>>,
    active: BTreeSet<NodeId>,
    bindings: BTreeMap<NodeId, Ty>,
    budget: usize,
    labels: BTreeMap<NodeId, Vec<String>>,
}
impl<'a> Lower<'a> {
    fn new(world: &'a World) -> R<Self> {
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
    fn program(&mut self) -> R<Expr> {
        let main = self.resolve("main")?;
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
fn main() -> std::process::ExitCode {
    match cli() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bina: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
fn cli() -> R<()> {
    let a: Vec<_> = env::args().skip(1).collect();
    if a.len() < 2 {
        return Err("usage: bina check|run|graph|build <file.bina|file.wml|store-dir> [output]; bina store <file.bina|file.wml> <new-dir>".into());
    }
    let path = Path::new(&a[1]);
    let world = if path.is_dir() {
        let s = Store::open(path).map_err(|e| format!("{e:?}"))?;
        persist::load(&s).map_err(|e| format!("{e:?}"))?
    } else {
        let s = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let s = if matches!(path.extension().and_then(|e| e.to_str()), Some("bina" | "bpl")) {
            surface::graph(&s)?
        } else {
            s
        };
        wml::compile(&s).map_err(|e| format!("{e:?}"))?.world
    };
    let expr = Lower::new(&world)?.program()?;
    match a[0].as_str() {
        "graph" if a.len() == 2 && matches!(path.extension().and_then(|e| e.to_str()), Some("bina" | "bpl")) => {
            print!(
                "{}",
                surface::graph(&fs::read_to_string(path).map_err(|e| e.to_string())?)?
            );
        }
        "check" if a.len() == 2 => println!("OK: {:?}", expr.ty()),
        "run" if a.len() == 2 => println!("{}", expr.run()?),
        "store" if a.len() == 3 && !path.is_dir() => {
            let dest = Path::new(&a[2]);
            fs::create_dir(dest).map_err(|e| e.to_string())?;
            let mut s = Store::open(dest).map_err(|e| format!("{e:?}"))?;
            persist::install(&mut s, &world).map_err(|e| format!("{e:?}"))?;
            println!("stored checked graph");
        }
        "build" if a.len() == 3 => {
            let out = Path::new(&a[2]);
            if out.exists() {
                return Err("output already exists".into());
            }
            // Generated solely from verified primitive operations and parsed numeric/boolean literals.
            // Never interpolate graph labels as arbitrary Rust source.
            let source = format!(
                "fn main() {{ let value = {}; println!(\"{{}}\", value); }}",
                expr.rust()
            );
            use std::io::Write;
            let mut child = Command::new("rustc")
                .args([
                    "--crate-name",
                    "binary_program",
                    "--edition=2021",
                    "-O",
                    "-C",
                    "overflow-checks=yes",
                    "-",
                    "-o",
                ])
                .arg(out)
                .stdin(std::process::Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            child
                .stdin
                .take()
                .ok_or("missing compiler stdin")?
                .write_all(source.as_bytes())
                .map_err(|e| e.to_string())?;
            if !child.wait().map_err(|e| e.to_string())?.success() {
                return Err("native build failed".into());
            }
            println!("built {}", out.display());
        }
        _ => return Err("invalid command or arguments".into()),
    }
    Ok(())
}
