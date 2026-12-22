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
const COMPILER_DEPS: &str = "root app driver\ndep driver lexer lexer\ndep lexer chars lexer_chars\ndep lexer utf8 lexer_utf8\ndep driver assemble assemble\ndep assemble output output\ndep driver functions functions\ndep functions syntax syntax\ndep functions lowering lowering\ndep driver globals globals\ndep driver index index\ndep index syntax syntax\ndep driver syntax syntax\ndep driver lowering lowering\ndep driver module module\ndep module syntax syntax\ndep module declarations declarations\ndep declarations syntax syntax\ndep module lowering lowering\ndep module output output\ndep module exports exports\ndep exports output output\ndep lowering types types\ndep lowering output output\ndep lowering calls calls\ndep calls output output\n";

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

type SourceRecipes = Vec<(&'static str, &'static str)>;

fn compiler_source_recipes() -> SourceRecipes {
    [
        ("lexer_chars", "lexer_chars.bina"),
        ("lexer_utf8", "utf8.bina"),
        ("lexer", "lexer_tokens.bina"),
    ].into_iter().chain(MODULES.iter().copied()).collect()
}

fn load_sources(
    dir: &Path,
    recipes: SourceRecipes,
    should_load: impl Fn(&str) -> bool,
) -> R<Vec<(&'static str, String)>> {
    recipes.into_iter().filter(|(name, _)| should_load(name))
        .map(|(name, file)| Ok((name, source(&dir.join(file))?)))
        .collect()
}

pub fn compiler_sources(dir: &Path) -> R<Vec<(&'static str, String)>> {
    load_sources(dir, compiler_source_recipes(), |_| true)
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

fn emitter_source_recipes() -> SourceRecipes {
    [
        ("mem", "native_arm64_bytes.bina"),
        ("scan", "native_arm64_scan.bina"),
        ("body", "native_arm64_body.bina"),
        ("abi", "native_arm64_abi.bina"),
        ("driver", "native_arm64.bina"),
    ]
    .into_iter()
    .collect()
}

fn emitter_sources(dir: &Path) -> R<Vec<(&'static str, String)>> {
    load_sources(dir, emitter_source_recipes(), |_| true)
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

/// Build the six contract-policy exports in fixed runner order.
pub fn build_native_reference_contract_image(
    emitter: &Path, scratch: &Path, input: &Path, output: &Path,
) -> R<()> {
    build_native_application_images(emitter,scratch,input,&["matching_targets","replacement_plan","construction_plan","decode_facts","encode_operations","decode_operations"],output)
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
            compiler::Ty::Ref => 3,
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

/// Experimental single-unit compiler pipeline. The controller is compiled
/// by the existing self-hosted compiler, then linked to its seven stages.
pub fn build_native_pipeline(
    compiler_dir: &Path,
    emitter_dir: &Path,
    scratch: &Path,
    pipeline_source: &Path,
    output: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        use crate::native_compiler::{NativeCompiler, NativeEmitter};
        if output.symlink_metadata().is_ok() {
            return Err("output already exists".into());
        }
        let lock = PackageLock::read(&compiler_dir.join("bina.lock"))?;
        let mut store = PackageStore::open(&compiler_dir.join("cache"))?;
        let emitter_lock = PackageLock::read(&emitter_dir.join("bina.lock"))?;
        let mut emitter_store = PackageStore::open(&emitter_dir.join("cache"))?;
        let emitter_policy = emitter_store.link(&emitter_lock, None, "app")?;
        let mut emitter = NativeEmitter::build(&emitter_policy, scratch)?;
        let instances = lock.packages.keys().cloned().collect();
        let mut compiler = NativeCompiler::build_with_native_emitter(
            &mut emitter,
            &mut store,
            &lock,
            "app",
            &instances,
            scratch,
        )?;
        let code = compiler.compile(&source(pipeline_source)?)?;
        drop(compiler);
        package_native_pipeline(&mut emitter, &store, lock, scratch, &code, output)
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "macos")))]
    {
        let _ = (compiler_dir, emitter_dir, scratch, pipeline_source, output);
        Err("native pipeline requires ARM64 macOS".into())
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn package_native_pipeline(
    emitter: &mut crate::native_compiler::NativeEmitter,
    store: &PackageStore,
    lock: PackageLock,
    scratch: &Path,
    code: &[u8],
    output: &Path,
) -> R<()> {
    let unit = link_native_controller(store, lock, scratch, code, "compile_pipeline", None, &[])?;
    use crate::native_image::{self, Entry};
    let machine = emitter.emit(&unit, "compile_pipeline", true)?;
    let image = native_image::encode(&[Entry {
        arity: 1,
        types: [2, 0, 0, 0, 0, 0, 0, 0],
        result: 2,
        code: machine,
    }])?;
    let executable = crate::macho_exit::from_image(&image)?;
    packages::write_new_executable(output, &executable).map_err(|e| e.to_string())
}

/// Recompile all compiler and emitter modules with the previous independent
/// compiler, then emit the next independent compiler. The current host still
/// links checked modules, prepares the native emitter and publishes Mach-O.
pub fn rebuild_native_pipeline(
    sources: &Path,
    previous: &Path,
    scratch: &Path,
    output: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        if output.symlink_metadata().is_ok() {
            return Err("output already exists".into());
        }
        let (compiler_unit, emitter_lock, mut emitter_store, _temp) =
            rebuild_native_units(sources, previous, scratch)?;
        let policy = emitter_store.link(&emitter_lock, None, "app")?;
        let mut emitter = crate::native_compiler::NativeEmitter::build(&policy, scratch)?;
        let machine = emitter.emit(&compiler_unit, "compile_pipeline", true)?;
        packages::write_new_executable(output, &pipeline_executable(machine, 1)?)
            .map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "macos")))]
    {
        let _ = (sources, previous, scratch, output);
        Err("native pipeline requires ARM64 macOS".into())
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn link_native_controller(
    store: &PackageStore,
    mut lock: PackageLock,
    scratch: &Path,
    code: &[u8],
    entry: &str,
    relocator: Option<&crate::native_compiler::StandaloneEmitter>,
    extra_modules: &[(&str, &[u8])],
) -> R<Vec<u8>> {
    use crate::packages::LockedPackage;
    let controller = if entry == "compile_pipeline" {
        "pipeline"
    } else {
        "controller"
    };
    if lock.packages.contains_key(controller) {
        return Err("controller package already exists".into());
    }
    // Do not change the input compiler distribution. Publish the new
    // controller and copy verified dependencies into a private cache.
    let temp = crate::native_compiler::Scratch::new(scratch)?;
    let mut linked_store = PackageStore::open(&temp.0.join("cache"))?;
    for pkg in lock.packages.values() {
        let path = store.path(&pkg.sha256, true)?;
        if linked_store.publish(&path)? != pkg.sha256 {
            return Err("compiler dependency mismatch".into());
        }
    }
    let artifact = temp.0.join("controller.bpk");
    packages::write_new(&artifact, code).map_err(|e| e.to_string())?;
    let hash = linked_store.publish(&artifact)?;
    let driver = lock
        .roots
        .insert("app".into(), controller.into())
        .ok_or("missing compiler root")?;
    let mut dependencies = std::collections::BTreeMap::from([("driver".into(), driver.clone())]);
    for (alias, module) in extra_modules {
        let name = format!("standalone_{alias}");
        let artifact = temp.0.join(format!("{name}.bpk"));
        packages::write_new(&artifact, module).map_err(|e| e.to_string())?;
        let sha256 = linked_store.publish(&artifact)?;
        if lock.packages.contains_key(&name) {
            return Err("duplicate standalone dependency".into());
        }
        lock.packages.insert(name.clone(), LockedPackage {
            name: name.clone(), version: "1.0.0".into(), sha256,
            dependencies: if *alias == "window" {
                std::collections::BTreeMap::from([("driver".into(), driver.clone())])
            } else if *alias == "ranges" {
                let mut deps = std::collections::BTreeMap::from([("output".into(),"standalone_output".into())]);
                if extra_modules.iter().any(|(name,_)| *name=="type_scan") {
                    deps.insert("type_scan".into(),"standalone_type_scan".into());
                } else if extra_modules.iter().any(|(name,_)| *name=="rules") {
                    deps.insert("rules".into(),"standalone_rules".into());
                }
                deps
            } else if *alias == "type_scan" {
                std::collections::BTreeMap::from([("output".into(),"standalone_output".into()),("rules".into(),"standalone_rules".into())])
            } else { Default::default() },
        });
        dependencies.insert((*alias).into(), name);
    }
    lock.packages.insert(
        controller.into(),
        LockedPackage {
            name: controller.into(),
            version: "1.0.0".into(),
            sha256: hash,
            dependencies,
        },
    );
    if let Some(emitter)=relocator {
        let extended=emitter.supports_link_graph()?;
        let native_writer = emitter.supports_package_writer()?;
        let mut policy=|op,a:&[u8],b:&[u8]| {
            if op >= 11 && !native_writer { return Ok(None); }
            emitter.link_operation(op,a,b,extended)
        };
        let linked=linked_store.link_relocated(&lock,None,"app",&mut policy)?;
        compiler::native_export_unit_with_policy(linked,entry,if extended{Some(&mut policy)}else{None})
    }else{
        compiler::native_export_unit(linked_store.link(&lock,None,"app")?,entry)
    }
}

pub fn build_standalone_emitter(
    emitter_dir: &Path,
    compiler_executable: &Path,
    controller_source: &Path,
    scratch: &Path,
    output: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        use crate::{
            native_compiler::{call_standalone, NativeEmitter, Scratch},
            native_image::{self, Entry},
        };
        if output.symlink_metadata().is_ok() {
            return Err("output already exists".into());
        }
        let lock = PackageLock::read(&emitter_dir.join("bina.lock"))?;
        let mut store = PackageStore::open(&emitter_dir.join("cache"))?;
        let policy = store.link(&lock, None, "app")?;
        let mut emitter = NativeEmitter::build(&policy, scratch)?;
        let scratch_dir = Scratch::new(scratch)?;
        let code = call_standalone(
            &fs::canonicalize(compiler_executable).map_err(|e| e.to_string())?,
            &scratch_dir,
            source(controller_source)?.as_bytes(),
        )?;
        let dispatch = compiler::load_compiled_package(&code)?;
        let mut extras = Vec::new();
        for (alias, file) in [("output", "package_writer.bina"), ("header", "macho_header.bina"), ("sign", "macho_signature.bina"), ("hash", "sha256.bina"), ("ranges", "package_ranges.bina"), ("window", "emitter_windows.bina"), ("symbols", "link_symbols.bina"), ("rules", "type_rules.bina"), ("type_scan", "native_type_scan.bina")] {
            if dispatch.imports().iter().any(|i| i.alias == alias) {
                let bytes = call_standalone(
                    &fs::canonicalize(compiler_executable).map_err(|e| e.to_string())?,
                    &scratch_dir,
                    source(&controller_source.with_file_name(file))?.as_bytes(),
                ).map_err(|e| format!("compile emitter module {file}: {e}"))?;
                compiler::load_compiled_package(&bytes)
                    .map_err(|e| format!("invalid emitter module {file}: {e}"))?;
                extras.push((alias, bytes));
            }
        }
        let extras: Vec<_> = extras.iter().map(|(alias, bytes)| (*alias, bytes.as_slice())).collect();
        let unit = link_native_controller(&store, lock, scratch, &code, "emit_stage", None, &extras)?;
        let machine = emitter.emit(&unit, "emit_stage", true)?;
        let image = native_image::encode(&[Entry {
            arity: 5,
            types: [2, 2, 2, 2, 2, 0, 0, 0],
            result: 2,
            code: machine,
        }])?;
        packages::write_new_executable(output, &crate::macho_exit::from_image(&image)?)
            .map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "macos")))]
    {
        let _ = (
            emitter_dir,
            compiler_executable,
            controller_source,
            scratch,
            output,
        );
        Err("standalone emitter requires ARM64 macOS".into())
    }
}

pub fn emit_with_standalone_emitter(
    executable: &Path,
    scratch: &Path,
    input: &Path,
    export: &str,
    output: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        use crate::{
            native_compiler::StandaloneEmitter,
            native_image::{self, Entry},
        };
        if output.symlink_metadata().is_ok() {
            return Err("output already exists".into());
        }
        let mut bytes = Vec::new();
        fs::File::open(input)
            .map_err(|e| e.to_string())?
            .take(65535)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 65534 {
            return Err("ARM64 export input budget".into());
        }
        let program = compiler::load_compiled_package(&bytes)?;
        let sig = program
            .exports()
            .into_iter()
            .find(|s| s.name == export)
            .ok_or("missing export")?;
        let mut emitter = StandaloneEmitter::open(executable, scratch)?;
        let code = emitter.emit(&bytes, export, false)?;
        let tag = |t: compiler::Ty| match t {
            compiler::Ty::Int => 0,
            compiler::Ty::Bool => 1,
            compiler::Ty::Bytes => 2,
            compiler::Ty::Ref => 3,
        };
        if sig.parameters.len() > 8 {
            return Err("unsupported export arity".into());
        }
        let mut types = [0; 8];
        for (i, t) in sig.parameters.iter().enumerate() {
            types[i] = tag(*t);
        }
        let image = native_image::encode(&[Entry {
            arity: sig.parameters.len() as u8,
            types,
            result: tag(sig.returns),
            code,
        }])?;
        packages::write_new(output, &image).map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "macos")))]
    {
        let _ = (executable, scratch, input, export, output);
        Err("standalone emitter requires ARM64 macOS".into())
    }
}

// A fresh source rebuild has no external package identities to resolve.
// Link its explicit in-memory dependency closure directly. The installed
// distribution path continues to enforce content-addressed package locks.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn fresh_dependencies(
    deps: &str,
    root: &str,
    extras: &[(&str, &str)],
    has_module: impl Fn(&str) -> bool,
) -> R<std::collections::BTreeMap<(String,String),String>> {
    use std::collections::BTreeMap;
    let mut declared = BTreeMap::new();
    let mut driver = None;
    for line in deps.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        match fields.as_slice() {
            ["root", "app", target] if driver.is_none() => driver = Some(*target),
            ["dep", from, alias, to] => {
                if !has_module(*from) || !has_module(*to) ||
                    declared.insert((from.to_string(), alias.to_string()), to.to_string()).is_some() {
                    return Err("invalid fresh module dependency".into());
                }
            }
            _ => return Err("invalid fresh module manifest".into()),
        }
    }
    let driver = driver.ok_or("missing fresh module driver")?;
    if !has_module(driver) { return Err("missing fresh module driver".into()); }
    if declared.insert((root.to_owned(), "driver".into()),driver.into()).is_some() {
        return Err("duplicate fresh module driver edge".into());
    }
    for &(alias,target) in extras {
        if !has_module(target) ||
            declared.insert((root.into(),alias.into()),target.into()).is_some() {
            return Err("invalid fresh controller dependency".into());
        }
    }
    if has_module("standalone_ranges") && has_module("standalone_output") {
        if declared.insert(("standalone_ranges".into(),"output".into()),"standalone_output".into()).is_some() {
            return Err("duplicate fresh ranges output edge".into());
        }
    }
    if has_module("standalone_type_scan") {
        for (module,alias,target) in [
            ("standalone_ranges","type_scan","standalone_type_scan"),
            ("standalone_type_scan","rules","standalone_rules"),
            ("standalone_type_scan","output","standalone_output"),
        ] {
            if !has_module(module) || !has_module(target) ||
                declared.insert((module.into(),alias.into()),target.into()).is_some() {
                return Err("invalid fresh type scan edge".into());
            }
        }
    } else if has_module("standalone_ranges") && has_module("standalone_rules") {
        if declared.insert(("standalone_ranges".into(),"rules".into()),"standalone_rules".into()).is_some() {
            return Err("duplicate fresh ranges type rules edge".into());
        }
    }
    if has_module("standalone_window") {
        if declared.insert(("standalone_window".into(), "driver".into()), driver.into()).is_some() {
            return Err("duplicate fresh emission-window driver edge".into());
        }
    }
    Ok(declared)
}

// Plan source compilation from the declared graph. Bina computes which
// modules are reachable; the host checks closure and never executes an
// operation encoded in the manifest.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn native_source_plan(
    names: &std::collections::BTreeSet<String>,
    declared: &std::collections::BTreeMap<(String,String),String>,
    root: &str,
    policy: &mut compiler::LinkPolicy<'_>,
) -> R<std::collections::BTreeSet<String>> {
    use std::collections::BTreeMap;
    if names.len() > 4096 { return Err("native source graph budget".into()); }
    let ids: BTreeMap<_,_> = names.iter().enumerate().map(|(i,name)| (name.as_str(), (i+1) as u16)).collect();
    let root_id = *ids.get(root).ok_or("missing native source root")?;
    let mut edges = Vec::new();
    for ((from,_),to) in declared {
        let a = ids.get(from.as_str()).ok_or("unknown native source")?;
        let b = ids.get(to.as_str()).ok_or("unknown native source dependency")?;
        edges.extend_from_slice(&a.to_be_bytes());
        edges.extend_from_slice(&b.to_be_bytes());
    }
    let request = [(names.len() as u16).to_be_bytes(),root_id.to_be_bytes()].concat();
    let flags = policy(9,&edges,&request)?.ok_or("native source planner unavailable")?;
    if flags.len()!=names.len() || flags[root_id as usize-1]!=1 ||
        flags.iter().any(|&f| f>1) || flags.iter().filter(|&&f|f==1).count()>128 {
        return Err("invalid native source plan".into());
    }
    let selected: std::collections::BTreeSet<_> = names.iter().zip(flags).filter(|(_,flag)|*flag==1)
        .map(|(name,_)|name.clone()).collect();
    if declared.iter().any(|((from,_),to)| selected.contains(from) && !selected.contains(to)) {
        return Err("incomplete native source plan".into());
    }
    Ok(selected)
}

#[cfg(all(test, target_arch = "aarch64", target_os = "macos"))]
fn link_fresh_modules(
    modules: std::collections::BTreeMap<String, compiler::Program>,
    deps: &str,
    root: &str,
    extras: &[(&str, &str)],
    native: Option<&mut compiler::LinkPolicy<'_>>,
    native_aliases: Option<&std::collections::BTreeMap<String,Vec<String>>>,
) -> R<(std::collections::BTreeMap<String, compiler::Program>,
        std::collections::BTreeMap<(String,String),String>)> {
    let declared = fresh_dependencies(deps,root,extras,|name| modules.contains_key(name))?;
    link_fresh_module_plan(modules,root,declared,native,native_aliases)
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn link_fresh_module_plan(
    mut modules: std::collections::BTreeMap<String, compiler::Program>,
    root: &str,
    declared: std::collections::BTreeMap<(String,String),String>,
    native: Option<&mut compiler::LinkPolicy<'_>>,
    native_aliases: Option<&std::collections::BTreeMap<String,Vec<String>>>,
) -> R<(std::collections::BTreeMap<String, compiler::Program>,
        std::collections::BTreeMap<(String,String),String>)> {
    use std::collections::{BTreeMap, BTreeSet};
    // Use the same native reachability operation as the function linker.
    // Keep the legacy traversal for older emitters.
    if let Some(policy) = native {
        if modules.len() > 4096 { return Err("native module graph budget".into()); }
        let ids: BTreeMap<_,_> = modules.keys().enumerate()
            .map(|(i,name)| (name.clone(), (i+1) as u16)).collect();
        let root_id = *ids.get(root).ok_or("missing fresh module")?;
        let mut graph = Vec::new();
        // Reuse the same checked alias table for reachability and binding.
        // Keep unresolved aliases until reachability is known: an unreachable
        // module may have imports outside the selected source plan.
        let mut bindings = BTreeMap::new();
        for (name,program) in &modules {
            let aliases = if let Some(tables) = native_aliases {
                tables.get(name).ok_or("missing native import table")?.clone()
            } else {
                program.imports().into_iter().map(|i| i.alias).collect()
            };
            let mut rows = Vec::with_capacity(aliases.len());
            for alias in aliases {
                let key = (name.clone(),alias);
                let target = declared.get(&key);
                if let Some(target) = target {
                    graph.extend_from_slice(&ids[name].to_be_bytes());
                    graph.extend_from_slice(&ids[target].to_be_bytes());
                }
                rows.push((key,target));
            }
            bindings.insert(name.clone(),rows);
        }
        let request = [(modules.len() as u16).to_be_bytes(),root_id.to_be_bytes()].concat();
        let flags = policy(9,&graph,&request)?.ok_or("native module graph unavailable")?;
        if flags.len() != modules.len() || flags[root_id as usize-1] != 1 ||
            flags.iter().any(|&f| f > 1) || flags.iter().filter(|&&f| f == 1).count() > 128 {
            return Err("invalid native module graph".into());
        }
        let mut selected = BTreeMap::new();
        let mut edges = BTreeMap::new();
        for (name,program) in modules {
            if flags[ids[&name] as usize-1] == 0 { continue; }
            for (key,target) in bindings.remove(&name).ok_or("missing native module bindings")? {
                let target = target.ok_or("undeclared fresh module dependency")?;
                if flags[ids[target] as usize-1] != 1 {
                    return Err("incomplete native module closure".into());
                }
                edges.insert(key,target.clone());
            }
            selected.insert(name,program);
        }
        return Ok((selected,edges));
    }
    let mut pending = vec![root.to_owned()];
    let mut seen = BTreeSet::new();
    let mut selected = BTreeMap::new();
    let mut edges = BTreeMap::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) { continue; }
        if seen.len() > 128 { return Err("fresh module budget".into()); }
        let program = modules.remove(&name).ok_or("missing fresh module")?;
        for import in program.imports() {
            let key = (name.clone(),import.alias);
            let target = declared.get(&key).ok_or("undeclared fresh module dependency")?;
            pending.push(target.clone());
            edges.insert(key,target.clone());
        }
        selected.insert(name,program);
    }
    Ok((selected,edges))
}

#[cfg(all(test, target_arch = "aarch64", target_os = "macos"))]
mod fresh_module_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn native_source_plan_selects_only_declared_reachable_modules() -> R<()> {
        let names: std::collections::BTreeSet<String> = ["driver","leaf","pipeline","unused"]
            .into_iter().map(str::to_owned).collect();
        let deps = "root app driver\ndep driver leaf leaf\n";
        let declared = fresh_dependencies(deps,"pipeline",&[],|name| names.contains(name))?;
        let mut plan = |op: u8, edges:&[u8], request:&[u8]| {
            assert_eq!(op,9);
            assert_eq!(edges,[0,1,0,2,0,3,0,1]);
            assert_eq!(request,[0,4,0,3]);
            Ok(Some(vec![1,1,1,0]))
        };
        let selected = native_source_plan(&names,&declared,"pipeline",&mut plan)?;
        assert_eq!(selected.into_iter().collect::<Vec<_>>(),["driver","leaf","pipeline"]);
        let mut omitted = |_:u8,_:&[u8],_:&[u8]| Ok(Some(vec![1,0,1,0]));
        assert!(native_source_plan(&names,&declared,"pipeline",&mut omitted).is_err());
        Ok(())
    }

    #[test]
    fn unselected_sources_are_not_opened_before_native_compile() -> R<()> {
        let root = std::env::temp_dir();
        let temp = crate::native_compiler::Scratch::new(&root)?;
        fs::write(temp.0.join("selected.bina"), "fn main()->Int{42}").map_err(|e| e.to_string())?;
        let recipes = vec![
            ("unused", "intentionally-missing.bina"),
            ("selected", "selected.bina"),
        ];
        let loaded = load_sources(&temp.0, recipes.clone(), |name| name=="selected")?;
        assert_eq!(loaded,[("selected","fn main()->Int{42}".into())]);
        assert!(load_sources(&temp.0,recipes,|_|true).is_err());
        Ok(())
    }

    #[test]
    fn lexer_components_use_declared_file_dependencies() -> R<()> {
        let sources: std::collections::BTreeMap<_, _> = compiler_source_recipes().into_iter().collect();
        assert_eq!(sources.get("lexer"), Some(&"lexer_tokens.bina"));
        assert_eq!(sources.get("lexer_chars"), Some(&"lexer_chars.bina"));
        assert_eq!(sources.get("lexer_utf8"), Some(&"utf8.bina"));
        let graph = fresh_dependencies(COMPILER_DEPS, "pipeline", &[], |name| {
            name == "pipeline" || sources.contains_key(name)
        })?;
        assert_eq!(graph.get(&("lexer".into(), "chars".into())).map(String::as_str), Some("lexer_chars"));
        assert_eq!(graph.get(&("lexer".into(), "utf8".into())).map(String::as_str), Some("lexer_utf8"));
        Ok(())
    }

    fn fixture() -> R<BTreeMap<String,compiler::Program>> {
        [
            ("pipeline","import driver.answer()->Int; pub fn run()->Int{driver.answer()} fn main()->Int{0}"),
            ("driver","import leaf.value()->Int; pub fn answer()->Int{leaf.value()+2} fn main()->Int{0}"),
            ("leaf","pub fn value()->Int{40} fn main()->Int{0}"),
            ("unused","pub fn value()->Int{99} fn main()->Int{0}"),
        ].into_iter().map(|(name,code)| Ok((name.into(),compiler::check_source(code)?))).collect()
    }

    #[test]
    fn fresh_link_selects_only_imported_modules() -> R<()> {
        let manifest = "root app driver\ndep driver leaf leaf\n";
        let (programs,edges) = link_fresh_modules(fixture()?,manifest,"pipeline",&[],None,None)?;
        assert_eq!(programs.len(),3);
        assert!(!programs.contains_key("unused"));
        let linked = compiler::link("pipeline",programs,&edges)?;
        assert_eq!(linked.call_export("run",&[])?,compiler::Val::Int(42));
        Ok(())
    }

    #[test]
    fn native_alias_plan_binds_the_same_edges_it_used_for_reachability() -> R<()> {
        // Inject the output of the alias layer to isolate this test from the
        // Rust program parser. Rebuild cross-checks that output before planning.
        let mut aliases = BTreeMap::from([
            ("pipeline".into(),vec!["alternate".into()]),
            ("driver".into(),vec!["leaf".into()]),
            ("leaf".into(),Vec::new()),
            ("unused".into(),vec!["not_declared".into()]),
        ]);
        let declared = BTreeMap::from([
            (("pipeline".into(),"alternate".into()),"driver".into()),
            (("driver".into(),"leaf".into()),"leaf".into()),
        ]);
        let mut plan = |op,a:&[u8],b:&[u8]| {
            assert_eq!(op,9);
            assert_eq!(a,&[0,1,0,2,0,3,0,1]);
            assert_eq!(b,&[0,4,0,3]);
            Ok(Some(vec![1,1,1,0]))
        };
        let (selected,edges)=link_fresh_module_plan(fixture()?,"pipeline",declared.clone(),Some(&mut plan),Some(&aliases))?;
        assert!(!selected.contains_key("unused"));
        assert_eq!(edges,declared);
        aliases.get_mut("pipeline").unwrap().push("not_declared".into());
        assert!(link_fresh_module_plan(fixture()?,"pipeline",declared,Some(&mut plan),Some(&aliases)).is_err());
        Ok(())
    }

    #[test]
    fn fresh_native_module_closure_checks_response() -> R<()> {
        let manifest = "root app driver\ndep driver leaf leaf\n";
        let mut native = |op,a:&[u8],b:&[u8]| {
            assert_eq!(op,9);
            assert_eq!(a,&[0,1,0,2,0,3,0,1]);
            assert_eq!(b,&[0,4,0,3]);
            Ok(Some(vec![1,1,1,0]))
        };
        let (programs,edges) = link_fresh_modules(fixture()?,manifest,"pipeline",&[],Some(&mut native),None)?;
        let linked = compiler::link("pipeline",programs,&edges)?;
        assert_eq!(linked.call_export("run",&[])?,compiler::Val::Int(42));
        for flags in [vec![1,0,1,0],vec![1,1,0,0],vec![1,1,1,2],vec![1]] {
            let mut invalid = |_,_:&[u8],_:&[u8]| Ok(Some(flags.clone()));
            assert!(link_fresh_modules(fixture()?,manifest,"pipeline",&[],Some(&mut invalid),None).is_err());
        }
        Ok(())
    }

    #[test]
    fn fresh_link_rejects_bad_manifests() -> R<()> {
        for manifest in [
            "root app driver\n",
            "root app driver\ndep driver leaf absent\n",
            "root app driver\ndep driver leaf leaf\ndep driver leaf unused\n",
            "root app driver\nroot app leaf\n",
        ] {
            assert!(link_fresh_modules(fixture()?,manifest,"pipeline",&[],None,None).is_err());
        }
        Ok(())
    }
}

#[cfg(any(test, all(target_arch = "aarch64", target_os = "macos")))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PairedTarget {
    Compiler,
    Emitter,
}

#[cfg(any(test, all(target_arch = "aarch64", target_os = "macos")))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PairedStep {
    Link(PairedTarget),
    Emit(PairedTarget),
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
impl PairedStep {
    fn code(self) -> u8 {
        match self {
            Self::Link(PairedTarget::Compiler) => 1,
            Self::Link(PairedTarget::Emitter) => 2,
            Self::Emit(PairedTarget::Compiler) => 3,
            Self::Emit(PairedTarget::Emitter) => 4,
        }
    }

    fn decode(code: u8) -> R<Self> {
        match code {
            1 => Ok(Self::Link(PairedTarget::Compiler)),
            2 => Ok(Self::Link(PairedTarget::Emitter)),
            3 => Ok(Self::Emit(PairedTarget::Compiler)),
            4 => Ok(Self::Emit(PairedTarget::Emitter)),
            _ => Err("invalid native rebuild continuation".into()),
        }
    }
}

#[cfg(any(test, all(target_arch = "aarch64", target_os = "macos")))]
fn checked_paired_plan(reply: &[u8], require_native_plan: bool) -> R<[PairedStep; 4]> {
    use PairedStep::{Emit, Link};
    use PairedTarget::{Compiler, Emitter};
    let steps = match reply {
        [] | [1, 2] | [2, 1] if require_native_plan => {
            return Err("native rebuild acceptance requires an explicit four-step Bina plan".into());
        }
        [] | [1, 2] => [1, 2, 3, 4],
        [2, 1] => [2, 1, 4, 3],
        [a, b, c, d] => [*a, *b, *c, *d],
        _ => return Err("invalid native paired rebuild plan length".into()),
    };
    let mut plan = [Link(Compiler); 4];
    let mut seen = 0u8;
    for (slot, code) in plan.iter_mut().zip(steps) {
        let (step, needs) = match code {
            1 => (Link(Compiler), 0),
            2 => (Link(Emitter), 0),
            3 => (Emit(Compiler), 1 << 1),
            4 => (Emit(Emitter), 1 << 2),
            _ => return Err("unknown native paired rebuild step".into()),
        };
        let bit = 1 << code;
        if seen & bit != 0 || seen & needs != needs {
            return Err("duplicate or out-of-order native paired rebuild step".into());
        }
        seen |= bit;
        *slot = step;
    }
    Ok(plan)
}

#[test]
fn native_paired_plan_checks_dependencies_and_compatibility() {
    use PairedStep::{Emit, Link};
    use PairedTarget::{Compiler, Emitter};
    assert_eq!(checked_paired_plan(&[], false).unwrap(), [Link(Compiler), Link(Emitter), Emit(Compiler), Emit(Emitter)]);
    assert_eq!(checked_paired_plan(&[2, 1], false).unwrap(), [Link(Emitter), Link(Compiler), Emit(Emitter), Emit(Compiler)]);
    assert_eq!(checked_paired_plan(&[2, 4, 1, 3], true).unwrap(), [Link(Emitter), Emit(Emitter), Link(Compiler), Emit(Compiler)]);
    for legacy in [&[][..], &[1, 2], &[2, 1]] {
        assert!(checked_paired_plan(legacy, true).unwrap_err().contains("explicit four-step"));
    }
    for bad in [&[1][..], &[2, 2], &[4, 2, 1, 3], &[1, 1, 2, 3], &[1, 2, 3, 9]] {
        assert!(checked_paired_plan(bad, true).is_err());
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
struct NativeRecipePlan {
    root: String,
    entry: String,
    recipes: Vec<(String,String)>,
    declared: std::collections::BTreeMap<(String,String),String>,
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn decode_native_recipe(reply:&[u8])->R<NativeRecipePlan> {
    use std::collections::{BTreeMap,BTreeSet};
    fn field(input:&mut &[u8])->R<String>{
        let (&n,rest)=input.split_first().ok_or("missing native recipe field")?;
        let n=usize::from(n);
        if n==0 || n>128 || rest.len()<n {return Err("invalid native recipe field length".into());}
        let (bytes,next)=rest.split_at(n);
        *input=next;
        std::str::from_utf8(bytes).map(str::to_owned).map_err(|_|"invalid native recipe text".into())
    }
    fn ident(s:&str)->bool{
        !s.is_empty() && s.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'_')
    }
    if reply.first()!=Some(&9) || reply.len()>16384 {return Err("invalid native recipe manifest".into());}
    let mut input=&reply[1..];
    let mut root=None;
    let mut recipes=Vec::new();
    let mut names=BTreeSet::new();
    let mut declared=BTreeMap::new();
    while let Some((&kind,tail))=input.split_first(){
        input=tail;
        let a=field(&mut input)?;
        let b=field(&mut input)?;
        if !ident(&a) {return Err("invalid native recipe name".into());}
        match kind {
            b'R' if root.is_none() && ident(&b)=>root=Some((a,b)),
            b'M' if b.strip_suffix(".bina").is_some_and(ident) && names.insert(a.clone())=>recipes.push((a,b)),
            b'D' if ident(&b)=>{
                let to=field(&mut input)?;
                if !ident(&to) || declared.insert((a,b),to).is_some(){
                    return Err("duplicate or invalid native recipe dependency".into());
                }
            }
            _=>return Err("invalid native recipe record".into()),
        }
    }
    let (root,entry)=root.ok_or("missing native recipe root")?;
    if !names.contains(&root) || names.len()>128 || declared.iter().any(|((from,_),to)|!names.contains(from)||!names.contains(to)){
        return Err("unknown native recipe module".into());
    }
    Ok(NativeRecipePlan{root,entry,recipes,declared})
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn rebuild_fresh_target(
    sources: &Path,
    previous: &Path,
    temp: &crate::native_compiler::Scratch,
    emitter: &crate::native_compiler::StandaloneEmitter,
    require_native_link: bool,
    target: PairedTarget,
) -> R<Vec<u8>> {
    use std::collections::BTreeMap;
    let path_input = crate::native_compiler::standalone_supports_source_path(previous)?;
    let native_batch = crate::native_compiler::standalone_output_abi(previous)? >= 4;
    let native_imports = emitter.supports_import_aliases()?;
    let extended = emitter.supports_link_graph()?;
    let native_writer = emitter.supports_package_writer()?;
    let relocation = emitter.supports_relocation()?;
    let raw_link = emitter.supports_raw_link()?;
    if require_native_link && !(native_imports && extended && native_writer && relocation && raw_link) {
        return Err("native-link acceptance requires the full native emitter linker protocol".into());
    }
    let verify = |bytes: Vec<u8>| -> R<(compiler::Program,Vec<String>,Vec<u8>,Vec<u8>)> {
        let checked = compiler::load_compiled_package(&bytes)?;
        let expected: Vec<_> = checked.imports().into_iter().map(|i| i.alias).collect();
        let aliases = if native_imports {
            let result = emitter.import_aliases(&bytes)?;
            if result != expected { return Err("native import table differs from checked IR".into()); }
            result
        } else { expected };
        let expected_symbols = compiler::checked_symbol_table(&checked);
        let symbols = if let Some(native) = emitter.export_symbols(&bytes)? {
            if native != expected_symbols { return Err("native export table differs from checked IR".into()); }
            native
        } else { expected_symbols };
        Ok((checked,aliases,symbols,bytes))
    };
    // Current generated Bina parses the source manifest. The host reads
    // and checks names and paths before starting any child. Old source
    // directories without this optional helper retain the seed recipe.
    let manifest_source=sources.join("rebuild_recipe_plan.bina");
    let prepared=if raw_link && path_input && emitter.supports_link_target_planner(&manifest_source)? {
        let manifest_path=sources.join(match &target {
            PairedTarget::Compiler=>"rebuild_compiler.plan",
            PairedTarget::Emitter=>"rebuild_emitter.plan",
        });
        let content=source(&manifest_path)?;
        let plan_scratch=crate::native_compiler::Scratch::new(&temp.0)?;
        let package=crate::native_compiler::compile_standalone_source_path(previous,temp,&manifest_source)?;
        let planner=emitter.build_link_target_planner(&plan_scratch,&package,"parse_recipe_manifest")?;
        let raw=emitter.run_link_target_planner(&planner,content.as_bytes())?;
        Some(decode_native_recipe(&raw)?)
    }else{None};
    let build = |modules: SourceRecipes, deps: &str, root: &str, entry: &str,
                 filename: &str, extras: &[(&str,&str)]| -> R<Vec<u8>> {
        let mut programs = BTreeMap::new();
        let mut aliases = BTreeMap::new();
        let mut symbols = BTreeMap::new();
        let mut packages = BTreeMap::new();
        let (all_recipes,names,declared)=if let Some(plan)=prepared {
            if plan.root!=root || plan.entry!=entry {return Err("native manifest root or export mismatch".into());}
            let names=plan.recipes.iter().map(|(name,_)|name.clone()).collect();
            (plan.recipes,names,plan.declared)
        }else{
        let targets: Vec<_> = extras.iter().map(|(alias,_)|(*alias,format!("standalone_{alias}"))).collect();
        let extra_edges: Vec<_> = targets.iter().map(|(alias,name)|(*alias,name.as_str())).collect();
        let mut names: std::collections::BTreeSet<_> = modules.iter().map(|(name,_)|(*name).to_owned()).collect();
        for (_,name) in &targets {
            if !names.insert(name.clone()) { return Err("duplicate fresh module".into()); }
        }
        if !names.insert(root.into()) { return Err("duplicate fresh root".into()); }
        let declared = fresh_dependencies(deps,root,&extra_edges,|name| names.contains(name))?;
            let mut all:Vec<_>=modules.into_iter().map(|(name,file)|(name.to_owned(),file.to_owned())).collect();
            all.extend(extras.iter().zip(targets).map(|((_,file),(_,name))|(name,(*file).to_owned())));
            all.push((root.into(),filename.to_owned()));
            (all,names,declared)
        };
        let mut policy = |op,a:&[u8],b:&[u8]| {
            let result = if op >= 11 && !native_writer {
                None
            } else {
                emitter.link_operation(op,a,b,extended)?
            };
            if require_native_link && result.is_none() {
                return Err(format!("native-link acceptance forbids Rust fallback for operation {op}"));
            }
            Ok(result)
        };
        let planned = if extended {
            native_source_plan(&names,&declared,root,&mut policy)?
        } else {
            names
        };
        let recipes:Vec<_>=all_recipes.into_iter().filter(|(name,_)|planned.contains(name)).collect();
        let planner_source=sources.join("link_target_plan.bina");
        let includes_planner=raw_link && path_input && emitter.supports_link_target_planner(&planner_source)?;
        let module_source=sources.join("link_module_plan.bina");
        let includes_modules=raw_link && path_input && emitter.supports_link_target_planner(&module_source)?;
        let binding_source=sources.join("link_bind_plan.bina");
        let includes_bindings=raw_link && path_input && emitter.supports_link_target_planner(&binding_source)?;
        let whole_source=sources.join("link_whole_plan.bina");
        let includes_whole=includes_planner && emitter.supports_link_target_planner(&whole_source)?;
        let mut compiled_files = if native_batch {
            let mut files: Vec<_> = recipes.iter().map(|(_, file)| sources.join(file)).collect();
            if includes_planner {files.push(planner_source.clone());}
            if includes_modules {files.push(module_source.clone());}
            if includes_bindings {files.push(binding_source.clone());}
            if includes_whole {files.push(whole_source.clone());}
            crate::native_compiler::compile_standalone_batch(previous, temp, &files)?
        } else { Vec::new() }.into_iter();
        for (name, file) in recipes {
            let compiled = if native_batch {
                compiled_files.next().ok_or_else(|| "native source batch omitted a package".to_owned())
            } else if path_input {
                crate::native_compiler::compile_standalone_source_path(previous, temp, &sources.join(file))
            } else {
                crate::native_compiler::compile_standalone_source_file(previous, temp, &sources.join(file))
            };
            let (program,imports,exports,bytes) = compiled.and_then(&verify)
                .map_err(|e|format!("{name}: {e}"))?;
            if programs.insert(name.clone(),program).is_some() { return Err("duplicate fresh module".into()); }
            aliases.insert(name.clone(),imports);
            symbols.insert(name.clone(),exports);
            packages.insert(name,bytes);
        }
        let planner_package=if includes_planner {
            let bytes=if native_batch {
                compiled_files.next().ok_or("native source batch omitted the linker package")?
            }else{
                crate::native_compiler::compile_standalone_source_path(previous,temp,&planner_source)
                    .map_err(|e|format!("compile native link target planner: {e}"))?
            };
            Some(bytes)
        }else{None};
        let module_package=if includes_modules {
            let bytes=if native_batch {
                compiled_files.next().ok_or("native source batch omitted module material package")?
            }else{
                crate::native_compiler::compile_standalone_source_path(previous,temp,&module_source)?
            };
            Some(bytes)
        }else{None};
        let binding_package=if includes_bindings {
            let bytes=if native_batch {
                compiled_files.next().ok_or("native source batch omitted link bindings package")?
            }else{
                crate::native_compiler::compile_standalone_source_path(previous,temp,&binding_source)?
            };
            Some(bytes)
        }else{None};
        let whole_package=if includes_whole {
            let bytes=if native_batch {
                compiled_files.next().ok_or("native source batch omitted whole link planner")?
            }else{
                crate::native_compiler::compile_standalone_source_path(previous,temp,&whole_source)?
            };
            Some(bytes)
        }else{None};
        if compiled_files.next().is_some() { return Err("extra native source batch package".into()); }
        // Verify the loaded modules' actual imports; a stale declared graph
        // must not silently change which functions are linked into the output.
        let (programs,edges) = link_fresh_module_plan(programs,root,declared,
            if extended { Some(&mut policy) } else { None },Some(&aliases))?;
        if raw_link {
            let planner_scratch=crate::native_compiler::Scratch::new(&temp.0)?;
            let planner=planner_package.as_deref()
                .map(|bytes|emitter.build_link_target_planner(&planner_scratch,bytes,"link_targets")).transpose()?;
            let material_scratch=crate::native_compiler::Scratch::new(&temp.0)?;
            let material=module_package.as_deref()
                .map(|bytes|emitter.build_link_target_planner(&material_scratch,bytes,"module_material")).transpose()?;
            let collect=|frame:&[u8]| emitter.run_link_target_planner(
                material.as_deref().ok_or("missing native module material planner")?,frame,
            );
            let plan=|frame:&[u8]| emitter.run_link_target_planner(
                planner.as_deref().ok_or("missing native link target planner")?,frame,
            );
            let binding_scratch=crate::native_compiler::Scratch::new(&temp.0)?;
            let binding=binding_package.as_deref()
                .map(|bytes|emitter.build_link_target_planner(&binding_scratch,bytes,"bind_modules")).transpose()?;
            let bind=|frame:&[u8]| emitter.run_link_target_planner(
                binding.as_deref().ok_or("missing native binding planner")?,frame,
            );
            let whole_scratch=crate::native_compiler::Scratch::new(&temp.0)?;
            let whole=whole_package.as_deref()
                .map(|bytes|emitter.build_link_target_planner(&whole_scratch,bytes,"whole_link")).transpose()?;
            let run_whole=|frame:&[u8]| -> R<Vec<u8>> {
                let stage=|input:&[u8]| emitter.run_link_target_planner(
                    whole.as_deref().ok_or("missing whole link planner")?,input);
                let graph=stage(frame)?;
                if !graph.starts_with(&[255,255]) {return Err("native whole link graph rejected".into());}
                let dense=plan(&graph)?;
                if dense.first()!=Some(&4) || dense.len()>4097 || 4+dense.len()+frame.len()>65_534 {
                    return Err("native whole link density rejected".into());
                }
                let mut request=vec![255,247];
                request.extend_from_slice(&(dense.len() as u16).to_be_bytes());
                request.extend_from_slice(&dense);
                request.extend_from_slice(frame);
                let job=stage(&request)?;
                if !job.starts_with(&[255,249]) {return Err("native whole link assembly plan rejected".into());}
                plan(&job)
            };
            return compiler::link_encoded_unit(root,entry,&programs,&edges,&packages,&symbols,
                &mut policy,require_native_link,
                planner.as_ref().map(|_| &plan as &dyn Fn(&[u8])->R<Vec<u8>>),
                material.as_ref().map(|_| &collect as &dyn Fn(&[u8])->R<Vec<u8>>),
                binding.as_ref().map(|_| &bind as &dyn Fn(&[u8])->R<Vec<u8>>),
                whole.as_ref().map(|_| &run_whole as &dyn Fn(&[u8])->R<Vec<u8>>));
        }
        let linked = if relocation {
            compiler::link_relocated_with_symbols(root,programs,&edges,&mut policy,&symbols)?
        } else {
            compiler::link(root,programs,&edges)?
        };
        compiler::native_export_unit_with_policy(linked,entry,if extended {Some(&mut policy)} else {None})
    };
    match target {
        PairedTarget::Compiler => build(compiler_source_recipes(),COMPILER_DEPS,"pipeline","compile_pipeline",
            "compile_pipeline.bina",&[]),
        PairedTarget::Emitter => build(emitter_source_recipes(),EMITTER_DEPS,"controller","emit_stage",
            "native_emitter_dispatch.bina",&[
                ("output","package_writer.bina"),("header","macho_header.bina"),
                ("sign","macho_signature.bina"),("hash","sha256.bina"),("ranges","package_ranges.bina"),
                ("window","emitter_windows.bina"),("symbols","link_symbols.bina"),("rules","type_rules.bina"),("type_scan","native_type_scan.bina"),
            ]),
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn rebuild_native_units(
    sources: &Path,
    previous: &Path,
    scratch: &Path,
) -> R<(
    Vec<u8>,
    PackageLock,
    PackageStore,
    crate::native_compiler::Scratch,
)> {
    // Keep the distribution cache alive until the old rebuild path finishes.
    // The private scratch owner must outlive every access to its stores.
    let previous = fs::canonicalize(previous).map_err(|e| e.to_string())?;
    let temp = crate::native_compiler::Scratch::new(scratch)?;
    let compile = |code: &str| -> R<Vec<u8>> {
        let bytes = crate::native_compiler::call_standalone(&previous, &temp, code.as_bytes())?;
        if bytes.is_empty() {
            return Err("standalone compiler rejected source".into());
        }
        compiler::load_compiled_package(&bytes)?;
        Ok(bytes)
    };
    let distribution =
        |name: &str, modules: Vec<(&str, String)>, deps: &str| -> R<(PackageLock, PackageStore)> {
            let store = PackageStore::open(&temp.0.join(name))?;
            let mut spec = String::from("BINA-LOCK 1\n");
            for (module, source) in modules {
                let bytes = compile(&source).map_err(|e| format!("{module}: {e}"))?;
                let file = temp.0.join("module.bpk");
                fs::write(&file, bytes).map_err(|e| e.to_string())?;
                let digest = store.publish(&file)?;
                spec.push_str(&format!("package {module} {module} 1.0.0 {digest}\n"));
            }
            spec.push_str(deps);
            Ok((PackageLock::parse(&spec)?, store))
        };
    let (lock, store) = distribution("compiler", compiler_sources(sources)?, COMPILER_DEPS)?;
    let (emitter_lock, emitter_store) =
        distribution("emitter", emitter_sources(sources)?, EMITTER_DEPS)?;
    let controller = compile(&source(&sources.join("compile_pipeline.bina"))?)?;
    let compiler_unit =
        link_native_controller(&store, lock, scratch, &controller, "compile_pipeline", None, &[])?;
    Ok((compiler_unit, emitter_lock, emitter_store, temp))
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn pipeline_executable(code: Vec<u8>, arity: u8) -> R<Vec<u8>> {
    use crate::native_image::{self, Entry};
    let mut types = [0; 8];
    types[..arity as usize].fill(2);
    crate::macho_exit::from_image(&native_image::encode(&[Entry {
        arity,
        types,
        result: 2,
        code,
    }])?)
}

/// Use the previous standalone compiler and emitter for every source and
/// machine-code stage. Native emitters also supply executable layout and
/// signature structure; the host still links, hashes pages and publishes files.
pub fn rebuild_standalone_toolchain(
    sources: &Path,
    previous_compiler: &Path,
    previous_emitter: &Path,
    scratch: &Path,
    output: &Path,
) -> R<()> {
    rebuild_standalone_toolchain_with_policy(sources, previous_compiler, previous_emitter, scratch, output, false, false)
}

/// Acceptance mode: require native link and packaging operations. Rust still
/// owns file/process I/O, package verification, and rebuild orchestration.
pub fn rebuild_standalone_toolchain_native_link(
    sources: &Path,
    previous_compiler: &Path,
    previous_emitter: &Path,
    scratch: &Path,
    output: &Path,
) -> R<()> {
    rebuild_standalone_toolchain_with_policy(sources, previous_compiler, previous_emitter, scratch, output, true, false)
}

/// Acceptance mode: require native linking and an explicit native phase plan.
pub fn rebuild_standalone_toolchain_native_plan(
    sources: &Path,
    previous_compiler: &Path,
    previous_emitter: &Path,
    scratch: &Path,
    output: &Path,
) -> R<()> {
    rebuild_standalone_toolchain_with_policy(sources, previous_compiler, previous_emitter, scratch, output, true, true)
}

/// Apply one requested effect in a private rebuild workspace. This worker
/// has no scheduling loop and never publishes the completed toolchain.
pub fn apply_standalone_rebuild_phase(
    sources: &Path,
    previous_compiler: &Path,
    previous_emitter: &Path,
    workspace: &Path,
    phase: u8,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        use crate::native_compiler::{self, Scratch, StandaloneEmitter};
        fn directory(path: &Path) -> R<()> {
            if !path.symlink_metadata().map_err(|e| format!("{}: {e}", path.display()))?.is_dir() {
                return Err(format!("expected a real staging directory: {}", path.display()));
            }
            Ok(())
        }
        let step = PairedStep::decode(phase)?;
        directory(workspace)?;
        let ready = workspace.join("ready");
        directory(&ready)?;
        let target = match step {
            PairedStep::Link(target) | PairedStep::Emit(target) => target,
        };
        let (unit_name, file, entry) = match target {
            PairedTarget::Compiler => ("compiler.bpk", "compiler.native", "compile_pipeline"),
            PairedTarget::Emitter => ("emitter.bpk", "emitter.native", "emit_stage"),
        };
        let unit_file = workspace.join(unit_name);
        let previous = fs::canonicalize(previous_compiler).map_err(|e| e.to_string())?;
        let scratch = Scratch::new(workspace)?;
        let mut emitter = StandaloneEmitter::open(previous_emitter, workspace)?;
        match step {
            PairedStep::Link(_) => {
                if unit_file.symlink_metadata().is_ok() {
                    return Err(format!("linked unit already exists: {unit_name}"));
                }
                let unit = rebuild_fresh_target(sources, &previous, &scratch, &emitter, true, target)?;
                if native_compiler::stage_standalone_linked_package(&previous, &scratch, &unit_file, &unit)? {
                    Ok(())
                } else {
                    packages::write_new(&unit_file, &unit).map_err(|e| e.to_string())
                }
            }
            PairedStep::Emit(_) => {
                const MAX_UNIT: u64 = 64 * 1024 * 1024;
                let dest = ready.join(file);
                if dest.symlink_metadata().is_ok() {
                    return Err(format!("staged executable already exists: {file}"));
                }
                let meta = unit_file.symlink_metadata()
                    .map_err(|_| format!("missing linked unit for {file}"))?;
                if !meta.is_file() || meta.len() > MAX_UNIT {
                    return Err(format!("invalid linked unit for {file}"));
                }
                let image = match emitter.emit_rebuild_file(&unit_file, meta.len(), entry)? {
                    Some(image) => image,
                    None => {
                        let mut unit = Vec::new();
                        fs::File::open(&unit_file).and_then(|f| f.take(MAX_UNIT + 1).read_to_end(&mut unit))
                            .map_err(|e| e.to_string())?;
                        if unit.len() as u64 > MAX_UNIT { return Err("linked unit exceeds size limit".into()); }
                        emitter.emit_linked_executable(&unit, entry, Some(&unit_file))?
                    }
                };
                if native_compiler::standalone_output_abi(&previous)? >= 1 {
                    native_compiler::write_standalone_executable(&previous, &scratch, &dest, &image)
                } else {
                    packages::write_new_executable(&dest, &image).map_err(|e| e.to_string())
                }
            }
        }
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "macos")))]
    {
        let _ = (sources, previous_compiler, previous_emitter, workspace, phase);
        Err("standalone rebuild phases require ARM64 macOS".into())
    }
}

/// CLI entry for the strict rebuild. A capable emitter drives and
/// publishes the four phases itself; earlier emitters retain the strict
/// host loop. The explicit worker still supplies individual Rust effects.
pub fn rebuild_standalone_toolchain_supervised(
    sources: &Path,
    previous_compiler: &Path,
    previous_emitter: &Path,
    scratch: &Path,
    output: &Path,
    worker: &Path,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        use crate::native_compiler::{self, Scratch};
        if native_compiler::native_stage_abi(previous_emitter)? >= 3 {
            if output.symlink_metadata().is_ok() { return Err("output already exists".into()); }
            let output = std::path::absolute(output).map_err(|e| e.to_string())?;
            let parent = output.parent().ok_or("missing output parent")?;
            let workspace = Scratch::new(parent)?;
            fs::create_dir(workspace.0.join("ready")).map_err(|e| e.to_string())?;
            let absolute = |path: &Path| std::path::absolute(path).map_err(|e| e.to_string());
            let result = std::process::Command::new(absolute(previous_emitter)?)
                .arg("rebuild-phases").arg(absolute(worker)?).arg(absolute(sources)?)
                .arg(absolute(previous_compiler)?).arg(&workspace.0).arg(&output)
                .env_clear().current_dir(scratch).stdin(std::process::Stdio::null())
                .output().map_err(|e| e.to_string())?;
            if !result.status.success() {
                return Err(format!("native rebuild supervisor failed: {}", String::from_utf8_lossy(&result.stderr).trim()));
            }
            if workspace.0.join("ready").exists() ||
                !["compiler.native", "emitter.native"].iter().all(|file| output.join(file).is_file())
            {
                return Err("native supervisor did not publish both executables".into());
            }
            fs::File::open(parent).and_then(|dir| dir.sync_all())
                .map_err(|e| format!("toolchain published but directory sync failed: {e}"))?;
            return Ok(());
        }
    }
    let _ = worker;
    rebuild_standalone_toolchain_native_plan(sources, previous_compiler, previous_emitter, scratch, output)
}

// Stage on the destination filesystem. A reader sees either no directory
// or the entire pair. Exclusive rename also protects a concurrent publisher.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn publish_standalone_pair(
    output: &Path,
    images: Vec<(&str, Vec<u8>)>,
    mut write: impl FnMut(&Path, &[u8]) -> R<()>,
    publish: impl FnOnce(&Path, &Path) -> R<()>,
) -> R<()> {
    let parent = output.parent().filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = crate::native_compiler::Scratch::new(parent)?;
    let pair = staging.0.join("pair");
    fs::create_dir(&pair).map_err(|e| e.to_string())?;
    for (file, image) in images {
        write(&pair.join(file), &image)?;
    }
    publish(&pair, output)?;
    fs::File::open(parent).and_then(|dir| dir.sync_all())
        .map_err(|e| format!("toolchain published but directory sync failed: {e}"))
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn publish_standalone_directory_legacy(staged: &Path, destination: &Path) -> R<()> {
    rustix::fs::renameat_with(
        rustix::fs::CWD, staged, rustix::fs::CWD, destination,
        rustix::fs::RenameFlags::NOREPLACE,
    ).map_err(|e| e.to_string())
}

#[cfg(all(test, target_arch = "aarch64", target_os = "macos"))]
#[test]
fn paired_publication_keeps_existing_output_and_hides_partial_writes() -> R<()> {
    let temp = crate::native_compiler::Scratch::new(&std::env::temp_dir())?;
    let output = temp.0.join("pair");
    let images = || vec![("compiler.native", vec![1]), ("emitter.native", vec![2])];
    let write = |dest: &Path, image: &[u8]| packages::write_new_executable(dest, image).map_err(|e| e.to_string());
    let broken = vec![("compiler.native", vec![1]), ("compiler.native", vec![2])];
    assert!(publish_standalone_pair(&output, broken, write, publish_standalone_directory_legacy).is_err());
    assert!(!output.exists());
    assert_eq!(fs::read_dir(&temp.0).map_err(|e| e.to_string())?.count(), 0);
    publish_standalone_pair(&output, images(), write, publish_standalone_directory_legacy)?;
    assert_eq!(fs::read(output.join("compiler.native")).unwrap(), [1]);
    assert_eq!(fs::read(output.join("emitter.native")).unwrap(), [2]);
    let existing = temp.0.join("existing");
    fs::create_dir(&existing).unwrap();
    assert!(publish_standalone_pair(&existing, images(), write, publish_standalone_directory_legacy).is_err());
    assert_eq!(fs::read_dir(existing).unwrap().count(), 0);
    Ok(())
}

fn rebuild_standalone_toolchain_with_policy(
    sources: &Path,
    previous_compiler: &Path,
    previous_emitter: &Path,
    scratch: &Path,
    output: &Path,
    require_native_link: bool,
    require_native_plan: bool,
) -> R<()> {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        if output.symlink_metadata().is_ok() {
            return Err("output already exists".into());
        }
        let mut emitter =
            crate::native_compiler::StandaloneEmitter::open(previous_emitter, scratch)?;
        let plan = checked_paired_plan(emitter.paired_rebuild_plan()?, require_native_plan)?;
        let previous = fs::canonicalize(previous_compiler).map_err(|e| e.to_string())?;
        let temp = crate::native_compiler::Scratch::new(scratch)?;
        let mut units: [Option<Vec<u8>>; 2] = [None, None];
        let mut images = Vec::with_capacity(2);
        let resume_native = emitter.supports_phase_resume()?;
        let mut completed = Vec::with_capacity(plan.len());
        for expected in plan {
            let step = if resume_native {
                let code = emitter.resume_paired_rebuild(&completed)?
                    .ok_or("native rebuild ended before all phases completed")?;
                let step = PairedStep::decode(code)?;
                if step != expected { return Err("native rebuild continuation differs from checked plan".into()); }
                step
            } else { expected };
            let target = match step {
                PairedStep::Link(target) | PairedStep::Emit(target) => target,
            };
            let (slot, file, entry) = match target {
                PairedTarget::Compiler => (0, "compiler.native", "compile_pipeline"),
                PairedTarget::Emitter => (1, "emitter.native", "emit_stage"),
            };
            match step {
                PairedStep::Link(_) => {
                    units[slot] = Some(rebuild_fresh_target(
                        sources, &previous, &temp, &emitter, require_native_link, target,
                    )?);
                }
                PairedStep::Emit(_) => {
                    let unit = units[slot].take().ok_or("missing linked native target")?;
                    images.push((file, emitter.emit_executable(&unit, entry)?));
                }
            }
            completed.push(step.code());
        }
        if resume_native && emitter.resume_paired_rebuild(&completed)?.is_some() {
            return Err("native rebuild did not finish after four phases".into());
        }
        let output_abi = crate::native_compiler::standalone_output_abi(&previous)?;
        publish_standalone_pair(output, images, |dest, image| {
            if output_abi >= 1 {
                crate::native_compiler::write_standalone_executable(&previous, &temp, dest, image)
            } else {
                packages::write_new_executable(dest, image).map_err(|e| e.to_string())
            }
        }, |staged, dest| {
            if output_abi >= 2 {
                crate::native_compiler::publish_standalone_directory(&previous, &temp, staged, dest)
            } else {
                publish_standalone_directory_legacy(staged, dest)
            }
        })
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "macos")))]
    {
        let _ = (
            sources,
            previous_compiler,
            previous_emitter,
            scratch,
            output,
            require_native_link,
            require_native_plan,
        );
        Err("standalone toolchain requires ARM64 macOS".into())
    }
}
