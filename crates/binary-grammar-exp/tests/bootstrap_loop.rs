use binary_grammar_exp::compiler::{check_source, compile_package, load_compiled_package, Bytes, Val};
use std::{fs, process::Command};

const SCAN: &str = include_str!("../../../examples/bootstrap/loop_scan.bina");

#[test]
fn loop_state_survives_checked_package_and_uses_constant_call_depth() {
    let source = check_source(SCAN).unwrap();
    let bytes = compile_package(&source).unwrap();
    let restored = load_compiled_package(&bytes).unwrap();
    for program in [&source, &restored] {
        assert_eq!(program.run().unwrap(), Val::Int(1000));
        for size in [0, 1, 31, 63, 256, 2048] {
            assert_eq!(program.call_export("scan", &[Val::Bytes(Bytes::new(&vec![42; size]).unwrap())]).unwrap(), Val::Int(size as i64));
        }
        assert!(program.call_export("scan", &[Val::Bytes(Bytes::new(&vec![42; 5000]).unwrap())]).unwrap_err().contains("loop budget"));
        let mut tokens = vec![42; 2048];
        tokens[1536] = 59;
        let input = Val::Bytes(Bytes::new(&tokens).unwrap());
        assert_eq!(program.call_export("scan_until", &[input.clone(), Val::Int(59)]).unwrap(), Val::Int(1536));
        assert_eq!(program.call_export("scan_until", &[input, Val::Int(0)]).unwrap(), Val::Int(2048));
    }
    assert_eq!(compile_package(&restored).unwrap(), bytes);
}

#[test]
fn loop_scope_types_and_shared_fuel_are_checked() {
    for (code, expected) in [
        ("fn main()->Int{while x:Int=7;false{9223372036854775807+1}}", Val::Int(7)),
        ("fn main()->Int{let x:Int=5; (while x:Int=x; x<8{x+1})+x}", Val::Int(13)),
        ("fn main()->Bool{while x:Bool=false; x==false{true}}", Val::Bool(true)),
        ("fn main()->Bytes{while b:Bytes=bytes(0x);byte_len(b)<3{byte_push(b,255)}}", Val::Bytes(Bytes::new(&[255;3]).unwrap())),
        ("fn main()->Int{while x:Int=0;x<3{while y:Int=x;y<x+1{y+1}}}", Val::Int(3)),
        ("fn while(x:Int)->Int{x+1} fn main()->Int{while(5)}", Val::Int(6)),
        ("fn main()->Int{let while:Int=3;while+1}", Val::Int(4)),
    ] {
        let a = check_source(code).unwrap();
        let b = load_compiled_package(&compile_package(&a).unwrap()).unwrap();
        assert_eq!(a.run().unwrap(), expected, "{code}");
        assert_eq!(b.run().unwrap(), expected, "{code}");
    }
    for code in [
        "fn main()->Int{while x:Int=x;x<3{x+1}}",
        "fn main()->Int{while x:Int=true;x<3{x+1}}",
        "fn main()->Int{while x:Int=0;1{x+1}}",
        "fn main()->Int{while x:Int=0;x<3{false}}",
        "fn main()->Int{(while x:Int=0;x<3{x+1})+x}",
    ] {
        assert!(check_source(code).is_err(), "{code}");
    }
    for code in [
        "fn main()->Int{while x:Int=0;true{x}}",
        "fn main()->Int{(while x:Int=0;x<3000{x+1})+(while y:Int=0;y<3000{y+1})}",
    ] {
        let a = check_source(code).unwrap();
        let b = load_compiled_package(&compile_package(&a).unwrap()).unwrap();
        assert_eq!(a.run().unwrap_err(), "loop budget exceeded");
        assert_eq!(b.run().unwrap_err(), "loop budget exceeded");
    }
}

#[test]
fn loop_builds_and_runs_as_standalone_native() {
    let dir = std::env::temp_dir().join(format!("bina-loop-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    let _cleanup = Cleanup(dir.clone());
    let src = dir.join("loop.bina");
    let graph = dir.join("loop.bnet");
    let exe = dir.join(format!("loop{}", std::env::consts::EXE_SUFFIX));
    let cli = |args: &[&std::ffi::OsStr]| {
        let out = Command::new(env!("CARGO_BIN_EXE_bina")).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    for (code, expected) in [
        (SCAN, Some("1000")),
        ("fn main()->Bytes{while b:Bytes=bytes(0x);byte_len(b)<3{byte_push(b,255)}}", Some("0xffffff")),
        ("fn main()->Int{while x:Int=0;true{x}}", None),
    ] {
        fs::write(&src, code).unwrap();
        cli(&["store-file".as_ref(), src.as_os_str(), graph.as_os_str()]);
        fs::remove_file(&src).unwrap();
        cli(&["build".as_ref(), graph.as_os_str(), exe.as_os_str()]);
        fs::remove_file(&graph).unwrap();
        let out = Command::new(&exe).output().unwrap();
        if let Some(expected) = expected {
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), expected);
        } else {
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains("loop budget exceeded"));
        }
        fs::remove_file(&exe).unwrap();
    }
}
