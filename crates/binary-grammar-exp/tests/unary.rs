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
            "bina-unary-test-{}-{}",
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
fn unary_checked_source_packages_and_native_agree() {
    let d = Temp::new();
    for (i, (src, expected)) in [
        ("fn main()->Int{let x:Int=7; -x}", Val::Int(-7)),
        ("fn main()->Int{let x:Int=7; -x*2+3}", Val::Int(-11)),
        ("fn main()->Int{-(2+3)*4}", Val::Int(-20)),
        ("fn main()->Int{--2}", Val::Int(2)),
        ("fn main()->Int{let x:Int=7; -(-x)}", Val::Int(7)),
        (
            "fn f(x:Int)->Int{x+1} fn main()->Int{-f(4)/2}",
            Val::Int(-2),
        ),
        ("fn main()->Int{-9223372036854775808}", Val::Int(i64::MIN)),
        (
            "fn main()->Int{let x:Int=9223372036854775807; -x}",
            Val::Int(-i64::MAX),
        ),
        (
            "fn main()->Bool{let x:Bool=false; !x && true}",
            Val::Bool(true),
        ),
        ("fn main()->Bool{!!true && !(3!=3)}", Val::Bool(true)),
        ("fn main()->Bool{!true == false}", Val::Bool(true)),
        ("fn main()->Bool{!false || 0/0==1}", Val::Bool(true)),
        ("fn main()->Bool{!true && 0/0==1}", Val::Bool(false)),
    ]
    .into_iter()
    .enumerate()
    {
        check_valid(src, expected, &d, i);
    }
    for (sugared, plain) in [
        (
            "fn main()->Int{let x:Int=7; -x}",
            "fn main()->Int{let x:Int=7; 0-x}",
        ),
        (
            "fn main()->Bool{let x:Bool=true; !x}",
            "fn main()->Bool{let x:Bool=true; x==false}",
        ),
    ] {
        assert_eq!(
            compiler::source_to_graph(sugared).unwrap(),
            compiler::source_to_graph(plain).unwrap()
        );
        assert_eq!(
            compiler::compile_package(&compiler::check_source(sugared).unwrap()).unwrap(),
            compiler::compile_package(&compiler::check_source(plain).unwrap()).unwrap()
        );
    }
}
#[test]
fn unary_overflow_type_errors_and_depth_fail_closed() {
    let d = Temp::new();
    for (i, src) in [
        "fn main()->Int{--9223372036854775808}",
        "fn main()->Int{let x:Int=-9223372036854775808; -x}",
    ]
    .into_iter()
    .enumerate()
    {
        let checked = compiler::check_source(src).unwrap();
        assert!(checked.run().unwrap_err().contains("integer overflow"));
        assert!(
            compiler::load_compiled_package(&compiler::compile_package(&checked).unwrap())
                .unwrap()
                .run()
                .unwrap_err()
                .contains("integer overflow")
        );
        let (source_run, native_run) = native(&d, i, src);
        for r in [source_run, native_run] {
            assert!(!r.status.success());
            assert!(r.stdout.is_empty());
            assert!(String::from_utf8_lossy(&r.stderr).contains("integer overflow"));
        }
    }
    for src in [
        "fn main()->Int{-true}",
        "fn main()->Bool{!1}",
        "fn main()->Bool{!bytes(0x00)}",
    ] {
        assert!(compiler::check_source(src)
            .err()
            .unwrap()
            .contains("type error"));
        let diagnostic = compiler::check_source_diagnostic(src).err().unwrap();
        let range = diagnostic.span.expect("error span");
        assert_eq!(
            &src[range.start_byte..range.end_byte],
            src.split_once('{').unwrap().1.trim_end_matches('}')
        );
    }
    for src in [
        "fn main()->Int{-9223372036854775809}",
        "fn main()->Int{-}",
        "fn main()->Bool{!}",
    ] {
        assert!(compiler::check_source(src).is_err());
    }
    let deep = format!("fn main()->Bool{{{}true}}", "!".repeat(120));
    assert!(compiler::check_source(&deep)
        .err()
        .unwrap()
        .contains("syntax depth exceeded"));
}
