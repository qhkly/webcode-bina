//! Local Bina source package store and exact dependency lock graph.
//! Content identity is distinct from logical dependency context. A package
//! artifact is an immutable checked program, not a mutable project checkout.
use crate::{compiler, persist};
use binary_storage::Store;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::atomic::{AtomicU64, Ordering},
};

type R<T> = Result<T, String>;
const MAX_BLOB: usize = 64 * 1024 * 1024;
const MAX_LOCK: usize = 1024 * 1024;
const MAX_PACKAGES: usize = 1024;
const MAX_EDGES: usize = 8192;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn valid_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn read_bounded(path: &Path, max: usize) -> R<Vec<u8>> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > max as u64 {
        return Err("invalid or oversized package file".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > max {
        return Err("oversized package file".into());
    }
    Ok(bytes)
}
fn checked(bytes: &[u8]) -> R<Store> {
    let store = Store::from_checkpoint(bytes).map_err(|e| e.to_string())?;
    compiler::check_world(&persist::load(&store).map_err(|e| e.to_string())?)?;
    Ok(store)
}

#[derive(Debug, Clone)]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub dependencies: BTreeMap<String, String>,
}
#[derive(Debug, Clone)]
pub struct PackageLock {
    pub format: u32,
    pub roots: BTreeMap<String, String>,
    pub packages: BTreeMap<String, LockedPackage>,
}
impl PackageLock {
    pub fn read(path: &Path) -> R<Self> {
        let bytes = read_bounded(path, MAX_LOCK)?;
        Self::parse(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?)
    }
    /// Strict line format, all identifiers contain no whitespace.
    pub fn parse(text: &str) -> R<Self> {
        if text.len() > MAX_LOCK {
            return Err("package lock too large".into());
        }
        let mut lines = text.lines();
        if lines.next() != Some("BINA-LOCK 1") {
            return Err("unsupported lock format".into());
        }
        let mut lock = Self {
            format: 1,
            roots: BTreeMap::new(),
            packages: BTreeMap::new(),
        };
        let mut dependencies = Vec::new();
        for line in lines {
            let fields: Vec<_> = line.split_ascii_whitespace().collect();
            match fields.as_slice() {
                [] => {}
                ["package", id, name, version, digest] => {
                    let pkg = LockedPackage {
                        name: name.to_string(),
                        version: version.to_string(),
                        sha256: digest.to_string(),
                        dependencies: BTreeMap::new(),
                    };
                    if lock.packages.insert(id.to_string(), pkg).is_some() {
                        return Err("duplicate package".into());
                    }
                }
                ["root", alias, id] => {
                    if lock
                        .roots
                        .insert(alias.to_string(), id.to_string())
                        .is_some()
                    {
                        return Err("duplicate root".into());
                    }
                }
                ["dep", owner, alias, id] => dependencies.push((*owner, *alias, *id)),
                _ => return Err("invalid lock record".into()),
            }
            if lock.packages.len() > MAX_PACKAGES
                || lock.roots.len() + dependencies.len() > MAX_EDGES
            {
                return Err("oversized lock graph".into());
            }
        }
        for (owner, alias, id) in dependencies {
            let pkg = lock
                .packages
                .get_mut(owner)
                .ok_or("unknown dependency owner")?;
            if pkg
                .dependencies
                .insert(alias.to_string(), id.to_string())
                .is_some()
            {
                return Err("duplicate dependency alias".into());
            }
        }
        lock.validate()?;
        Ok(lock)
    }
    pub fn encode(&self) -> R<String> {
        self.validate()?;
        let mut out = String::from("BINA-LOCK 1\n");
        for (id, p) in &self.packages {
            out.push_str(&format!(
                "package {id} {} {} {}\n",
                p.name, p.version, p.sha256
            ));
        }
        for (alias, id) in &self.roots {
            out.push_str(&format!("root {alias} {id}\n"));
        }
        for (owner, p) in &self.packages {
            for (alias, id) in &p.dependencies {
                out.push_str(&format!("dep {owner} {alias} {id}\n"));
            }
        }
        if out.len() > MAX_LOCK {
            return Err("package lock too large".into());
        }
        Ok(out)
    }
    pub fn validate(&self) -> R<()> {
        if self.format != 1 || self.packages.len() > MAX_PACKAGES || self.roots.len() > MAX_PACKAGES
        {
            return Err("unsupported or oversized package lock".into());
        }
        let mut edges = self.roots.len();
        let mut releases = BTreeMap::new();
        for (id, pkg) in &self.packages {
            if !valid_name(id)
                || !valid_name(&pkg.name)
                || pkg.version.len() > 128
                || semver::Version::parse(&pkg.version).is_err()
                || !valid_digest(&pkg.sha256)
            {
                return Err(format!("invalid package identity: {id}"));
            }
            if let Some(previous) = releases.insert((&pkg.name, &pkg.version), &pkg.sha256) {
                if previous != &pkg.sha256 {
                    return Err(format!(
                        "conflicting content for {} {}",
                        pkg.name, pkg.version
                    ));
                }
            }
            edges += pkg.dependencies.len();
            if edges > MAX_EDGES {
                return Err("too many dependency edges".into());
            }
            self.validate_refs(&pkg.dependencies)?;
        }
        self.validate_refs(&self.roots)?;
        // Iterative depth-first traversal; only reachable instances may be locked.
        let mut done = BTreeSet::new();
        let mut active = BTreeSet::new();
        let mut stack: Vec<(&str, bool)> =
            self.roots.values().map(|id| (id.as_str(), false)).collect();
        while let Some((id, exit)) = stack.pop() {
            if exit {
                active.remove(id);
                done.insert(id);
                continue;
            }
            if done.contains(id) {
                continue;
            }
            if !active.insert(id) {
                return Err(format!("cyclic dependency: {id}"));
            }
            stack.push((id, true));
            for dep in self.packages[id].dependencies.values() {
                stack.push((dep, false));
            }
        }
        if done.len() != self.packages.len() {
            return Err("unreachable locked package".into());
        }
        Ok(())
    }
    fn validate_refs(&self, refs: &BTreeMap<String, String>) -> R<()> {
        for (alias, id) in refs {
            if !valid_name(alias) || !self.packages.contains_key(id) {
                return Err(format!("invalid dependency {alias} -> {id}"));
            }
        }
        Ok(())
    }
    /// Identity of the canonical lock graph, independent of input record order.
    pub fn revision(&self) -> R<String> {
        Ok(sha(self.encode()?.as_bytes()))
    }
    pub fn resolve(&self, owner: Option<&str>, alias: &str) -> R<&str> {
        let deps = match owner {
            None => &self.roots,
            Some(id) => {
                &self
                    .packages
                    .get(id)
                    .ok_or("unknown dependency context")?
                    .dependencies
            }
        };
        deps.get(alias)
            .map(String::as_str)
            .ok_or_else(|| format!("undeclared dependency: {alias}"))
    }
}

/// Immutable graph payloads are shared by digest in one host process.
/// Handles retain the logical context, not just the bytes.
fn is_compiled_bytes(bytes: &[u8]) -> bool {
    bytes.starts_with(compiler::COMPILED_MAGIC)
        || bytes.starts_with(crate::native_package::MAGIC)
        || bytes.starts_with(b"BINANAT1")
}
const NATIVE_LINK_REQUIRED: &str = "native BPK requires native linking, not interpretation";
enum Artifact {
    Source(Store),
    Compiled(compiler::Program),
    Native(crate::native_package::NativePackage),
}
struct Payload {
    artifact: Artifact,
    bytes: usize,
}
impl Payload {
    fn decode(bytes: &[u8]) -> R<Self> {
        if bytes.starts_with(b"BINANAT1") {
            return Err("experimental native ABI 1 is retired; recompile from source".into());
        }
        let artifact = if bytes.starts_with(crate::native_package::MAGIC) {
            Artifact::Native(crate::native_package::NativePackage::decode(bytes)?)
        } else if bytes.starts_with(compiler::COMPILED_MAGIC) {
            Artifact::Compiled(compiler::load_compiled_package(bytes)?)
        } else {
            Artifact::Source(checked(bytes)?)
        };
        Ok(Self {
            artifact,
            bytes: bytes.len(),
        })
    }
    fn program(&self) -> R<compiler::Program> {
        match &self.artifact {
            Artifact::Source(graph) => {
                compiler::check_world(&persist::load(graph).map_err(|e| e.to_string())?)
            }
            Artifact::Compiled(program) => Ok(program.clone()),
            Artifact::Native(_) => Err(NATIVE_LINK_REQUIRED.into()),
        }
    }
}
pub struct LoadedPackage {
    instance: String,
    metadata: LockedPackage,
    lock_id: String,
    payload: Rc<Payload>,
}
impl LoadedPackage {
    pub fn interface(&self) -> R<Vec<compiler::FunctionSignature>> {
        match &self.payload.artifact {
            Artifact::Native(p) => Ok(p.exports().to_vec()),
            _ => Ok(self.payload.program()?.exports()),
        }
    }
    pub fn call(&self, name: &str, args: &[compiler::Val]) -> R<compiler::Val> {
        self.payload.program()?.call_export(name, args)
    }
    /// Read-only IDE metadata; never exposes native object bytes or private functions.
    pub fn format_name(&self) -> &'static str {
        match &self.payload.artifact {
            Artifact::Source(_) => "bnet",
            Artifact::Compiled(_) => "legacy-ir",
            Artifact::Native(_) => "bpk-native",
        }
    }
    pub fn native_target(&self) -> Option<&str> {
        match &self.payload.artifact {
            Artifact::Native(p) => Some(p.target()),
            _ => None,
        }
    }
    pub fn lock_revision(&self) -> &str {
        &self.lock_id
    }
    pub fn instance(&self) -> &str {
        &self.instance
    }
    pub fn metadata(&self) -> &LockedPackage {
        &self.metadata
    }
    pub fn is_compiled(&self) -> bool {
        matches!(
            &self.payload.artifact,
            Artifact::Compiled(_) | Artifact::Native(_)
        )
    }
    pub fn checkout(&self, destination: &Path) -> R<()> {
        if destination.extension().and_then(|v| v.to_str()) != Some("bnet") {
            return Err("checkout requires .bnet".into());
        }
        self.graph()
            .ok_or("compiled package has no editable source network")?
            .save_final_state_if_unchanged(destination, None)
            .map_err(|e| e.to_string())
    }
    pub fn graph(&self) -> Option<&Store> {
        match &self.payload.artifact {
            Artifact::Source(graph) => Some(graph),
            Artifact::Compiled(_) | Artifact::Native(_) => None,
        }
    }
    pub fn shares_payload(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.payload, &other.payload)
    }
}
pub struct PackageStore {
    root: PathBuf,
    loaded: HashMap<String, Weak<Payload>>,
}
impl PackageStore {
    pub fn open(root: &Path) -> R<Self> {
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
        Ok(Self {
            root,
            loaded: HashMap::new(),
        })
    }
    /// Open an existing cache for inspection without creating directories.
    pub fn open_existing(root: &Path) -> R<Self> {
        let meta = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err("expected existing package directory".into());
        }
        let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
        Ok(Self {
            root,
            loaded: HashMap::new(),
        })
    }
    pub(crate) fn path(&self, digest: &str, compiled: bool) -> R<PathBuf> {
        if !valid_digest(digest) {
            return Err("invalid content hash".into());
        }
        Ok(self.root.join(format!(
            "{digest}.{}",
            if compiled { "bpk" } else { "bnet" }
        )))
    }
    /// Publish checked source or compiled bytes under their SHA-256, never overwrite.
    pub fn publish(&self, source: &Path) -> R<String> {
        let bytes = read_bounded(source, MAX_BLOB)?;
        Payload::decode(&bytes)?;
        self.publish_bytes(&bytes)
    }
    // Only called for an already validated, immutable snapshot.
    fn publish_bytes(&self, bytes: &[u8]) -> R<String> {
        let digest = sha(bytes);
        let dest = self.path(&digest, is_compiled_bytes(&bytes))?;
        match fs::symlink_metadata(&dest) {
            Ok(_) => {
                self.verify_existing(&dest, &digest)?;
                return Ok(digest);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        match write_new(&dest, &bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.verify_existing(&dest, &digest)?
            }
            Err(e) => return Err(e.to_string()),
        }
        Ok(digest)
    }
    fn verify_existing(&self, path: &Path, digest: &str) -> R<()> {
        if sha(&read_bounded(path, MAX_BLOB)?) != digest {
            return Err("package content hash mismatch".into());
        }
        Ok(())
    }
    /// Resolve an alias in its exact importing context. Load only this
    /// artifact, not its transitive dependencies. Callers retain handles.
    pub fn load(
        &mut self,
        lock: &PackageLock,
        owner: Option<&str>,
        alias: &str,
    ) -> R<LoadedPackage> {
        lock.validate()?;
        let instance = lock.resolve(owner, alias)?.to_owned();
        let metadata = lock.packages[&instance].clone();
        let payload = self.load_payload(&metadata.sha256)?;
        Ok(LoadedPackage {
            instance,
            metadata,
            lock_id: lock.revision()?,
            payload,
        })
    }
    fn load_payload(&mut self, digest: &str) -> R<Rc<Payload>> {
        self.loaded.retain(|_, weak| weak.strong_count() > 0);
        let payload = if let Some(payload) = self.loaded.get(digest).and_then(Weak::upgrade) {
            payload
        } else {
            let source_path = self.path(digest, false)?;
            let compiled_path = self.path(digest, true)?;
            let source_exists = match fs::symlink_metadata(&source_path) {
                Ok(_) => true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) => return Err(e.to_string()),
            };
            let compiled_exists = match fs::symlink_metadata(&compiled_path) {
                Ok(_) => true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) => return Err(e.to_string()),
            };
            if source_exists == compiled_exists {
                return Err("missing or ambiguous package content".into());
            }
            let bytes = read_bounded(
                if source_exists {
                    &source_path
                } else {
                    &compiled_path
                },
                MAX_BLOB,
            )?;
            if is_compiled_bytes(&bytes) != compiled_exists {
                return Err("package format mismatch".into());
            }

            if sha(&bytes) != digest {
                return Err("package content hash mismatch".into());
            }
            let payload = Rc::new(Payload::decode(&bytes)?);
            self.loaded
                .insert(digest.to_owned(), Rc::downgrade(&payload));
            payload
        };
        Ok(payload)
    }
    pub fn load_dependency(
        &mut self,
        lock: &PackageLock,
        parent: &LoadedPackage,
        alias: &str,
    ) -> R<LoadedPackage> {
        if parent.lock_id != sha(lock.encode()?.as_bytes()) {
            return Err("dependency handle belongs to a different lock graph".into());
        }
        self.load(lock, Some(parent.instance()), alias)
    }
    /// Link only the selected instance and the dependencies it actually imports.
    /// The lock validates acyclicity; an instance is lowered once per link.
    pub fn link(
        &mut self,
        lock: &PackageLock,
        owner: Option<&str>,
        alias: &str,
    ) -> R<compiler::Program> {
        self.link_native_leaves(lock,owner,alias,&BTreeSet::new()).map(|(p,_)|p)
    }
    /// Load the same exact locked checked packages and replace selected
    /// dependency-closed modules with explicit typed boundary imports.
    /// Internal native calls are resolved in a closed checked export unit.
    pub(crate) fn link_native_leaves(
        &mut self,lock:&PackageLock,owner:Option<&str>,alias:&str,
        leaves:&BTreeSet<String>,
    )->R<(compiler::Program,BTreeMap<(String,String),Vec<u8>>)>{
        self.link_native_impl(lock,owner,alias,leaves,None)
    }
    pub(crate) fn link_relocated(
        &mut self,lock:&PackageLock,owner:Option<&str>,alias:&str,
        relocate:&mut compiler::LinkPolicy<'_>,
    )->R<compiler::Program>{
        self.link_native_impl(lock,owner,alias,&BTreeSet::new(),Some(relocate)).map(|(p,_)|p)
    }
    fn link_native_impl(
        &mut self,lock:&PackageLock,owner:Option<&str>,alias:&str,
        leaves:&BTreeSet<String>,
        relocate:Option<&mut compiler::LinkPolicy<'_>>,
    )->R<(compiler::Program,BTreeMap<(String,String),Vec<u8>>)>{
        lock.validate()?;
        let root = self.load(lock, owner, alias)?;
        let root_id = root.instance().to_owned();
        let mut pending = vec![root];
        let mut seen = BTreeSet::from([root_id.clone()]);
        let mut programs = BTreeMap::new();
        let mut edges = BTreeMap::new();
        // Keep the graph handles alive to share identical payloads across contexts.
        let mut handles = Vec::new();
        let mut nodes = 0usize;
        let mut links = 0u64;
        let mut bytes = 0usize;
        while let Some(pkg) = pending.pop() {
            if let Some(graph) = pkg.graph() {
                nodes = nodes.saturating_add(graph.graph().node_count());
                links = links.saturating_add(graph.graph().link_count());
            }
            bytes = bytes.saturating_add(pkg.payload.bytes);

            if programs.len() >= 128
                || nodes > 1_000_000
                || links > 2_000_000
                || bytes > 128 * 1024 * 1024
            {
                return Err("linked graph budget exceeded".into());
            }

            let instance = pkg.instance().to_owned();
            let checked = pkg.payload.program()?;
            for import in checked.imports() {
                let target = lock.resolve(Some(&instance), &import.alias)?.to_owned();
                edges.insert((instance.clone(), import.alias.clone()), target.clone());
                if seen.insert(target) {
                    pending.push(self.load_dependency(lock, &pkg, &import.alias)?);
                }
            }
            programs.insert(instance, checked);
            handles.push(pkg);
        }
        if leaves.is_empty(){
            let linked=if let Some(policy)=relocate {
                compiler::link_relocated(&root_id,programs,&edges,policy)?
            }else{compiler::link(&root_id,programs,&edges)?};
            return Ok((linked,BTreeMap::new()));
        }
        // All selected instances (including dependencies used only inside
        // native units) must be exact, checked BPK content.
        let mut exact=BTreeMap::new();
        for leaf in leaves{
            if !programs.contains_key(leaf){return Err(format!("unreachable native module {leaf}"));}
            let digest=&lock.packages[leaf].sha256;
            let bytes=read_bounded(&self.path(digest,true)?,MAX_BLOB)?;
            if !bytes.starts_with(compiler::COMPILED_MAGIC) || sha(&bytes)!=*digest{
                return Err(format!("native module requires exact checked IR package: {leaf}"));
            }
            exact.insert(leaf.clone(),bytes);
        }
        if leaves.contains(&root_id){
            if leaves.len()!=programs.len(){
                return Err("native root requires every reachable dependency selected".into());
            }
            // Reuse the checked linker for the full exact dependency closure.
            let program=compiler::link(&root_id,programs,&edges)?;
            let signatures=program.exports();
            let mut native=BTreeMap::new();
            for &(name,arity) in compiler::DIRECT_STAGES{
                if !signatures.iter().any(|s|s.name==name && s.parameters==vec![compiler::Ty::Bytes;arity] && s.returns==compiler::Ty::Bytes){
                    return Err(format!("invalid native root compiler stage: {name}"));
                }
                native.insert((root_id.clone(),name.to_owned()),compiler::native_export_unit(program.clone(),name)?);
            }
            return Ok((program,native));
        }
        let program=compiler::link_with_leaves(&root_id,programs.clone(),&edges,leaves)?;
        let mut native=BTreeMap::new();
        for import in program.imports(){
            let instance=&import.alias;
            let key=(instance.clone(),import.name.clone());
            if native.contains_key(&key){continue;}
            let bytes=if programs[instance].imports().is_empty(){
                exact[instance].clone()
            }else{
                // Resolve only the selected module's transitive dependency
                // closure. Every internal call will be a native local call.
                let mut closure=BTreeMap::new();
                let mut pending=vec![instance.clone()];
                while let Some(id)=pending.pop(){
                    if closure.contains_key(&id){continue;}
                    if !leaves.contains(&id){return Err("unselected native dependency".into());}
                    let p=compiler::load_compiled_package(exact.get(&id).ok_or("native dependency absent")?)?;
                    for i in p.imports(){
                        pending.push(edges.get(&(id.clone(),i.alias)).ok_or("native dependency edge absent")?.clone());
                    }
                    closure.insert(id,p);
                }
                let linked=compiler::link(instance,closure,&edges)?;
                compiler::native_export_unit(linked,&import.name)?
            };
            native.insert(key,bytes);
        }
        Ok((program,native))
    }
    pub fn resident_payloads(&self) -> usize {
        self.loaded
            .values()
            .filter(|x| x.strong_count() > 0)
            .count()
    }
}

/// Compile a source checkpoint into a separate immutable binary IR artifact.
pub fn compile_ir_source_file(source: &Path, dest: &Path) -> R<()> {
    if dest.extension().and_then(|s| s.to_str()) != Some("bpk") {
        return Err("compiled output requires .bpk".into());
    }
    let graph = checked(&read_bounded(source, MAX_BLOB)?)?;
    let program = compiler::check_world(&persist::load(&graph).map_err(|e| e.to_string())?)?;
    let bytes = compiler::compile_package(&program)?;
    compiler::load_compiled_package(&bytes)?;
    write_new(dest, &bytes).map_err(|e| e.to_string())
}
pub(crate) fn write_new(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_new_with(dest, bytes, |_| Ok(()))
}
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(crate) fn write_new_executable(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    write_new_with(dest, bytes, |file| file.set_permissions(fs::Permissions::from_mode(0o700)))
}
fn write_new_with(dest: &Path, bytes: &[u8], prepare: impl FnOnce(&File) -> std::io::Result<()>) -> std::io::Result<()> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let (temp, mut file) = loop {
        let temp = parent.join(format!(
            ".publish-{}-{}",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        prepare(&file)?;
        file.sync_all()?;
        drop(file);
        fs::hard_link(&temp, dest)?;
        #[cfg(unix)]
        File::open(parent).and_then(|f| f.sync_all())?;
        Ok(())
    })();
    let _ = fs::remove_file(&temp);
    result
}

/// Native BPK is now the default published compilation format. An imported
/// source package needs its lock context; compile_linked supplies that context.
pub fn compile_source_file(source: &Path, dest: &Path) -> R<()> {
    let graph = checked(&read_bounded(source, MAX_BLOB)?)?;
    let program = compiler::check_world(&persist::load(&graph).map_err(|e| e.to_string())?)?;
    write_native_package(&program, dest)
}
fn write_native_package(program: &compiler::Program, dest: &Path) -> R<()> {
    if dest.extension().and_then(|s| s.to_str()) != Some("bpk") {
        return Err("compiled output requires .bpk".into());
    }
    if dest.exists() {
        return Err("output already exists".into());
    }
    let p = crate::native_package::compile(program)?;
    write_new(dest, &p.encode()?).map_err(|e| e.to_string())
}
impl PackageStore {
    /// Compile a source/legacy IR dependency closure into one native library.
    /// No source/IR dependency payload is needed by the resulting artifact.
    pub fn compile_linked(
        &mut self,
        lock: &PackageLock,
        owner: Option<&str>,
        alias: &str,
        dest: &Path,
    ) -> R<()> {
        write_native_package(&self.link(lock, owner, alias)?, dest)
    }

    /// Interpret pure source programs; use a transient native executable
    /// for source entry programs which import a native library.
    pub fn run(&mut self, lock: &PackageLock, owner: Option<&str>, alias: &str) -> R<String> {
        match self.link(lock, owner, alias) {
            Ok(p) => Ok(p.run()?.to_string()),
            Err(e) if e == NATIVE_LINK_REQUIRED => {
                let dir = crate::native_package::Scratch::new()?;
                let executable = dir
                    .0
                    .join(format!("program{}", std::env::consts::EXE_SUFFIX));
                self.build_native(lock, owner, alias, &executable)?;
                let output = std::process::Command::new(executable)
                    .output()
                    .map_err(|e| e.to_string())?;
                if !output.status.success() {
                    return Err("native program failed".into());
                }
                Ok(String::from_utf8(output.stdout)
                    .map_err(|e| e.to_string())?
                    .trim()
                    .to_owned())
            }
            Err(e) => Err(e),
        }
    }
    /// Compile source instances separately and link native BPK objects directly.
    /// Metadata is checked before code generation; the host linker handles
    /// relocations. Source graphs and the shared cache are never modified.
    pub fn build_native(
        &mut self,
        lock: &PackageLock,
        owner: Option<&str>,
        alias: &str,
        out: &Path,
    ) -> R<()> {
        use crate::native_package as native;
        lock.validate()?;
        if out.exists() {
            return Err("output already exists".into());
        }
        let (target, toolchain) = native::host_identity()?;
        let root = self.load(lock, owner, alias)?;
        let root_id = root.instance().to_owned();
        if matches!(&root.payload.artifact, Artifact::Native(_)) {
            return Err("native BPK is a library; select a source entry program".into());
        }
        let mut pending = vec![root];
        let mut seen = BTreeSet::from([root_id.clone()]);
        let mut handles = BTreeMap::new();
        let mut programs = BTreeMap::new();
        let mut edges = BTreeMap::new();
        let mut bytes = 0usize;
        let mut nodes = 0usize;
        let mut links = 0u64;
        while let Some(pkg) = pending.pop() {
            let instance = pkg.instance().to_owned();
            bytes = bytes.saturating_add(pkg.payload.bytes);
            if let Some(graph) = pkg.graph() {
                nodes = nodes.saturating_add(graph.graph().node_count());
                links = links.saturating_add(graph.graph().link_count());
            }
            if handles.len() >= 128
                || bytes > 128 * 1024 * 1024
                || nodes > 1_000_000
                || links > 2_000_000
            {
                return Err("native link budget exceeded".into());
            }
            let imports = match &pkg.payload.artifact {
                Artifact::Native(p) => {
                    p.require_host(&target, &toolchain)?;
                    p.imports().to_vec()
                }
                _ => {
                    let program = pkg.payload.program()?;
                    let imports = program.imports();
                    programs.insert(instance.clone(), program);
                    imports
                }
            };
            for import in imports {
                let dep = lock.resolve(Some(&instance), &import.alias)?.to_owned();
                edges.insert((instance.clone(), import.alias.clone()), dep.clone());
                if seen.insert(dep) {
                    pending.push(self.load_dependency(lock, &pkg, &import.alias)?);
                }
            }
            handles.insert(instance, pkg);
        }
        let lock_hash = native::digest(lock.encode()?.as_bytes());
        let mut namespaces = BTreeMap::new();
        let mut claimed = BTreeMap::<String, String>::new();
        for (instance, pkg) in &handles {
            let namespace = match &pkg.payload.artifact {
                Artifact::Native(p) => p.namespace().to_owned(),
                _ => native::digest(
                    format!("BINA-SOURCE-ABI2:{target}:{toolchain}:{lock_hash}:{instance}")
                        .as_bytes(),
                ),
            };
            if let Some(previous) = claimed.insert(namespace.clone(), pkg.metadata().sha256.clone())
            {
                if previous != pkg.metadata().sha256 {
                    return Err("native symbol namespace collision".into());
                }
            }
            namespaces.insert(instance.clone(), namespace);
        }
        let mut generated = BTreeMap::new();
        for (instance, program) in &programs {
            generated.insert(
                instance.clone(),
                program.emit_native_unit(&namespaces[instance])?,
            );
        }
        // Resolve every import against the public interface in its exact
        // lock context before invoking the platform linker.
        let mut bindings = BTreeMap::new();
        for (instance, pkg) in &handles {
            let imports = match &pkg.payload.artifact {
                Artifact::Native(p) => p.imports().to_vec(),
                _ => programs[instance].imports(),
            };
            let mut slots = Vec::new();
            for import in imports {
                let dep = edges
                    .get(&(instance.clone(), import.alias.clone()))
                    .ok_or("missing native dependency")?;
                let sigs = handles[dep].interface()?;
                let (ordinal, sig) = sigs
                    .iter()
                    .enumerate()
                    .find(|(_, f)| f.name == import.name)
                    .ok_or_else(|| format!("{} is not exported by {}", import.name, dep))?;
                if sig.parameters != import.parameters || sig.returns != import.returns {
                    return Err(format!(
                        "signature mismatch: {}.{}",
                        import.alias, import.name
                    ));
                }
                slots.push((dep.clone(), format!("bina2_{}_{ordinal}", namespaces[dep])));
            }
            bindings.insert(instance.clone(), slots);
        }
        if bindings.values().map(Vec::len).sum::<usize>() > 8192 {
            return Err("native import context budget exceeded".into());
        }
        // Context tables are initialized dependency-first on the entry
        // stack. Their lifetime covers the entire synchronous execution.
        // The immutable code object is shared, while each instance has
        // its own import table (including the callee's own context).
        let mut contexts = BTreeMap::<String, String>::new();
        let mut declarations = BTreeSet::new();
        let mut setup = String::new();
        while contexts.len() < bindings.len() {
            let before = contexts.len();
            for (instance, slots) in &bindings {
                if contexts.contains_key(instance)
                    || slots.iter().any(|(d, _)| !contexts.contains_key(d))
                {
                    continue;
                }
                let name = format!("context_{}", contexts.len());
                let fields = slots
                    .iter()
                    .map(|(dep, symbol)| {
                        if dep != &root_id {
                            declarations.insert(symbol.clone());
                        }
                        format!(
                            "Binding{{call:{symbol},context:{}.as_ptr()}}",
                            contexts[dep]
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                setup.push_str(&format!(
                    "let {name}:[Binding;{}]=[{fields}];\n",
                    slots.len()
                ));
                contexts.insert(instance.clone(), name);
            }
            if before == contexts.len() {
                return Err("native dependency context cycle".into());
            }
        }
        let entry = generated.get_mut(&root_id).ok_or("missing native entry")?;
        for symbol in declarations {
            entry.push_str(&format!("extern \"C\" {{fn {symbol}(context:*const Binding,depth:usize,fuel:*mut usize,slots:*const i64,len:usize)->i64;}}\n"));
        }
        entry.push_str(
            &programs[&root_id]
                .emit_native_entry(&setup, &format!("{}.as_ptr()", contexts[&root_id])),
        );
        // Build all objects in a fresh private directory. Deduplicate native
        // artifacts by namespace, but never conflate source lock contexts.
        let scratch = native::Scratch::new()?;
        let mut objects = Vec::new();
        let mut emitted = BTreeSet::new();
        for (instance, pkg) in &handles {
            if instance == &root_id {
                continue;
            }
            let namespace = &namespaces[instance];
            if !emitted.insert(namespace.clone()) {
                continue;
            }
            let path = scratch.0.join(format!("{namespace}.o"));
            match &pkg.payload.artifact {
                Artifact::Native(p) => fs::write(&path, p.object()).map_err(|e| e.to_string())?,
                _ => native::rustc(&generated[instance], &target, namespace, &path, true, &[])?,
            }
            objects.push(path);
        }
        // Place output in a sibling private directory to atomically publish
        // with no-clobber semantics and retain executable permissions.
        let parent = out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let staging = native::Scratch::new_in(parent)?;
        let executable = staging
            .0
            .join(format!("program{}", std::env::consts::EXE_SUFFIX));
        native::rustc(
            &generated[&root_id],
            &target,
            &namespaces[&root_id],
            &executable,
            false,
            &objects,
        )?;
        // Windows FlushFileBuffers requires a handle opened for writing.
        // Sync before publishing, so failure cannot expose an incomplete file.
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        options.write(true);
        options.open(&executable)
            .and_then(|f| f.sync_all())
            .map_err(|e| format!("sync linked executable: {e}"))?;
        fs::hard_link(&executable, out)
            .map_err(|e| format!("publish linked executable: {e}"))?;
        #[cfg(unix)]
        File::open(parent)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Proposed replacement of precisely one resolved lock instance. Existing
/// dependency edges remain fixed; graph-wide import checking happens before
/// writing a new candidate lock. Never changes an active lock in place.
pub struct StageRequest<'a> {
    pub owner: Option<&'a str>,
    pub alias: &'a str,
    pub version: &'a str,
    pub expected_revision: &'a str,
    pub destination: &'a Path,
}

impl PackageStore {
    fn replacement_lock(
        &self,
        base: &PackageLock,
        request: &StageRequest<'_>,
        digest: &str,
        development: bool,
    ) -> R<PackageLock> {
        if base.revision()? != request.expected_revision {
            return Err("package lock changed; refresh before staging".into());
        }
        if request.destination.exists() {
            return Err("candidate lock already exists".into());
        }
        let instance = base.resolve(request.owner, request.alias)?;
        let old = &base.packages[instance];
        let old_version = semver::Version::parse(&old.version).map_err(|e| e.to_string())?;
        let version = semver::Version::parse(request.version).map_err(|e| e.to_string())?;
        if development {
            if version.pre.is_empty() || request.version == old.version {
                return Err("development requires a distinct prerelease version".into());
            }
        } else if version.cmp_precedence(&old_version) != std::cmp::Ordering::Greater {
            return Err("upgrade version must be newer than the locked version".into());
        }
        let mut candidate = base.clone();
        let package = candidate
            .packages
            .get_mut(instance)
            .ok_or("missing package instance")?;
        package.version = request.version.to_owned();
        package.sha256 = digest.to_owned();
        candidate.validate()?;
        Ok(candidate)
    }

    /// Check every selected package's typed imports against its own locked
    /// context. This is a structural/interface gate, not a behavioral test
    /// or a substitute for a real platform link.
    fn validate_replacement(
        &mut self,
        lock: &PackageLock,
        staged: Option<(&str, &Payload)>,
    ) -> R<()> {
        if lock.packages.len() > 128 {
            return Err("candidate validation instance budget exceeded".into());
        }
        let mut interfaces = BTreeMap::new();
        let mut imports = BTreeMap::new();
        let mut bytes = 0usize;
        let mut signatures = 0usize;
        for (instance, meta) in &lock.packages {
            let owned;
            let payload = if let Some((digest, payload)) =
                staged.filter(|(digest, _)| *digest == meta.sha256)
            {
                let _ = digest;
                payload
            } else {
                owned = self.load_payload(&meta.sha256)?;
                &owned
            };
            bytes = bytes.saturating_add(payload.bytes);
            if bytes > 128 * 1024 * 1024 {
                return Err("candidate validation payload budget exceeded".into());
            }
            let (exports, required) = match &payload.artifact {
                Artifact::Native(p) => (p.exports().to_vec(), p.imports().to_vec()),
                _ => {
                    let program = payload.program()?;
                    (program.exports(), program.imports())
                }
            };
            signatures = signatures
                .saturating_add(exports.len())
                .saturating_add(required.len());
            if signatures > 65536 {
                return Err("candidate validation interface budget exceeded".into());
            }
            interfaces.insert(instance.clone(), exports);
            imports.insert(instance.clone(), required);
        }
        for (instance, required) in imports {
            for import in required {
                let target = lock.resolve(Some(&instance), &import.alias)?;
                let export = interfaces[target]
                    .iter()
                    .find(|f| f.name == import.name)
                    .ok_or_else(|| {
                        format!(
                            "missing public export: {instance}.{}.{}",
                            import.alias, import.name
                        )
                    })?;
                if export.parameters != import.parameters || export.returns != import.returns {
                    return Err(format!(
                        "incompatible public signature: {instance}.{}.{}",
                        import.alias, import.name
                    ));
                }
            }
        }
        Ok(())
    }

    /// Stage an edited source copy into a project-local immutable cache.
    /// Original cache entries, source files and the base lock are unchanged.
    pub fn stage_development(
        &mut self,
        base: &PackageLock,
        request: StageRequest<'_>,
        source: &Path,
    ) -> R<String> {
        let original = self.load(base, request.owner, request.alias)?;
        if original.graph().is_none() {
            return Err("only BNET packages have editable development copies".into());
        }
        if source.extension().and_then(|e| e.to_str()) != Some("bnet") {
            return Err("development copy must be a .bnet file".into());
        }
        let bytes = read_bounded(source, MAX_BLOB)?;
        let payload = Payload::decode(&bytes)?;
        if !matches!(&payload.artifact, Artifact::Source(_)) {
            return Err("development copy must contain a source network".into());
        }
        let digest = sha(&bytes);
        let candidate = self.replacement_lock(base, &request, &digest, true)?;
        self.validate_replacement(&candidate, Some((&digest, &payload)))?;
        let encoded = candidate.encode()?;
        self.publish_bytes(&bytes)?;
        write_new(request.destination, encoded.as_bytes()).map_err(|e| e.to_string())?;
        Ok(sha(encoded.as_bytes()))
    }

    /// Explicitly select an already available immutable artifact and exact
    /// newer version. No registry lookup or automatic upgrade.
    pub fn stage_upgrade(
        &mut self,
        base: &PackageLock,
        request: StageRequest<'_>,
        digest: &str,
    ) -> R<String> {
        let candidate = self.replacement_lock(base, &request, digest, false)?;
        self.validate_replacement(&candidate, None)?;
        write_new(request.destination, candidate.encode()?.as_bytes())
            .map_err(|e| e.to_string())?;
        candidate.revision()
    }
}

/// A switch is a compare-and-swap of an active lock with a validated candidate.
/// All cooperating writers take the same sidecar lock. The history file is
/// published durably before changing the active lock.
pub struct SwitchRequest<'a> {
    pub active: &'a Path,
    pub candidate: &'a Path,
    pub expected_active: &'a str,
    pub expected_candidate: &'a str,
    pub backup: &'a Path,
}

impl PackageStore {
    /// Switch or roll back to an exact, previously tested lock. This checks
    /// dependency interfaces again, but does not execute arbitrary programs.
    /// External writers that ignore the sidecar are outside the CAS contract.
    pub fn switch_lock(&mut self, request: SwitchRequest<'_>) -> R<String> {
        let active = request.active;
        let name = active.file_name().ok_or("missing active lock filename")?;
        let parent = active
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut guard_name = name.to_os_string();
        guard_name.push(".writer.lock");
        let guard_path = parent.join(guard_name);
        if request.backup == active
            || request.candidate == active
            || request.backup == request.candidate
        {
            return Err("active, candidate and backup must be separate files".into());
        }
        if request.backup == guard_path || request.candidate == guard_path {
            return Err("reserved writer lock path".into());
        }
        // Reject symlinked guard files; the project directory itself is trusted.
        if let Ok(meta) = fs::symlink_metadata(&guard_path) {
            if !meta.is_file() {
                return Err("invalid writer lock file".into());
            }
        }
        let guard = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&guard_path)
            .map_err(|e| e.to_string())?;
        guard
            .try_lock()
            .map_err(|_| "package lock writer busy".to_owned())?;
        let old_bytes = read_bounded(active, MAX_LOCK)?;
        let old = PackageLock::parse(std::str::from_utf8(&old_bytes).map_err(|e| e.to_string())?)?;
        if old.revision()? != request.expected_active {
            return Err("active lock revision conflict".into());
        }
        let next_bytes = read_bounded(request.candidate, MAX_LOCK)?;
        let next =
            PackageLock::parse(std::str::from_utf8(&next_bytes).map_err(|e| e.to_string())?)?;
        let revision = next.revision()?;
        if revision != request.expected_candidate {
            return Err("candidate lock revision conflict".into());
        }
        if revision == request.expected_active {
            return Err("candidate is already active".into());
        }
        // Do not silently change the project's roots or its dependency graph.
        // This also permits rollback to a prior version of a staged instance.
        if old.roots != next.roots
            || old.packages.len() != next.packages.len()
            || old.packages.iter().any(|(id, p)| {
                next.packages
                    .get(id)
                    .is_none_or(|n| n.name != p.name || n.dependencies != p.dependencies)
            })
        {
            return Err("candidate changes dependency topology".into());
        }
        // Check exact immutable artifacts again, not stale in-memory handles.
        let mut fresh = PackageStore::open_existing(&self.root)?;
        fresh.validate_replacement(&next, None)?;
        if fs::symlink_metadata(request.backup).is_ok() {
            return Err("backup lock already exists".into());
        }
        // Never overwrite an earlier backup. Existing locks remain recoverable
        // even if a subsequent replace fails or the process is interrupted.
        write_new(request.backup, &old_bytes).map_err(|e| e.to_string())?;
        let encoded = next.encode()?;
        let (temp, mut file) = loop {
            let path = parent.join(format!(
                ".lock-switch-{}-{}",
                std::process::id(),
                TEMP_ID.fetch_add(1, Ordering::Relaxed)
            ));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(f) => break (path, f),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        };
        let result = (|| -> R<()> {
            file.write_all(encoded.as_bytes())
                .map_err(|e| e.to_string())?;
            file.sync_all().map_err(|e| e.to_string())?;
            drop(file);
            if read_bounded(active, MAX_LOCK)? != old_bytes {
                return Err("active lock changed during switch; backup preserved".into());
            }
            fs::rename(&temp, active).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            File::open(parent).and_then(|f| f.sync_all()).map_err(|e| {
                format!("lock replacement durability uncertain; reopen active lock: {e}")
            })?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
        Ok(revision)
    }
}
