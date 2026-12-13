//! Native BPK v2: target-specific relocatable object and embedded typed interface.
//! Native objects are executable trusted code, not a sandboxed input format.
use crate::compiler::{self, FunctionSignature, Import, Program, Ty};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};
type R<T> = Result<T, String>;
pub const MAGIC: &[u8; 8] = b"BINANAT2";
const MAX: usize = 64 * 1024 * 1024;
static ID: AtomicU64 = AtomicU64::new(0);
pub(crate) fn digest(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && (s.as_bytes()[0].is_ascii_alphabetic() || s.as_bytes()[0] == b'_')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn target_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn parse_ty(s: &str) -> R<Ty> {
    match s {
        "Int" => Ok(Ty::Int),
        "Bool" => Ok(Ty::Bool),
        _ => Err("invalid native interface type".into()),
    }
}
pub fn host_target() -> R<String> {
    Ok(host_identity()?.0)
}
pub(crate) fn host_identity() -> R<(String, String)> {
    let out = Command::new("rustc")
        .arg("-vV")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("rustc target discovery failed".into());
    }
    let text = String::from_utf8(out.stdout).map_err(|e| e.to_string())?;
    let target = text
        .lines()
        .find_map(|l| l.strip_prefix("host: "))
        .ok_or("missing host target")?;
    if !target_name(target) {
        return Err("invalid host target".into());
    }
    Ok((target.into(), digest(text.as_bytes())))
}
/// Preliminary object container validation, not a verifier of machine code.
fn object_header(target: &str, obj: &[u8]) -> R<()> {
    if obj.len() < 32 {
        return Err("truncated native object".into());
    }
    let arch = target.split('-').next().unwrap_or("");
    let valid = if target.ends_with("-apple-darwin") {
        let cpu = match arch {
            "aarch64" => 0x0100000cu32,
            "x86_64" => 0x01000007,
            _ => 0,
        };
        cpu != 0
            && obj[..4] == [0xcf, 0xfa, 0xed, 0xfe]
            && obj[4..8] == cpu.to_le_bytes()
            && obj[12..16] == 1u32.to_le_bytes()
    } else if target.contains("-linux-") {
        let machine = match arch {
            "aarch64" => 183u16,
            "x86_64" => 62,
            _ => 0,
        };
        machine != 0
            && obj.len() >= 64
            && obj[..6] == [0x7f, b'E', b'L', b'F', 2, 1]
            && obj[16..18] == 1u16.to_le_bytes()
            && obj[18..20] == machine.to_le_bytes()
    } else if target.contains("-windows-") {
        let machine = match arch {
            "aarch64" => 0xaa64u16,
            "x86_64" => 0x8664,
            _ => 0,
        };
        machine != 0 && obj[..2] == machine.to_le_bytes() && obj[16..18] == [0, 0]
    } else {
        false
    };
    if valid {
        Ok(())
    } else {
        Err("unsupported target or non-relocatable native object".into())
    }
}
pub struct NativePackage {
    target: String,
    toolchain: String,
    namespace: String,
    exports: Vec<FunctionSignature>,
    imports: Vec<Import>,
    object: Vec<u8>,
}
impl NativePackage {
    pub fn target(&self) -> &str {
        &self.target
    }
    pub fn namespace(&self) -> &str {
        &self.namespace
    }
    pub fn exports(&self) -> &[FunctionSignature] {
        &self.exports
    }
    pub fn imports(&self) -> &[Import] {
        &self.imports
    }
    pub(crate) fn object(&self) -> &[u8] {
        &self.object
    }
    fn metadata(&self) -> R<String> {
        if !target_name(&self.target)
            || !hex(&self.namespace)
            || !hex(&self.toolchain)
            || self.exports.len() > 65536
            || self.imports.len() > 65536
        {
            return Err("invalid native package metadata".into());
        }
        let mut text = format!(
            "target {}\nabi 2\ntoolchain {}\nnamespace {}\n",
            self.target, self.toolchain, self.namespace
        );
        let mut previous = None;
        for f in &self.exports {
            if !identifier(&f.name)
                || f.name == "main"
                || f.parameters.len() > 32
                || previous.is_some_and(|p: &str| p >= f.name.as_str())
            {
                return Err("invalid native exports".into());
            }
            previous = Some(f.name.as_str());
            text.push_str(&format!("fn {} {:?}", f.name, f.returns));
            for t in &f.parameters {
                text.push_str(&format!(" {t:?}"))
            }
            text.push('\n');
        }
        let mut names = std::collections::BTreeSet::new();
        for i in &self.imports {
            if !identifier(&i.alias)
                || !identifier(&i.name)
                || i.name == "main"
                || i.parameters.len() > 32
                || !names.insert((&i.alias, &i.name))
            {
                return Err("invalid native imports".into());
            }
            text.push_str(&format!("import {} {} {:?}", i.alias, i.name, i.returns));
            for t in &i.parameters {
                text.push_str(&format!(" {t:?}"))
            }
            text.push('\n');
        }
        Ok(text)
    }
    pub fn encode(&self) -> R<Vec<u8>> {
        let meta = self.metadata()?;
        object_header(&self.target, &self.object)?;
        if meta.len() > 1024 * 1024
            || self.object.len() > MAX
            || meta.len() + self.object.len() + 48 > MAX
        {
            return Err("native package size limit".into());
        }
        let mut bytes = MAGIC.to_vec();
        bytes.extend((meta.len() as u32).to_le_bytes());
        bytes.extend((self.object.len() as u32).to_le_bytes());
        bytes.extend(meta.as_bytes());
        bytes.extend(&self.object);
        let hash = Sha256::digest(&bytes);
        bytes.extend(hash);
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8]) -> R<Self> {
        if bytes.len() < 48 || bytes.len() > MAX || !bytes.starts_with(MAGIC) {
            return Err("invalid native BPK header".into());
        }
        let ml = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let ol = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        if ml > 1024 * 1024
            || 16usize
                .checked_add(ml)
                .and_then(|n| n.checked_add(ol))
                .and_then(|n| n.checked_add(32))
                != Some(bytes.len())
        {
            return Err("invalid native BPK length".into());
        }
        let end = bytes.len() - 32;
        if Sha256::digest(&bytes[..end])[..] != bytes[end..] {
            return Err("native BPK checksum mismatch".into());
        }
        let meta =
            std::str::from_utf8(&bytes[16..16 + ml]).map_err(|_| "invalid native metadata")?;
        let mut lines = meta.lines();
        let target = lines
            .next()
            .and_then(|l| l.strip_prefix("target "))
            .ok_or("missing target")?
            .to_owned();
        if lines.next() != Some("abi 2") {
            return Err("unsupported native ABI".into());
        }
        let toolchain = lines
            .next()
            .and_then(|l| l.strip_prefix("toolchain "))
            .ok_or("missing native toolchain")?
            .to_owned();
        let namespace = lines
            .next()
            .and_then(|l| l.strip_prefix("namespace "))
            .ok_or("missing namespace")?
            .to_owned();
        let mut exports = Vec::new();
        let mut imports = Vec::new();
        for line in lines {
            let fields: Vec<_> = line.split_ascii_whitespace().collect();
            if let ["import", alias, name, ret, args @ ..] = fields.as_slice() {
                if args.len() > 32 || imports.len() >= 65536 {
                    return Err("native import limit".into());
                }
                imports.push(Import {
                    alias: (*alias).into(),
                    name: (*name).into(),
                    parameters: args.iter().map(|t| parse_ty(t)).collect::<R<_>>()?,
                    returns: parse_ty(ret)?,
                });
                continue;
            }
            let ["fn", name, ret, args @ ..] = fields.as_slice() else {
                return Err("invalid native export record".into());
            };
            if args.len() > 32 || exports.len() >= 65536 {
                return Err("native interface limit".into());
            }
            exports.push(FunctionSignature {
                name: (*name).into(),
                parameters: args.iter().map(|a| parse_ty(a)).collect::<R<_>>()?,
                returns: parse_ty(ret)?,
            });
        }
        let object = bytes[16 + ml..end].to_vec();
        let p = Self {
            target,
            toolchain,
            namespace,
            exports,
            imports,
            object,
        };
        if p.metadata()? != meta {
            return Err("noncanonical native metadata".into());
        }
        object_header(&p.target, &p.object)?;
        Ok(p)
    }
    pub(crate) fn require_host(&self, target: &str, toolchain: &str) -> R<()> {
        if self.target != target {
            Err(format!(
                "native target mismatch: {} != {target}",
                self.target
            ))
        } else if self.toolchain != toolchain {
            Err("native toolchain mismatch".into())
        } else {
            Ok(())
        }
    }
}
pub(crate) struct Scratch(pub PathBuf);
impl Scratch {
    pub(crate) fn new() -> R<Self> {
        Self::new_in(&std::env::temp_dir())
    }
    pub(crate) fn new_in(parent: &Path) -> R<Self> {
        loop {
            let path = parent.join(format!(
                "bina-native-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub(crate) fn rustc(
    code: &str,
    target: &str,
    namespace: &str,
    output: &Path,
    object: bool,
    links: &[PathBuf],
) -> R<()> {
    let mut cmd = Command::new("rustc");
    cmd.args([
        "--edition=2021",
        "--target",
        target,
        "--crate-name",
        &format!("bina_{}", &namespace[..24]),
        "-O",
        "-C",
        "panic=abort",
        "-C",
        "overflow-checks=yes",
        "-C",
        "debuginfo=0",
        "-C",
        "codegen-units=1",
    ]);
    if object {
        cmd.args(["--crate-type=lib", "--emit=obj"]);
    } else {
        cmd.args(["-C", "strip=symbols"]);
    }
    for p in links {
        cmd.arg("-C").arg(format!("link-arg={}", p.display()));
    }
    let mut child = cmd
        .args(["-", "-o"])
        .arg(output)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let written = child
        .stdin
        .take()
        .ok_or("missing compiler stdin")?
        .write_all(code.as_bytes());
    let status = child.wait().map_err(|e| e.to_string())?;
    written.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("native compile or link failed".into());
    }
    Ok(())
}
pub fn compile(program: &Program) -> R<NativePackage> {
    let (target, toolchain) = host_identity()?;
    // Include target and ABI in symbol identity; the IR is used only internally.
    let mut seed = format!("BINA-NATIVE-ABI2:{target}:{toolchain}:").into_bytes();
    seed.extend(compiler::compile_package(program)?);
    let namespace = digest(&seed);
    let scratch = Scratch::new()?;
    let path = scratch.0.join("unit.o");
    rustc(
        &program.emit_native_unit(&namespace)?,
        &target,
        &namespace,
        &path,
        true,
        &[],
    )?;
    let object = fs::read(path).map_err(|e| e.to_string())?;
    let package = NativePackage {
        target,
        toolchain,
        namespace,
        exports: program.exports(),
        imports: program.imports(),
        object,
    };
    package.encode()?;
    Ok(package)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_abi_checks_exact_target_and_toolchain() {
        let p = compile(
            &compiler::check_source("pub fn inc(x: Int) -> Int { x + 1 } fn main() -> Int { 0 }")
                .unwrap(),
        )
        .unwrap();
        let (target, toolchain) = host_identity().unwrap();
        p.require_host(&target, &toolchain).unwrap();
        assert!(p.require_host("wrong-target", &toolchain).is_err());
        assert!(p.require_host(&target, &"0".repeat(64)).is_err());
    }
}
