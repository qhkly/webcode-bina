//! Opt-in native modules for the actual Bina checked-package compiler.
//! The package lock determines every leaf's exact checked IR. The trusted
//! Bina emitter generates instructions; clang packages them for the OS.
//! A dedicated child executes those instructions, never an interpreter.
//! The child is not a security sandbox; the compiler and emitter are trusted.
use crate::{
    compiler::{self, Bytes, HostImports, Import, Program, Ty, Val},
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

struct Scratch(PathBuf);
impl Scratch {
    fn new(parent: &Path) -> R<Self> {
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
const RUNNER: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <stddef.h>
typedef int (*entry)(uint64_t*,uint64_t,const uint64_t*);
typedef struct { entry fn; unsigned n; unsigned types[8]; unsigned result; } binding;
static int read64(uint64_t *v){return fread(v,1,8,stdin)==8;}
static int write64(uint64_t v){return fwrite(&v,1,8,stdout)==8;}
static uint64_t in[8][8193], out[8193], args[8];
static int serve(const binding *bindings,size_t n){
    uint64_t id;
    while(read64(&id)){
        if(id>=n)return 2;
        const binding *b=&bindings[id];
        for(unsigned i=0;i<b->n;i++){
            uint64_t v;
            if(!read64(&v))return 3;
            if(b->types[i]==2){
                if(v>65536)return 4;
                in[i][0]=v;
                if(fread(in[i]+1,1,(size_t)v,stdin)!=v)return 5;
                args[i]=(uint64_t)(uintptr_t)in[i];
            }else{
                if(b->types[i]==1 && v>1)return 6;
                args[i]=v;
            }
        }
        int status=b->fn(out,sizeof(out),args);
        if(!write64((uint64_t)status))return 7;
        if(status==0){
            uint64_t v=out[0];
            if(b->result==2 && v>65536)return 8;
            if(!write64(v))return 9;
            if(b->result==2 && fwrite(out+1,1,(size_t)v,stdout)!=v)return 10;
        }
        if(fflush(stdout))return 11;
        // No fallback after a native failure.
        if(status!=0)return 12;
    }
    return feof(stdin)?0:13;
}
"#;
fn ty_tag(t: Ty) -> u8 {
    match t {
        Ty::Int => 0,
        Ty::Bool => 1,
        Ty::Bytes => 2,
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
        let mut asm = String::from(".text\n");
        let mut c = String::from(RUNNER);
        let mut table = String::from("static const binding bindings[]={\n");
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
            let prefix = if cfg!(target_os = "macos") { "_" } else { "" };
            let symbol = format!("bina_native_leaf_{i}");
            asm.push_str(&format!(
                ".p2align 2\n.globl {prefix}{symbol}\n{prefix}{symbol}:\n"
            ));
            for chunk in code.chunks(64) {
                asm.push_str(".byte ");
                asm.push_str(
                    &chunk
                        .iter()
                        .map(u8::to_string)
                        .collect::<Vec<_>>()
                        .join(","),
                );
                asm.push('\n');
            }
            c.push_str(&format!(
                "extern int {symbol}(uint64_t*,uint64_t,const uint64_t*);\n"
            ));
            let mut types = [0u8; 8];
            for (j, t) in import.parameters.iter().enumerate() {
                types[j] = ty_tag(*t);
            }
            table.push_str(&format!(
                "{{{symbol},{},{{{}}},{}}},\n",
                import.parameters.len(),
                types
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                ty_tag(import.returns)
            ));
            bindings.insert(
                (import.alias.clone(), import.name.clone()),
                Binding {
                    import,
                    index: i as u64,
                },
            );
        }
        table.push_str(
            "};\nint main(void){return serve(bindings,sizeof(bindings)/sizeof(bindings[0]));}\n",
        );
        c.push_str(&table);
        let src = scratch.0.join("leaves.s");
        let runner = scratch.0.join("runner.c");
        let exe = scratch.0.join("leaves.native");
        fs::write(&src, asm).map_err(|e| e.to_string())?;
        fs::write(&runner, c).map_err(|e| e.to_string())?;
        let build = Command::new("clang")
            .arg("-O2")
            .arg(&src)
            .arg(&runner)
            .arg("-o")
            .arg(&exe)
            .output()
            .map_err(|e| e.to_string())?;
        if !build.status.success() {
            return Err(format!(
                "native leaf linker: {}",
                String::from_utf8_lossy(&build.stderr)
            ));
        }
        Self::spawn(scratch, bindings)
    }
    fn spawn(scratch: Scratch, bindings: BTreeMap<(String, String), Binding>) -> R<Self> {
        let exe = scratch.0.join("leaves.native");
        let mut child = Command::new(&exe)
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

fn prepared_manifest(lock: &PackageLock, exe: &[u8]) -> R<String> {
    Ok(format!(
        "BINA-PREPARED-NATIVE 1\nplatform {}-{}\nprotocol {}\nlock {}\nexecutable {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        digest(format!("{RUNNER}\n{:?}", compiler::DIRECT_STAGES).as_bytes()),
        digest(lock.encode()?.as_bytes()),
        digest(exe)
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
    /// compiler/emitter packages, local clang, and a trusted scratch parent.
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
        let manifest = prepared_manifest(lock, &bytes)?;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(dest)
            .map_err(|e| e.to_string())?;
        crate::packages::write_new(&dest.join("runner.native"), &bytes)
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
        if manifest != prepared_manifest(lock, &bytes)?.as_bytes() {
            return Err("prepared native manifest mismatch".into());
        }
        // Copy the exact verified bytes into a private scratch directory,
        // avoiding a check-then-execute race on the supplied executable path.
        let scratch = Scratch::new(scratch_parent)?;
        let exe = scratch.0.join("leaves.native");
        fs::write(&exe, &bytes).map_err(|e| e.to_string())?;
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
