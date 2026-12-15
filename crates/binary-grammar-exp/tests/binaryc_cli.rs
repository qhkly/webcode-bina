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
