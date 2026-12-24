use binary_grammar_exp::compiler::{self, Val};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
static SERIAL: AtomicUsize = AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "bina-div-test-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bina"))
        .args(args)
        .output()
        .unwrap()
}
fn native(dir: &Temp, i: usize, src: &str) -> (Output, Output) {
    let p = dir.0.join(format!("case-{i}.bina"));
    fs::write(&p, src).unwrap();
    let run = cli(&["run", p.to_str().unwrap()]);
    let exe = dir.0.join(format!(
        "case-{i}{}",
        if cfg!(windows) { ".exe" } else { "" }
    ));
    let build = cli(&["build", p.to_str().unwrap(), exe.to_str().unwrap()]);
    assert!(
        build.status.success(),
        "build {src}: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let compiled = Command::new(exe).output().unwrap();
    (run, compiled)
}
fn check_valid(src: &str, expected: Val, dir: &Temp, i: usize) {
    let program = compiler::check_source(src).unwrap();
    assert_eq!(program.run().unwrap(), expected);
    let package = compiler::compile_package(&program).unwrap();
    assert_eq!(
        compiler::load_compiled_package(&package)
            .unwrap()
            .run()
            .unwrap(),
        expected
    );
    assert_eq!(
        compiler::check_source_diagnostic(src)
            .unwrap()
            .run()
            .unwrap(),
        expected
    );
    let (interpret, compiled) = native(dir, i, src);
    for result in [interpret, compiled] {
        assert!(
            result.status.success(),
            "{src}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&result.stdout).trim(),
            expected.to_string()
        );
    }
}
#[test]
fn division_remainder_signed_precedence_and_native() {
    let d = Temp::new();
    for (i, (expr, value)) in [
        ("7/2", 3),
        ("7%2", 1),
        ("(0-7)/2", -3),
        ("(0-7)%2", -1),
        ("7/(0-2)", -3),
        ("7%(0-2)", 1),
        ("(0-7)/(0-2)", 3),
        ("(0-7)%(0-2)", -1),
        ("2+12/3*2%5", 5),
        ("20/3/2", 3),
        ("0%7", 0),
        ("9223372036854775807/1", i64::MAX),
        ("((0-9223372036854775807)-1)/1", i64::MIN),
        ("((0-9223372036854775807)-1)%1", 0),
        ("if false {7/0} else {42}", 42),
    ]
    .into_iter()
    .enumerate()
    {
        check_valid(&format!("fn main()->Int{{{expr}}}"), Val::Int(value), &d, i);
    }
    check_valid(
        include_str!("../../../examples/collections/primes.bina"),
        Val::Bool(true),
        &d,
        20,
    );
}
#[test]
fn division_errors_and_unsupported_backends_fail_closed() {
    let d = Temp::new();
    for (i, (expr, message)) in [
        ("7/0", "integer division by zero"),
        ("7%0", "integer division by zero"),
        ("((0-9223372036854775807)-1)/(0-1)", "integer overflow"),
        ("((0-9223372036854775807)-1)%(0-1)", "integer overflow"),
    ]
    .into_iter()
    .enumerate()
    {
        let src = format!("fn main()->Int{{{expr}}}");
        let checked = compiler::check_source(&src).unwrap();
        assert!(checked.run().unwrap_err().contains(message));
        assert!(
            compiler::load_compiled_package(&compiler::compile_package(&checked).unwrap())
                .unwrap()
                .run()
                .unwrap_err()
                .contains(message)
        );
        let (a, b) = native(&d, i, &src);
        for r in [a, b] {
            assert!(!r.status.success(), "{src} unexpectedly succeeded");
            assert!(r.stdout.is_empty());
            assert!(
                String::from_utf8_lossy(&r.stderr).contains(message),
                "{src}: {}",
                String::from_utf8_lossy(&r.stderr)
            );
        }
    }
    for src in ["fn main()->Int{true/2}", "fn main()->Int{7%false}"] {
        assert!(compiler::check_source(src)
            .err()
            .unwrap()
            .contains("type error"));
    }
    let no_emitter = compiler::check_source("fn main()->Int{0}").unwrap();
    let p = compiler::compile_package(
        &compiler::check_source("pub fn divide(x:Int)->Int{x/2} fn main()->Int{divide(7)}")
            .unwrap(),
    )
    .unwrap();
    assert!(compiler::emit_arm64_subset(&no_emitter, &p)
        .unwrap_err()
        .contains("does not support integer division/remainder"));
    assert!(compiler::emit_arm64_export(&no_emitter, &p, "divide")
        .unwrap_err()
        .contains("does not support integer division/remainder"));
}
