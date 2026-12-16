#![cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]

use binary_grammar_exp::{compiler, packages::PackageLock};
use std::{fs, path::Path, process::Command};

#[test]
fn persisted_native_compiler_cli() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "bina-native-cli-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let seed = dir.join("compiler");
    let emitter = dir.join("emitter");
    let sample = dir.join("sample.bina");
    let output = dir.join("sample.bpk");
    let cli = env!("CARGO_BIN_EXE_bina");
    let invoke = |args: &[&Path]| {
        Command::new(cli)
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    let seed_result = invoke(&[Path::new("bootstrap-seed"), &src, &seed]);
    assert!(
        seed_result.status.success(),
        "{}",
        String::from_utf8_lossy(&seed_result.stderr)
    );
    let result = invoke(&[Path::new("bootstrap-emitter"), &src, &seed, &emitter]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        PackageLock::read(&emitter.join("bina.lock"))?
            .packages
            .len(),
        5
    );
    let code = "fn main()->Int{let x:Int=40;x+2}";
    fs::write(&sample, code).unwrap();
    let result = invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &dir,
        &sample,
        &output,
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(&output).unwrap();
    assert_eq!(
        bytes,
        compiler::compile_package(&compiler::check_source(code)?)?
    );
    assert_eq!(
        compiler::load_compiled_package(&bytes)?.run()?,
        compiler::Val::Int(42)
    );
    let result = invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &dir,
        &sample,
        &output,
    ]);
    assert!(!result.status.success());
    assert_eq!(fs::read(&output).unwrap(), bytes);
    Ok(())
}
