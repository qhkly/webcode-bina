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
    Call(Vec<(NodeId, Expr)>, Box<Expr>),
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
            Self::Call(_, body) => body.ty(),
            Self::Let(_, _, body) => body.ty(),
            Self::Lit(Val::Int(_)) => Ty::Int,
            Self::Lit(Val::Bool(_)) => Ty::Bool,
            Self::Bin(Op::Eq, _, _) => Ty::Bool,
            Self::Bin(_, _, _) => Ty::Int,
            Self::If(_, a, _) => a.ty(),
        }
    }
    pub(super) fn run(&self) -> R<Val> {
        self.eval(&mut BTreeMap::new())
    }
    fn eval(&self, env: &mut BTreeMap<NodeId, Val>) -> R<Val> {
        match self {
            Self::Call(args, body) => {
                let mut callee = BTreeMap::new();
                for (id, arg) in args {
                    let val = arg.eval(env)?;
                    if callee.insert(*id, val).is_some() {
                        return Err("duplicate parameter".into());
                    }
                }
                body.eval(&mut callee)
            }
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
    pub(super) fn rust(&self) -> String {
        match self {
            Self::Call(args, body) => {
                let ids = args
                    .iter()
                    .map(|(id, _)| format!("binding_{}", id.0))
                    .collect::<Vec<_>>()
                    .join(",");
                let values = args
                    .iter()
                    .map(|(_, arg)| arg.rust())
                    .collect::<Vec<_>>()
                    .join(",");
                if args.is_empty() {
                    format!("{{ {} }}", body.rust())
                } else {
                    format!("{{ let ({ids},) = ({values},); {} }}", body.rust())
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
