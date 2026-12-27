#[path = "support/native_arm64.rs"]
mod acceptance;
#[path = "support/unique_temp_dir.rs"]
mod unique_temp_dir;
use binary_grammar_exp::compiler;
#[test]
fn arm64_backend_machine_code() -> Result<(), String> {
    let root = unique_temp_dir::try_create("bina-arm64-native").map_err(|e| e.to_string())?;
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
