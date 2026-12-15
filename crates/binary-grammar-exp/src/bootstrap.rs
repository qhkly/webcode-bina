//! Explicit seed creation and subsequent Bina-only compiler rebuilds.
//! The lock is the completion marker. An interrupted build may leave an
//! incomplete new directory, but must not publish a usable lock.
use crate::{
    compiler,
    packages::{self, PackageLock, PackageStore},
};
use std::{fs, io::Read, path::Path};

type R<T> = Result<T, String>;

const MODULES: &[(&str, &str)] = &[
    ("syntax", "parser_stream.bina"),
    ("types", "type_rules.bina"),
    ("output", "package_writer.bina"),
    ("calls", "compile_calls.bina"),
    ("lowering", "compile_lower.bina"),
    ("exports", "compile_exports.bina"),
    ("declarations", "compile_declarations.bina"),
    ("module", "compile_module.bina"),
    ("index", "compile_index.bina"),
    ("globals", "compile_globals.bina"),
    ("functions", "compile_function.bina"),
    ("assemble", "compile_assemble.bina"),
    ("driver", "compile_body.bina"),
];
const COMPILER_DEPS: &str = "root app driver\ndep driver lexer lexer\ndep driver assemble assemble\ndep assemble output output\ndep driver functions functions\ndep functions syntax syntax\ndep functions lowering lowering\ndep driver globals globals\ndep driver index index\ndep index syntax syntax\ndep driver syntax syntax\ndep driver lowering lowering\ndep driver module module\ndep module syntax syntax\ndep module declarations declarations\ndep declarations syntax syntax\ndep module lowering lowering\ndep module output output\ndep module exports exports\ndep exports output output\ndep lowering types types\ndep lowering output output\ndep lowering calls calls\ndep calls output output\n";

fn source(path: &Path) -> R<String> {
    let metadata = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !metadata.is_file() || metadata.len() > compiler::MAX_SOURCE_BYTES as u64 {
        return Err(format!("invalid source file {}", path.display()));
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("source must be a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(compiler::MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > compiler::MAX_SOURCE_BYTES {
        return Err("source exceeds limit".into());
    }
    String::from_utf8(bytes).map_err(|_| format!("source is not UTF-8: {}", path.display()))
}

fn without_main(text: &str) -> R<&str> {
    text.rsplit_once("\nfn main(")
        .map(|(body, _)| body)
        .ok_or_else(|| "lexer component lacks its sample main".into())
}

pub fn compiler_sources(dir: &Path) -> R<Vec<(&'static str, String)>> {
    let chars = source(&dir.join("lexer_chars.bina"))?;
    let utf8 = source(&dir.join("utf8.bina"))?;
    let tokens = source(&dir.join("lexer_tokens.bina"))?;
    let lexer = format!(
        "{}\n{}\n{}",
        without_main(&chars)?,
        without_main(&utf8)?,
        tokens
    );
    let mut sources = vec![("lexer", lexer)];
    for &(name, file) in MODULES {
        sources.push((name, source(&dir.join(file))?));
    }
    Ok(sources)
}

/// Only the seed operation can invoke the Rust reference compiler.
pub enum BootstrapMode<'a> {
    Seed,
    Rebuild(&'a Path),
}

pub fn build_compiler(sources: &Path, dest: &Path, mode: BootstrapMode<'_>) -> R<()> {
    // Read and validate all source files, and load the previous compiler,
    // before creating the new destination. Never modify its predecessor.
    let sources = compiler_sources(sources)?;
    let previous = match mode {
        BootstrapMode::Seed => None,
        BootstrapMode::Rebuild(dir) => {
            let lock = PackageLock::read(&dir.join("bina.lock"))?;
            let mut store = PackageStore::open(&dir.join("cache"))?;
            Some(store.link(&lock, None, "app")?)
        }
    };
    fs::create_dir(dest).map_err(|e| format!("new compiler directory: {e}"))?;
    let mut store = PackageStore::open(&dest.join("cache"))?;
    let mut spec = String::from("BINA-LOCK 1\n");
    for (name, code) in sources {
        let bytes = match &previous {
            Some(policy) => compiler::compile_source_direct(policy, &code),
            None => compiler::check_source(&code).and_then(|p| compiler::compile_package(&p)),
        }
        .map_err(|e| format!("{name}: {e}"))?;
        let artifact = dest.join(format!("{name}.bpk"));
        packages::write_new(&artifact, &bytes).map_err(|e| e.to_string())?;
        let digest = store.publish(&artifact)?;
        fs::remove_file(&artifact).map_err(|e| e.to_string())?;
        spec.push_str(&format!("package {name} {name} 1.0.0 {digest}\n"));
    }
    spec.push_str(COMPILER_DEPS);
    let lock = PackageLock::parse(&spec)?;
    let policy = store.link(&lock, None, "app")?;
    // Reject a broken toolchain before publishing its completion marker.
    let probe = compiler::compile_source_direct(&policy, "fn main()->Int{40+2}")?;
    if compiler::load_compiled_package(&probe)?.run()? != compiler::Val::Int(42) {
        return Err("compiler probe failed".into());
    }
    packages::write_new(&dest.join("bina.lock"), lock.encode()?.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(())
}
