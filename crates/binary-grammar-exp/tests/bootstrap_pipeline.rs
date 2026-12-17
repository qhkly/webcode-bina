#![cfg(all(target_arch = "aarch64", target_os = "macos"))]
use binary_grammar_exp::{bootstrap, compiler};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[test]
fn standalone_pipeline_rebuilds_two_generations() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!(
        "bina-pipeline-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let seed = root.join("seed");
    let emitter = root.join("emitter");
    let first = root.join("first");
    let second = root.join("second");
    let third = root.join("third");
    bootstrap::build_compiler(&sources, &seed, bootstrap::BootstrapMode::Seed)?;
    bootstrap::build_emitter(&sources, &seed, &emitter)?;
    bootstrap::build_native_pipeline(
        &seed,
        &emitter,
        &root,
        &sources.join("compile_pipeline.bina"),
        &first,
    )?;
    fs::remove_dir_all(&seed).unwrap();
    fs::remove_dir_all(&emitter).unwrap();
    bootstrap::rebuild_native_pipeline(&sources, &first, &root, &second)?;
    bootstrap::rebuild_native_pipeline(&sources, &second, &root, &third)?;
    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
    assert_eq!(fs::read(&second).unwrap(), fs::read(&third).unwrap());
    fs::remove_file(&first).unwrap();
    fs::remove_file(&second).unwrap();
    let isolated = root.join("isolated");
    fs::create_dir(&isolated).unwrap();
    let executable = isolated.join("compiler");
    fs::rename(&third, &executable).unwrap();
    let compile = |source: &str| {
        let mut child = Command::new(&executable)
            .env_clear()
            .current_dir(&isolated)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(source.as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "{:?}", result.status);
        result.stdout
    };
    let sample = "pub fn answer(x:Int)->Int{x+2} fn main()->Int{answer(40)}";
    let bytes = compile(sample);
    assert_eq!(
        bytes,
        compiler::compile_package(&compiler::check_source(sample)?)?
    );
    assert_eq!(
        compiler::load_compiled_package(&bytes)?.run()?,
        compiler::Val::Int(42)
    );
    for (name, source) in bootstrap::compiler_sources(&sources)? {
        assert_eq!(
            compile(&source),
            compiler::compile_package(&compiler::check_source(&source)?)?,
            "{name}"
        );
    }
    let source = fs::read_to_string(sources.join("compile_pipeline.bina")).unwrap();
    assert_eq!(
        compile(&source),
        compiler::compile_package(&compiler::check_source(&source)?)?
    );
    assert!(compile("fn main()->Int{unknown}").is_empty());
    Ok(())
}
