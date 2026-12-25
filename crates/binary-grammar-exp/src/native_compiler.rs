//! Opt-in native modules for the actual Bina checked-package compiler.
//! The package lock determines every leaf's exact checked IR. The trusted
//! Bina emitter generates instructions; the isolated host loads the native image.
//! A dedicated child executes those instructions, never an interpreter.
//! The child is not a security sandbox; the compiler and emitter are trusted.
use crate::{
    compiler::{self, Bytes, HostImports, Import, Program, Ty, Val},
    native_image::{self, Entry},
    packages::{PackageLock, PackageStore},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use sha2::{Digest, Sha256};

type R<T> = Result<T, String>;
const MAX_NATIVE_CALLS: u64 = 1_000_000;

pub(crate) struct Scratch(pub(crate) PathBuf);
impl Scratch {
    pub(crate) fn new(parent: &Path) -> R<Self> {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let path = parent.join(format!("bina-native-{}-{n}", std::process::id()));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Binding {
    import: Import,
    index: u64,
}
struct NativeLeaves {
    bindings: BTreeMap<(String, String), Binding>,
    calls: BTreeMap<(String, String), u64>,
    remaining: u64,
    failed: bool,
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    _scratch: Scratch,
}
impl Drop for NativeLeaves {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
// No grammar or compiler behavior lives here. It only marshals the typed
// argument and result buffers of the machine-code ABI.
// The helper is part of the trusted host installation, not discovered via PATH.
fn installed_runner() -> R<PathBuf> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = executable
        .parent()
        .ok_or("missing host executable directory")?;
    let path = runner_directory(parent).join("bina-native-runner");
    if !path.is_file() {
        return Err(
            "native runner is missing; build/install bina and bina-native-runner together".into(),
        );
    }
    Ok(path)
}

// Cargo used deps/ for integration test executables, and newer Cargo may
// place them under build/<crate>/<hash>/out/. Only recognize these layouts;
// a normal installed executable still requires its sibling runner.
fn runner_directory(parent: &Path) -> &Path {
    if parent.file_name().is_some_and(|name| name == "deps") {
        return parent.parent().unwrap_or(parent);
    }
    if parent.file_name().is_some_and(|name| name == "out") {
        if let Some(hash) = parent.parent() {
            if let Some(package) = hash.parent() {
                if package.file_name().is_some_and(|name| name == "binary-grammar-exp") {
                    if let Some(build) = package.parent() {
                        if build.file_name().is_some_and(|name| name == "build") {
                            return build.parent().unwrap_or(parent);
                        }
                    }
                }
            }
        }
    }
    parent
}

#[cfg(test)]
#[test]
fn runner_directory_matches_cargo_and_installed_layouts() {
    for (actual, expected) in [
        ("/install/bin", "/install/bin"),
        ("/target/debug/deps", "/target/debug"),
        ("/target/debug/build/binary-grammar-exp/abcd/out", "/target/debug"),
        ("/install/out", "/install/out"),
        ("/target/debug/build/other/abcd/out", "/target/debug/build/other/abcd/out"),
    ] {
        assert_eq!(runner_directory(Path::new(actual)), Path::new(expected));
    }
}

fn ty_tag(t: Ty) -> u8 {
    match t {
        Ty::Int => 0,
        Ty::Bool => 1,
        Ty::Bytes => 2,
        Ty::Ref => 3,
    }
}
fn write_word(w: &mut impl Write, v: u64) -> R<()> {
    w.write_all(&v.to_le_bytes()).map_err(|e| e.to_string())
}
fn read_word(r: &mut impl Read) -> R<u64> {
    let mut b = [0; 8];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(u64::from_le_bytes(b))
}
impl NativeLeaves {
    fn build(
        imports: Vec<Import>,
        packages: &BTreeMap<(String, String), Vec<u8>>,
        parent: &Path,
        generate: &mut dyn FnMut(&[u8], &str) -> R<Vec<u8>>,
    ) -> R<Self> {
        let scratch = Scratch::new(parent)?;
        if imports.is_empty() {
            return Err("no native compiler imports".into());
        }
        let mut entries = Vec::new();
        let mut bindings = BTreeMap::new();
        for (i, import) in imports.into_iter().enumerate() {
            let pkg = packages
                .get(&(import.alias.clone(), import.name.clone()))
                .ok_or("native leaf package absent")?;
            let code = generate(pkg, &import.name).map_err(|e| {
                format!(
                    "native {}.{} ({} bytes): {e}",
                    import.alias,
                    import.name,
                    pkg.len()
                )
            })?;
            if import.parameters.len() > 8 {
                return Err("native image arity exceeds limit".into());
            }
            let mut types = [0u8; 8];
            for (j, t) in import.parameters.iter().enumerate() {
                types[j] = ty_tag(*t);
            }
            entries.push(Entry {
                arity: import.parameters.len() as u8,
                types,
                result: ty_tag(import.returns),
                code,
            });
            bindings.insert(
                (import.alias.clone(), import.name.clone()),
                Binding {
                    import,
                    index: i as u64,
                },
            );
        }
        let image = native_image::encode(&entries)?;
        fs::write(scratch.0.join("runner.image"), image).map_err(|e| e.to_string())?;
        fs::copy(installed_runner()?, scratch.0.join("leaves.native"))
            .map_err(|e| e.to_string())?;
        Self::spawn(scratch, bindings)
    }
    fn spawn(scratch: Scratch, bindings: BTreeMap<(String, String), Binding>) -> R<Self> {
        let exe = scratch.0.join("leaves.native");
        let mut child = Command::new(&exe)
            .arg("--trusted-image")
            .arg(scratch.0.join("runner.image"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let input = child.stdin.take().ok_or("native runner stdin absent")?;
        let output = child.stdout.take().ok_or("native runner stdout absent")?;
        Ok(Self {
            bindings,
            calls: BTreeMap::new(),
            remaining: MAX_NATIVE_CALLS,
            failed: false,
            child,
            input,
            output,
            _scratch: scratch,
        })
    }
    fn exchange(&mut self, index: u64, import: &Import, args: &[Val]) -> R<Val> {
        // Build a complete bounded request before sending any bytes.
        let mut request = Vec::new();
        write_word(&mut request, index)?;
        for (arg, ty) in args.iter().zip(&import.parameters) {
            match (arg, ty) {
                (Val::Int(n), Ty::Int) => write_word(&mut request, *n as u64)?,
                (Val::Ref(n), Ty::Ref) if n.0 != 0 => write_word(&mut request, n.0)?,
                (Val::Bool(b), Ty::Bool) => write_word(&mut request, u64::from(*b))?,
                (Val::Bytes(b), Ty::Bytes) => {
                    write_word(&mut request, b.as_slice().len() as u64)?;
                    request.extend_from_slice(b.as_slice());
                }
                _ => return Err("native leaf argument type mismatch".into()),
            }
        }
        self.input.write_all(&request).map_err(|e| e.to_string())?;
        self.input.flush().map_err(|e| e.to_string())?;
        let status = read_word(&mut self.output)?;
        if status != 0 {
            return Err(format!(
                "native leaf {}.{} trapped ({status})",
                import.alias, import.name
            ));
        }
        let value = read_word(&mut self.output)?;
        match import.returns {
            Ty::Ref => {
                if value != 0
                    && args
                        .iter()
                        .zip(&import.parameters)
                        .any(|(v, t)| matches!((v,t),(Val::Ref(n),Ty::Ref) if n.0==value))
                {
                    Ok(Val::Ref(binary_core::NodeId(value)))
                } else {
                    Err("native reference result outside input authority".into())
                }
            }
            Ty::Int => Ok(Val::Int(value as i64)),
            Ty::Bool => match value {
                0 => Ok(Val::Bool(false)),
                1 => Ok(Val::Bool(true)),
                _ => Err("invalid native Bool result".into()),
            },
            Ty::Bytes => {
                let n = usize::try_from(value).map_err(|_| "invalid native Bytes length")?;
                if n > Bytes::MAX_LEN {
                    return Err("invalid native Bytes length".into());
                }
                let mut data = vec![0; n];
                self.output
                    .read_exact(&mut data)
                    .map_err(|e| e.to_string())?;
                Ok(Val::Bytes(Bytes::new(&data)?))
            }
        }
    }
}
impl HostImports for NativeLeaves {
    fn supports(&self, import: &Import) -> bool {
        self.bindings
            .get(&(import.alias.clone(), import.name.clone()))
            .is_some_and(|b| b.import == *import)
    }
    fn invoke(&mut self, import: &Import, args: &[Val]) -> R<Val> {
        if self.failed {
            return Err("native runner unavailable after failure".into());
        }
        let key = (import.alias.clone(), import.name.clone());
        let binding = self.bindings.get(&key).ok_or("ungranted native leaf")?;
        if binding.import != *import || args.len() != import.parameters.len() || args.len() > 8 {
            return Err("native leaf signature mismatch".into());
        }
        let index = binding.index;
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or("native compiler call budget exceeded")?;
        *self.calls.entry(key).or_default() += 1;
        let result = self.exchange(index, import, args);
        if result.is_err() {
            self.failed = true;
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        result
    }
}

impl NativeLeaves {
    fn open_policy(
        image: &Path,
        scratch_parent: &Path,
        alias: &str,
        signatures: &[(&str, Vec<Ty>, Ty)],
    ) -> R<Self> {
        let data = read_prepared(image, native_image::MAX_IMAGE as u64)?;
        let entries = native_image::decode(&data)?;
        if entries.len() != signatures.len() {
            return Err("invalid native policy image entry count".into());
        }
        let mut bindings = BTreeMap::new();
        for (i, ((name, parameters, returns), entry)) in signatures.iter().zip(&entries).enumerate()
        {
            if entry.arity as usize != parameters.len()
                || entry.result != ty_tag(*returns)
                || parameters
                    .iter()
                    .enumerate()
                    .any(|(j, t)| entry.types[j] != ty_tag(*t))
            {
                return Err("invalid native policy image ABI".into());
            }
            let import = Import {
                alias: alias.into(),
                name: (*name).into(),
                parameters: parameters.clone(),
                returns: *returns,
            };
            bindings.insert(
                (import.alias.clone(), import.name.clone()),
                Binding {
                    import,
                    index: i as u64,
                },
            );
        }
        let scratch = Scratch::new(scratch_parent)?;
        fs::write(scratch.0.join("runner.image"), data).map_err(|e| e.to_string())?;
        fs::copy(installed_runner()?, scratch.0.join("leaves.native"))
            .map_err(|e| e.to_string())?;
        Self::spawn(scratch, bindings)
    }
    fn call_policy(&mut self, alias: &str, name: &str, args: &[Val]) -> R<Val> {
        let import = self
            .bindings
            .get(&(alias.into(), name.into()))
            .ok_or("missing native policy entry")?
            .import
            .clone();
        self.invoke(&import, args)
    }
}

/// Locally generated trusted contract-selection code. The store and
/// transaction authority never leave the caller.
pub struct NativeReferenceContract {
    leaves: NativeLeaves,
}

impl NativeReferenceContract {
    /// Open an image generated for the six reference contract exports.
    pub fn open(image: &Path, scratch: &Path) -> R<Self> {
        Ok(Self {
            leaves: NativeLeaves::open_policy(
                image,
                scratch,
                "contract",
                &[
                    ("matching_targets", vec![Ty::Bytes, Ty::Bytes], Ty::Bytes),
                    ("replacement_plan", vec![Ty::Bytes], Ty::Bytes),
                    ("construction_plan", vec![Ty::Int, Ty::Bool], Ty::Bytes),
                    ("decode_facts", vec![Ty::Bytes, Ty::Bytes], Ty::Bytes),
                    ("encode_operations", vec![Ty::Bytes], Ty::Bytes),
                    ("decode_operations", vec![Ty::Bytes], Ty::Bytes),
                ],
            )?,
        })
    }
    pub fn calls_for(&self, name: &str) -> u64 {
        self.leaves
            .calls
            .get(&("contract".into(), name.into()))
            .copied()
            .unwrap_or(0)
    }
    pub fn calls(&self) -> u64 {
        self.leaves.calls.values().sum()
    }
}
impl crate::typed_reference_io::TargetPolicy for NativeReferenceContract {
    fn matching_targets(&mut self, expected: Bytes, types: Bytes) -> R<Bytes> {
        match self.leaves.call_policy(
            "contract",
            "matching_targets",
            &[Val::Bytes(expected), Val::Bytes(types)],
        )? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid native target policy result".into()),
        }
    }
    fn decode_operations(&mut self, data: Bytes) -> R<Bytes> {
        match self
            .leaves
            .call_policy("contract", "decode_operations", &[Val::Bytes(data)])?
        {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid native operation decoding".into()),
        }
    }
    fn encode_operations(&mut self, rows: Bytes) -> R<Bytes> {
        match self
            .leaves
            .call_policy("contract", "encode_operations", &[Val::Bytes(rows)])?
        {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid native operation encoding".into()),
        }
    }
    fn decode_facts(&mut self, roles: Bytes, rows: Bytes) -> R<Bytes> {
        match self.leaves.call_policy(
            "contract",
            "decode_facts",
            &[Val::Bytes(roles), Val::Bytes(rows)],
        )? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid native fact decoder result".into()),
        }
    }
    fn construction_plan(&mut self, fields: usize, durable: bool) -> R<Bytes> {
        match self.leaves.call_policy(
            "contract",
            "construction_plan",
            &[Val::Int(fields as i64), Val::Bool(durable)],
        )? {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid native construction plan".into()),
        }
    }
    fn replacement_plan(&mut self, rows: Bytes) -> R<Bytes> {
        match self
            .leaves
            .call_policy("contract", "replacement_plan", &[Val::Bytes(rows)])?
        {
            Val::Bytes(result) => Ok(result),
            _ => Err("invalid native replacement plan".into()),
        }
    }
}

/// Locally generated Mach-O policy machine code, in fixed export order.
pub(crate) struct NativeMachO {
    header: NativeLeaves,
    signature: NativeLeaves,
}
impl NativeMachO {
    pub(crate) fn open(header: &Path, signature: &Path, scratch: &Path) -> R<Self> {
        Ok(Self {
            header: NativeLeaves::open_policy(
                header,
                scratch,
                "header",
                &[
                    ("executable_text_size", vec![Ty::Int], Ty::Int),
                    ("executable_prefix", vec![Ty::Int, Ty::Int], Ty::Bytes),
                    ("executable_stdout_text_size", vec![Ty::Int], Ty::Int),
                    (
                        "executable_stdout_prefix",
                        vec![Ty::Int, Ty::Int],
                        Ty::Bytes,
                    ),
                    ("executable_filter_text_size", vec![Ty::Int], Ty::Int),
                    (
                        "executable_filter_prefix",
                        vec![Ty::Int, Ty::Int],
                        Ty::Bytes,
                    ),
                    ("executable_stage_text_size", vec![Ty::Int], Ty::Int),
                    (
                        "executable_stage_prefix",
                        vec![Ty::Int, Ty::Int, Ty::Int],
                        Ty::Bytes,
                    ),
                ],
            )?,
            signature: NativeLeaves::open_policy(
                signature,
                scratch,
                "signature",
                &[
                    ("signature_size", vec![Ty::Int], Ty::Int),
                    ("signature_finish", vec![Ty::Int, Ty::Bytes], Ty::Bytes),
                ],
            )?,
        })
    }
    pub(crate) fn call(&mut self, name: &str, args: &[Val]) -> R<Val> {
        match name {
            "executable_text_size"
            | "executable_prefix"
            | "executable_stdout_text_size"
            | "executable_stdout_prefix"
            | "executable_filter_text_size"
            | "executable_filter_prefix"
            | "executable_stage_text_size"
            | "executable_stage_prefix" => self.header.call_policy("header", name, args),
            "signature_size" | "signature_finish" => {
                self.signature.call_policy("signature", name, args)
            }
            _ => Err("unknown Mach-O policy export".into()),
        }
    }
}

/// Trusted SHA-256 machine code, with a fixed entry order and checked ABI.
/// The caller explicitly authorizes execution of the local image.
pub struct NativeSha256 {
    leaves: NativeLeaves,
}

impl NativeSha256 {
    pub fn open(image: &Path, scratch_parent: &Path) -> R<Self> {
        let signatures = [
            ("schedule_chunk", vec![Ty::Bytes], Ty::Bytes),
            (
                "rounds_chunk",
                vec![Ty::Bytes, Ty::Bytes, Ty::Int],
                Ty::Bytes,
            ),
            ("finish", vec![Ty::Bytes, Ty::Bytes], Ty::Bytes),
            ("setup", vec![Ty::Int], Ty::Bytes),
        ];
        Ok(Self {
            leaves: NativeLeaves::open_policy(image, scratch_parent, "sha256", &signatures)?,
        })
    }

    fn call(&mut self, name: &str, args: &[Val], expected: usize) -> R<Vec<u8>> {
        match self.leaves.call_policy("sha256", name, args)? {
            Val::Bytes(b) if b.as_slice().len() == expected => Ok(b.as_slice().to_vec()),
            _ => Err("invalid SHA256 native result size".into()),
        }
    }

    /// Hash one Mach-O signing page (including SHA-256 padding).
    pub fn page(&mut self, page: &[u8]) -> R<[u8; 32]> {
        if page.len() != 4096 {
            return Err("expected a complete signing page".into());
        }
        let setup = self.call("setup", &[Val::Int(page.len() as i64)], 96)?;
        let mut state = setup[..32].to_vec();
        let padding = &setup[32..];
        let bytes = |data: &[u8]| Bytes::new(data).map(Val::Bytes);
        for block in page.chunks_exact(64).chain(std::iter::once(padding)) {
            let mut schedule = block.to_vec();
            for n in 3..=8 {
                schedule = self.call("schedule_chunk", &[bytes(&schedule)?], n * 32)?;
            }
            let mut work = state.clone();
            for start in (0..64).step_by(8) {
                work = self.call(
                    "rounds_chunk",
                    &[bytes(&work)?, bytes(&schedule)?, Val::Int(start)],
                    32,
                )?;
            }
            state = self.call("finish", &[bytes(&state)?, bytes(&work)?], 32)?;
        }
        state
            .try_into()
            .map_err(|_| "invalid SHA256 digest length".into())
    }
}

// The standalone wrapper transports Bytes parameters and a Bytes result.
fn executable_bytes_arity(signature: &[u8]) -> R<u8> {
    if !(2..=9).contains(&signature.len()) || signature.iter().any(|&tag| tag != 2) {
        return Err("standalone executable requires a Bytes-to-Bytes signature".into());
    }
    Ok((signature.len() - 1) as u8)
}

#[cfg(test)]
#[test]
fn standalone_executable_arity_checks_parameter_and_result_types() {
    assert_eq!(executable_bytes_arity(&[2, 2]).unwrap(), 1);
    assert_eq!(executable_bytes_arity(&[2; 6]).unwrap(), 5);
    for invalid in [&[][..], &[2][..], &[2; 10][..], &[0, 2][..], &[2, 0][..]] {
        assert!(executable_bytes_arity(invalid).is_err());
    }
}

// An explicitly trusted prepared executable is not a sandbox or a signature.
// Bind the runner to its checked compiler lock, protocol and host platform.
const MAX_PREPARED_BYTES: u64 = 64 * 1024 * 1024;

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read_prepared(path: &Path, limit: u64) -> R<Vec<u8>> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > limit {
        return Err("invalid prepared artifact size or file type".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("prepared artifact exceeds limit".into());
    }
    Ok(bytes)
}

fn prepared_manifest(lock: &PackageLock, exe: &[u8], image: &[u8]) -> R<String> {
    Ok(format!(
        "BINA-PREPARED-NATIVE 2\nplatform {}-{}\nprotocol {}\nlock {}\nexecutable {}\nimage {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        digest(format!("BNIMG001\nABI1\n{:?}", compiler::DIRECT_STAGES).as_bytes()),
        digest(lock.encode()?.as_bytes()),
        digest(exe),
        digest(image)
    ))
}

fn root_imports(root: &str) -> Vec<Import> {
    compiler::DIRECT_STAGES
        .iter()
        .map(|&(name, arity)| Import {
            alias: root.to_owned(),
            name: name.to_owned(),
            parameters: vec![Ty::Bytes; arity],
            returns: Ty::Bytes,
        })
        .collect()
}

enum CompilerMode {
    Mixed(Program),
    NativeRoot(String),
}
/// Explicitly selected dependency-closed native compiler modules.
/// Selecting the root and every reachable dependency executes all seven
/// direct compiler stages natively, without retaining an interpreted program.
/// Partial selections execute other modules through checked Bina IR.
pub struct NativeCompiler {
    mode: CompilerMode,
    leaves: NativeLeaves,
}
impl NativeCompiler {
    /// Builds and starts a dedicated native process. Use only trusted
    /// compiler/emitter packages, installed native runner, and a trusted scratch parent.
    /// The process is not sandboxed; machine instructions are not verified.
    /// Neither a prebuilt executable path nor code from the source being
    /// compiled is accepted by this API.
    pub fn build(
        emitter: &Program,
        store: &mut PackageStore,
        lock: &PackageLock,
        root_alias: &str,
        instances: &BTreeSet<String>,
        scratch_parent: &Path,
    ) -> R<Self> {
        Self::build_with_generator(
            store,
            lock,
            root_alias,
            instances,
            scratch_parent,
            &mut |pkg, name, arena| {
                if arena {
                    compiler::emit_arm64_compiler_export(emitter, pkg, name)
                } else {
                    compiler::emit_arm64_export(emitter, pkg, name)
                }
            },
        )
    }
    pub fn build_with_native_emitter(
        emitter: &mut NativeEmitter,
        store: &mut PackageStore,
        lock: &PackageLock,
        root_alias: &str,
        instances: &BTreeSet<String>,
        scratch_parent: &Path,
    ) -> R<Self> {
        Self::build_with_generator(
            store,
            lock,
            root_alias,
            instances,
            scratch_parent,
            &mut |pkg, name, arena| emitter.emit(pkg, name, arena),
        )
    }
    fn build_with_generator(
        store: &mut PackageStore,
        lock: &PackageLock,
        root_alias: &str,
        instances: &BTreeSet<String>,
        scratch_parent: &Path,
        generate: &mut dyn FnMut(&[u8], &str, bool) -> R<Vec<u8>>,
    ) -> R<Self> {
        if instances.is_empty() {
            return Err("native compiler requires selected modules".into());
        }
        let (program, packages) = store.link_native_leaves(lock, None, root_alias, instances)?;
        let root_id = lock.resolve(None, root_alias)?.to_owned();
        let root = instances.contains(&root_id).then_some(root_id);
        let imports = if let Some(root) = &root {
            root_imports(root)
        } else {
            program.imports()
        };
        let leaves = NativeLeaves::build(imports, &packages, scratch_parent, &mut |pkg, name| {
            generate(pkg, name, root.is_some())
        })?;
        let mode = match root {
            Some(root) => CompilerMode::NativeRoot(root),
            None => CompilerMode::Mixed(program),
        };
        Ok(Self { mode, leaves })
    }
    /// Persist the already linked native executable, not an interpreted
    /// package. The lock must be the one used to construct this runner.
    pub(crate) fn save_prepared(&self, lock: &PackageLock, dest: &Path) -> R<()> {
        if !matches!(self.mode, CompilerMode::NativeRoot(_)) || self.leaves.failed {
            return Err("prepared distribution requires a live native root".into());
        }
        let bytes = read_prepared(
            &self.leaves._scratch.0.join("leaves.native"),
            MAX_PREPARED_BYTES,
        )?;
        let image = read_prepared(
            &self.leaves._scratch.0.join("runner.image"),
            native_image::MAX_IMAGE as u64,
        )?;
        let manifest = prepared_manifest(lock, &bytes, &image)?;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(dest)
            .map_err(|e| e.to_string())?;
        crate::packages::write_new(&dest.join("runner.native"), &bytes)
            .map_err(|e| e.to_string())?;
        crate::packages::write_new(&dest.join("runner.image"), &image)
            .map_err(|e| e.to_string())?;
        crate::packages::write_new(&dest.join("native.lock"), manifest.as_bytes())
            .map_err(|e| e.to_string())
    }

    /// Load a local executable only with explicit caller trust. Hashes detect
    /// corruption/mismatch, not hostile replacements of the entire bundle.
    /// No emitter, clang or interpreter fallback is used here.
    pub(crate) fn load_prepared(
        store: &mut PackageStore,
        lock: &PackageLock,
        bundle: &Path,
        scratch_parent: &Path,
    ) -> R<Self> {
        let instances = lock.packages.keys().cloned().collect();
        let root = lock.resolve(None, "app")?.to_owned();
        let (_, packages) = store.link_native_leaves(lock, None, "app", &instances)?;
        let imports = root_imports(&root);
        let mut bindings = BTreeMap::new();
        for (i, import) in imports.into_iter().enumerate() {
            let key = (import.alias.clone(), import.name.clone());
            if !packages.contains_key(&key) {
                return Err("prepared compiler stage absent".into());
            }
            bindings.insert(
                key,
                Binding {
                    import,
                    index: i as u64,
                },
            );
        }
        let manifest = read_prepared(&bundle.join("native.lock"), 4096)?;
        let bytes = read_prepared(&bundle.join("runner.native"), MAX_PREPARED_BYTES)?;
        let image = read_prepared(&bundle.join("runner.image"), native_image::MAX_IMAGE as u64)?;
        if manifest != prepared_manifest(lock, &bytes, &image)?.as_bytes() {
            return Err("prepared native manifest mismatch".into());
        }
        let entries = native_image::decode(&image)?;
        if entries.len() != bindings.len() {
            return Err("prepared native image entry count mismatch".into());
        }
        for binding in bindings.values() {
            let entry = &entries[binding.index as usize];
            let import = &binding.import;
            if entry.arity as usize != import.parameters.len()
                || entry.result != ty_tag(import.returns)
                || !import
                    .parameters
                    .iter()
                    .enumerate()
                    .all(|(i, t)| entry.types[i] == ty_tag(*t))
            {
                return Err("prepared native image signature mismatch".into());
            }
        }
        // Copy the exact verified bytes into a private scratch directory,
        // avoiding a check-then-execute race on the supplied executable path.
        let scratch = Scratch::new(scratch_parent)?;
        let exe = scratch.0.join("leaves.native");
        fs::write(&exe, &bytes).map_err(|e| e.to_string())?;
        fs::write(scratch.0.join("runner.image"), &image).map_err(|e| e.to_string())?;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        let leaves = NativeLeaves::spawn(scratch, bindings)?;
        Ok(Self {
            mode: CompilerMode::NativeRoot(root),
            leaves,
        })
    }

    pub fn compile(&mut self, source: &str) -> R<Vec<u8>> {
        self.leaves.calls.clear();
        self.leaves.remaining = MAX_NATIVE_CALLS;
        if self.leaves.failed {
            return Err("native runner unavailable after failure".into());
        }
        match &self.mode {
            CompilerMode::NativeRoot(root) => {
                compiler::compile_source_with_dispatch(source, &mut |name, args| {
                    let arity = compiler::DIRECT_STAGES
                        .iter()
                        .find(|(stage, _)| *stage == name)
                        .ok_or("unknown native compiler stage")?
                        .1;
                    let import = Import {
                        alias: root.clone(),
                        name: name.to_owned(),
                        parameters: vec![Ty::Bytes; arity],
                        returns: Ty::Bytes,
                    };
                    self.leaves.invoke(&import, args)
                })
            }
            CompilerMode::Mixed(program) => {
                compiler::compile_source_direct_with_host(program, source, &mut self.leaves)
            }
        }
    }
    pub fn calls(&self) -> &BTreeMap<(String, String), u64> {
        &self.leaves.calls
    }
}

/// Transitional compiler driver: each trusted compiler stage is a standalone
/// OS executable. No native runner or checked interpreter executes stages.
#[cfg(target_os = "macos")]
pub(crate) fn compile_standalone_stages(
    image: &Path,
    scratch_parent: &Path,
    source: &str,
) -> R<Vec<u8>> {
    let entries = native_image::decode(&read_prepared(image, native_image::MAX_IMAGE as u64)?)?;
    if entries.len() != compiler::DIRECT_STAGES.len() {
        return Err("invalid compiler stage count".into());
    }
    let scratch = Scratch::new(scratch_parent)?;
    let mut stages = BTreeMap::new();
    for (entry, &(name, arity)) in entries.into_iter().zip(compiler::DIRECT_STAGES) {
        if entry.arity as usize != arity
            || entry.result != 2
            || entry.types[..arity].iter().any(|&t| t != 2)
        {
            return Err("invalid compiler stage ABI".into());
        }
        let executable = crate::macho_exit::from_image(&native_image::encode(&[entry])?)?;
        let path = scratch.0.join(name);
        crate::packages::write_new_executable(&path, &executable).map_err(|e| e.to_string())?;
        stages.insert(name, path);
    }
    compiler::compile_source_with_dispatch(source, &mut |name, args| {
        let stage = stages.get(name).ok_or("unknown compiler stage")?;
        let mut frame = Vec::new();
        for arg in args {
            let Val::Bytes(bytes) = arg else {
                return Err("expected Bytes stage argument".into());
            };
            frame.extend_from_slice(&(bytes.as_slice().len() as u64).to_le_bytes());
            frame.extend_from_slice(bytes.as_slice());
        }
        // File-backed stdin avoids a pipe deadlock when a stage rejects input.
        let input = scratch.0.join("input");
        fs::write(&input, frame).map_err(|e| e.to_string())?;
        let mut child = Command::new(stage)
            .env_clear()
            .current_dir(&scratch.0)
            .stdin(fs::File::open(&input).map_err(|e| e.to_string())?)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut result = Vec::new();
        let read = child
            .stdout
            .take()
            .ok_or("missing stage stdout")?
            .take(65537)
            .read_to_end(&mut result);
        if read.is_err() || result.len() > 65536 {
            let _ = child.kill();
            let _ = child.wait();
            return Err("invalid standalone stage output".into());
        }
        if !child.wait().map_err(|e| e.to_string())?.success() {
            return Err(format!("standalone stage {name} failed"));
        }
        Ok(Val::Bytes(Bytes::new(&result)?))
    })
}

/// Execute a bounded Bytes-only frame on a trusted standalone Mach-O.
#[cfg(target_os = "macos")]
pub(crate) fn call_standalone(path: &Path, scratch: &Scratch, frame: &[u8]) -> R<Vec<u8>> {
    call_standalone_with_input(path, scratch, Stdio::piped(), Some(frame), &[])
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn compile_standalone_source_file(
    path: &Path, scratch: &Scratch, source: &Path,
) -> R<Vec<u8>> {
    use std::os::unix::fs::OpenOptionsExt;
    // O_NONBLOCK prevents a replaced FIFO from hanging before metadata is checked.
    let input = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK)
        .open(source).map_err(|e| format!("{}: {e}", source.display()))?;
    let metadata = input.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > compiler::MAX_SOURCE_BYTES as u64 {
        return Err(format!("invalid source file {}", source.display()));
    }
    // The native filter bounds bytes it reads even if the file grows after open.
    // The native lexer validates UTF-8 before a checked package can be produced.
    call_standalone_with_input(path, scratch, Stdio::from(input), None, &[])
}

// Match the ABI prologue of our trusted ARM64 Mach-O filter, not the
// accompanying emitter version: older compilers and newer emitters can mix.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn standalone_supports_source_path(path: &Path) -> R<bool> {
    use std::io::{Seek, SeekFrom};
    const PATH_PROLOGUE: [u8; 12] = [
        0x1b, 0x00, 0x80, 0xd2, 0xe9, 0x03, 0x00, 0x2a, 0x3f, 0x05, 0x00, 0x71,
    ];
    let mut executable = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut magic = [0; 8];
    if let Err(error) = executable.read_exact(&mut magic) {
        return if error.kind() == std::io::ErrorKind::UnexpectedEof { Ok(false) }
            else { Err(error.to_string()) };
    }
    if magic != [0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1] { return Ok(false); }
    executable.seek(SeekFrom::Start(1024)).map_err(|e| e.to_string())?;
    let mut found = [0; PATH_PROLOGUE.len()];
    match executable.read_exact(&mut found) {
        Ok(()) => Ok(found == PATH_PROLOGUE),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn compile_standalone_source_path(
    path: &Path, scratch: &Scratch, source: &Path,
) -> R<Vec<u8>> {
    // The compiler runs in a fresh scratch directory, not the caller's cwd.
    let source = std::path::absolute(source).map_err(|e| e.to_string())?;
    call_standalone_with_input(path, scratch, Stdio::null(), None, &[source.as_os_str()])
        .map_err(|e| format!("{}: {e}", source.display()))
}

// Only trusted generated compiler images are accepted by the rebuild CLI.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn standalone_output_abi(path: &Path) -> R<u8> {
    use std::io::{Seek, SeekFrom};
    if !standalone_supports_source_path(path)? { return Ok(0); }
    let mut executable = fs::File::open(path).map_err(|e| e.to_string())?;
    for (offset, expected, abi) in [(2300, b"BINAWR06", 6), (2020, b"BINAWR05", 5), (1944, b"BINAWR04", 4), (1996, b"BINAWR04", 4), (1944, b"BINAWR03", 3), (1784, b"BINAWR02", 2), (1720, b"BINAWR01", 1)] {
        executable.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
        let mut marker = [0; 8];
        match executable.read_exact(&mut marker) {
            Ok(()) if &marker == expected => return Ok(abi),
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => (),
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(0)
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn publish_standalone_directory(
    compiler: &Path, scratch: &Scratch, staged: &Path, destination: &Path,
) -> R<()> {
    use std::ffi::OsStr;
    let staged = std::path::absolute(staged).map_err(|e| e.to_string())?;
    let destination = std::path::absolute(destination).map_err(|e| e.to_string())?;
    let out = call_standalone_with_input(
        compiler, scratch, Stdio::null(), None,
        &[OsStr::new("publish-pair"), staged.as_os_str(), destination.as_os_str()],
    )?;
    if !out.is_empty() { return Err("unexpected native publisher output".into()); }
    Ok(())
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn stage_standalone_linked_package(
    compiler: &Path, scratch: &Scratch, destination: &Path, bytes: &[u8],
) -> R<bool> {
    use std::{ffi::OsStr, os::unix::fs::PermissionsExt};
    // Older workers and packages exceeding the checked raw input arena
    // retain the existing host writer. Once selected, this path never falls back.
    if bytes.len() > 1_048_576 || standalone_output_abi(compiler)? < 5 { return Ok(false); }
    let staged = std::path::absolute(scratch.0.join("linked-package.bpk")).map_err(|e| e.to_string())?;
    let out = call_standalone_with_input(
        compiler, scratch, Stdio::piped(), Some(bytes),
        &[OsStr::new("write-executable"), OsStr::new("p"), staged.as_os_str()],
    )?;
    if !out.is_empty() { return Err("unexpected native linked package writer output".into()); }
    let file = fs::File::open(&staged).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() != bytes.len() as u64 || meta.permissions().mode() & 0o777 != 0o600 {
        return Err("invalid native staged linked package".into());
    }
    file.sync_all().map_err(|e| e.to_string())?;
    fs::hard_link(&staged,destination).map_err(|e| e.to_string())?;
    let parent=destination.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::File::open(parent).and_then(|f|f.sync_all()).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn write_standalone_executable(
    compiler: &Path, scratch: &Scratch, destination: &Path, bytes: &[u8],
) -> R<()> {
    use std::ffi::OsStr;
    let destination = std::path::absolute(destination).map_err(|e| e.to_string())?;
    let out = call_standalone_with_input(
        compiler, scratch, Stdio::piped(), Some(bytes),
        &[OsStr::new("write-executable"), OsStr::new("-"), destination.as_os_str()],
    )?;
    if !out.is_empty() { return Err("unexpected native publisher output".into()); }
    let file = fs::File::open(&destination).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() != bytes.len() as u64 || meta.permissions().mode() & 0o777 != 0o700 {
        return Err("invalid native published executable".into());
    }
    file.sync_all().map_err(|e| e.to_string())
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn compile_standalone_batch(
    compiler: &Path, scratch: &Scratch, sources: &[PathBuf],
) -> R<Vec<Vec<u8>>> {
    use std::ffi::OsStr;
    const MAX_BATCH: usize = 64;
    const MAX_PACKAGE: u64 = 65536;
    let staging = Scratch::new(&scratch.0)?;
    let file_batch=standalone_output_abi(compiler)? >= 6;
    let mut packages = Vec::with_capacity(sources.len());
    for (batch, inputs) in sources.chunks(MAX_BATCH).enumerate() {
        let inputs: Vec<_> = inputs.iter().map(std::path::absolute)
            .collect::<std::io::Result<_>>().map_err(|e| e.to_string())?;
        let outputs: Vec<_> = (0..inputs.len())
            .map(|i| staging.0.join(format!("{batch}-{i}.bpk")))
            .map(std::path::absolute)
            .collect::<std::io::Result<_>>().map_err(|e| e.to_string())?;
        use std::os::unix::ffi::OsStrExt;
        let mut plan=vec![inputs.len() as u8];
        for (source,dest) in inputs.iter().zip(&outputs){
            for path in [source,dest] {
                let bytes=path.as_os_str().as_bytes();
                if bytes.contains(&0) {return Err("native source plan contains NUL".into());}
                plan.extend_from_slice(bytes);
                plan.push(0);
            }
        }
        let plan_path=std::path::absolute(staging.0.join(format!("batch-{batch}.plan"))).map_err(|e|e.to_string())?;
        let mut args: Vec<&OsStr>;
        if file_batch && plan.len()<=65_536 {
            crate::packages::write_new(&plan_path,&plan).map_err(|e|e.to_string())?;
            args=vec![OsStr::new("load-compiler-plan"),compiler.as_os_str(),plan_path.as_os_str()];
        }else{
            args=vec![OsStr::new("run-compiler"),compiler.as_os_str()];
            for (source,dest) in inputs.iter().zip(&outputs) {
                args.extend([source.as_os_str(),dest.as_os_str()]);
            }
        }
        let stdout = call_standalone_with_input(compiler, scratch, Stdio::null(), None, &args)
            .map_err(|e| {
                let source = inputs.iter().zip(&outputs).find(|(_, dest)| !dest.is_file())
                    .map(|(source, _)| source.display().to_string());
                match source {
                    Some(source) => format!("native source batch stopped at {source}: {e}"),
                    None => format!("native source batch failed: {e}"),
                }
            })?;
        if !stdout.is_empty() { return Err("unexpected native source batch output".into()); }
        for output in outputs {
            let mut package = Vec::new();
            fs::File::open(&output).and_then(|file| file.take(MAX_PACKAGE + 1).read_to_end(&mut package))
                .map_err(|e| e.to_string())?;
            if package.is_empty() || package.len() as u64 > MAX_PACKAGE {
                return Err("invalid native batch package size".into());
            }
            packages.push(package);
        }
    }
    Ok(packages)
}

fn call_standalone_with_input(
    path: &Path, scratch: &Scratch, stdin: Stdio, frame: Option<&[u8]>,
    args: &[&std::ffi::OsStr],
) -> R<Vec<u8>> {
    call_standalone_with_limited_output(path, scratch, stdin, frame, args, 65_536)
}

fn call_standalone_with_limited_output(
    path: &Path, scratch: &Scratch, stdin: Stdio, frame: Option<&[u8]>,
    args: &[&std::ffi::OsStr], max_output: usize,
) -> R<Vec<u8>> {
    let writer=frame.map(|bytes| move |pipe: &mut std::process::ChildStdin| pipe.write_all(bytes));
    call_standalone_with_writer(path,scratch,stdin,writer,args,max_output)
}

fn call_standalone_with_writer(
    path: &Path, scratch: &Scratch, stdin: Stdio,
    writer: Option<impl FnOnce(&mut std::process::ChildStdin) -> std::io::Result<()> + Send>,
    args: &[&std::ffi::OsStr], max_output: usize,
) -> R<Vec<u8>> {
    let mut command = Command::new(path);
    command.args(args);
    let mut child = command
        .env_clear()
        .current_dir(&scratch.0)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let Some(output) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("missing standalone output pipe".into());
    };
    std::thread::scope(|scope| {
        let sender = if let Some(writer) = writer {
            let Some(mut input) = child.stdin.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return Err("missing standalone input pipe".into());
            };
            // Drain output while writing: either frame can fill an OS pipe buffer.
            let thread = std::thread::Builder::new().spawn_scoped(scope, move || writer(&mut input));
            match thread {
                Ok(sender) => Some(sender),
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error.to_string());
                }
            }
        } else { None };
        let mut result = Vec::new();
        let read = output.take((max_output + 1) as u64).read_to_end(&mut result);
        if read.is_err() || result.len() > max_output {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(sender) = sender { let _ = sender.join(); }
            return Err("invalid standalone output".into());
        }
        let exit = child.wait().map_err(|e| e.to_string());
        let sent = sender.map(|sender| sender.join()
            .map_err(|_| "standalone input writer failed".to_string()))
            .transpose()?;
        if !exit?.success() {
            return Err("standalone executable failed".into());
        }
        if let Some(sent) = sent { sent.map_err(|e| format!("standalone input: {e}"))?; }
        Ok(result)
    })
}

#[cfg(all(test, target_arch = "aarch64", target_os = "macos"))]
#[test]
fn standalone_path_capability_matches_generated_wrapper() -> R<()> {
    let dir = Scratch::new(&std::env::temp_dir())?;
    let code = [0xf900001fu32, 0x52800000, 0xd65f03c0]
        .into_iter().flat_map(u32::to_le_bytes).collect();
    let image = native_image::encode(&[Entry {
        arity: 1, result: 2, types: [2, 0, 0, 0, 0, 0, 0, 0], code,
    }])?;
    let path = dir.0.join("native-filter");
    let mut executable = crate::macho_exit::from_image(&image)?;
    fs::write(&path, &executable).map_err(|e| e.to_string())?;
    assert!(standalone_supports_source_path(&path)?);
    executable[1024] ^= 1;
    fs::write(&path, &executable).map_err(|e| e.to_string())?;
    assert!(!standalone_supports_source_path(&path)?);
    fs::write(&path, &executable[..12]).map_err(|e| e.to_string())?;
    assert!(!standalone_supports_source_path(&path)?);
    Ok(())
}

#[cfg(all(test, target_arch = "aarch64", target_os = "macos"))]
#[test]
fn standalone_source_descriptor_rejects_oversized_and_nonregular_input() -> R<()> {
    let dir = Scratch::new(&std::env::temp_dir())?;
    let file = dir.0.join("source");
    fs::write(&file, b"hello").map_err(|e| e.to_string())?;
    assert_eq!(compile_standalone_source_file(Path::new("/bin/cat"), &dir, &file)?, b"hello");
    fs::OpenOptions::new().write(true).open(&file).and_then(|f| f.set_len(65535))
        .map_err(|e| e.to_string())?;
    assert!(compile_standalone_source_file(Path::new("/bin/cat"), &dir, &file)
        .unwrap_err().contains("invalid source file"));
    assert!(compile_standalone_source_file(Path::new("/bin/cat"), &dir, &dir.0)
        .unwrap_err().contains("invalid source file"));
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn standalone_pipes_handle_full_frames_and_reject_oversized_output() -> R<()> {
    let dir = Scratch::new(&std::env::temp_dir())?;
    let frame = vec![0x42; 65536];
    assert_eq!(call_standalone(Path::new("/bin/cat"), &dir, &frame)?, frame);
    assert!(!dir.0.join("frame").exists());
    let too_large = vec![0; 65537];
    assert_eq!(
        call_standalone(Path::new("/bin/cat"), &dir, &too_large).unwrap_err(),
        "invalid standalone output"
    );
    assert!(!dir.0.join("frame").exists());
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn standalone_emitter_probes_protocol_once_and_rejects_replacement() -> R<()> {
    let temp = Scratch::new(&std::env::temp_dir())?;
    let file = temp.0.join("fixture-emitter");
    let script = r"#!/bin/sh
/bin/cat >/dev/null
printf x >> count
printf BEMIT14
";
    fs::write(&file,script).map_err(|e|e.to_string())?;
    fs::set_permissions(&file,fs::Permissions::from_mode(0o700)).map_err(|e|e.to_string())?;
    let emitter = StandaloneEmitter::open(&file,&temp.0)?;
    assert!(emitter.supports_raw_link()?);
    assert!(emitter.supports_import_aliases()?);
    assert!(emitter.supports_package_writer()?);
    assert_eq!(fs::read(emitter.scratch.0.join("count")).map_err(|e|e.to_string())?, b"x");
    let replacement = temp.0.join("new-emitter");
    fs::write(&replacement,script).map_err(|e|e.to_string())?;
    fs::rename(replacement,file).map_err(|e|e.to_string())?;
    assert!(emitter.supports_raw_link().is_err());
    Ok(())
}

#[cfg(target_os = "macos")]
struct ResidentStage {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    failed: bool,
}

#[cfg(target_os = "macos")]
impl ResidentStage {
    fn open(path: &Path, scratch: &Scratch) -> R<Self> {
        let mut child = Command::new(path)
            .arg("session").env_clear().current_dir(&scratch.0)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().map_err(|e| e.to_string())?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("missing resident emitter pipes".into());
        };
        Ok(Self { child, input, output, failed: false })
    }

    fn request(&mut self, frame: &[u8]) -> R<Vec<u8>> {
        if self.failed { return Err("resident emitter is unavailable".into()); }
        let result = (|| -> R<Vec<u8>> {
            self.input.write_all(&[1]).and_then(|_| self.input.write_all(frame))
                .map_err(|e| format!("resident emitter request: {e}"))?;
            let mut header = [0; 8];
            self.output.read_exact(&mut header).map_err(|e| format!("resident emitter reply: {e}"))?;
            let len = u64::from_le_bytes(header);
            if len > 65_536 { return Err("invalid resident emitter reply size".into()); }
            let mut output = vec![0; len as usize];
            self.output.read_exact(&mut output).map_err(|e| format!("resident emitter payload: {e}"))?;
            Ok(output)
        })();
        if result.is_err() { self.failed = true; }
        result
    }
}

#[cfg(target_os = "macos")]
impl Drop for ResidentStage {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn native_stage_abi(path: &Path) -> R<u8> {
    use std::io::{Seek, SeekFrom};
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    for (offset, expected, abi) in [(5760, b"BINASR15", 15), (5720, b"BINASR14", 14), (5680, b"BINASR13", 13), (5768, b"BINASR13", 13), (5600, b"BINASR12", 12), (5504, b"BINASR11", 11), (5408, b"BINASR10", 10), (4896, b"BINASR09", 9), (4832, b"BINASR08", 8), (4536, b"BINASR07", 7), (4240, b"BINASR06", 6), (3728, b"BINASR05", 5), (2976, b"BINASR04", 4), (2032, b"BINASR03", 3), (1920, b"BINASR02", 2), (1480, b"BINASR01", 1)] {
        file.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
        let mut marker = [0; 8];
        match file.read_exact(&mut marker) {
            Ok(()) if &marker == expected => return Ok(abi),
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => (),
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(0)
}

#[cfg(target_os = "macos")]
pub(crate) struct StandaloneEmitter {
    resident: Option<std::cell::RefCell<ResidentStage>>,
    path: PathBuf,
    scratch: Scratch,
    identity: (u64, u64, u64, i64, i64, i64, i64),
    protocol_version: std::cell::OnceCell<Vec<u8>>,
}

#[cfg(target_os = "macos")]
impl StandaloneEmitter {
    pub(crate) fn open(path: &Path, scratch_parent: &Path) -> R<Self> {
        let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
        let identity = Self::identity_of(&path)?;
        let scratch = Scratch::new(scratch_parent)?;
        let resident = if native_stage_abi(&path)? >= 1 {
            Some(std::cell::RefCell::new(ResidentStage::open(&path, &scratch)?))
        } else { None };
        Ok(Self { resident, identity, path, scratch, protocol_version: std::cell::OnceCell::new() })
    }

    fn identity_of(path: &Path) -> R<(u64, u64, u64, i64, i64, i64, i64)> {
        use std::os::unix::fs::MetadataExt;
        let m = fs::metadata(path).map_err(|e| e.to_string())?;
        if !m.is_file() { return Err("standalone emitter must be a regular file".into()); }
        Ok((m.dev(), m.ino(), m.size(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()))
    }

    fn check_identity(&self) -> R<()> {
        if Self::identity_of(&self.path)? != self.identity {
            return Err("standalone emitter changed during the rebuild".into());
        }
        Ok(())
    }

    fn protocol_descriptor(&self) -> R<&[u8]> {
        self.check_identity()?;
        if let Some(version) = self.protocol_version.get() { return Ok(version); }
        let version = self.invoke([6, 0, 0], &[])?;
        self.check_identity()?;
        self.protocol_version.set(version).map_err(|_| "standalone emitter protocol already read".to_string())?;
        self.protocol_version.get().map(Vec::as_slice).ok_or("missing standalone protocol".into())
    }

    fn protocol(&self) -> R<&[u8]> {
        let descriptor = self.protocol_descriptor()?;
        if (matches!(descriptor.len(), 9 | 11) && descriptor.starts_with(b"BEMIT14"))
            || (descriptor.len() == 11 && (descriptor.starts_with(b"BEMIT15") || descriptor.starts_with(b"BEMIT16") || descriptor.starts_with(b"BEMIT17"))) {
            return Ok(b"BEMIT14");
        }
        Ok(descriptor)
    }

    fn invoke(&self, op: [u8; 3], args: &[&[u8]]) -> R<Vec<u8>> {
        self.check_identity()?;
        let mut frame = Vec::new();
        frame.extend_from_slice(&3u64.to_le_bytes());
        frame.extend_from_slice(&op);
        for i in 0..4 {
            let data = args.get(i).copied().unwrap_or(&[]);
            if data.len() > 65_536 { return Err("standalone emitter request field exceeds limit".into()); }
            frame.extend_from_slice(&(data.len() as u64).to_le_bytes());
            frame.extend_from_slice(data);
        }
        if let Some(resident) = &self.resident {
            resident.borrow_mut().request(&frame)
        } else {
            call_standalone(&self.path, &self.scratch, &frame)
        }
    }

    pub(crate) fn paired_rebuild_plan(&self) -> R<&[u8]> {
        let descriptor = self.protocol_descriptor()?;
        Ok(descriptor.strip_prefix(b"BEMIT17").or_else(|| descriptor.strip_prefix(b"BEMIT16")).or_else(|| descriptor.strip_prefix(b"BEMIT15"))
            .or_else(|| descriptor.strip_prefix(b"BEMIT14")).unwrap_or_default())
    }

    pub(crate) fn supports_phase_resume(&self) -> R<bool> {
        let descriptor = self.protocol_descriptor()?;
        Ok(descriptor.len() == 11 && (descriptor.starts_with(b"BEMIT15") || descriptor.starts_with(b"BEMIT16") || descriptor.starts_with(b"BEMIT17")))
    }

    pub(crate) fn resume_paired_rebuild(&self, completed: &[u8]) -> R<Option<u8>> {
        let reply = self.invoke([6, 1, 0], &[completed])?;
        match reply.as_slice() {
            [] => Ok(None),
            [step @ 1..=4] => Ok(Some(*step)),
            _ => Err("invalid native rebuild continuation".into()),
        }
    }

    pub(crate) fn supports_raw_link(&self) -> R<bool> {
        Ok(matches!(self.protocol()?, b"BEMIT13" | b"BEMIT14"))
    }

    pub(crate) fn export_symbols(&self, package: &[u8]) -> R<Option<Vec<u8>>> {
        if !matches!(self.protocol()?, b"BEMIT12" | b"BEMIT13" | b"BEMIT14") { return Ok(None); }
        let response = self.invoke([21, 0, 0], &[package])?;
        if response.first() != Some(&1) { return Err("native export table rejected".into()); }
        Ok(Some(response[1..].to_vec()))
    }

    pub(crate) fn supports_import_aliases(&self) -> R<bool> {
        Ok(matches!(self.protocol()?, b"BEMIT10" | b"BEMIT11" | b"BEMIT12" | b"BEMIT13" | b"BEMIT14"))
    }

    pub(crate) fn import_aliases(&self, package: &[u8]) -> R<Vec<String>> {
        let response = self.invoke([19, 0, 0], &[package])?;
        if response.first() != Some(&1) { return Err("native import table rejected".into()); }
        let mut rest = &response[1..];
        let mut aliases = Vec::new();
        while let Some((&len, tail)) = rest.split_first() {
            let len = len as usize;
            if len == 0 || len > tail.len() { return Err("invalid native import alias".into()); }
            aliases.push(std::str::from_utf8(&tail[..len]).map_err(|_| "invalid native import name")?.to_owned());
            rest = &tail[len..];
        }
        Ok(aliases)
    }

    pub(crate) fn supports_relocation(&self) -> R<bool> {
        match self.protocol()? {
            b"BEMIT3" | b"BEMIT4" | b"BEMIT5" | b"BEMIT6" | b"BEMIT7" | b"BEMIT8" | b"BEMIT9" | b"BEMIT10" | b"BEMIT11" | b"BEMIT12" | b"BEMIT13" | b"BEMIT14" => Ok(true),
            b"BEMIT2" | b"" => Ok(false),
            _ => Err("unsupported standalone emitter protocol".into()),
        }
    }

    pub(crate) fn supports_link_graph(&self) -> R<bool> {
        match self.protocol()? {
            b"BEMIT4" | b"BEMIT5" | b"BEMIT6" | b"BEMIT7" | b"BEMIT8" | b"BEMIT9" | b"BEMIT10" | b"BEMIT11" | b"BEMIT12" | b"BEMIT13" | b"BEMIT14" => Ok(true),
            b"BEMIT3" | b"BEMIT2" | b"" => Ok(false),
            _ => Err("unsupported standalone emitter protocol".into()),
        }
    }

    pub(crate) fn supports_package_writer(&self) -> R<bool> {
        match self.protocol()? {
            b"BEMIT5" | b"BEMIT6" | b"BEMIT7" | b"BEMIT8" | b"BEMIT9" | b"BEMIT10" | b"BEMIT11" | b"BEMIT12" | b"BEMIT13" | b"BEMIT14" => Ok(true),
            b"BEMIT4" | b"BEMIT3" | b"BEMIT2" | b"" => Ok(false),
            _ => Err("unsupported standalone emitter protocol".into()),
        }
    }

    #[cfg(target_arch = "aarch64")]
    pub(crate) fn package_executable(&self, code: Vec<u8>, arity: u8) -> R<Vec<u8>> {
        let version = self.protocol()?;
        if version != b"BEMIT6" && version != b"BEMIT7" && version != b"BEMIT8" && version != b"BEMIT9" && version != b"BEMIT10" && version != b"BEMIT11" && version != b"BEMIT12" && version != b"BEMIT13" && version != b"BEMIT14" {
            return crate::bootstrap::pipeline_executable(code, arity);
        }
        if !(1..=8).contains(&arity) || code.len() < 4 || code.len() > 524288 || code.len() % 4 != 0 {
            return Err("invalid executable machine code".into());
        }
        if native_stage_abi(&self.path)? >= 4 && self.protocol_descriptor()?.starts_with(b"BEMIT17") {
            let mut request = Vec::with_capacity(8 + code.len());
            request.extend_from_slice(&(code.len() as u32).to_le_bytes());
            request.extend_from_slice(&u32::from(arity).to_le_bytes());
            request.extend_from_slice(&code);
            let image = call_standalone_with_limited_output(
                &self.path, &self.scratch, Stdio::piped(), Some(&request),
                &[std::ffi::OsStr::new("package-machine")], 540_672 + 4_352,
            )?;
            if !image.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]) {
                return Err("native packaging did not produce a Mach-O image".into());
            }
            return Ok(image);
        }
        let frame = self.invoke([13, arity, 0], &[&(code.len() as u32).to_le_bytes()])?;
        let prefix_len = match (arity, frame.len()) {
            (1, 1264) => 1256, // Legacy stdin-only compiler.
            (1, 1356) => 1348, // Compiler with optional source path.
            (1, 1444) => 1436, // Compiler with explicit native handoff.
            (1, 1560) => 1552, // Compiler with explicit package output.
            (1, 1736) => 1728, // Compiler with native executable writing.
            (1, 1800) => 1792, // Compiler with native paired publication.
            (1, 1960) => 1952, // Compiler with native child wait.
            (1, 2036) => 2028, // Native package writer mode.
            (1, 2012) => 2004, // Compiler with native batch compilation.
            (2..=8, 1352) => 1344, // Legacy single-request stage.
            (2..=8, 1504) => 1496, // Resident-capable stage.
            (2..=8, 1944) => 1936, // Native phase supervisor.
            (2..=8, 2056) => 2048, // Native supervisor and atomic publication.
            (2..=8, 3000) => 2992, // Native executable packaging.
            (2..=8, 3752) => 3744, // Native machine emission.
            (2..=8, 4264) => 4256, // Native window-stream machine emission.
            (2..=8, 4560) => 4552, // Direct linked-package file input.
            (2..=8, 4856) => 4848, // Direct executable file input.
            (2..=8, 4920) => 4912, // Direct executable file input with explicit arena.
            (2..=8, 5432) => 5424, // Native staging and ordinary emit supervision.
            (2..=8, 5528) => 5520, // Native bounded window file reader.
            (2..=8, 5624) => 5616, // Checked body windows from disk.
            (2..=8, 5784) => 5776, // Fully file-backed plan payload.
            (2..=8, 5744) => 5736, // On-disk directory and bodies.
            (2..=8, 5704) => 5696, // Compact native disk-backed body emission.
            (2..=8, 5792) => 5784, // Native disk-backed body emission.
            _ => return Err("invalid native executable layout".into()),
        };
        let text_size = u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize;
        let sig_size = u32::from_le_bytes(frame[4..8].try_into().unwrap()) as usize;
        if !(16384..=540672).contains(&text_size) || text_size % 16384 != 0
            || prefix_len + code.len() > text_size || sig_size != 128 + 32 * (text_size / 4096) {
            return Err("invalid native executable dimensions".into());
        }
        let mut bytes = Vec::with_capacity(text_size + sig_size);
        let mut hashes = Vec::new();
        let descriptor = self.protocol_descriptor()?;
        let native_page_digest = descriptor.len() == 11 && descriptor.starts_with(b"BEMIT17");
        let native_page_padding = if native_page_digest {
            let setup = self.invoke([16, 0, 0], &[&4096u32.to_le_bytes()])?;
            if setup.len() != 96 { return Err("invalid native page digest setup".into()); }
            setup[32..].to_vec()
        } else { Vec::new() };
        if version == b"BEMIT9" || version == b"BEMIT10" || version == b"BEMIT11" || version == b"BEMIT12" || version == b"BEMIT13" || version == b"BEMIT14" {
            let prefix = &frame[8..];
            for offset in (0..text_size).step_by(4096) {
                let end = offset + 4096;
                let a = &prefix[offset.min(prefix.len())..end.min(prefix.len())];
                let b = &code[offset.saturating_sub(prefix.len()).min(code.len())
                    ..end.saturating_sub(prefix.len()).min(code.len())];
                let op = if native_page_digest { 23 } else { 18 };
                let page = self.invoke([op, 0, 0], &[a, b])?;
                let expected = if native_page_digest { 4096 + 32 } else { 4096 };
                if page.len() != expected {
                    return Err("invalid native executable page".into());
                }
                bytes.extend_from_slice(&page[..4096]);
                if native_page_digest {
                    let mut state = page[4096..].to_vec();
                    for block in page[512..4096].chunks_exact(512)
                        .chain(std::iter::once(native_page_padding.as_slice())) {
                        state = self.invoke([24, 0, 0], &[&state, block])?;
                        if state.len() != 32 { return Err("invalid native page digest state".into()); }
                    }
                    hashes.extend(state);
                }
            }
        } else {
            bytes.extend_from_slice(&frame[8..]);
            bytes.extend(code);
            bytes.resize(text_size, 0);
        }
        if native_page_digest {
            if hashes.len() != 32 * (text_size / 4096) {
                return Err("missing native executable page digests".into());
            }
        } else if version == b"BEMIT7" || version == b"BEMIT8" || version == b"BEMIT9" || version == b"BEMIT10" || version == b"BEMIT11" || version == b"BEMIT12" || version == b"BEMIT13" || version == b"BEMIT14" {
            let setup = self.invoke([16, 0, 0], &[&4096u32.to_le_bytes()])?;
            if setup.len() != 96 {
                return Err("invalid native signing hash setup".into());
            }
            for page in bytes.chunks_exact(4096) {
                let mut state = setup[..32].to_vec();
                for chunk in page.chunks_exact(256).chain(std::iter::once(&setup[32..])) {
                    state = self.invoke([15, 0, 0], &[&state, chunk])?;
                    if state.len() != 32 {
                        return Err("invalid native signing hash state".into());
                    }
                }
                hashes.extend_from_slice(&state);
            }
        } else {
            for page in bytes.chunks(4096) {
                hashes.extend_from_slice(&Sha256::digest(page));
            }
        }
        let signature = self.invoke([14, 0, 0], &[&(text_size as u32).to_le_bytes(), &hashes])?;
        if signature.len() != sig_size {
            return Err("invalid native executable signature".into());
        }
        bytes.extend(signature);
        Ok(bytes)
    }

    pub(crate) fn link_operation(
        &self,
        op: u8,
        a: &[u8],
        b: &[u8],
        extended: bool,
    ) -> R<Option<Vec<u8>>> {
        if op == 22 && b == [1] && self.protocol()? != b"BEMIT14" {
            return Ok(None);
        }
        if op == 20 && !matches!(self.protocol()?, b"BEMIT11" | b"BEMIT12" | b"BEMIT13" | b"BEMIT14") {
            return Ok(None);
        }
        if op != 7 && !extended {
            return Ok(None);
        }
        if a.len() > 65536 || b.len() > 65536 || (op == 7 && a.len() > 65532) {
            return Err("native linker input budget".into());
        }
        let result = self.invoke([op, 0, 0], &[a, b])?;
        if op == 7 && result.len() != a.len() {
            return Err("native linker rejected expression".into());
        }
        Ok(Some(result))
    }

    pub(crate) fn emit(&mut self, package: &[u8], name: &str, compiler_arena: bool) -> R<Vec<u8>> {
        self.emit_with_signature(package, name, compiler_arena, false, None)
            .map(|(code, _)| code)
    }

    pub(crate) fn supports_link_target_planner(&self, source: &Path) -> R<bool> {
        if native_stage_abi(&self.path)? < 9 {return Ok(false);}
        match source.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Ok(meta) if meta.is_file() => Ok(true),
            _ => Err("expected a regular link target planner source".into()),
        }
    }

    pub(crate) fn build_link_target_planner(&self, scratch: &Scratch, bytes: &[u8], entry: &str) -> R<PathBuf> {
        let package=scratch.0.join("link-target-planner.bpk");
        crate::packages::write_new(&package,bytes).map_err(|e|e.to_string())?;
        let image=self.emit_rebuild_file(&package,bytes.len() as u64,entry)?
            .ok_or("native link target planner exceeds ordinary emission budget")?;
        let executable=scratch.0.join("link-target-planner.native");
        crate::packages::write_new_executable(&executable,&image).map_err(|e|e.to_string())?;
        fs::canonicalize(executable).map_err(|e|e.to_string())
    }

    pub(crate) fn run_link_target_planner(&self, planner: &Path, frame: &[u8]) -> R<Vec<u8>> {
        call_standalone_with_limited_output(planner,&self.scratch,Stdio::piped(),Some(frame),&[],65_534)
    }

    pub(crate) fn emit_rebuild_file(
        &self, file: &Path, len: u64, name: &str,
    ) -> R<Option<Vec<u8>>> {
        if len > 65_534 || native_stage_abi(&self.path)? < 9 {
            return Ok(None);
        }
        self.check_identity()?;
        // The emitter runs in its own scratch directory.
        let file = fs::canonicalize(file).map_err(|e| e.to_string())?;
        let image = call_standalone_with_limited_output(
            &self.path, &self.scratch, Stdio::null(), None,
            &[std::ffi::OsStr::new("emit-executable"), file.as_os_str(),
              std::ffi::OsStr::new(name), std::ffi::OsStr::new("--arena")],
            1 << 20,
        ).map_err(|e| format!("native rebuild emission of {}: {e}", file.display()))?;
        if !image.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]) {
            return Err("native rebuild did not return an executable image".into());
        }
        Ok(Some(image))
    }

    pub(crate) fn emit_executable(&mut self, package: &[u8], name: &str) -> R<Vec<u8>> {
        self.emit_linked_executable(package, name, None)
    }

    pub(crate) fn emit_linked_executable(
        &mut self, package: &[u8], name: &str, source: Option<&Path>,
    ) -> R<Vec<u8>> {
        let (code, arity) = self.emit_with_signature(package, name, true, true, source)?;
        self.package_executable(code, arity)
    }

    fn emit_with_signature(
        &mut self, package: &[u8], name: &str, compiler_arena: bool, executable: bool,
        source: Option<&Path>,
    ) -> R<(Vec<u8>, u8)> {
        let stage_abi = native_stage_abi(&self.path)?;
        let required_abi = if package.len() > 65_534 { 6 } else { 5 };
        if stage_abi >= required_abi && self.protocol_descriptor()?.starts_with(b"BEMIT17") {
            self.check_identity()?;
            let native_ranges = package.len() > 65_534 && self.invoke([22,0,0], &[&[], &[2]]).map_err(|e|format!("probe native body scan: {e}"))? == [2];
            let native_header = native_ranges && self.invoke([22,0,0], &[&[], &[3]])? == [3];
            let checked_calls = native_header && self.invoke([22,0,0], &[&[], &[4]])? == [4];
            let call_table=if checked_calls {
                let table=self.invoke([22,0,0], &[&package[..65_534], &[4]])?;
                if table.first()!=Some(&4) || table.len()>1+254*42 {
                    return Err("native emitter rejected package call signatures".into());
                }
                table
            }else{Vec::new()};
            let native_scope=native_header && self.invoke([22,0,0], &[&[], &[8]])?==[8];
            let function_scope=native_scope && self.invoke([22,0,0], &[&[], &[9]])?==[9];
            let typed_scope=function_scope && self.invoke([22,0,0], &[&[], &[12]])?==[12];
            let native_return = native_ranges && self.invoke([22,0,0], &[&[0;9], &[13], &[0]])?==[1];
            let linked_path = if native_header && stage_abi >= 11 {
                source.map(std::path::absolute).transpose().map_err(|e| e.to_string())?
            } else { None };
            let scan = |window: &[u8], mode: u8, extra: &[u8]| {
                if mode==3 {
                    if !native_header {return Ok(Vec::new());}
                    if let Some(path) = &linked_path {
                        // Offset zero, then the existing Bina directory-scan mode.
                        let request = [0,0,0,0,0,0,0,0,3];
                        let directory = call_standalone_with_limited_output(
                            &self.path, &self.scratch, Stdio::piped(), Some(&request),
                            &[std::ffi::OsStr::new("scan-linked-window"), path.as_os_str()], 3,
                        ).map_err(|e|format!("scan linked file directory: {e}"))?;
                        if directory.len()!=3 || directory[0]!=3 {
                            return Err("invalid native linked file directory".into());
                        }
                        return Ok(directory);
                    }
                }
                if mode==2 && checked_calls && stage_abi>=12 {
                    if let Some(path) = &linked_path {
                        // All body windows borrow slices of this staged package.
                        let offset = (window.as_ptr() as usize).checked_sub(package.as_ptr() as usize)
                            .filter(|&offset| offset <= package.len().saturating_sub(window.len()))
                            .ok_or("invalid native disk body window")?;
                        let mut request = (offset as u64).to_le_bytes().to_vec();
                        request.push(5);
                        request.extend_from_slice(&(window.len() as u16).to_le_bytes());
                        request.extend_from_slice(&(call_table.len() as u16).to_le_bytes());
                        request.extend_from_slice(&call_table);
                        return call_standalone_with_limited_output(
                            &self.path, &self.scratch, Stdio::piped(), Some(&request),
                            &[std::ffi::OsStr::new("scan-linked-window"), path.as_os_str()], 17,
                        ).map_err(|e|format!("scan linked file bodies at {offset}: {e}"));
                    }
                }
                if mode==8 && !native_scope {return Ok(vec![2]);}
                if mode==10 && !function_scope {return Ok(Vec::new());}
                let request=if mode==2 && checked_calls {5}
                    else if mode==10 && typed_scope {11}else{mode};
                if mode==13 && !native_return {return Ok(vec![2]);}
                let data=if mode==9 || mode==12 || mode==13 {extra}else{call_table.as_slice()};
                let reply = self.invoke([22,0,0], &[window, &[request], data])
                    .map_err(|e|format!("scan native package bytes (mode {mode}, {} bytes): {e}",window.len()))?;
                if (mode==3 || mode==10) && reply.is_empty() {return Err("native emitter rejected package header".into());}
                Ok(reply)
            };
            let frame = compiler::arm64_emission_frame(package, name, compiler_arena,
                if native_ranges {Some(&scan)} else {None})?;
            let disk = linked_path.as_deref().filter(|_| stage_abi >= 13);
            let mut args = vec![std::ffi::OsStr::new(if disk.is_some() {
                "emit-machine-windows"
            } else { "emit-machine" })];
            args.extend(disk.map(Path::as_os_str));
            let result = call_standalone_with_writer(
                &self.path, &self.scratch, Stdio::piped(),
                Some(|pipe: &mut std::process::ChildStdin| {
                    if disk.is_some() { frame.write_disk_request(stage_abi, pipe) } else { frame.write_to(pipe) }
                }),
                &args, 524_288 + 10,
            )?;
            let sig_len = result.first().copied().unwrap_or(0) as usize;
            if !(1..=9).contains(&sig_len) || result.len() <= sig_len + 1 {
                return Err("invalid native machine signature response".into());
            }
            let (signature, code) = result[1..].split_at(sig_len);
            if signature.iter().any(|&tag| tag > 3) || code.len() < 4 ||
                code.len() % 4 != 0 || code.len() > 524_288
            {
                return Err("invalid native machine emission".into());
            }
            let arity = if executable { executable_bytes_arity(signature)? } else { 0 };
            return Ok((code.to_vec(), arity));
        }
        if package.len() > 65_534 {
            let descriptor = self.protocol_descriptor()?;
            if descriptor.len() != 11 || !(descriptor.starts_with(b"BEMIT16") || descriptor.starts_with(b"BEMIT17")) {
                return Err(format!(
                    "standalone emitter lacks function windows for {}-byte package", package.len(),
                ));
            }
            let arity = if executable {
                let program = compiler::load_compiled_package(package)?;
                let (_, signature, _) = compiler::arm64_export_profile(&program, name, true)?;
                executable_bytes_arity(&signature)?
            } else { 0 };
            let code = self.emit_legacy(package, name, compiler_arena)?;
            return Ok((code, arity));
        }
        let version = self.protocol()?;
        if version.is_empty() {
            let arity = if executable {
                let (_, signature, _) = compiler::arm64_export_request(package, name, true)?;
                executable_bytes_arity(&signature)?
            } else { 0 };
            return self.emit_legacy(package, name, compiler_arena).map(|code| (code, arity));
        }
        if version != b"BEMIT2" && version != b"BEMIT3" && version != b"BEMIT4" && version != b"BEMIT5" && version != b"BEMIT6" && version != b"BEMIT7" && version != b"BEMIT8" && version != b"BEMIT9" && version != b"BEMIT10" && version != b"BEMIT11" && version != b"BEMIT12" && version != b"BEMIT13" && version != b"BEMIT14" {
            return Err("unsupported standalone emitter protocol".into());
        }
        let (id, signature, count) = if version == b"BEMIT8" || version == b"BEMIT9" || version == b"BEMIT10" || version == b"BEMIT11" || version == b"BEMIT12" || version == b"BEMIT13" || version == b"BEMIT14" {
            let request = self.invoke([17, 0, 0], &[package, name.as_bytes()])?;
            if !(3..=11).contains(&request.len()) || request[0] == 0
                || request[0] > 254 || request[1] == 0 || request[1] > request[0]
                || request[2..].iter().any(|&tag| tag > 3)
            {
                return Err("native export request rejected".into());
            }
            (request[1], request[2..].to_vec(), request[0] as usize)
        } else {
            let (id, signature, count) = compiler::arm64_export_request(package, name, true)?;
            (u8::try_from(id).map_err(|_| "invalid export ID")?, signature, count)
        };
        let arity = if executable { executable_bytes_arity(&signature)? } else { 0 };
        let mut state = Vec::new();
        let mut fragments = Vec::new();
        for i in 0..=count {
            let r = self.invoke(
                [5, id, u8::from(compiler_arena)],
                &[package, &signature, &state],
            )?;
            if r.len() < 6 {
                return Err("standalone emission rejected".into());
            }
            let n = u16::from_be_bytes([r[0], r[1]]) as usize;
            if n > r.len() - 2 {
                return Err("invalid emission frame".into());
            }
            let next = &r[2..2 + n];
            let code = &r[2 + n..];
            if code.is_empty() || code.len() % 4 != 0 || fragments.len() + code.len() > 512 * 1024 {
                return Err("invalid native fragment size".into());
            }
            if n == 0 {
                if i != count {
                    return Err("premature emission completion".into());
                }
                let mut output = code.to_vec();
                output.extend(fragments);
                return Ok((output, arity));
            }
            if i == count || n != 3 + 2 * (i + 1) || next[2] as usize != i + 1 {
                return Err("invalid emission progress".into());
            }
            state = next.to_vec();
            fragments.extend_from_slice(code);
        }
        Err("standalone emission incomplete".into())
    }

    fn emit_legacy(&mut self, package: &[u8], name: &str, compiler_arena: bool) -> R<Vec<u8>> {
        compiler::emit_arm64_export_dispatch(
            package,
            name,
            true,
            compiler_arena,
            &mut |stage, args| {
                let (op, id, flag, values): (u8, u8, u8, Vec<&Val>) = match (stage, args) {
                    ("emit_export_begin", [p, Val::Int(id)]) => (
                        0,
                        u8::try_from(*id).map_err(|_| "invalid export id")?,
                        0,
                        vec![p],
                    ),
                    ("emit_export_scan", [p, h, s, previous]) => (1, 0, 0, vec![p, h, s, previous]),
                    ("emit_export_lower", [p, scan, previous]) => {
                        (2, 0, 0, vec![p, scan, previous])
                    }
                    ("emit_export_fragment", [h, s, scan, lower]) => {
                        (3, 0, 0, vec![h, s, scan, lower])
                    }
                    ("emit_export_prefix", [p, s, Val::Int(id), sig, Val::Bool(arena)]) => (
                        4,
                        u8::try_from(*id).map_err(|_| "invalid export id")?,
                        u8::from(*arena),
                        vec![p, s, sig],
                    ),
                    _ => return Err("invalid standalone emitter stage".into()),
                };
                let mut frame = Vec::new();
                frame.extend_from_slice(&3u64.to_le_bytes());
                frame.extend_from_slice(&[op, id, flag]);
                for i in 0..4 {
                    let data = match values.get(i) {
                        Some(Val::Bytes(b)) => b.as_slice(),
                        None => &[],
                        _ => return Err("expected emitter byte argument".into()),
                    };
                    frame.extend_from_slice(&(data.len() as u64).to_le_bytes());
                    frame.extend_from_slice(data);
                }
                Ok(Val::Bytes(Bytes::new(&call_standalone(
                    &self.path,
                    &self.scratch,
                    &frame,
                )?)?))
            },
        )
    }
}

// The five bounded Bina machine-code generation stages. Their exact
// signatures are checked before building the independent native runner.
const EMITTER_STAGES: &[(&str, &[Ty])] = &[
    ("emit_export_begin", &[Ty::Bytes, Ty::Int]),
    (
        "emit_export_scan",
        &[Ty::Bytes, Ty::Bytes, Ty::Bytes, Ty::Bytes],
    ),
    ("emit_export_lower", &[Ty::Bytes, Ty::Bytes, Ty::Bytes]),
    (
        "emit_export_fragment",
        &[Ty::Bytes, Ty::Bytes, Ty::Bytes, Ty::Bytes],
    ),
    (
        "emit_export_prefix",
        &[Ty::Bytes, Ty::Bytes, Ty::Int, Ty::Bytes, Ty::Bool],
    ),
];
/// Native machine-code emitter. Preparation uses the trusted checked Bina
/// emitter once; subsequent generation uses only this native process.
pub struct NativeEmitter {
    runner: NativeLeaves,
    units: BTreeMap<(String, String), Vec<u8>>,
}
impl NativeEmitter {
    pub fn build(policy: &Program, scratch_parent: &Path) -> R<Self> {
        Self::build_with_generator(policy, scratch_parent, &mut |pkg, name| {
            compiler::emit_arm64_compiler_export(policy, pkg, name)
        })
    }
    /// Prepare a newly compiled checked emitter with this native generator.
    /// The new policy is inspected and linked, never interpreted.
    pub fn rebuild_policy(&mut self, policy: &Program, scratch_parent: &Path) -> R<Self> {
        Self::build_with_generator(policy, scratch_parent, &mut |pkg, name| {
            self.emit(pkg, name, true)
        })
    }
    fn build_with_generator(
        policy: &Program,
        scratch_parent: &Path,
        generate: &mut dyn FnMut(&[u8], &str) -> R<Vec<u8>>,
    ) -> R<Self> {
        policy.require_linked()?;
        let signatures = policy.exports();
        let mut imports = Vec::new();
        let mut packages = BTreeMap::new();
        for &(name, params) in EMITTER_STAGES {
            if !signatures
                .iter()
                .any(|s| s.name == name && s.parameters == params && s.returns == Ty::Bytes)
            {
                return Err(format!("invalid native emitter stage: {name}"));
            }
            let import = Import {
                alias: "emitter".into(),
                name: name.into(),
                parameters: params.to_vec(),
                returns: Ty::Bytes,
            };
            packages.insert(
                (import.alias.clone(), import.name.clone()),
                compiler::native_export_unit(policy.clone(), name)?,
            );
            imports.push(import);
        }
        let runner = NativeLeaves::build(imports, &packages, scratch_parent, generate)?;
        Ok(Self {
            runner,
            units: packages,
        })
    }
    /// Rebuild the same five emitter entries using this native emitter.
    /// No checked interpreter is available to this operation.
    pub fn rebuild(&mut self, scratch_parent: &Path) -> R<Self> {
        let units = self.units.clone();
        let imports = EMITTER_STAGES
            .iter()
            .map(|&(name, params)| Import {
                alias: "emitter".into(),
                name: name.into(),
                parameters: params.to_vec(),
                returns: Ty::Bytes,
            })
            .collect();
        let runner = NativeLeaves::build(imports, &units, scratch_parent, &mut |pkg, name| {
            self.emit(pkg, name, true)
        })?;
        Ok(Self { runner, units })
    }
    /// Independently emit the canonical checked unit for each of the five
    /// native emitter stages. Useful for byte-level reproducibility checks.
    pub fn own_code(&mut self) -> R<BTreeMap<String, Vec<u8>>> {
        let mut result = BTreeMap::new();
        for ((_, name), package) in self.units.clone() {
            result.insert(name.clone(), self.emit(&package, &name, true)?);
        }
        Ok(result)
    }
    pub fn emit(&mut self, package: &[u8], name: &str, compiler_arena: bool) -> R<Vec<u8>> {
        if self.runner.failed {
            return Err("native emitter unavailable after failure".into());
        }
        self.runner.remaining = MAX_NATIVE_CALLS;
        compiler::emit_arm64_export_dispatch(
            package,
            name,
            true,
            compiler_arena,
            &mut |stage, args| {
                let params = EMITTER_STAGES
                    .iter()
                    .find(|(name, _)| *name == stage)
                    .ok_or("unknown native emitter stage")?
                    .1;
                let import = Import {
                    alias: "emitter".into(),
                    name: stage.into(),
                    parameters: params.to_vec(),
                    returns: Ty::Bytes,
                };
                self.runner.invoke(&import, args)
            },
        )
    }
    pub fn calls(&self) -> &BTreeMap<(String, String), u64> {
        &self.runner.calls
    }
}
