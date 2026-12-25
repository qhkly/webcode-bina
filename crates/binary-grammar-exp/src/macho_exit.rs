//! Minimal ARM64 macOS executable for a trusted, closed scalar export.
//! No linker, assembler, external signer, or Bina runner at execution time.
//! Scalars return the low eight bits as exit status; Bytes are written to stdout.
use crate::native_image::{self, Entry};
use sha2::{Digest, Sha256};

#[cfg(test)]
const PAGE: usize = 16384;
const ENTRY_OFFSET: usize = 1024;
#[cfg(test)]
const BASE: u64 = 0x1_0000_0000;
#[cfg(test)]
fn u32le(b: &mut Vec<u8>, v: u32) {
    b.extend(v.to_le_bytes());
}
#[cfg(test)]
fn u64le(b: &mut Vec<u8>, v: u64) {
    b.extend(v.to_le_bytes());
}
#[cfg(test)]
fn u32be(b: &mut Vec<u8>, v: u32) {
    b.extend(v.to_be_bytes());
}
#[cfg(test)]
fn u64be(b: &mut Vec<u8>, v: u64) {
    b.extend(v.to_be_bytes());
}
#[cfg(test)]
fn name(b: &mut Vec<u8>, n: &str) {
    b.extend(n.as_bytes());
    b.resize(b.len() + 16 - n.len(), 0);
}
#[cfg(test)]
fn segment(
    b: &mut Vec<u8>,
    n: &str,
    addr: u64,
    vm: u64,
    off: u64,
    size: u64,
    prot: u32,
    sections: u32,
) {
    u32le(b, 0x19);
    u32le(b, 72 + 80 * sections);
    name(b, n);
    for v in [addr, vm, off, size] {
        u64le(b, v);
    }
    for v in [prot, prot, sections, 0] {
        u32le(b, v);
    }
}
fn signature_policy() -> Result<crate::compiler::Program, String> {
    crate::compiler::check_source(include_str!(
        "../../../examples/bootstrap/macho_signature.bina"
    ))
}
#[cfg(test)]
fn signature_size(policy: &crate::compiler::Program, text_size: usize) -> Result<usize, String> {
    use crate::compiler::Val;
    match policy.call_export("signature_size", &[Val::Int(text_size as i64)])? {
        Val::Int(n) if n > 0 && n <= 16384 => Ok(n as usize),
        _ => Err("invalid Bina signature size".into()),
    }
}
#[cfg(test)]
fn signature(policy: &crate::compiler::Program, code: &[u8]) -> Result<Vec<u8>, String> {
    signature_with(policy, code, |page| Ok(Sha256::digest(page).into()))
}
#[cfg(test)]
fn signature_with(
    policy: &crate::compiler::Program,
    code: &[u8],
    mut hash: impl FnMut(&[u8]) -> Result<[u8; 32], String>,
) -> Result<Vec<u8>, String> {
    use crate::compiler::{Bytes, Val};
    let mut hashes = Vec::new();
    for page in code.chunks(4096) {
        hashes.extend_from_slice(&hash(page)?);
    }
    let size = code.len();
    let result = policy.call_export(
        "signature_finish",
        &[Val::Int(size as i64), Val::Bytes(Bytes::new(&hashes)?)],
    )?;
    match result {
        Val::Bytes(bytes) if bytes.as_slice().len() == signature_size(policy, size)? => {
            Ok(bytes.as_slice().to_vec())
        }
        _ => Err("invalid Bina signature structure".into()),
    }
}

#[cfg(test)]
fn reference_signature(code: &[u8]) -> Vec<u8> {
    let ident = b"bina-exit\0";
    let hashes = code.chunks(4096).len() as u32;
    let hash_off = 88 + ident.len() as u32;
    let cd_len = hash_off + hashes * 32;
    let mut b = Vec::new();
    for v in [
        0xfade0cc0,
        20 + cd_len,
        1,
        0,
        20,
        0xfade0c02,
        cd_len,
        0x20400,
        0x20002,
        hash_off,
        88,
        0,
        hashes,
        code.len() as u32,
    ] {
        u32be(&mut b, v);
    }
    b.extend([32, 2, 0, 12]);
    for _ in 0..4 {
        u32be(&mut b, 0);
    }
    // codeLimit64, execSegBase, execSegLimit, execSegFlags
    // The first two zero words above are spare2 and scatterOffset;
    // the next two are teamOffset and spare3.
    u64be(&mut b, 0);
    u64be(&mut b, 0);
    u64be(&mut b, code.len() as u64);
    u64be(&mut b, 1);
    debug_assert_eq!(b.len(), 20 + 88);
    b.extend(ident);
    for page in code.chunks(4096) {
        b.extend(Sha256::digest(page));
    }
    b.resize((b.len() + 15) & !15, 0);
    b
}

#[test]
fn signature_policy_matches_previous_rust() {
    let policy = signature_policy().unwrap();
    for size in [16384, 32768, 81920, 540672] {
        let code: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        assert_eq!(
            signature(&policy, &code).unwrap(),
            reference_signature(&code)
        );
    }
}

#[cfg(test)]
fn bina_header(code_len: usize, text_size: usize, sig_size: usize) -> Result<Vec<u8>, String> {
    use crate::compiler::{check_source, Val};
    let policy = check_source(include_str!(
        "../../../examples/bootstrap/macho_header.bina"
    ))?;
    let result = policy.call_export(
        "macho_header",
        &[
            Val::Int(code_len as i64),
            Val::Int(text_size as i64),
            Val::Int(sig_size as i64),
        ],
    )?;
    match result {
        Val::Bytes(bytes) if bytes.as_slice().len() == 424 => Ok(bytes.as_slice().to_vec()),
        _ => Err("invalid Bina Mach-O header".into()),
    }
}

#[cfg(test)]
fn reference_header(code_len: usize, text_size: usize, sig_size: usize) -> Vec<u8> {
    let mut c = Vec::new();
    segment(&mut c, "__PAGEZERO", 0, BASE, 0, 0, 0, 0);
    segment(
        &mut c,
        "__TEXT",
        BASE,
        text_size as u64,
        0,
        text_size as u64,
        5,
        1,
    );
    name(&mut c, "__text");
    name(&mut c, "__TEXT");
    u64le(&mut c, BASE + ENTRY_OFFSET as u64);
    u64le(&mut c, code_len as u64);
    for v in [ENTRY_OFFSET as u32, 2, 0, 0, 0x80000400, 0, 0, 0] {
        u32le(&mut c, v);
    }
    segment(
        &mut c,
        "__LINKEDIT",
        BASE + text_size as u64,
        ((sig_size + PAGE - 1) & !(PAGE - 1)) as u64,
        text_size as u64,
        sig_size as u64,
        1,
        0,
    );
    // LC_LOAD_DYLINKER, LC_BUILD_VERSION, LC_MAIN, LC_CODE_SIGNATURE.
    for v in [0xe, 32, 12] {
        u32le(&mut c, v);
    }
    c.extend(b"/usr/lib/dyld\0");
    c.resize(c.len() + 6, 0);
    for v in [0x32, 24, 1, 0x000b0000, 0x000b0000, 0] {
        u32le(&mut c, v);
    }
    u32le(&mut c, 0x80000028);
    u32le(&mut c, 24);
    u64le(&mut c, ENTRY_OFFSET as u64);
    u64le(&mut c, 0);
    for v in [0x1d, 16, text_size as u32, sig_size as u32] {
        u32le(&mut c, v);
    }
    let mut b = Vec::new();
    for v in [
        0xfeedfacf,
        0x0100000c,
        0,
        2,
        7,
        c.len() as u32,
        0x00200085,
        0,
    ] {
        u32le(&mut b, v);
    }
    b.extend(c);
    b
}

pub fn from_image(image: &[u8]) -> Result<Vec<u8>, String> {
    from_image_with(image, |page| Ok(Sha256::digest(page).into()))
}
fn from_image_with(
    image: &[u8],
    hash: impl FnMut(&[u8]) -> Result<[u8; 32], String>,
) -> Result<Vec<u8>, String> {
    let layout = crate::compiler::check_source(include_str!(
        "../../../examples/bootstrap/macho_header.bina"
    ))?;
    let policy = signature_policy()?;
    from_image_with_policy(image, hash, |name, args| match name {
        "executable_text_size"
        | "executable_prefix"
        | "executable_stdout_text_size"
        | "executable_stdout_prefix"
        | "executable_filter_text_size"
        | "executable_filter_prefix"
        | "executable_stage_text_size"
        | "executable_stage_prefix" => layout.call_export(name, args),
        _ => policy.call_export(name, args),
    })
}

fn from_image_with_policy(
    image: &[u8],
    mut hash: impl FnMut(&[u8]) -> Result<[u8; 32], String>,
    mut call: impl FnMut(&str, &[crate::compiler::Val]) -> Result<crate::compiler::Val, String>,
) -> Result<Vec<u8>, String> {
    let entries = native_image::decode(image)?;
    let [Entry {
        arity,
        types,
        result,
        code,
        ..
    }] = entries.as_slice()
    else {
        return Err("executable requires exactly one supported export".into());
    };
    use crate::compiler::{Bytes, Val};
    if *result == 3 || types.contains(&3) {
        return Err("standalone reference exports require a trusted typed caller".into());
    }
    let code_len = Val::Int(code.len() as i64);
    let (size_export, prefix_export, stub_len) = if *arity == 1 && types[0] == 2 && *result == 2 {
        (
            "executable_filter_text_size",
            "executable_filter_prefix",
            232,
        )
    } else if *arity >= 2 && *result == 2 && types[..*arity as usize].iter().all(|&t| t == 2) {
        ("executable_stage_text_size", "executable_stage_prefix", 4752)
    } else if *arity != 0 {
        return Err("executable requires a zero-argument export or Bytes -> Bytes filter".into());
    } else if *result == 2 {
        (
            "executable_stdout_text_size",
            "executable_stdout_prefix",
            124,
        )
    } else {
        ("executable_text_size", "executable_prefix", 48)
    };
    let text_size = match call(size_export, &[code_len.clone()])? {
        Val::Int(n) if n > 0 && n <= 540672 => n as usize,
        _ => return Err("invalid Bina executable text size".into()),
    };
    let sig_size = match call("signature_size", &[Val::Int(text_size as i64)])? {
        Val::Int(n) if n > 0 && n <= 16384 => n as usize,
        _ => return Err("invalid Bina signature size".into()),
    };
    let mut prefix_args = vec![code_len, Val::Int(sig_size as i64)];
    if *arity >= 2 {
        prefix_args.push(Val::Int(*arity as i64));
    }
    let mut b = match call(prefix_export, &prefix_args)? {
        Val::Bytes(bytes)
            if bytes.as_slice().len() == ENTRY_OFFSET + stub_len
                || (prefix_export == "executable_filter_prefix"
                    && matches!(bytes.as_slice().len().checked_sub(ENTRY_OFFSET), Some(324 | 412 | 528 | 704 | 768 | 928 | 980 | 1004 | 1284)))
                || (prefix_export == "executable_stage_prefix" && matches!(bytes.as_slice().len().checked_sub(ENTRY_OFFSET), Some(320 | 472 | 912 | 1024 | 1968 | 2720 | 3232 | 3528 | 3824 | 3888 | 4400 | 4496 | 4592 | 4672 | 4712 | 4760))) =>
        {
            bytes.as_slice().to_vec()
        }
        _ => return Err("invalid Bina executable prefix".into()),
    };
    if b.len() + code.len() > text_size {
        return Err("invalid Bina executable layout".into());
    }
    b.extend(code);
    b.resize(text_size, 0);
    let mut hashes = Vec::new();
    for page in b.chunks(4096) {
        hashes.extend_from_slice(&hash(page)?);
    }
    match call(
        "signature_finish",
        &[Val::Int(text_size as i64), Val::Bytes(Bytes::new(&hashes)?)],
    )? {
        Val::Bytes(bytes) if bytes.as_slice().len() == sig_size => {
            b.extend_from_slice(bytes.as_slice())
        }
        _ => return Err("invalid Bina signature structure".into()),
    }
    Ok(b)
}

/// Publish a trusted native image as an executable without overwriting files.
pub fn write_executable(input: &std::path::Path, output: &std::path::Path) -> Result<(), String> {
    write_executable_with(input, output, None)
}

/// Use a caller-trusted SHA-256 native image rather than the Rust hash.
pub fn write_executable_with(
    input: &std::path::Path,
    output: &std::path::Path,
    sha256_image: Option<&std::path::Path>,
) -> Result<(), String> {
    write_executable_with_policies(input, output, sha256_image, None)
}

/// Use trusted native images for all Mach-O construction policies.
pub fn write_executable_with_policies(
    input: &std::path::Path,
    output: &std::path::Path,
    sha256_image: Option<&std::path::Path>,
    policies: Option<(&std::path::Path, &std::path::Path)>,
) -> Result<(), String> {
    if policies.is_some() && sha256_image.is_none() {
        return Err("native Mach-O policies require a SHA-256 image".into());
    }
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        use std::{fs::File, io::Read};
        let file = File::open(input).map_err(|e| e.to_string())?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("expected regular native image".into());
        }
        let mut image = Vec::new();
        file.take(native_image::MAX_IMAGE as u64 + 1)
            .read_to_end(&mut image)
            .map_err(|e| e.to_string())?;
        if image.len() > native_image::MAX_IMAGE {
            return Err("native image size limit".into());
        }
        let executable = if let Some(path) = sha256_image {
            let mut hasher =
                crate::native_compiler::NativeSha256::open(path, &std::env::temp_dir())?;
            if let Some((header, signature)) = policies {
                let mut policy = crate::native_compiler::NativeMachO::open(
                    header,
                    signature,
                    &std::env::temp_dir(),
                )?;
                from_image_with_policy(
                    &image,
                    |page| hasher.page(page),
                    |name, args| policy.call(name, args),
                )?
            } else {
                from_image_with(&image, |page| hasher.page(page))?
            }
        } else {
            from_image(&image)?
        };
        crate::packages::write_new_executable(output, &executable).map_err(|e| e.to_string())
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "macos")))]
    {
        let _ = (input, output, sha256_image, policies);
        Err("executable generation currently requires ARM64 macOS".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bina_header_accepts_current_stage_stub_at_machine_code_limit() {
        let text_size = 540_672;
        let sig_size = 128 + 32 * (text_size / 4096);
        let code_len = 524_288 + 4_400;
        assert_eq!(bina_header(code_len, text_size, sig_size).unwrap(),
            reference_header(code_len, text_size, sig_size));
        assert!(bina_header(text_size - ENTRY_OFFSET + 4, text_size, sig_size).is_err());
    }

    #[test]
    fn bina_header_matches_reference() {
        for n in [4, 16, 15312, 15316, 65536, 524288] {
            let image = native_image::encode(&[Entry {
                arity: 0,
                result: 0,
                types: [0; 8],
                code: vec![0; n],
            }])
            .unwrap();
            let reference = from_image(&image).unwrap();
            let code_len = n + 48;
            let text_size = (ENTRY_OFFSET + code_len + PAGE - 1) & !(PAGE - 1);
            let sig_size = reference.len() - text_size;
            let header = bina_header(code_len, text_size, sig_size).unwrap();
            assert_eq!(header.len(), 424);
            assert_eq!(
                header,
                reference_header(code_len, text_size, sig_size),
                "code size {n}"
            );
            assert_eq!(header, &reference[..424]);
            assert!(reference[424..1024].iter().all(|&b| b == 0));
            let stub = [
                0xd10083ffu32,
                0x910003e0,
                0xd2800101,
                0x910043e2,
                0x94000008,
                0x350000a0,
                0xf94003e0,
                0xd2800030,
                0xd4001001,
                0xd4200000,
                0xd2800fa0,
                0x17fffffc,
            ];
            assert_eq!(
                reference[1024..1072],
                stub.into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                reference.len(),
                text_size + reference_signature(&reference[..text_size]).len()
            );
        }
    }
    #[test]
    fn rejects_nonzero_arity() {
        for (arity, result) in [(1, 0), (1, 2)] {
            let image = native_image::encode(&[Entry {
                arity,
                result,
                types: [0; 8],
                code: vec![0; 4],
            }])
            .unwrap();
            assert!(from_image(&image).is_err());
        }
    }
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    #[test]
    fn executes_without_runner_or_tools() {
        use std::{fs, os::unix::fs::PermissionsExt, process::Command};
        // ABI fixture: mov x3,#42; str x3,[x0]; mov w0,#0; ret.
        let code = [0xd2800543u32, 0xf9000003, 0x52800000, 0xd65f03c0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let image = native_image::encode(&[Entry {
            arity: 0,
            result: 0,
            types: [0; 8],
            code,
        }])
        .unwrap();
        let path = std::env::temp_dir().join(format!("bina-macho-test-{}", std::process::id()));
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        use std::io::Write;
        f.write_all(&from_image(&image).unwrap()).unwrap();
        drop(f);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let result = Command::new(&path).env("PATH", "").status();
        let _ = fs::remove_file(path);
        assert_eq!(result.unwrap().code(), Some(42));
    }
}
