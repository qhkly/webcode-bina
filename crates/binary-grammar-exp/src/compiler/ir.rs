//! Typed executable representation. Does not depend on graph storage or CLI.
use super::R;
use binary_core::NodeId;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Int,
    Bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Val {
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
#[derive(Clone, Debug)]
pub(super) enum Expr {
    Lit(Val),
    Ref(NodeId, Ty),
    Call(NodeId, Ty, Vec<Expr>),
    Let(NodeId, Box<Expr>, Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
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
}
impl Expr {
    pub(super) fn remap_calls(&mut self, ids: &BTreeMap<NodeId, NodeId>) -> R<()> {
        match self {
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
            Self::If(a, b, c) => {
                a.remap_calls(ids)?;
                b.remap_calls(ids)?;
                c.remap_calls(ids)?;
            }
            Self::Lit(_) | Self::Ref(_, _) => {}
        }
        Ok(())
    }
    pub(super) fn ty(&self) -> Ty {
        match self {
            Self::Ref(_, ty) => *ty,
            Self::Call(_, ty, _) => *ty,
            Self::Let(_, _, body) => body.ty(),
            Self::Lit(Val::Int(_)) => Ty::Int,
            Self::Lit(Val::Bool(_)) => Ty::Bool,
            Self::Bin(
                Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::And | Op::Or,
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
    ) -> R<Val> {
        match self {
            Self::Call(id, _, args) => {
                let f = functions.get(id).ok_or("missing checked function")?;
                let mut callee = BTreeMap::new();
                for ((param, _), arg) in f.params.iter().zip(args) {
                    let val = arg.eval(env, functions, depth, fuel)?;
                    callee.insert(*param, val);
                }
                if depth >= MAX_DEPTH || *fuel == 0 {
                    return Err("call budget exceeded".into());
                }
                *fuel -= 1;
                f.body.eval(&mut callee, functions, depth + 1, fuel)
            }
            Self::Ref(id, _) => env
                .get(id)
                .copied()
                .ok_or("unbound runtime variable".into()),
            Self::Let(id, init, body) => {
                let value = init.eval(env, functions, depth, fuel)?;
                if env.contains_key(id) {
                    return Err("duplicate active binding".into());
                }
                env.insert(*id, value);
                let result = body.eval(env, functions, depth, fuel);
                env.remove(id);
                result
            }
            Self::Lit(v) => Ok(*v),
            Self::If(c, a, b) => match c.eval(env, functions, depth, fuel)? {
                Val::Bool(true) => a.eval(env, functions, depth, fuel),
                Val::Bool(false) => b.eval(env, functions, depth, fuel),
                _ => Err("invalid condition".into()),
            },
            Self::Bin(op, a, b) => {
                let a = a.eval(env, functions, depth, fuel)?;
                // Boolean operators are short-circuiting in both backends.
                match (op, a) {
                    (Op::And, Val::Bool(false)) => return Ok(Val::Bool(false)),
                    (Op::Or, Val::Bool(true)) => return Ok(Val::Bool(true)),
                    (Op::And | Op::Or, Val::Bool(_)) => return b.eval(env, functions, depth, fuel),
                    _ => {}
                }
                let b = b.eval(env, functions, depth, fuel)?;
                if matches!(op, Op::Eq | Op::Ne) {
                    return Ok(Val::Bool(if matches!(op, Op::Eq) {
                        a == b
                    } else {
                        a != b
                    }));
                }
                let (Val::Int(a), Val::Int(b)) = (a, b) else {
                    return Err("expected Int".into());
                };
                let n = match op {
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
        match self {
            Self::Call(id, _, args) => {
                let name = format!("function_{}", id.0);
                if args.is_empty() {
                    format!("{name}(depth+1, fuel)")
                } else {
                    let values = args.iter().map(|a| a.rust()).collect::<Vec<_>>().join(",");
                    let fields = (0..args.len())
                        .map(|i| format!(", args.{i}"))
                        .collect::<String>();
                    format!("{{ let args = ({values},); {name}(depth+1, fuel{fields}) }}")
                }
            }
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
                format!("({} {symbol} {})", a.rust(), b.rust())
            }
            Self::Bin(op, a, b) => format!(
                "({}).{}({}).expect(\"integer overflow\")",
                a.rust(),
                match op {
                    Op::Add => "checked_add",
                    Op::Sub => "checked_sub",
                    Op::Mul => "checked_mul",
                    _ => unreachable!(),
                },
                b.rust()
            ),
        }
    }
}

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
        if !self.imports.is_empty() {
            return Err("program has unresolved package imports".into());
        }
        let mut fuel = MAX_CALLS;
        self.main
            .eval(&mut BTreeMap::new(), &self.functions, 0, &mut fuel)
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
        let id = self.exports.get(name).ok_or("function is not exported")?;
        let f = &self.functions[id];
        if f.params.len() != args.len() {
            return Err("argument count mismatch".into());
        }
        let mut env = BTreeMap::new();
        for ((param, ty), arg) in f.params.iter().zip(args) {
            if !matches!((ty, arg), (Ty::Int, Val::Int(_)) | (Ty::Bool, Val::Bool(_))) {
                return Err("argument type mismatch".into());
            }
            env.insert(*param, *arg);
        }
        let mut fuel = MAX_CALLS - 1;
        f.body.eval(&mut env, &self.functions, 1, &mut fuel)
    }
    fn emit_rust_functions(&self) -> String {
        fn ty(t: Ty) -> &'static str {
            match t {
                Ty::Int => "i64",
                Ty::Bool => "bool",
            }
        }
        let mut out = String::from("#![allow(unused_variables, unused_parens, dead_code)]\n");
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
    /// Native ABI 1 uses a shared depth and fuel across module boundaries.
    /// Only canonical linker-generated symbols are accepted.
    pub(super) fn emit_native_unit(
        &self,
        namespace: &str,
        bindings: &BTreeMap<(String, String), String>,
        entry: bool,
    ) -> R<String> {
        let valid_digest = |s: &str| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        if !valid_digest(namespace) {
            return Err("invalid native namespace".into());
        }
        let valid_symbol = |s: &str| {
            s.strip_prefix("bina1_")
                .and_then(|s| s.split_once('_'))
                .is_some_and(|(n, i)| {
                    valid_digest(n)
                        && i.parse::<u32>().is_ok()
                        && i.bytes().all(|b| b.is_ascii_digit())
                })
        };
        let ty = |t: Ty| match t {
            Ty::Int => "i64",
            Ty::Bool => "bool",
        };
        let mut out = self.emit_rust_functions();
        for (id, import) in &self.imports {
            let symbol = bindings
                .get(&(import.alias.clone(), import.name.clone()))
                .ok_or("unresolved native import")?;
            if !valid_symbol(symbol) {
                return Err("invalid native import symbol".into());
            }
            let params = import
                .parameters
                .iter()
                .enumerate()
                .map(|(i, t)| format!(", arg_{i}: {}", ty(*t)))
                .collect::<String>();
            let args = (0..import.parameters.len())
                .map(|i| format!(", arg_{i}"))
                .collect::<String>();
            out.push_str(&format!("extern \"C\" {{ #[link_name=\"{symbol}\"] fn foreign_{}(depth: usize, fuel: &mut usize{params}) -> {}; }}\n",id.0,ty(import.returns)));
            out.push_str(&format!("fn function_{}(depth: usize, fuel: &mut usize{params}) -> {} {{ unsafe {{ foreign_{}(depth, fuel{args}) }} }}\n",id.0,ty(import.returns),id.0));
        }
        for (index, (_, id)) in self.exports.iter().enumerate() {
            let f = &self.functions[id];
            let params = f
                .params
                .iter()
                .enumerate()
                .map(|(i, (_, t))| format!(", arg_{i}: {}", ty(*t)))
                .collect::<String>();
            let args = (0..f.params.len())
                .map(|i| format!(", arg_{i}"))
                .collect::<String>();
            out.push_str(&format!("#[no_mangle] pub extern \"C\" fn bina1_{namespace}_{index}(depth: usize, fuel: &mut usize{params}) -> {} {{ function_{}(depth, fuel{args}) }}\n",ty(f.body.ty()),id.0));
        }
        if entry {
            out.push_str(&format!("fn main() {{ let depth = 0usize; let mut budget = {MAX_CALLS}usize; let fuel = &mut budget; let value = {}; println!(\"{{}}\", value); }}",self.main.rust()));
        }
        Ok(out)
    }
    pub fn emit_rust(&self) -> String {
        let mut out = self.emit_rust_functions();
        out.push_str(&format!("fn main() {{ let depth = 0usize; let mut budget = {MAX_CALLS}usize; let fuel = &mut budget; let value = {}; println!(\"{{}}\", value); }}",self.main.rust()));
        out
    }
}
