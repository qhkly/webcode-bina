//! Isolated experiment. The host executes a small graph-coded functional IR;
//! the evaluator for that SAME IR is a WML graph program, not a host opcode.
//! No production execution, writes, network or authorization surface.
use binary_core::NodeId;
use binary_grammar_exp::{
    grammar::{Resolution, World},
    persist, semantics, wml,
};
use binary_storage::Store;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Node(NodeId),
    Pair(Box<Value>, Box<Value>),
}
impl Value {
    fn node(&self) -> Result<NodeId, &'static str> {
        match self {
            Self::Node(n) => Ok(*n),
            _ => Err("expected node"),
        }
    }
    fn pair(a: Value, b: Value) -> Self {
        Self::Pair(Box::new(a), Box::new(b))
    }
}
type ResultV = Result<Value, &'static str>;
struct Kernel {
    // Derived read-only index of the isolated synthetic graph, not authority.
    fields: BTreeMap<(NodeId, NodeId), Vec<Option<NodeId>>>,
    ids: BTreeMap<&'static str, NodeId>,
    fuel: usize,
}
impl Kernel {
    fn new(world: &World) -> Result<Self, &'static str> {
        let mut ids = BTreeMap::new();
        for name in [
            "op", "x", "y", "z", "target", "body", "quote", "arg", "choose", "eq", "field", "pair",
            "head", "tail", "call", "fail", "yes", "no", "unit", "red", "blue", "evaluate",
            "identity", "loop", "f_test", "f_bad", "f_lazy", "f_loop", "f_pair", "f_field",
            "f_arg",
        ] {
            let Resolution::Unique(n) = semantics::resolve_label(world, name) else {
                return Err("missing or ambiguous vocabulary");
            };
            ids.insert(name, n);
        }
        let mut fields: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for statement in world.all_statements() {
            if !semantics::is_current(world, statement) {
                continue;
            }
            let f = world.cached_fact(statement).map_err(|_| "malformed fact")?;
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
        Ok(Self {
            fields,
            ids,
            fuel: 200_000,
        })
    }
    fn id(&self, name: &str) -> NodeId {
        self.ids[name]
    }
    fn get(&self, n: NodeId, p: NodeId) -> Result<NodeId, &'static str> {
        match self.fields.get(&(n, p)).map(Vec::as_slice) {
            Some([Some(v)]) => Ok(*v),
            _ => Err("missing, ambiguous or nonplain field"),
        }
    }
    fn slot(&self, n: NodeId, p: &str) -> Result<NodeId, &'static str> {
        self.get(n, self.id(p))
    }
    fn run(&mut self, f: NodeId, arg: Value) -> ResultV {
        let e = self.slot(f, "body")?;
        self.eval(e, &arg, 0)
    }
    fn eval(&mut self, e: NodeId, arg: &Value, depth: usize) -> ResultV {
        if self.fuel == 0 || depth >= 128 {
            return Err("execution budget");
        }
        self.fuel -= 1;
        let op = self.slot(e, "op")?;
        if op == self.id("quote") {
            return Ok(Value::Node(self.slot(e, "x")?));
        }
        if op == self.id("arg") {
            return Ok(arg.clone());
        }
        if op == self.id("fail") {
            return Err("explicit failure");
        }
        if op == self.id("choose") {
            let c = self.slot(e, "x")?;
            let v = self.eval(c, arg, depth + 1)?.node()?;
            let branch = if v == self.id("yes") {
                "y"
            } else if v == self.id("no") {
                "z"
            } else {
                return Err("expected boolean");
            };
            return self.eval(self.slot(e, branch)?, arg, depth + 1);
        }
        if op == self.id("call") {
            let body = self.slot(self.slot(e, "target")?, "body")?;
            let v = self.eval(self.slot(e, "x")?, arg, depth + 1)?;
            return self.eval(body, &v, depth + 1);
        }
        if op == self.id("head") || op == self.id("tail") {
            let v = self.eval(self.slot(e, "x")?, arg, depth + 1)?;
            let Value::Pair(a, b) = v else {
                return Err("expected pair");
            };
            return Ok(if op == self.id("head") { *a } else { *b });
        }
        if op != self.id("eq") && op != self.id("field") && op != self.id("pair") {
            return Err("unknown opcode");
        }
        let a = self.eval(self.slot(e, "x")?, arg, depth + 1)?;
        let b = self.eval(self.slot(e, "y")?, arg, depth + 1)?;
        if op == self.id("eq") {
            Ok(Value::Node(self.id(if a == b { "yes" } else { "no" })))
        } else if op == self.id("field") {
            Ok(Value::Node(self.get(a.node()?, b.node()?)?))
        } else {
            Ok(Value::pair(a, b))
        }
    }
    fn interpreted(&mut self, f: &str, arg: Value) -> ResultV {
        let body = self.slot(self.id(f), "body")?;
        self.run(self.id("evaluate"), Value::pair(Value::Node(body), arg))
    }
}
const PROGRAM: &str = include_str!("wml/bootstrap.wml");
fn check(world: &World) {
    let mut k = Kernel::new(world).unwrap();
    for f in ["f_test", "f_lazy", "f_pair", "f_field", "f_arg"] {
        let arg = Value::Node(k.id("unit"));
        let direct = k.run(k.id(f), arg.clone()).unwrap();
        assert_eq!(k.interpreted(f, arg).unwrap(), direct, "{f}");
    }
    let arg = Value::Node(k.id("unit"));
    assert_eq!(
        k.interpreted("f_test", arg.clone()),
        Ok(Value::Node(k.id("blue")))
    );
    assert_eq!(k.interpreted("f_bad", arg), Err("explicit failure"));
}
#[test]
fn graph_program_interprets_same_language() {
    check(&wml::compile(PROGRAM).unwrap().world);
}
#[test]
fn evaluator_itself_can_be_interpreted() {
    let c = wml::compile(PROGRAM).unwrap();
    let mut k = Kernel::new(&c.world).unwrap();
    let body = k.slot(k.id("f_lazy"), "body").unwrap();
    let arg = Value::pair(Value::Node(body), Value::Node(k.id("unit")));
    let direct = k.run(k.id("evaluate"), arg.clone()).unwrap();
    assert_eq!(direct, Value::Node(k.id("red")));
    // The graph evaluator evaluates its own body, not just a guest example.
    assert_eq!(k.interpreted("evaluate", arg), Ok(direct));
}
#[test]
fn persistence_reopens_code_and_executes() {
    let c = wml::compile(PROGRAM).unwrap();
    let dir = std::env::temp_dir().join(format!(
        "wml-bootstrap-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let mut store = Store::open(&dir).unwrap();
        persist::install(&mut store, &c.world).unwrap();
    }
    {
        let store = Store::open(&dir).unwrap();
        let w = persist::load(&store).unwrap();
        check(&w);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn unbounded_recursion_stops() {
    let c = wml::compile(PROGRAM).unwrap();
    let mut k = Kernel::new(&c.world).unwrap();
    let arg = Value::Node(k.id("unit"));
    assert_eq!(k.run(k.id("f_loop"), arg.clone()), Err("execution budget"));
    assert_eq!(k.interpreted("f_loop", arg), Err("execution budget"));
}
#[test]
fn ambiguous_or_scoped_instruction_is_rejected() {
    let c = wml::compile(&format!("{PROGRAM}\nfact conflicting: f_test body unit\n")).unwrap();
    let mut k = Kernel::new(&c.world).unwrap();
    assert!(k.run(k.id("f_test"), Value::Node(k.id("unit"))).is_err());
    let c = wml::compile(&format!(
        "{PROGRAM}\nfact hidden: f_test body unit scope red\n"
    ))
    .unwrap();
    let mut k = Kernel::new(&c.world).unwrap();
    assert!(k.run(k.id("f_test"), Value::Node(k.id("unit"))).is_err());
}

#[test]
fn new_function_requires_no_host_opcode_or_code_change() {
    let c = wml::compile(&format!(
        "{PROGRAM}\nnode new_function label \"new_function\"\nnode new_body\nfact nb1: new_function body new_body\nfact nb2: new_body op quote\nfact nb3: new_body x blue\n"
    )).unwrap();
    let Resolution::Unique(f) = semantics::resolve_label(&c.world, "new_function") else {
        panic!("new function must have an identity");
    };
    let mut k = Kernel::new(&c.world).unwrap();
    let arg = Value::Node(k.id("unit"));
    let body = k.slot(f, "body").unwrap();
    let expected = Value::Node(k.id("blue"));
    assert_eq!(k.run(f, arg.clone()), Ok(expected.clone()));
    assert_eq!(
        k.run(k.id("evaluate"), Value::pair(Value::Node(body), arg)),
        Ok(expected)
    );
}
