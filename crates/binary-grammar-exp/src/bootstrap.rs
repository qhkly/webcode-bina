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

const EMITTER_DEPS: &str = "root app driver\ndep driver body body\ndep driver mem mem\ndep driver abi abi\ndep abi body body\ndep body scan scan\ndep body mem mem\n";

fn emitter_sources(dir: &Path) -> R<Vec<(&'static str, String)>> {
    let modules = [
        ("mem", "native_arm64_bytes.bina"),
        ("scan", "native_arm64_scan.bina"),
        ("body", "native_arm64_body.bina"),
        ("abi", "native_arm64_abi.bina"),
        ("driver", "native_arm64.bina"),
    ];
    modules
        .iter()
        .map(|(name, file)| Ok((*name, source(&dir.join(file))?)))
        .collect()
}

/// Construct a persisted ARM64 emitter distribution using a checked Bina
/// compiler. The reference compiler is not used to compile emitter sources.
pub fn build_emitter(sources: &Path, previous: &Path, dest: &Path) -> R<()> {
    let sources = emitter_sources(sources)?;
    let lock = PackageLock::read(&previous.join("bina.lock"))?;
    let mut previous_store = PackageStore::open(&previous.join("cache"))?;
    let previous = previous_store.link(&lock, None, "app")?;

    fs::create_dir(dest).map_err(|e| format!("new emitter directory: {e}"))?;
    let mut store = PackageStore::open(&dest.join("cache"))?;
    let mut spec = String::from("BINA-LOCK 1\n");
    for (name, code) in sources {
        let bytes = compiler::compile_source_direct(&previous, &code)
            .map_err(|e| format!("{name}: {e}"))?;
        let artifact = dest.join(format!("{name}.bpk"));
        packages::write_new(&artifact, &bytes).map_err(|e| e.to_string())?;
        let digest = store.publish(&artifact)?;
        fs::remove_file(&artifact).map_err(|e| e.to_string())?;
        spec.push_str(&format!("package {name} {name} 1.0.0 {digest}\n"));
    }
    spec.push_str(EMITTER_DEPS);
    let lock = PackageLock::parse(&spec)?;
    let policy = store.link(&lock, None, "app")?;
    let probe =
        compiler::compile_source_direct(&previous, "pub fn f(x:Int)->Int{x+42} fn main()->Int{0}")?;
    if compiler::emit_arm64_export(&policy, &probe, "f")?.is_empty() {
        return Err("emitter probe produced no machine code".into());
    }
    packages::write_new(&dest.join("bina.lock"), lock.encode()?.as_bytes())
        .map_err(|e| e.to_string())
}

/// Compile a source file with all compiler stages executing natively. Only
/// persisted checked distributions are required; no compiler/emitter source
/// or reference compilation is used. The output must not already exist.
pub fn compile_native_file(
    compiler_dir: &Path,
    emitter_dir: &Path,
    scratch: &Path,
    input: &Path,
    output: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
    {
        use crate::native_compiler::{NativeCompiler, NativeEmitter};
        let code = source(input)?;
        if output.symlink_metadata().is_ok() {
            return Err("output already exists".into());
        }
        let emitter_lock = PackageLock::read(&emitter_dir.join("bina.lock"))?;
        let mut emitter_store = PackageStore::open(&emitter_dir.join("cache"))?;
        let policy = emitter_store.link(&emitter_lock, None, "app")?;
        let lock = PackageLock::read(&compiler_dir.join("bina.lock"))?;
        let mut store = PackageStore::open(&compiler_dir.join("cache"))?;
        let instances = lock.packages.keys().cloned().collect();
        let mut emitter = NativeEmitter::build(&policy, scratch)?;
        let mut native = NativeCompiler::build_with_native_emitter(
            &mut emitter,
            &mut store,
            &lock,
            "app",
            &instances,
            scratch,
        )?;
        let bytes = native.compile(&code)?;
        packages::write_new(output, &bytes).map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux"))))]
    {
        let _ = (compiler_dir, emitter_dir, scratch, input, output);
        Err("native compiler requires ARM64 macOS or Linux".into())
    }
}

/// Emit a single exported function from a checked, closed BPK into a trusted
/// ARM64 application image. The image runs via bina-native-runner without
/// an external compiler or linker; it is not a standalone OS executable.
pub fn build_native_application_image(
    emitter_dir: &Path,
    scratch: &Path,
    input: &Path,
    export: &str,
    output: &Path,
) -> R<()> {
    build_native_application_images(emitter_dir, scratch, input, &[export], output)
}

/// Emit the call protocol policy in runner ABI order.
pub fn build_native_protocol_image(
    emitter_dir: &Path, scratch: &Path, input: &Path, output: &Path,
) -> R<()> {
    build_native_application_images(emitter_dir, scratch, input,
        &["entry_index", "value_valid"], output)
}

/// Emit the native image metadata policy in runner ABI order.
pub fn build_native_metadata_image(
    emitter_dir: &Path, scratch: &Path, input: &Path, output: &Path,
) -> R<()> {
    build_native_application_images(emitter_dir, scratch, input,
        &["image_count", "entry_size"], output)
}

/// Emit the four SHA-256 exports in the fixed signing-runner ABI order.
pub fn build_native_sha256_image(
    emitter_dir: &Path, scratch: &Path, input: &Path, output: &Path,
) -> R<()> {
    build_native_application_images(emitter_dir, scratch, input,
        &["schedule_chunk", "rounds_chunk", "finish", "setup"], output)
}

/// Emit Mach-O header or signature policy exports in fixed ABI order.
pub fn build_native_macho_policy_image(
    emitter: &Path, scratch: &Path, input: &Path, kind: &str, output: &Path,
) -> R<()> {
    let exports: &[&str] = match kind {
        "header" => &["executable_text_size", "executable_prefix", "executable_stdout_text_size", "executable_stdout_prefix", "executable_filter_text_size", "executable_filter_prefix", "executable_stage_text_size", "executable_stage_prefix"],
        "signature" => &["signature_size", "signature_finish"],
        _ => return Err("expected header or signature policy".into()),
    };
    build_native_application_images(emitter, scratch, input, exports, output)
}

fn build_native_application_images(
    emitter_dir: &Path, scratch: &Path, input: &Path, exports: &[&str], output: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
    {
        use crate::{native_compiler::NativeEmitter, native_image::{self, Entry}};
        if output.symlink_metadata().is_ok() {
            return Err("output already exists".into());
        }
        let file = fs::File::open(input).map_err(|e| e.to_string())?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("expected regular checked package".into());
        }
        let mut package = Vec::new();
        file.take(65535).read_to_end(&mut package).map_err(|e| e.to_string())?;
        if package.len() > 65534 {
            return Err("ARM64 export input budget".into());
        }
        let program = compiler::load_compiled_package(&package)?;
        let signatures = program.exports();
        let lock = PackageLock::read(&emitter_dir.join("bina.lock"))?;
        let mut store = PackageStore::open(&emitter_dir.join("cache"))?;
        let policy = store.link(&lock, None, "app")?;
        let mut emitter = NativeEmitter::build(&policy, scratch)?;
        let tag = |t| match t {
            compiler::Ty::Int => 0,
            compiler::Ty::Bool => 1,
            compiler::Ty::Bytes => 2,
        };
        let mut entries = Vec::new();
        for &export in exports {
            let signature = signatures.iter().find(|signature| signature.name == export)
                .ok_or("unknown ARM64 export")?;
            if signature.parameters.len() > 8 {
                return Err("unsupported ARM64 export signature".into());
            }
            let code = emitter.emit(&package, export, false)?;
            let mut types = [0; 8];
            for (slot, ty) in types.iter_mut().zip(&signature.parameters) {
                *slot = tag(*ty);
            }
            entries.push(Entry {
                arity: signature.parameters.len() as u8,
                types,
                result: tag(signature.returns),
                code,
            });
        }
        let image = native_image::encode(&entries)?;
        packages::write_new(output, &image).map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux"))))]
    {
        let _ = (emitter_dir, scratch, input, exports, output);
        Err("native application image requires ARM64 macOS or Linux".into())
    }
}

/// Rebuild both checked distributions using the preceding native compiler.
/// Publish locks only after the new native generation compiles a probe.
pub fn rebuild_native(
    sources: &Path,
    previous_compiler: &Path,
    previous_emitter: &Path,
    scratch: &Path,
    dest: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
    {
        use crate::native_compiler::{NativeCompiler, NativeEmitter};
        let compiler_sources = compiler_sources(sources)?;
        let emitter_sources = emitter_sources(sources)?;
        let emitter_lock = PackageLock::read(&previous_emitter.join("bina.lock"))?;
        let mut emitter_store = PackageStore::open(&previous_emitter.join("cache"))?;
        let policy = emitter_store.link(&emitter_lock, None, "app")?;
        let lock = PackageLock::read(&previous_compiler.join("bina.lock"))?;
        let mut store = PackageStore::open(&previous_compiler.join("cache"))?;
        let instances = lock.packages.keys().cloned().collect();
        let mut emitter = NativeEmitter::build(&policy, scratch)?;
        let mut native = NativeCompiler::build_with_native_emitter(
            &mut emitter,
            &mut store,
            &lock,
            "app",
            &instances,
            scratch,
        )?;

        // A destination is never reused or allowed to overwrite its predecessor.
        fs::create_dir(dest).map_err(|e| format!("new generation directory: {e}"))?;
        let compiler_dir = dest.join("compiler");
        let emitter_dir = dest.join("emitter");
        let (new_compiler_lock, mut new_compiler_store) =
            stage_native_distribution(&compiler_dir, compiler_sources, COMPILER_DEPS, &mut native)?;
        let (new_emitter_lock, mut new_emitter_store) =
            stage_native_distribution(&emitter_dir, emitter_sources, EMITTER_DEPS, &mut native)?;
        drop(native);

        // Generate the successor emitter with the preceding *native* emitter,
        // then generate and execute the successor compiler without a fallback.
        let new_policy = new_emitter_store.link(&new_emitter_lock, None, "app")?;
        let mut new_emitter = emitter.rebuild_policy(&new_policy, scratch)?;
        drop(emitter);
        let instances = new_compiler_lock.packages.keys().cloned().collect();
        let mut successor = NativeCompiler::build_with_native_emitter(
            &mut new_emitter,
            &mut new_compiler_store,
            &new_compiler_lock,
            "app",
            &instances,
            scratch,
        )?;
        let probe = successor.compile("fn main()->Int{40+2}")?;
        if compiler::load_compiled_package(&probe)?.run()? != compiler::Val::Int(42) {
            return Err("native successor probe failed".into());
        }
        // Both locks are absent until the successor passes the probe.
        packages::write_new(
            &compiler_dir.join("bina.lock"),
            new_compiler_lock.encode()?.as_bytes(),
        )
        .map_err(|e| e.to_string())?;
        packages::write_new(
            &emitter_dir.join("bina.lock"),
            new_emitter_lock.encode()?.as_bytes(),
        )
        .map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux"))))]
    {
        let _ = (sources, previous_compiler, previous_emitter, scratch, dest);
        Err("native compiler requires ARM64 macOS or Linux".into())
    }
}

#[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
fn stage_native_distribution(
    dest: &Path,
    sources: Vec<(&str, String)>,
    deps: &str,
    native: &mut crate::native_compiler::NativeCompiler,
) -> R<(PackageLock, PackageStore)> {
    fs::create_dir(dest).map_err(|e| e.to_string())?;
    let store = PackageStore::open(&dest.join("cache"))?;
    let mut spec = String::from("BINA-LOCK 1\n");
    for (name, code) in sources {
        let bytes = native.compile(&code).map_err(|e| format!("{name}: {e}"))?;
        let artifact = dest.join(format!("{name}.bpk"));
        packages::write_new(&artifact, &bytes).map_err(|e| e.to_string())?;
        let digest = store.publish(&artifact)?;
        fs::remove_file(&artifact).map_err(|e| e.to_string())?;
        spec.push_str(&format!("package {name} {name} 1.0.0 {digest}\n"));
    }
    spec.push_str(deps);
    Ok((PackageLock::parse(&spec)?, store))
}

/// Prepare a local trusted native compiler executable once.
pub fn prepare_native(
    compiler_dir: &Path,
    emitter_dir: &Path,
    scratch: &Path,
    dest: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
    {
        use crate::native_compiler::{NativeCompiler, NativeEmitter};
        let emitter_lock = PackageLock::read(&emitter_dir.join("bina.lock"))?;
        let mut emitter_store = PackageStore::open(&emitter_dir.join("cache"))?;
        let policy = emitter_store.link(&emitter_lock, None, "app")?;
        let lock = PackageLock::read(&compiler_dir.join("bina.lock"))?;
        let mut store = PackageStore::open(&compiler_dir.join("cache"))?;
        let instances = lock.packages.keys().cloned().collect();
        let mut emitter = NativeEmitter::build(&policy, scratch)?;
        let mut native = NativeCompiler::build_with_native_emitter(
            &mut emitter,
            &mut store,
            &lock,
            "app",
            &instances,
            scratch,
        )?;
        let probe = native.compile("fn main()->Int{40+2}")?;
        if compiler::load_compiled_package(&probe)?.run()? != compiler::Val::Int(42) {
            return Err("prepared compiler probe failed".into());
        }
        native.save_prepared(&lock, dest)
    }
    #[cfg(not(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux"))))]
    {
        let _ = (compiler_dir, emitter_dir, scratch, dest);
        Err("native compiler requires ARM64 macOS or Linux".into())
    }
}

/// Execute a previously prepared, explicitly trusted local native bundle.
pub fn compile_prepared_file(
    compiler_dir: &Path,
    bundle: &Path,
    scratch: &Path,
    input: &Path,
    output: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
    {
        let code = source(input)?;
        if output.symlink_metadata().is_ok() {
            return Err("output already exists".into());
        }
        let lock = PackageLock::read(&compiler_dir.join("bina.lock"))?;
        let mut store = PackageStore::open(&compiler_dir.join("cache"))?;
        let mut native = crate::native_compiler::NativeCompiler::load_prepared(
            &mut store, &lock, bundle, scratch,
        )?;
        let bytes = native.compile(&code)?;
        packages::write_new(output, &bytes).map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux"))))]
    {
        let _ = (compiler_dir, bundle, scratch, input, output);
        Err("native compiler requires ARM64 macOS or Linux".into())
    }
}

/// Compile using a trusted seven-entry compiler image, with each stage
/// launched as a standalone macOS executable.
pub fn compile_standalone_stages_file(image: &Path, scratch: &Path, input: &Path, output: &Path) -> R<()> {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        if output.symlink_metadata().is_ok() { return Err("output already exists".into()); }
        let bytes = crate::native_compiler::compile_standalone_stages(image, scratch, &source(input)?)?;
        packages::write_new(output, &bytes).map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "macos")))]
    {
        let _ = (image, scratch, input, output);
        Err("standalone compiler stages require macOS ARM64".into())
    }
}
