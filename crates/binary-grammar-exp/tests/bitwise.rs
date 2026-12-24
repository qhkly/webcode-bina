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
            "bina-bit-test-{}-{}",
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
fn checked_bit_patterns() {
    let d = Temp::new();
    for (i, (expr, n)) in [
        ("5&3", 1),
        ("5|3", 7),
        ("5^3", 6),
        ("~0", -1),
        ("~-1", 0),
        ("1<<63", i64::MIN),
        ("-1<<63", i64::MIN),
        ("-2>>1", -1),
        ("(-9223372036854775808)>>63", -1),
        ("7<<0", 7),
        ("1+2<<3", 24),
        ("1|2^3&6", 1),
        ("~1&7", 6),
        ("-(1<<3)", -8),
        ("8>>1>>1", 2),
        ("if false && (1<<64)==1 {1}else{7}", 7),
        ("if true || (1>>-1)==0 {2}else{3}", 2),
    ]
    .into_iter()
    .enumerate()
    {
        check_valid(&format!("fn main()->Int{{{expr}}}"), Val::Int(n), &d, i);
    }
}
#[test]
fn invalid_shift_and_strict() {
    let d = Temp::new();
    for (i, expr) in ["1<<64", "1>>64", "1<<-1", "1>>-1", "1<<9223372036854775807"]
        .into_iter()
        .enumerate()
    {
        let src = format!("fn main()->Int{{{expr}}}");
        let p = compiler::check_source(&src).unwrap();
        assert!(p.run().unwrap_err().contains("invalid shift count"));
        assert!(
            compiler::load_compiled_package(&compiler::compile_package(&p).unwrap())
                .unwrap()
                .run()
                .unwrap_err()
                .contains("invalid shift count")
        );
        let (a, b) = native(&d, i, &src);
        for r in [a, b] {
            assert!(!r.status.success());
            assert!(String::from_utf8_lossy(&r.stderr).contains("invalid shift count"));
        }
    }
    for src in [
        "fn main()->Int{true&1}",
        "fn main()->Int{~false}",
        "fn main()->Int{1<<true}",
    ] {
        assert!(compiler::check_source(src).is_err());
    }
    let p = compiler::check_source("pub fn f(x:Int)->Int{x^1} fn main()->Int{f(7)}").unwrap();
    let bytes = compiler::compile_package(&p).unwrap();
    let emitter = compiler::check_source("fn main()->Int{0}").unwrap();
    assert!(compiler::emit_arm64_subset(&emitter, &bytes)
        .unwrap_err()
        .contains("bitwise"));
    assert!(compiler::emit_arm64_export(&emitter, &bytes, "f")
        .unwrap_err()
        .contains("bitwise"));
}
