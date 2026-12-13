//! Acceptance of the byte-value bootstrap boundary across actual graph,
//! interpreter, serialized IR and standalone executable.
use binary_grammar_exp::compiler::{
    check_source, compile_package, load_compiled_package, Bytes, Val,
};
use std::{fs, process::Command};

const SOURCE: &str = "pub fn size(data: Bytes) -> Int { byte_len(data) } pub fn get(data: Bytes, index: Int) -> Int { byte_at(data, index) } fn main() -> Int { let data: Bytes = bytes(0xe4b8ade6968700ff); byte_len(data) + byte_at(data, 7) }";

#[test]
fn byte_values_survive_graph_and_compiled_execution() {
    let program = check_source(SOURCE).unwrap();
    let restored = load_compiled_package(&compile_package(&program).unwrap()).unwrap();
    let raw = "中文".as_bytes();
    let mut input = raw.to_vec();
    input.extend_from_slice(&[0, 255]);
    let value = Val::Bytes(Bytes::new(&input).unwrap());
    for p in [&program, &restored] {
        assert_eq!(p.run().unwrap(), Val::Int(263));
        assert_eq!(
            p.call_export("size", &[value.clone()]).unwrap(),
            Val::Int(8)
        );
        for (i, byte) in input.iter().enumerate() {
            assert_eq!(
                p.call_export("get", &[value.clone(), Val::Int(i as i64)])
                    .unwrap(),
                Val::Int(*byte as i64)
            );
        }
        for index in [-1, 8, i64::MAX] {
            assert!(p
                .call_export("get", &[value.clone(), Val::Int(index)])
                .is_err());
        }
        assert!(p.call_export("size", &[Val::Int(1)]).is_err());
    }
    assert!(Bytes::new(&vec![0; Bytes::MAX_LEN + 1]).is_err());
    assert_eq!(Bytes::new(&[]).unwrap().as_slice(), &[]);
    // A byte buffer is not implicitly UTF-8.
    assert!(std::str::from_utf8(&input).is_err());
    assert_eq!(std::str::from_utf8(raw).unwrap(), "中文");
}

#[test]
fn saved_binary_graph_runs_after_source_removal() {
    let d = std::env::temp_dir().join(format!(
        "bina-bootstrap-bytes-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&d).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(d.clone());
    let src = d.join("bytes.bina");
    let graph = d.join("bytes.bnet");
    fs::write(&src, SOURCE).unwrap();
    let cli = |args: &[&std::ffi::OsStr]| {
        let output = Command::new(env!("CARGO_BIN_EXE_bina"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    cli(&["store-file".as_ref(), src.as_os_str(), graph.as_os_str()]);
    let before = fs::read(&graph).unwrap();
    fs::remove_file(&src).unwrap();
    assert_eq!(cli(&["run".as_ref(), graph.as_os_str()]), "263");
    let exe = d.join(format!("program{}", std::env::consts::EXE_SUFFIX));
    cli(&["build".as_ref(), graph.as_os_str(), exe.as_os_str()]);
    assert_eq!(fs::read(&graph).unwrap(), before);
    fs::remove_file(&graph).unwrap();
    let output = Command::new(exe).output().unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "263");
}
