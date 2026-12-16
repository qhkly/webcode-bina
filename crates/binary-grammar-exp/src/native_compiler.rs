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
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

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
        policy: &Program,
        imports: Vec<Import>,
        packages: &BTreeMap<(String, String), Vec<u8>>,
        parent: &Path,
        compiler_arena: bool,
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
            let code = (if compiler_arena {
                compiler::emit_arm64_compiler_export(policy, pkg, &import.name)
            } else {
                compiler::emit_arm64_export(policy, pkg, &import.name)
            })
            .map_err(|e| {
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
        if instances.is_empty() {
            return Err("native compiler requires selected modules".into());
        }
        let (program, packages) = store.link_native_leaves(lock, None, root_alias, instances)?;
        let root_id = lock.resolve(None, root_alias)?.to_owned();
        let root = instances.contains(&root_id).then_some(root_id);
        let imports = if let Some(root) = &root {
            compiler::DIRECT_STAGES
                .iter()
                .map(|&(name, arity)| Import {
                    alias: root.clone(),
                    name: name.to_owned(),
                    parameters: vec![Ty::Bytes; arity],
                    returns: Ty::Bytes,
                })
                .collect()
        } else {
            program.imports()
        };
        let leaves =
            NativeLeaves::build(emitter, imports, &packages, scratch_parent, root.is_some())?;
        let mode = match root {
            Some(root) => CompilerMode::NativeRoot(root),
            None => CompilerMode::Mixed(program),
        };
        Ok(Self { mode, leaves })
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
