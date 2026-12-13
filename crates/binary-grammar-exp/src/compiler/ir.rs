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
#[derive(Debug)]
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
}
impl Expr {
    pub(super) fn ty(&self) -> Ty {
        match self {
            Self::Ref(_, ty) => *ty,
            Self::Call(_, ty, _) => *ty,
            Self::Let(_, _, body) => body.ty(),
            Self::Lit(Val::Int(_)) => Ty::Int,
            Self::Lit(Val::Bool(_)) => Ty::Bool,
            Self::Bin(Op::Eq, _, _) => Ty::Bool,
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
                let b = b.eval(env, functions, depth, fuel)?;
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

const MAX_DEPTH: usize = 32;
const MAX_CALLS: usize = 4096;

pub(super) struct Function {
    pub params: Vec<(NodeId, Ty)>,
    pub body: Expr,
}
pub(super) struct Executable {
    pub main: Expr,
    pub functions: BTreeMap<NodeId, Function>,
}
impl Executable {
    pub fn ty(&self) -> Ty {
        self.main.ty()
    }
    pub fn run(&self) -> R<Val> {
        let mut fuel = MAX_CALLS;
        self.main
            .eval(&mut BTreeMap::new(), &self.functions, 0, &mut fuel)
    }
    pub fn emit_rust(&self) -> String {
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
        out.push_str(&format!("fn main() {{ let depth = 0usize; let mut budget = {MAX_CALLS}usize; let fuel = &mut budget; let value = {}; println!(\"{{}}\", value); }}",self.main.rust()));
        out
    }
}
