#[path = "support/native_arm64.rs"]
mod acceptance;
use binary_grammar_exp::compiler;
#[test]
fn arm64_backend_machine_code() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!(
        "bina-arm64-native-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    ));
    std::fs::create_dir(&root).map_err(|e| e.to_string())?;
    let policy = acceptance::build_policy(
        |source| compiler::compile_package(&compiler::check_source(source)?),
        &root,
    )?;
    let result = acceptance::verify_arm64(
        &policy,
        |source| compiler::compile_package(&compiler::check_source(source)?),
        &root,
    );
    std::fs::remove_dir_all(&root).map_err(|e| e.to_string())?;
    result
}
