//! Compare a Bina graph evaluator with an independent Rust lambda evaluator.
//! Both use the same graph and storage crates, with no symbol bindings on the
//! input graph. The evaluator itself uses the current stage-0 toolchain. The only
//! contract is the shape of a function, a reference, an ordered call and a root.
//! No symbols, reserved node numbers, arithmetic opcodes or literal payloads.
use binary_core::{Graph, NodeId};
use binary_storage::{ChangeSet, Op, Store};
use std::{collections::BTreeMap, rc::Rc};

type Id = NodeId;

// These helpers build fixtures. Only nodes and directed links reach the evaluator.
/// A marked node carries a self-link. In a call this distinguishes the
/// argument slot from the function slot. In an expression it means a reference.
fn point(g: &mut Graph, to: Id, marked: bool) -> Id {
    let n = g.create_node();
    g.connect(n, to).unwrap();
    if marked {
        g.connect(n, n).unwrap();
    }
    n
}

fn function(g: &mut Graph, f: impl FnOnce(&mut Graph, Id) -> Id) -> Id {
    let binder = g.create_node();
    let body = f(g, binder);
    g.connect(binder, body).unwrap();
    binder
}

fn call(g: &mut Graph, fun: Id, arg: Id) -> Id {
    let n = g.create_node();
    for (target, mark) in [(fun, false), (arg, true)] {
        let slot = point(g, target, mark);
        g.connect(n, slot).unwrap();
    }
    n
}

// Church numeral n = f => x => f(...f(x)). Only the fixture builder knows n.
fn numeral(g: &mut Graph, n: usize) -> Id {
    function(g, |g, f| {
        function(g, |g, x| {
            let mut v = point(g, x, true);
            for _ in 0..n {
                let step = point(g, f, true);
                v = call(g, step, v);
            }
            v
        })
    })
}

fn sum(g: &mut Graph, m: Id, n: Id) -> Id {
    // f => x => m(f)(n(f)(x))
    function(g, |g, f| {
        function(g, |g, x| {
            let f1 = point(g, f, true);
            let f2 = point(g, f, true);
            let seed = point(g, x, true);
            let mf = call(g, m, f1);
            let nf = call(g, n, f2);
            let inner = call(g, nf, seed);
            call(g, mf, inner)
        })
    })
}
fn product(g: &mut Graph, m: Id, n: Id) -> Id {
    // f => m(n(f))
    function(g, |g, f| {
        let step = point(g, f, true);
        let nf = call(g, n, step);
        call(g, m, nf)
    })
}

type Operation = fn(&mut Graph, Id, Id) -> Id;
fn program(op: Operation, x: usize, y: usize) -> Graph {
    let mut g = Graph::new();
    let fun = function(&mut g, |g, m| {
        function(g, |g, n| {
            let a = point(g, m, true);
            let b = point(g, n, true);
            op(g, a, b)
        })
    });
    let a = numeral(&mut g, x);
    let b = numeral(&mut g, y);
    let partial = call(&mut g, fun, a);
    let root = call(&mut g, partial, b);
    point(&mut g, root, false);
    g
}

// An evaluator receives only a Graph. A function points to its body, a
// reference to an enclosing binder, and a call to two distinct slot nodes.
type Env = BTreeMap<Id, Rc<Value>>;
enum Value {
    Function(Id, Id, Env),
    Free,
    Application(Rc<Value>, Rc<Value>),
}
type ResultOf<T> = Result<T, &'static str>;

fn target(g: &Graph, n: Id) -> ResultOf<Id> {
    let mut out = g.outgoing(n);
    out.retain(|&x| x != n);
    match out.as_slice() {
        [x] => Ok(*x),
        _ => Err("invalid slot"),
    }
}

struct Machine<'a> {
    graph: &'a Graph,
    fuel: usize,
}
impl Machine<'_> {
    fn eval(&mut self, n: Id, env: &Env, depth: usize) -> ResultOf<Rc<Value>> {
        if self.fuel == 0 || depth > 192 {
            return Err("budget");
        }
        self.fuel -= 1;
        let g = self.graph;
        if g.exists(n, n) {
            return env.get(&target(g, n)?).cloned().ok_or("unbound variable");
        }
        match g.outgoing(n).as_slice() {
            [body] => Ok(Rc::new(Value::Function(n, *body, env.clone()))),
            [a, b] => {
                let (left, right) = match (g.exists(*a, *a), g.exists(*b, *b)) {
                    (false, true) => (*a, *b),
                    (true, false) => (*b, *a),
                    _ => return Err("ambiguous call"),
                };
                let fun = self.eval(target(g, left)?, env, depth + 1)?;
                let arg = self.eval(target(g, right)?, env, depth + 1)?;
                self.apply(fun, arg, depth + 1)
            }
            _ => Err("invalid expression"),
        }
    }
    fn apply(&mut self, fun: Rc<Value>, arg: Rc<Value>, depth: usize) -> ResultOf<Rc<Value>> {
        if let Value::Function(param, body, scope) = fun.as_ref() {
            let mut env = scope.clone();
            env.insert(*param, arg);
            self.eval(*body, &env, depth)
        } else {
            Ok(Rc::new(Value::Application(fun, arg)))
        }
    }
}

// Observe the result with two fresh, inert values. The evaluator does not
// know what numbers mean. Count only the outer f(f(...x)) after evaluation.
fn observe(g: &Graph) -> ResultOf<usize> {
    let roots: Vec<_> = g.nodes().filter(|&n| g.in_degree(n) == 0).collect();
    let [entry] = roots.as_slice() else {
        return Err("ambiguous entry");
    };
    let mut vm = Machine {
        graph: g,
        fuel: 25000,
    };
    let term = vm.eval(target(g, *entry)?, &Env::new(), 0)?;
    let f = Rc::new(Value::Free);
    let x = Rc::new(Value::Free);
    let partial = vm.apply(term, f.clone(), 0)?;
    let mut v = vm.apply(partial, x.clone(), 0)?;
    let mut count = 0;
    while let Value::Application(k, a) = v.as_ref() {
        if !Rc::ptr_eq(k, &f) {
            return Err("invalid step");
        }
        v = a.clone();
        count += 1;
    }
    if Rc::ptr_eq(&v, &x) {
        Ok(count)
    } else {
        Err("invalid result")
    }
}

// Send just the graph through the real checkpoint codec. A nonzero seed
// moves every ID to a disjoint range and shuffles it deterministically.
fn checkpoint(g: &Graph, seed: u64) -> Vec<u8> {
    let mut keys: Vec<_> = g.nodes().collect();
    keys.sort();
    let mut ids = keys.clone();
    if seed != 0 {
        let mut s = seed;
        for i in (1..ids.len()).rev() {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            ids.swap(i, (s >> 32) as usize % (i + 1));
        }
        for id in &mut ids {
            id.0 += 1_000_000
        }
    }
    let map: BTreeMap<_, _> = keys.into_iter().zip(ids).collect();
    let mut changes = ChangeSet::new();
    for &n in map.values() {
        changes.push(Op::CreateNode(n));
    }
    for (a, b) in g.links() {
        changes.push(Op::Connect(map[&a], map[&b]));
    }
    let mut s = Store::in_memory();
    s.commit(&changes).unwrap();
    s.export_checkpoint().unwrap()
}
fn check(g: &Graph, expected: usize, seeds: u64) {
    assert_eq!(observe(g), Ok(expected));
    for seed in 0..=seeds {
        let s = Store::from_checkpoint(&checkpoint(g, seed)).unwrap();
        assert_eq!(s.stats().symbols, 0);
        assert_eq!(observe(s.graph()), Ok(expected), "seed={seed}");
    }
}
#[test]
fn no_symbols_or_fixed_ids() {
    for (op, expected) in [(sum as Operation, 42), (product as Operation, 80)] {
        let g = program(op, 40, 2);
        check(&g, expected, 16);
        eprintln!("40 and 2 -> {expected}, {} nodes / {} links, original + 16 renumbered checkpoints, 0 symbols",g.node_count(),g.link_count());
    }
}
#[test]
fn arithmetic_grid() {
    for a in 0..=5 {
        for b in 0..=5 {
            check(&program(sum, a, b), a + b, 1);
            check(&program(product, a, b), a * b, 1);
        }
    }
}
#[test]
fn argument_order_and_malformed_input() {
    // Both operands occur in a closed term even for a projection.
    let first = program(first, 7, 3);
    let second = program(second, 7, 3);
    check(&first, 7, 4);
    check(&second, 3, 4);
    let mut bad = program(sum, 1, 2);
    let entry = bad.nodes().find(|&n| bad.in_degree(n) == 0).unwrap();
    let root = target(&bad, entry).unwrap();
    let arg = bad
        .outgoing(root)
        .into_iter()
        .find(|&n| bad.exists(n, n))
        .unwrap();
    bad.disconnect(arg, arg).unwrap();
    assert_eq!(observe(&bad), Err("ambiguous call"));
    bad.create_node();
    assert_eq!(observe(&bad), Err("ambiguous entry"));
}
#[test]
fn missing_binding_and_exhausted_budget_are_rejected() {
    let mut g = Graph::new();
    let absent = g.create_node();
    let var = point(&mut g, absent, true);
    point(&mut g, var, false);
    assert_eq!(observe(&g), Err("unbound variable"));
    let mut vm = Machine { graph: &g, fuel: 0 };
    assert_eq!(vm.eval(var, &Env::new(), 0).err(), Some("budget"));
}
fn first(g: &mut Graph, m: Id, n: Id) -> Id {
    let k = function(g, |_, _| m);
    call(g, k, n)
}
fn second(g: &mut Graph, m: Id, n: Id) -> Id {
    let k = function(g, |_, _| n);
    call(g, k, m)
}

fn scratch_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "bina-binary-proof-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn file_roundtrip_has_no_symbol_bindings() {
    let dir = scratch_dir();
    for (op, expected) in [(sum as Operation, 42), (product as Operation, 80)] {
        let path = dir.join("example.bnet");
        {
            let s = Store::from_checkpoint(&checkpoint(&program(op, 40, 2), 39)).unwrap();
            s.save_final_state(&path).unwrap();
        }
        let loaded = Store::open_final_state(&path).unwrap();
        assert_eq!(loaded.stats().symbols, 0);
        assert_eq!(observe(loaded.graph()), Ok(expected));
        std::fs::remove_file(path).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}

use binary_grammar_exp::compiler::{self, Bytes, Program, Val};
const NETWORK_EVAL: &str = include_str!("../../../examples/bootstrap/network_eval.bina");

// Read-only generic rows, not decoded syntax. Row indices start at one and
// zero denotes a missing neighbour. No root, slot, binding or operation hints.
fn adjacency(g: &Graph) -> ResultOf<Bytes> {
    if g.node_count() > 255 {
        return Err("graph row limit");
    }
    let mut nodes: Vec<_> = g.nodes().collect();
    nodes.sort();
    let mut data = Vec::with_capacity(3 * nodes.len());
    for &n in &nodes {
        let mut row = [g.in_degree(n) as u8, 0, 0];
        if g.out_degree(n) > 2 {
            return Err("graph degree limit");
        }
        for (i, v) in g.outgoing(n).iter().enumerate() {
            row[i + 1] = (nodes.binary_search(v).map_err(|_| "missing target")? + 1) as u8;
        }
        data.extend_from_slice(&row);
    }
    Bytes::new(&data).map_err(|_| "input too large")
}

fn run_network(p: &Program, g: &Graph) -> Result<Val, String> {
    p.call_export("observe_graph", &[Val::Bytes(adjacency(g)?)])
}

fn source_with_input(g: &Graph) -> String {
    // Surface literals are also WML identifiers, limited to 64 characters.
    // Supply small chunks only for the zero-argument native CLI entry.
    let data = adjacency(g).unwrap();
    let input = data
        .as_slice()
        .chunks(28)
        .map(|c| format!("bytes({})", Bytes::new(c).unwrap()))
        .reduce(|a, b| format!("byte_concat({a},{b})"))
        .unwrap();
    let (defs, _) = NETWORK_EVAL.rsplit_once("\nfn main(").unwrap();
    format!("{defs}\nfn main() -> Int {{ observe_graph({input}) }}\n")
}

fn stored_evaluator(path: &std::path::Path) -> Program {
    use binary_grammar_exp::persist;
    {
        let wml = compiler::source_to_graph(NETWORK_EVAL).unwrap();
        let world = compiler::parse_graph(&wml).unwrap();
        let mut store = Store::in_memory();
        persist::install(&mut store, &world).unwrap();
        store.save_final_state(path).unwrap();
    }
    let store = Store::open_final_state(path).unwrap();
    let world = persist::load(&store).unwrap();
    eprintln!(
        "Bina evaluator: {} nodes, {} edges, {} symbol bindings",
        world.graph.node_count(),
        world.graph.link_count(),
        store.stats().symbols
    );
    compiler::check_world(&world).unwrap()
}

#[test]
fn network_interprets_reloaded_graphs() {
    let dir = scratch_dir();
    let evaluator = stored_evaluator(&dir.join("evaluator.bnet"));
    let code = compiler::compile_package(&evaluator).unwrap();
    assert_eq!(
        code,
        compiler::compile_package(&compiler::check_source(NETWORK_EVAL).unwrap()).unwrap()
    );
    let loaded = compiler::load_compiled_package(&code).unwrap();
    for p in [&evaluator, &loaded] {
        assert_eq!(p.run(), Ok(Val::Int(0)));
        for (op, expected) in [(sum as Operation, 42), (product as Operation, 80)] {
            let g = program(op, 40, 2);
            for seed in 0..=16 {
                let path = dir.join("data.bnet");
                let s = Store::from_checkpoint(&checkpoint(&g, seed)).unwrap();
                s.save_final_state(&path).unwrap();
                drop(s);
                let saved = Store::open_final_state(&path).unwrap();
                assert_eq!(saved.stats().symbols, 0);
                assert_eq!(
                    run_network(p, saved.graph()),
                    Ok(Val::Int(expected)),
                    "seed={seed}"
                );
                std::fs::remove_file(path).unwrap();
            }
        }
    }
    std::fs::remove_file(dir.join("evaluator.bnet")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn network_agrees_with_independent_interpreter() {
    let p = compiler::check_source(NETWORK_EVAL).unwrap();
    for a in 0..=5 {
        for b in 0..=5 {
            for op in [sum as Operation, product] {
                let g = program(op, a, b);
                let v = observe(&g).unwrap();
                assert_eq!(run_network(&p, &g), Ok(Val::Int(v as i64)), "a={a}, b={b}");
            }
        }
    }
    // Both addition and multiplication commute. Check argument order separately.
    for (op, v) in [(first as Operation, 7), (second as Operation, 3)] {
        let g = program(op, 7, 3);
        for seed in 0..=4 {
            let data = Store::from_checkpoint(&checkpoint(&g, seed)).unwrap();
            assert_eq!(run_network(&p, data.graph()), Ok(Val::Int(v)));
        }
    }
}

#[test]
fn network_rejects_ambiguous_or_out_of_scope_links() {
    let p = compiler::check_source(NETWORK_EVAL).unwrap();
    let mut bad = program(sum, 1, 2);
    let entry = bad.nodes().find(|&n| bad.in_degree(n) == 0).unwrap();
    let root = target(&bad, entry).unwrap();
    let arg = bad
        .outgoing(root)
        .into_iter()
        .find(|&n| bad.exists(n, n))
        .unwrap();
    bad.disconnect(arg, arg).unwrap();
    assert_eq!(run_network(&p, &bad), Ok(Val::Int(-1)));
    bad.create_node();
    assert_eq!(run_network(&p, &bad), Ok(Val::Int(-1)));
    let mut g = Graph::new();
    let absent = g.create_node();
    let var = point(&mut g, absent, true);
    point(&mut g, var, false);
    assert_eq!(run_network(&p, &g), Ok(Val::Int(-1)));
    let extra = g.create_node();
    g.connect(var, extra).unwrap();
    assert_eq!(adjacency(&g).unwrap_err(), "graph degree limit");
    let mut g = Graph::new();
    for _ in 0..255 {
        g.create_node();
    }
    assert_eq!(adjacency(&g).unwrap().as_slice().len(), 765);
    g.create_node();
    assert_eq!(adjacency(&g).unwrap_err(), "graph row limit");
    for bytes in [
        &[][..],
        &[0, 1],
        &[0, 255, 0],
        &[0, 2, 0, 1, 0, 0],
        &[0, 2, 0, 1, 1, 0, 3],
        &vec![1; 768],
    ] {
        assert_eq!(
            p.call_export("observe_graph", &[Val::Bytes(Bytes::new(bytes).unwrap())]),
            Ok(Val::Int(-1))
        );
    }
}

#[test]
fn network_native_and_interpreted_match() {
    use std::process::Command;
    let dir = scratch_dir();
    for (operation, want) in [(sum as Operation, 42), (product, 80)] {
        let g = program(operation, 40, 2);
        let data = Store::from_checkpoint(&checkpoint(&g, 17)).unwrap();
        let text = source_with_input(data.graph());
        let p = compiler::check_source(&text).unwrap();
        let (result, stats) = p.profile_run();
        assert_eq!(result, Ok(Val::Int(want)));
        eprintln!(
            "result={want} calls={} max_depth={} expr={}",
            stats.calls, stats.max_call_depth, stats.expressions
        );
        let src = dir.join("sample.bina");
        let exe = dir.join(format!("test{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&src, text).unwrap();
        let build = Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("build")
            .arg(&src)
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        std::fs::remove_file(src).unwrap();
        let run = Command::new(&exe).current_dir(&dir).output().unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(
            String::from_utf8(run.stdout).unwrap().trim(),
            want.to_string()
        );
        std::fs::remove_file(exe).unwrap();
    }
    // The freshly created scratch directory can contain platform-specific
    // native build artifacts in addition to the executable.
    std::fs::remove_dir_all(dir).unwrap();
}

// The package adapter only installs and links Bina programs. Source text
// crosses into Bina as bytes. Neither the parser's output nor any graph
// edges pass through the Rust reference builder on the way to execution.
fn graph_compiler(dir: &std::path::Path) -> Program {
    use binary_grammar_exp::{
        packages::{PackageLock, PackageStore},
        persist,
    };
    let mut store = PackageStore::open(&dir.join("cache")).unwrap();
    let mut spec = String::from("BINA-LOCK 1\n");
    for (name, src) in [
        (
            "syntax",
            include_str!("../../../examples/bootstrap/parser_stream.bina"),
        ),
        ("machine", NETWORK_EVAL),
        (
            "output",
            include_str!("../../../examples/bootstrap/graph_emit.bina"),
        ),
        (
            "driver",
            include_str!("../../../examples/bootstrap/graph_compile.bina"),
        ),
    ] {
        let path = dir.join(format!("{name}.bnet"));
        let w = compiler::parse_graph(&compiler::source_to_graph(src).unwrap()).unwrap();
        let mut s = Store::in_memory();
        persist::install(&mut s, &w).unwrap();
        s.save_final_state(&path).unwrap();
        let hash = store.publish(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        spec.push_str(&format!("package {name} {name} 1.0.0 {hash}\n"));
    }
    spec.push_str("root app driver\ndep driver syntax syntax\ndep driver machine machine\ndep driver output output\n");
    let lock = PackageLock::parse(&spec).unwrap();
    std::fs::write(dir.join("bina.lock"), lock.encode().unwrap()).unwrap();
    store.link(&lock, None, "app").unwrap()
}

// Decode only after the Bina-to-Bina path has executed, to independently
// check every degree and edge and to exercise the real checkpoint codec.
fn graph_from_rows(bytes: &[u8]) -> Graph {
    assert!(!bytes.is_empty() && bytes.len() % 3 == 0 && bytes.len() <= 765);
    let mut graph = Graph::new();
    let ids: Vec<_> = bytes.chunks_exact(3).map(|_| graph.create_node()).collect();
    for (id, row) in ids.iter().zip(bytes.chunks_exact(3)) {
        assert_ne!(row[1], 0);
        assert_ne!(row[1], row[2]);
        for &dst in &row[1..] {
            if dst != 0 {
                graph.connect(*id, ids[usize::from(dst) - 1]).unwrap();
            }
        }
    }
    for (id, row) in ids.iter().zip(bytes.chunks_exact(3)) {
        assert_eq!(
            graph.in_degree(*id),
            usize::from(row[0]),
            "wrong in-degree at {id:?}"
        );
    }
    graph
}

#[test]
fn bina_emits_and_runs_unlabelled_arithmetic_graphs() {
    let dir = scratch_dir();
    let p = graph_compiler(&dir);
    assert_eq!(p.run(), Ok(Val::Int(42)));
    let linked = compiler::load_compiled_package(&compiler::compile_package(&p).unwrap()).unwrap();
    let evaluator = compiler::check_source(NETWORK_EVAL).unwrap();
    let input = |s: &str| Val::Bytes(Bytes::new(s.as_bytes()).unwrap());
    for (text, want) in [
        ("40+2", 42),
        ("40*2", 80),
        ("2*40", 80),
        ("0*5+3", 3),
        ("7*0", 0),
        ("2+3*4", 14),
        ("(2+3)*4", 20),
        ("2*(3+4)", 14),
        (" 2 * (3 + 4)\n", 14),
        ("(((((((((((((5)))))))))))))", 5),
        ("62", 62),
        ("0", 0),
    ] {
        let src = input(text);
        assert_eq!(
            linked.call_export("run_math", &[src.clone()]),
            Ok(Val::Int(want)),
            "{text}"
        );
        let Val::Bytes(rows) = linked.call_export("compile_math", &[src]).unwrap() else {
            panic!("expected graph")
        };
        let g = graph_from_rows(rows.as_slice());
        eprintln!("{text:?}: {} rows, result={want}", g.node_count());
        assert_eq!(observe(&g), Ok(want as usize));
        for seed in [1, 5, 17] {
            let reloaded = Store::from_checkpoint(&checkpoint(&g, seed)).unwrap();
            assert_eq!(reloaded.stats().symbols, 0);
            assert_eq!(
                run_network(&evaluator, reloaded.graph()),
                Ok(Val::Int(want))
            );
        }
    }
    for bad in [
        "",
        "  ",
        "2+",
        "x",
        "2-1",
        "1 2",
        "(7",
        "7)",
        "2**3",
        "100",
        "63",
        "40+40",
        &"(".repeat(49),
    ] {
        let src = input(bad);
        assert_eq!(
            p.call_export("compile_math", &[src.clone()]),
            Ok(input("")),
            "{bad:?}"
        );
        assert_eq!(
            p.call_export("run_math", &[src]),
            Ok(Val::Int(-1)),
            "{bad:?}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn arithmetic_graph_pipeline_runs_without_the_package_store() {
    use std::process::Command;
    let dir = scratch_dir();
    drop(graph_compiler(&dir));
    let exe = dir.join(format!("math{}", std::env::consts::EXE_SUFFIX));
    let cache = dir.join("cache");
    let lock = dir.join("bina.lock");
    let build = Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("package-build-linked")
        .arg(&cache)
        .arg(&lock)
        .arg("app")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    std::fs::remove_dir_all(cache).unwrap();
    std::fs::remove_file(lock).unwrap();
    let run = Command::new(&exe).current_dir(&dir).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");
    std::fs::remove_dir_all(dir).unwrap();
}
