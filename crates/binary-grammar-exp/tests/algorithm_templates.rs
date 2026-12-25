use binary_grammar_exp::compiler;
use std::{fs,io::Write,path::PathBuf,process::{Command,Output,Stdio}};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let stem = format!(
            "bina-algorithms-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        );
        Self::new_in(&std::env::temp_dir(), &stem)
    }

    fn new_in(parent: &std::path::Path, stem: &str) -> Self {
        // Wall-clock precision can give parallel callers the same stem.
        // Atomic create reserves an exclusive directory; never reuse or remove
        // someone else's directory, even if the previous test crashed.
        for attempt in 0..128 {
            let path = parent.join(format!("{stem}-{attempt}"));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create temporary test directory {}: {error}", path.display()),
            }
        }
        panic!("temporary test directory collision budget exhausted for {stem}");
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn concurrent_temp_directories_reserve_unique_paths_even_on_same_clock_tick() {
    let parent = Temp::new();
    let stale = parent.0.join("same-tick-0");
    fs::create_dir(&stale).unwrap();
    fs::write(stale.join("keep"), b"not ours").unwrap();
    let barrier = std::sync::Barrier::new(8);
    let dirs = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8).map(|_| {
            let root = &parent.0;
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                Temp::new_in(root, "same-tick")
            })
        }).collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect::<Vec<_>>()
    });
    let unique: std::collections::BTreeSet<_> = dirs.iter().map(|d| d.0.clone()).collect();
    assert_eq!(unique.len(), 8);
    assert!(unique.iter().all(|p| p.is_dir() && p != &stale));
    drop(dirs);
    assert!(unique.iter().all(|p| !p.exists()));
    assert_eq!(fs::read(stale.join("keep")).unwrap(), b"not ours");
}

fn cli(a:&[&str])->Output{Command::new(env!("CARGO_BIN_EXE_bina")).args(a).output().unwrap()}
fn ok(out:Output,expected:&str){
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(),expected);
}
#[test]
fn six_algorithm_templates_source_graph_and_checked_packages(){
    let t=Temp::new();
    for (name,source,value,native) in [
        ("gcd",include_str!("../../../examples/algorithms/gcd.bina"),"6",true),
        ("bit-flags",include_str!("../../../examples/algorithms/bit-flags.bina"),"true",true),
        ("prefix-sum",include_str!("../../../examples/algorithms/prefix-sum.bina"),"5",false),
        ("binary-search",include_str!("../../../examples/algorithms/binary-search.bina"),"true",false),
        ("stable-dedupe",include_str!("../../../examples/algorithms/stable-dedupe.bina"),"true",false),
        ("bfs",include_str!("../../../examples/algorithms/bfs.bina"),"true",false),
    ]{
        let src=t.0.join(format!("{name}.bina"));let net=t.0.join(format!("{name}.bnet"));
        let pkg=t.0.join(format!("{name}.bpk"));let direct=t.0.join(format!("{name}-direct.bpk"));
        let exe=t.0.join(format!("{name}{}",if cfg!(windows){".exe"}else{""}));
        fs::write(&src,source).unwrap();
        let path=src.to_str().unwrap();
        let checked=compiler::check_source(source).unwrap_or_else(|e|panic!("{name}: {e}"));
        fs::write(&direct,compiler::compile_package(&checked).unwrap()).unwrap();
        ok(cli(&["run",path]),value);
        ok(cli(&["run",direct.to_str().unwrap()]),value);
        assert!(cli(&["store-file",path,net.to_str().unwrap()]).status.success(),"{name}");
        assert!(cli(&["package-compile-ir",net.to_str().unwrap(),pkg.to_str().unwrap()]).status.success(),"{name}");
        ok(cli(&["run",pkg.to_str().unwrap()]),value);
        let built=cli(&["build",path,exe.to_str().unwrap()]);
        if native {
            assert!(built.status.success(),"{}",String::from_utf8_lossy(&built.stderr));
            ok(Command::new(&exe).output().unwrap(),value);
        }else{
            assert!(!built.status.success(),"{name}: hosted containers unexpectedly native");
            assert!(String::from_utf8_lossy(&built.stderr).contains("unresolved package imports"),"{name}");
        }
    }
}
#[test]
fn existing_stdio_a_plus_b_template_actual_pipe(){
    let t=Temp::new();let pkg=t.0.join("add.bpk");
    let source=include_str!("../../../examples/io/a-plus-b.bina");
    let checked=compiler::check_source(source).unwrap();
    fs::write(&pkg,compiler::compile_package(&checked).unwrap()).unwrap();
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina"))
        .args(["run-stdio",pkg.to_str().unwrap()])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut input=child.stdin.take().unwrap();
    input.write_all(b"3 5\n").unwrap();drop(input);
    let out=child.wait_with_output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stdout,b"8\n");assert!(out.stderr.is_empty());
}

#[test]
fn algorithm_documented_domain_guard_fails_closed(){
    let template=include_str!("../../../examples/algorithms/gcd.bina");
    let function_prefix=template.split("fn main").next().unwrap();
    for value in [-1,1000001] {
        let src=format!("{function_prefix}fn main()->Int{{gcd({value},1)}}");
        let program=compiler::check_source(&src).unwrap();
        assert!(program.run().unwrap_err().contains("USER_ASSERT: gcd input out of range"));
        let packed=compiler::load_compiled_package(&compiler::compile_package(&program).unwrap()).unwrap();
        assert!(packed.run().unwrap_err().contains("USER_ASSERT: gcd input out of range"));
    }
    let template=include_str!("../../../examples/algorithms/bit-flags.bina");
    let function_prefix=template.split("fn main").next().unwrap();
    for bit in [-1,64] {
        let src=format!("{function_prefix}fn main()->Int{{mask({bit})}}");
        let program=compiler::check_source(&src).unwrap();
        assert!(program.run().unwrap_err().contains("USER_ASSERT: invalid bit index"));
        let packed=compiler::load_compiled_package(&compiler::compile_package(&program).unwrap()).unwrap();
        assert!(packed.run().unwrap_err().contains("USER_ASSERT: invalid bit index"));
    }
}
