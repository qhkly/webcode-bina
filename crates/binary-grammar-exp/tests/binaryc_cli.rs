use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
fn invoke(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bina"))
        .args(args)
        .output()
        .unwrap()
}
fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).trim().to_owned()
}
fn ok(args: &[&str]) -> Output {
    let o = invoke(args);
    assert!(
        o.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    o
}
fn dir() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // Wall-clock resolution may be coarser than nanoseconds on macOS.
    loop {
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let d =
            std::env::temp_dir().join(format!("bpl-{}-{timestamp}-{sequence}", std::process::id()));
        match fs::create_dir(&d) {
            Ok(()) => return d,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("cannot create test directory {d:?}: {e}"),
        }
    }
}
#[test]
fn parallel_test_directories_are_unique() {
    let paths: Vec<_> = (0..8)
        .map(|_| std::thread::spawn(|| (0..32).map(|_| dir()).collect::<Vec<_>>()))
        .collect::<Vec<_>>()
        .into_iter()
        .flat_map(|thread| thread.join().unwrap())
        .collect();
    let unique: std::collections::HashSet<_> = paths.iter().collect();
    assert_eq!(unique.len(), 256);
    for path in paths {
        fs::remove_dir(path).unwrap();
    }
}
fn source(d: &Path, s: &str) -> String {
    let p = d.join("test.bina");
    fs::write(&p, s).unwrap();
    p.to_str().unwrap().to_owned()
}
#[test]
fn typed_graph_and_native_agree() {
    let d = dir();
    let p = source(
        &d,
        "fn main() -> Int { if 2 * 3 == 6 { 40 + 2 } else { 0 } }",
    );
    assert_eq!(out(&ok(&["check", &p])), "OK: Int");
    assert_eq!(out(&ok(&["run", &p])), "42");
    let w = d.join("world.wml");
    fs::write(&w, ok(&["graph", &p]).stdout).unwrap();
    let store = d.join("graph");
    let store = store.to_str().unwrap();
    ok(&["store", w.to_str().unwrap(), store]);
    fs::remove_file(w).unwrap();
    fs::remove_file(p).unwrap();
    assert_eq!(out(&ok(&["run", store])), "42");
    let exe = d.join(if cfg!(windows) { "hello.exe" } else { "hello" });
    ok(&["build", store, exe.to_str().unwrap()]);
    let result = Command::new(&exe).output().unwrap();
    assert!(result.status.success());
    assert_eq!(out(&result), "42");
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn check_source_reports_proven_locations_and_preserves_cli_contract() {
    let d = dir();
    let p = source(&d, "fn okay()->Bool { true }\r\nfn main()->Int {\r\n    true\r\n}\r\n");
    let result = invoke(&["check", &p]);
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    let expected = format!("bina: type error: function return type\n  --> {p}:3:5");
    assert_eq!(String::from_utf8_lossy(&result.stderr).trim(), expected);

    let utf8 = "fn main()->Int { let label:Bytes=\"茶😀\"; let n:Int=true; n }";
    let p = source(&d, utf8);
    let column = utf8[..utf8.find("true").unwrap()].chars().count() + 1;
    let result = invoke(&["check", &p]);
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&result.stderr).trim(),
        format!("bina: type error: variable initializer\n  --> {p}:1:{column}"));

    // The machine contract remains JSON on stdout and the plain error on stderr.
    let result = invoke(&["check-json", &p]);
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&result.stderr).trim(),
        "bina: type error: variable initializer");
    assert!(out(&result).contains(&format!("\"start_column\":{column},")));
    assert!(out(&result).contains("\"ok\":false,"));

    // No source span is known for a source-independent error.
    let p = source(&d, "fn helper()->Int {42}");
    let result = invoke(&["check", &p]);
    assert_eq!(result.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&result.stderr).contains("-->"));

    let p = source(&d, "fn main()->Int { 42 }");
    assert_eq!(out(&ok(&["check", &p])), "OK: Int");
    assert_eq!(out(&ok(&["run", &p])), "42");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn bad_types_and_syntax_are_rejected_before_execution() {
    let d = dir();
    for s in [
        "fn main() -> Int { true + 1 }",
        "fn main() -> Int { true }",
        "fn main() -> Bool { if 1 { true } else { false } }",
        "fn main() -> Int { if true { 1 } else { false } }",
        "fn main() -> Int { 2 } extra",
    ] {
        let p = source(&d, s);
        let exe = d.join("not-built");
        assert!(!invoke(&["check", &p]).status.success(), "{s}");
        assert!(!invoke(&["build", &p, exe.to_str().unwrap()])
            .status
            .success());
        assert!(!exe.exists());
    }
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn runtime_overflow_and_lazy_condition() {
    let d = dir();
    let p = source(&d, "fn main() -> Int { 9223372036854775807 + 1 }");
    ok(&["check", &p]);
    assert!(!invoke(&["run", &p]).status.success());
    let exe = d.join(if cfg!(windows) {
        "overflow.exe"
    } else {
        "overflow"
    });
    ok(&["build", &p, exe.to_str().unwrap()]);
    assert!(!Command::new(&exe).output().unwrap().status.success());
    let p = source(
        &d,
        "fn main() -> Int { if true { -9223372036854775808 } else { 9223372036854775807 + 1 } }",
    );
    assert_eq!(out(&ok(&["run", &p])), "-9223372036854775808");
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn graph_rejects_cycle_conflict_and_scoped_instruction() {
    let d = dir();
    let p = source(&d, "fn main() -> Int { 1 + 2 }");
    let g = out(&ok(&["graph", &p]));
    let w = d.join("bad.wml");
    for x in [
        "fact extra: main body main",
        "fact extra: main body main scope main",
        "fact extra not: main body main",
    ] {
        fs::write(&w, format!("{g}\n{x}\n")).unwrap();
        assert!(
            !invoke(&["check", w.to_str().unwrap()]).status.success(),
            "{x}"
        );
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn lexical_bindings_and_shadowing_survive_graph_storage() {
    let d = dir();
    let p = source(
        &d,
        "fn main() -> Int { let x: Int = 40; let y: Int = (let x: Int = 2; x); x + y }",
    );
    assert_eq!(out(&ok(&["run", &p])), "42");
    let store = d.join("store");
    let store = store.to_str().unwrap();
    ok(&["store", &p, store]);
    fs::remove_file(&p).unwrap();
    assert_eq!(out(&ok(&["run", store])), "42");
    let exe = d.join(if cfg!(windows) { "vars.exe" } else { "vars" });
    ok(&["build", store, exe.to_str().unwrap()]);
    assert_eq!(out(&Command::new(&exe).output().unwrap()), "42");
    // Human names do not act as global graph operation identities.
    let p = source(&d, "fn main() -> Int { let body: Int = 42; body }");
    assert_eq!(out(&ok(&["run", &p])), "42");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn lexical_and_type_errors_fail_closed() {
    let d = dir();
    for s in [
        "fn main() -> Int { let x: Int = true; x }",
        "fn main() -> Int { let x: Int = x; x }",
        "fn main() -> Int { (let x: Int = 2; x) + x }",
        "fn main() -> Int { let x: Bool = true; x + 1 }",
    ] {
        let p = source(&d, s);
        assert!(!invoke(&["check", &p]).status.success(), "{s}");
    }
    let p = source(&d, "fn main() -> Int { let x: Int = 42; x }");
    let g = out(&ok(&["graph", &p]));
    // Change the entry to the reference, bypassing the declaration.
    let r = g
        .lines()
        .find(|s| s.ends_with(" op refop"))
        .unwrap()
        .split_whitespace()
        .nth(2)
        .unwrap();
    let g = g
        .lines()
        .map(|s| {
            if s.contains(": main body ") {
                format!("fact forged: main body {r}")
            } else {
                s.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let w = d.join("forged.wml");
    fs::write(&w, g).unwrap();
    let result = invoke(&["check", w.to_str().unwrap()]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("outside lexical scope"));
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn functions_and_ordered_arguments_survive_persistence() {
    let d = dir();
    let p = source(&d, "fn main() -> Int { let a: Int = 50; difference(a, 8) + difference(4, 4) } fn difference(a: Int, b: Int) -> Int { a - b }");
    assert_eq!(out(&ok(&["check", &p])), "OK: Int");
    assert_eq!(out(&ok(&["run", &p])), "42");
    let store = d.join("store");
    let store = store.to_str().unwrap();
    ok(&["store", &p, store]);
    fs::remove_file(p).unwrap();
    assert_eq!(out(&ok(&["run", store])), "42");
    let exe = d.join(if cfg!(windows) {
        "functions.exe"
    } else {
        "functions"
    });
    ok(&["build", store, exe.to_str().unwrap()]);
    let result = Command::new(&exe).output().unwrap();
    assert!(result.status.success());
    assert_eq!(out(&result), "42");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn shared_compiler_api_checks_independent_call_frames() {
    use binary_grammar_exp::compiler::{
        check_source, check_world, parse_graph, source_to_graph, Ty, Val,
    };
    let s = "fn twice(x: Int) -> Int { x + x } fn inc(x: Int) -> Int { x + 1 } fn main() -> Int { let x: Int = 20; twice(inc(x)) }";
    let a = check_source(s).unwrap();
    let graph = source_to_graph(s).unwrap();
    let b = check_world(&parse_graph(&graph).unwrap()).unwrap();
    assert_eq!(a.ty(), Ty::Int);
    assert_eq!(a.run().unwrap(), Val::Int(42));
    assert_eq!(b.run().unwrap(), Val::Int(42));
    assert_eq!(a.emit_rust(), b.emit_rust());
    assert_eq!(
        check_source("fn yes() -> Bool { true } fn main() -> Bool { yes() }")
            .unwrap()
            .run()
            .unwrap(),
        Val::Bool(true)
    );
    assert_eq!(
        check_source("fn main() -> Int { f(10, f(12, 20)) } fn f(a: Int, b: Int) -> Int { a + b }")
            .unwrap()
            .run()
            .unwrap(),
        Val::Int(42)
    );
}

#[test]
fn function_type_arity_and_scope_errors_are_rejected() {
    use binary_grammar_exp::compiler::check_source;
    for s in [
        "fn main() -> Int { f(true) } fn f(a: Int) -> Int { a }",
        "fn main() -> Int { f() } fn f(a: Int) -> Int { a }",
        "fn main() -> Int { f(1,2) } fn f(a: Int) -> Int { a }",
        "fn main() -> Int { 0 } fn f(a: Int) -> Bool { a }",
        "fn main() -> Int { let x: Int = 1; f() } fn f() -> Int { x }",
        "fn main() -> Int { missing() }",
        "fn main() -> Int { 0 } fn f(x: Int,x: Int) -> Int { x }",
    ] {
        assert!(check_source(s).is_err(), "accepted: {s}");
    }
}

#[test]
fn malformed_function_graph_does_not_bypass_scope_or_order() {
    use binary_grammar_exp::compiler::{check_world, parse_graph, source_to_graph};
    let g = source_to_graph("fn main() -> Int { f(42) } fn f(x: Int) -> Int { x }").unwrap();
    // Replace a list's next link with a self-loop, without relying on textual source checks.
    let line = g
        .lines()
        .find(|s| s.contains(" next_role nil_list"))
        .unwrap();
    let id = line.split_whitespace().nth(2).unwrap();
    let bad = g.replace(line, &format!("fact forged: {id} next_role {id}"));
    assert!(check_world(&parse_graph(&bad).unwrap()).is_err());
    // Conflicting target facts cannot silently select a callee.
    let line = g.lines().find(|s| s.contains(" target_role fn_f")).unwrap();
    let id = line.split_whitespace().nth(2).unwrap();
    let bad = format!("{g}\nfact forged: {id} target_role main\n");
    assert!(check_world(&parse_graph(&bad).unwrap()).is_err());
}

#[test]
fn recursive_calls_from_persisted_graph_match_native() {
    let d = dir();
    let p=source(&d,"fn main() -> Int { fact(5) } fn fact(n: Int) -> Int { if n == 0 { 1 } else { n * fact(n - 1) } }");
    let store = d.join("store");
    let store = store.to_str().unwrap();
    ok(&["store", &p, store]);
    fs::remove_file(p).unwrap();
    assert_eq!(out(&ok(&["run", store])), "120");
    let exe = d.join(if cfg!(windows) {
        "recursive.exe"
    } else {
        "recursive"
    });
    ok(&["build", store, exe.to_str().unwrap()]);
    let result = Command::new(&exe).output().unwrap();
    assert!(result.status.success());
    assert_eq!(out(&result), "120");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn mutual_recursion_and_compile_size() {
    use binary_grammar_exp::compiler::{check_source, Val};
    let p=check_source("fn main() -> Bool { even(10) } fn even(n: Int) -> Bool { if n == 0 { true } else { odd(n - 1) } } fn odd(n: Int) -> Bool { if n == 0 { false } else { even(n - 1) } }").unwrap();
    assert_eq!(p.run().unwrap(), Val::Bool(true));
    assert_eq!(p.emit_rust().matches("fn function_").count(), 2);
    assert!(p.emit_rust().len() < 2500);
}

#[test]
fn recursive_depth_and_total_calls_are_bounded_in_both_engines() {
    let d = dir();
    for (i,s) in [
        "fn main() -> Int { f(32) } fn f(n: Int) -> Int { if n == 0 { 0 } else { f(n - 1) } }",
        "fn main() -> Int { f(13) } fn f(n: Int) -> Int { if n == 0 { 1 } else { f(n - 1) + f(n - 1) } }",
    ].iter().enumerate(){
        let p=source(&d,s);
        ok(&["check",&p]);
        let r=invoke(&["run",&p]);
        assert!(!r.status.success());
        assert!(String::from_utf8_lossy(&r.stderr).contains("call budget exceeded"));
        let exe=d.join(format!("budget{i}{}",if cfg!(windows){".exe"}else{""}));
        ok(&["build",&p,exe.to_str().unwrap()]);
        let r=Command::new(&exe).output().unwrap();
        assert!(!r.status.success());
        assert!(String::from_utf8_lossy(&r.stderr).contains("call budget exceeded"));
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn last_permitted_recursive_frame_succeeds() {
    use binary_grammar_exp::compiler::{check_source, Val};
    let p = check_source(
        "fn main() -> Int { f(31) } fn f(n: Int) -> Int { if n == 0 { 42 } else { f(n - 1) } }",
    )
    .unwrap();
    assert_eq!(p.run().unwrap(), Val::Int(42));
}

#[test]
fn order_rules_are_bina_programs_and_graphs() {
    use binary_grammar_exp::compiler::{check_source, Val};
    let order_source = include_str!("../../../examples/order-system/order.bina");
    let rules = order_source.split("fn main()").next().unwrap();
    for (expr, want) in [
        ("order_total(1999,3,10)", Val::Int(5997)),
        ("order_total(1999,11,10)", Val::Int(-1)),
        ("order_total(1999,0,10)", Val::Int(-1)),
        ("order_total(-1,3,10)", Val::Int(-1)),
        ("remaining_stock(3,10)", Val::Int(7)),
        ("remaining_stock(11,10)", Val::Int(-1)),
        ("can_pay(5997,5997,true)", Val::Bool(true)),
        ("can_pay(5997,5996,true)", Val::Bool(false)),
        ("can_pay(5997,5997,false)", Val::Bool(false)),
        ("can_cancel(true,true)", Val::Bool(false)),
        ("can_cancel(true,false)", Val::Bool(true)),
    ] {
        let ty = match want {
            Val::Int(_) => "Int",
            Val::Bool(_) => "Bool",
            Val::Bytes(_) => "Bytes",
            Val::Ref(_) => "Ref",
        };
        let program = check_source(&format!("{rules} fn main() -> {ty} {{ {expr} }}")).unwrap();
        assert_eq!(program.run().unwrap(), want, "{expr}");
    }
    let d = dir();
    let p = source(&d, order_source);
    let store = d.join("order-graph");
    let store = store.to_str().unwrap();
    ok(&["store", &p, store]);
    fs::remove_file(p).unwrap();
    assert_eq!(out(&ok(&["run", store])), "5997");
    let exe = d.join(if cfg!(windows) { "order.exe" } else { "order" });
    ok(&["build", store, exe.to_str().unwrap()]);
    let r = Command::new(&exe).output().unwrap();
    assert!(r.status.success());
    assert_eq!(out(&r), "5997");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn comparison_types_and_short_circuit() {
    use binary_grammar_exp::compiler::{check_source, Val};
    for e in ["true < false", "1 && 2", "1 == true", "true >= 1"] {
        assert!(check_source(&format!("fn main() -> Bool {{ {e} }}")).is_err());
    }
    let d = dir();
    for (i, expr) in [
        "false && boom()",
        "true || boom()",
        "1 + 2 * 3 == 7 && 4 >= 4 || false",
        "4 <= 4 && 3 != 4 && 4 < 5 && 5 > 4",
    ]
    .iter()
    .enumerate()
    {
        let s = format!("fn main() -> Bool {{ {expr} }} fn boom() -> Bool {{ boom() }}");
        let expected = if i == 0 {
            Val::Bool(false)
        } else {
            Val::Bool(true)
        };
        assert_eq!(check_source(&s).unwrap().run().unwrap(), expected);
        let p = source(&d, &s);
        let exe = d.join(format!(
            "boolean{i}{}",
            if cfg!(windows) { ".exe" } else { "" }
        ));
        ok(&["build", &p, exe.to_str().unwrap()]);
        let r = Command::new(exe).output().unwrap();
        assert!(r.status.success());
        assert_eq!(out(&r), if i == 0 { "false" } else { "true" });
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn debugger_suspends_real_frames_and_resumes_without_replay() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    let d = dir();
    let source = source(&d, "fn helper(x: Int) -> Int { let y: Int = x + 2; y * 3 } fn main() -> Int { let base: Int = 5; helper(base) + 1 }");
    let graph = d.join("debug.bnet");
    ok(&["store-file", &source, graph.to_str().unwrap()]);
    let before = fs::read(&graph).unwrap();
    assert_eq!(out(&ok(&["run", graph.to_str().unwrap()])), "22");
    let spawn = || {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("debug-session")
            .arg(&graph)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let mut child = spawn();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    fn line(output: &mut impl BufRead) -> String {
        let mut line = String::new();
        assert_ne!(output.read_line(&mut line).unwrap(), 0, "debugger closed");
        line.trim().to_owned()
    }
    fn ask(input: &mut impl Write, output: &mut impl BufRead, cmd: &str) -> String {
        writeln!(input, "{cmd}").unwrap();
        input.flush().unwrap();
        line(output)
    }
    assert!(line(&mut output).starts_with("STOP 1 entry 1 - let "));
    let list = ask(&mut input, &mut output, "functions 0");
    assert!(list.starts_with("OK functions "));
    let ids: Vec<_> = list.split_whitespace().skip(4).map(str::to_owned).collect();
    assert!(!ids.is_empty());
    for id in &ids {
        assert_eq!(
            ask(&mut input, &mut output, &format!("break {id}")),
            "OK breakpoint"
        );
    }
    assert_eq!(
        ask(&mut input, &mut output, "break 0"),
        "ERR unknown function ID"
    );
    let stop = ask(&mut input, &mut output, "continue");
    let parts: Vec<_> = stop.split_whitespace().collect();
    assert_eq!(parts[2], "breakpoint");
    assert_eq!(parts[3], "2");
    let helper = parts[4].to_owned();
    let stack = ask(&mut input, &mut output, "stack");
    assert!(stack.contains("0:-:1"));
    assert!(stack.contains(&format!("1:{helper}:1")));
    let caller = ask(&mut input, &mut output, "vars 0 0");
    let callee = ask(&mut input, &mut output, "vars 1 0");
    assert!(caller.ends_with("=5"));
    assert!(callee.ends_with("=5"));
    assert_eq!(
        ask(&mut input, &mut output, "vars 99 0"),
        "ERR invalid frame or offset"
    );
    let step = ask(&mut input, &mut output, "step");
    assert!(step.starts_with("STOP "));
    assert!(step.contains(" step 2 "));
    // Real lexical binding becomes visible only after its initializer.
    let mut saw_local = false;
    for _ in 0..12 {
        let vars = ask(&mut input, &mut output, "vars 1 0");
        if vars.contains("=7") {
            saw_local = true;
            break;
        }
        let stop = ask(&mut input, &mut output, "step");
        assert!(stop.contains(" step 2 "), "{stop}");
    }
    assert!(saw_local);
    let returned = ask(&mut input, &mut output, "out");
    assert!(returned.contains(" step 1 "), "{returned}");
    assert_eq!(ask(&mut input, &mut output, "continue"), "END value 22");
    assert!(child.wait().unwrap().success());

    let mut child = spawn();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    assert!(line(&mut output).starts_with("STOP 1 "));
    for _ in 0..4 {
        let stop = ask(&mut input, &mut output, "step");
        if stop.contains(" 1 - call ") {
            break;
        }
    }
    // Keep stepping over from the caller through the complete callee.
    let mut finished = false;
    for _ in 0..12 {
        let stop = ask(&mut input, &mut output, "next");
        if stop == "END value 22" {
            finished = true;
            break;
        }
        assert!(stop.contains(" step 1 "), "{stop}");
    }
    assert!(finished);
    assert!(child.wait().unwrap().success());
    let mut child = spawn();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    assert!(line(&mut output).starts_with("STOP 1 "));
    assert_eq!(ask(&mut input, &mut output, "quit"), "END aborted");
    assert!(child.wait().unwrap().success());
    let mut child = spawn();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    assert!(line(&mut output).starts_with("STOP 1 "));
    drop(child.stdin.take());
    assert_eq!(line(&mut output), "END aborted");
    assert!(child.wait().unwrap().success());
    assert_eq!(fs::read(&graph).unwrap(), before);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn debugger_locates_exact_graph_node_and_innermost_runtime_fault() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    let d = dir();
    let src = source(
        &d,
        "fn overflow(x: Int) -> Int { x + 1 } fn main() -> Int { overflow(9223372036854775807) }",
    );
    let graph = d.join("overflow.bnet");
    ok(&["store-file", &src, graph.to_str().unwrap()]);
    let before = fs::read(&graph).unwrap();
    let spawn = || {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("debug-session-v2")
            .arg(&graph)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    fn line(out: &mut impl BufRead) -> String {
        let mut line = String::new();
        assert_ne!(out.read_line(&mut line).unwrap(), 0);
        line.trim().to_owned()
    }
    fn ask(input: &mut impl Write, out: &mut impl BufRead, cmd: &str) -> String {
        writeln!(input, "{cmd}").unwrap();
        input.flush().unwrap();
        line(out)
    }
    let mut child = spawn();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let start = line(&mut output);
    let fields = start.split_whitespace().collect::<Vec<_>>();
    assert_eq!(fields.len(), 8);
    assert_eq!(fields[5], "call");
    let root = fields[7];
    assert_eq!(
        ask(&mut input, &mut output, "location"),
        format!("OK location {root}")
    );
    let nodes = ask(&mut input, &mut output, "nodes 0");
    assert!(nodes.contains(&format!("{root}:call")));
    let failing = nodes
        .split_whitespace()
        .skip(4)
        .find_map(|item| item.strip_suffix(":binary"))
        .unwrap()
        .to_owned();
    assert_ne!(failing, root);
    assert_eq!(
        ask(&mut input, &mut output, "break-node 0"),
        "ERR unknown expression node ID"
    );
    assert_eq!(
        ask(&mut input, &mut output, &format!("break-node {failing}")),
        "OK breakpoint"
    );
    let stopped = ask(&mut input, &mut output, "continue");
    let fields = stopped.split_whitespace().collect::<Vec<_>>();
    assert_eq!(fields[2], "breakpoint");
    assert_eq!(fields[3], "2");
    assert_eq!(fields[5], "binary");
    assert_eq!(fields[7], failing);
    let function = fields[4];
    assert!(ask(&mut input, &mut output, "vars 1 0").ends_with("=9223372036854775807"));
    assert_eq!(
        ask(&mut input, &mut output, "continue"),
        format!("END error {failing} {function} 2 integer overflow")
    );
    assert!(!child.wait().unwrap().success());
    let mut child = spawn();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    assert!(line(&mut output).starts_with("STOP 1 entry"));
    assert_eq!(
        ask(&mut input, &mut output, &format!("break-node {failing}")),
        "OK breakpoint"
    );
    assert_eq!(
        ask(&mut input, &mut output, &format!("clear-node {failing}")),
        "OK breakpoint"
    );
    assert!(ask(&mut input, &mut output, "continue").starts_with(&format!("END error {failing} ")));
    assert!(!child.wait().unwrap().success());
    assert_eq!(fs::read(&graph).unwrap(), before);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn network_and_profile_measure_exact_snapshot_without_editing() {
    use sha2::{Digest, Sha256};
    let d = dir();
    let src=source(&d,"fn helper(x: Int) -> Int { let y: Int = x + 2; y * 3 } fn main() -> Int { let base: Int = 5; helper(base) + 1 }");
    let graph = d.join("profile.bnet");
    ok(&["store-file", &src, graph.to_str().unwrap()]);
    let path = graph.to_str().unwrap();
    let before = fs::read(&graph).unwrap();
    let digest = format!("{:x}", Sha256::digest(&before));
    let graph_info = out(&ok(&["inspect", path]));
    let first = graph_info.lines().next().unwrap();
    let (nodes, links) = first.split_once(" links=").unwrap();
    let nodes = nodes.strip_prefix("nodes=").unwrap();
    let network = out(&ok(&["network-stats", path]));
    assert_eq!(network,format!("BINA-NETWORK-STATS 1\nsha256 {digest}\nsnapshot_bytes {}\nnodes {nodes}\nlinks {links}",before.len()));
    let profile = out(&ok(&["profile-run", path]));
    assert!(profile.starts_with(&network));
    assert!(profile.contains("\ncalls 1\nmax_call_depth 1\npeak_live_bindings 3\n"));
    let expression_count: usize = profile
        .lines()
        .find_map(|l| l.strip_prefix("expressions "))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(expression_count, 13);
    assert!(profile.ends_with("result 22\nstatus passed"));
    let visits: u64 = profile
        .lines()
        .filter_map(|l| l.strip_prefix("hot_node "))
        .map(|l| l.split_whitespace().last().unwrap().parse::<u64>().unwrap())
        .sum();
    assert_eq!(visits, expression_count as u64);
    assert_eq!(fs::read(&graph).unwrap(), before);
    assert!(!invoke(&["profile-run", &src]).status.success());
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn profile_counts_only_executed_branches_and_keeps_failure_metrics() {
    use binary_grammar_exp::compiler;
    let p = compiler::check_source(
        "fn f(n: Int) -> Int { if n == 0 { 0 } else { f(n - 1) + 1 } } fn main() -> Int { f(3) }",
    )
    .unwrap();
    let (result, stats) = p.profile_run();
    assert_eq!(result.unwrap(), compiler::Val::Int(3));
    assert_eq!(stats.calls, 4);
    assert_eq!(stats.max_call_depth, 4);
    assert_eq!(stats.peak_live_bindings, 4);
    assert_eq!(stats.node_visits.values().sum::<u64>(), stats.expressions);
    assert!(stats.node_visits.values().any(|n| *n == 4));

    let p = compiler::check_source("fn main() -> Bool { false && (9223372036854775807 + 1 == 0) }")
        .unwrap();
    let (result, stats) = p.profile_run();
    assert_eq!(result.unwrap(), compiler::Val::Bool(false));
    assert_eq!(stats.expressions, 2);
    assert_eq!(stats.calls, 0);
    assert_eq!(stats.peak_live_bindings, 0);
    assert_eq!(stats.node_visits.len(), 2);

    let d = dir();
    let src = source(
        &d,
        "fn overflow(x: Int) -> Int { x + 1 } fn main() -> Int { overflow(9223372036854775807) }",
    );
    let graph = d.join("error.bnet");
    ok(&["store-file", &src, graph.to_str().unwrap()]);
    let failed = invoke(&["profile-run", graph.to_str().unwrap()]);
    assert!(!failed.status.success());
    let report = out(&failed);
    assert!(report.contains("\ncalls 1\nmax_call_depth 1\npeak_live_bindings 1\n"));
    assert!(report.ends_with("error integer overflow\nstatus failed"));
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn network_diff_pages_are_pinned_to_exact_physical_snapshots() {
    use binary_core::NodeId;
    use binary_storage::{ChangeSet, Op, Store};
    use sha2::{Digest, Sha256};
    let d = dir();
    let a = d.join("before.bnet");
    let b = d.join("after.bnet");
    let mut store = Store::in_memory();
    let mut initial = ChangeSet::new();
    initial.push(Op::CreateNode(NodeId(1)));
    initial.push(Op::CreateNode(NodeId(2)));
    initial.push(Op::Connect(NodeId(1), NodeId(2)));
    initial.push(Op::BindSymbol("old".into(), NodeId(2)));
    store.commit(&initial).unwrap();
    store.save_final_state_if_unchanged(&a, None).unwrap();
    let mut changes = ChangeSet::new();
    changes.push(Op::UnbindSymbol("old".into()));
    changes.push(Op::Disconnect(NodeId(1), NodeId(2)));
    changes.push(Op::RemoveNode(NodeId(2)));
    changes.push(Op::CreateNode(NodeId(3)));
    changes.push(Op::Connect(NodeId(3), NodeId(1)));
    changes.push(Op::BindSymbol("new".into(), NodeId(3)));
    store.commit(&changes).unwrap();
    store.save_final_state_if_unchanged(&b, None).unwrap();
    let before = fs::read(&a).unwrap();
    let after = fs::read(&b).unwrap();
    let ad = format!("{:x}", Sha256::digest(&before));
    let bd = format!("{:x}", Sha256::digest(&after));
    let a = a.to_str().unwrap();
    let b = b.to_str().unwrap();
    let first = out(&ok(&["network-diff", a, b, "-", "-", "0", "2"]));
    assert!(first.starts_with("BINA-NETWORK-DIFF 1\n"));
    assert!(first.contains(&format!("before {ad} {} 2 1 3 1", before.len())));
    assert!(first.contains(&format!("after {bd} {} 2 1 4 1", after.len())));
    assert!(first.ends_with("counts 1 1 1 1 1 1\npage 0 2 6\nnode removed 2\nnode added 3"));
    let second = out(&ok(&["network-diff", a, b, &ad, &bd, "2", "2"]));
    assert!(second.ends_with("page 2 2 6\nlink removed 1 2\nlink added 3 1"));
    let third = out(&ok(&["network-diff", a, b, &ad, &bd, "4", "2"]));
    assert!(third.ends_with(&format!(
        "page 4 2 6\nsymbol added 3 {:x}\nsymbol removed 2 {:x}",
        Sha256::digest(b"new"),
        Sha256::digest(b"old")
    )));
    let empty = out(&ok(&["network-diff", a, a, "-", "-", "0", "32"]));
    assert!(empty.ends_with("counts 0 0 0 0 0 0\npage 0 32 0"));
    let end = out(&ok(&["network-diff", a, b, &ad, &bd, "6", "2"]));
    assert!(end.ends_with("page 6 2 6"));
    assert!(!invoke(&["network-diff", a, b, "-", "-", "2", "2"])
        .status
        .success());
    assert!(!invoke(&["network-diff", a, b, &ad, &ad, "2", "2"])
        .status
        .success());
    assert!(!invoke(&["network-diff", a, b, &ad, &bd, "0", "33"])
        .status
        .success());
    assert_eq!(fs::read(a).unwrap(), before);
    assert_eq!(fs::read(b).unwrap(), after);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn system_profile_reports_os_counters_and_preserves_legacy_protocol() {
    let d = dir();
    let src = source(
        &d,
        "fn f(n: Int) -> Int { if n == 0 { 0 } else { f(n - 1) + 1 } } fn main() -> Int { f(20) }",
    );
    let graph = d.join("system.bnet");
    ok(&["store-file", &src, graph.to_str().unwrap()]);
    let path = graph.to_str().unwrap();
    let before = fs::read(&graph).unwrap();
    let legacy = out(&ok(&["profile-run", path]));
    assert!(!legacy.contains("BINA-PROCESS-USAGE"));
    assert!(legacy.ends_with("result 20\nstatus passed"));
    let measured = invoke(&["profile-system", path]);
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        assert!(
            measured.status.success(),
            "{}",
            String::from_utf8_lossy(&measured.stderr)
        );
        let report = out(&measured);
        let (prefix, os) = report.split_once("BINA-PROCESS-USAGE 1\n").unwrap();
        assert!(prefix.contains("\ncalls 21\nmax_call_depth 21\npeak_live_bindings 21\n"));
        let number = |key: &str| {
            os.lines()
                .find_map(|l| l.strip_prefix(key))
                .unwrap()
                .parse::<u64>()
                .unwrap()
        };
        assert!(os.starts_with(&format!("platform {}\n", std::env::consts::OS)));
        let user = number("cpu_user_us ");
        let system = number("cpu_system_us ");
        assert!(user.checked_add(system).is_some());
        let base = number("peak_rss_before_bytes ");
        let peak = number("peak_rss_after_bytes ");
        assert!(base > 0 && peak >= base);
        assert!(os.ends_with("result 20\nstatus passed"));
        assert_eq!(
            legacy.lines().take(5).collect::<Vec<_>>(),
            report.lines().take(5).collect::<Vec<_>>()
        );
        let src = source(&d, "fn main() -> Int { 9223372036854775807 + 1 }");
        let failed = d.join("failed.bnet");
        ok(&["store-file", &src, failed.to_str().unwrap()]);
        let measured = invoke(&["profile-system", failed.to_str().unwrap()]);
        assert!(!measured.status.success());
        let report = out(&measured);
        assert!(report.contains("BINA-PROCESS-USAGE 1\n"));
        assert!(report.ends_with("error integer overflow\nstatus failed"));
    } else {
        assert!(!measured.status.success());
        assert!(measured.stdout.is_empty());
        assert!(String::from_utf8_lossy(&measured.stderr)
            .contains("currently supports macOS and Linux only"));
    }
    assert_eq!(fs::read(&graph).unwrap(), before);
    fs::remove_dir_all(d).unwrap();
}
