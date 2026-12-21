use binary_grammar_exp::compiler::{check_source, Bytes, Val};
use sha2::{Digest, Sha256};

#[test]
fn compression_matches_sha256() {
    let program = check_source(include_str!("../../../examples/bootstrap/sha256.bina")).unwrap();
    let initial: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    for len in [0usize, 3, 55, 56, 64, 129, 4096] {
        let data: Vec<u8> = (0..len).map(|i| (i * 137) as u8).collect();
        let mut padded = data.clone();
        padded.push(128);
        while padded.len() % 64 != 56 {
            padded.push(0);
        }
        padded.extend_from_slice(&((len as u64) * 8).to_be_bytes());
        let mut state: Vec<u8> = initial.iter().flat_map(|x| x.to_be_bytes()).collect();
        for block in padded.chunks_exact(64) {
            let bytes = |data: &[u8]| Val::Bytes(Bytes::new(data).unwrap());
            let call = |name: &str, args: &[Val]| match program.call_export(name, args).unwrap() {
                Val::Bytes(b) => b.as_slice().to_vec(),
                _ => panic!("expected bytes"),
            };
            let mut schedule = block.to_vec();
            for _ in 0..6 {
                schedule = call("schedule_chunk", &[bytes(&schedule)]);
            }
            let mut work = state.clone();
            for start in (0..64).step_by(8) {
                work = call(
                    "rounds_chunk",
                    &[bytes(&work), bytes(&schedule), Val::Int(start)],
                );
            }
            state = call("finish", &[bytes(&state), bytes(&work)]);
        }
        assert_eq!(state.as_slice(), &Sha256::digest(&data)[..], "length {len}");
    }
}

#[test]
fn rejects_invalid_chunk_boundaries() {
    let program = check_source(include_str!("../../../examples/bootstrap/sha256.bina")).unwrap();
    let bytes = |len| Val::Bytes(Bytes::new(&vec![0; len]).unwrap());
    let empty = bytes(0);
    for len in [0, 63, 65, 256] {
        assert_eq!(
            program
                .call_export("schedule_chunk", &[bytes(len)])
                .unwrap(),
            empty
        );
    }
    for start in [-1, 1, 63, 64] {
        assert_eq!(
            program
                .call_export("rounds_chunk", &[bytes(32), bytes(256), Val::Int(start)])
                .unwrap(),
            empty
        );
    }
    assert_eq!(
        program
            .call_export("finish", &[bytes(31), bytes(32)])
            .unwrap(),
        empty
    );
}

#[test]
fn setup_matches_padding_at_every_block_boundary() {
    let program = check_source(include_str!("../../../examples/bootstrap/sha256.bina")).unwrap();
    let initial = [
        0x6a09e667u32,
        0xbb67ae85,
        0x3c6ef372,
        0xa54ff53a,
        0x510e527f,
        0x9b05688c,
        0x1f83d9ab,
        0x5be0cd19,
    ];
    for len in (0..128).chain([4096, 65535, 65536]) {
        let Val::Bytes(setup) = program.call_export("setup", &[Val::Int(len)]).unwrap() else {
            panic!("expected bytes")
        };
        let mut expected: Vec<u8> = initial.iter().flat_map(|x| x.to_be_bytes()).collect();
        let mut padding = vec![128];
        while (len as usize + padding.len()) % 64 != 56 {
            padding.push(0);
        }
        padding.extend_from_slice(&((len as u64) * 8).to_be_bytes());
        expected.extend(padding);
        assert_eq!(setup.as_slice(), expected, "length {len}");
    }
    for len in [-1, 65537] {
        assert_eq!(
            program.call_export("setup", &[Val::Int(len)]).unwrap(),
            Val::Bytes(Bytes::new(&[]).unwrap())
        );
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
#[test]
fn sha256_self_hosted_native_execution() {
    use std::{
        fs,
        io::{Read, Write},
        path::Path,
        process::{Command, Stdio},
    };
    let root = std::env::temp_dir().join(format!("bina-sha256-native-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let seed = root.join("compiler");
    let emitter = root.join("emitter");
    let package = root.join("sha256.bpk");
    let empty_path = root.join("empty");
    fs::create_dir(&empty_path).unwrap();
    let invoke = |args: &[&Path]| {
        let result = Command::new(env!("CARGO_BIN_EXE_bina"))
            .args(args)
            .env("PATH", &empty_path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    invoke(&[Path::new("bootstrap-seed"), &sources, &seed]);
    invoke(&[Path::new("bootstrap-emitter"), &sources, &seed, &emitter]);
    invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &root,
        &sources.join("sha256.bina"),
        &package,
    ]);
    let image = root.join("sha256.image");
    invoke(&[
        Path::new("bootstrap-native-sha256-image"),
        &emitter,
        &root,
        &package,
        &image,
    ]);
    assert_eq!(
        binary_grammar_exp::native_image::decode(&fs::read(&image).unwrap())
            .unwrap()
            .len(),
        4
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
        .arg("--trusted-image")
        .arg(&image)
        .env("PATH", &empty_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    let mut call = |id: u64, args: &[Val]| {
        input.write_all(&id.to_le_bytes()).unwrap();
        for arg in args {
            match arg {
                Val::Int(n) => input.write_all(&n.to_le_bytes()).unwrap(),
                Val::Bytes(b) => {
                    input
                        .write_all(&(b.as_slice().len() as u64).to_le_bytes())
                        .unwrap();
                    input.write_all(b.as_slice()).unwrap();
                }
                _ => panic!("unexpected argument"),
            }
        }
        input.flush().unwrap();
        let mut word = [0; 8];
        output.read_exact(&mut word).unwrap();
        assert_eq!(u64::from_le_bytes(word), 0, "native entry {id}");
        output.read_exact(&mut word).unwrap();
        let len = u64::from_le_bytes(word) as usize;
        assert!(len <= 256);
        let mut result = vec![0; len];
        output.read_exact(&mut result).unwrap();
        result
    };
    let bytes = |data: &[u8]| Val::Bytes(Bytes::new(data).unwrap());
    for len in [0usize, 3, 56, 129, 4096] {
        let data: Vec<u8> = (0..len).map(|i| (i * 137) as u8).collect();
        let setup = call(3, &[Val::Int(len as i64)]);
        assert!(setup.len() >= 41);
        let mut state = setup[..32].to_vec();
        let mut padded = data.clone();
        padded.extend_from_slice(&setup[32..]);
        assert_eq!(padded.len() % 64, 0);
        for block in padded.chunks_exact(64) {
            let mut schedule = block.to_vec();
            for _ in 0..6 {
                schedule = call(0, &[bytes(&schedule)]);
            }
            let mut work = state.clone();
            for start in (0..64).step_by(8) {
                work = call(1, &[bytes(&work), bytes(&schedule), Val::Int(start)]);
            }
            state = call(2, &[bytes(&state), bytes(&work)]);
        }
        assert_eq!(state.as_slice(), &Sha256::digest(&data)[..], "length {len}");
    }
    drop(call);
    drop(input);
    assert!(child.wait().unwrap().success());
    let app_source = root.join("app.bina");
    let app_package = root.join("app.bpk");
    let app_image = root.join("app.image");
    let executable = root.join("app.native");
    fs::write(
        &app_source,
        "pub fn answer()->Int { 42 } fn main()->Int { 0 }",
    )
    .unwrap();
    invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &root,
        &app_source,
        &app_package,
    ]);
    invoke(&[
        Path::new("bootstrap-native-app-image"),
        &emitter,
        &root,
        &app_package,
        Path::new("answer"),
        &app_image,
    ]);
    invoke(&[
        Path::new("bootstrap-native-app-executable"),
        Path::new("--trust-native"),
        &app_image,
        &executable,
        Path::new("--sha256-image"),
        &image,
    ]);
    assert_eq!(
        fs::read(&executable).unwrap(),
        binary_grammar_exp::macho_exit::from_image(&fs::read(&app_image).unwrap()).unwrap()
    );
    let bad_image = root.join("bad-hash.image");
    fs::write(&bad_image, fs::read(&app_image).unwrap()).unwrap();
    let rejected = root.join("rejected.native");
    let result = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            Path::new("bootstrap-native-app-executable"),
            Path::new("--trust-native"),
            &app_image,
            &rejected,
            Path::new("--sha256-image"),
            &bad_image,
        ])
        .env("PATH", &empty_path)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!rejected.exists());
    let result = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            Path::new("bootstrap-native-app-executable"),
            Path::new("--trust-native"),
            &app_image,
            &executable,
            Path::new("--sha256-image"),
            &image,
        ])
        .env("PATH", &empty_path)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_eq!(
        fs::read(&executable).unwrap(),
        binary_grammar_exp::macho_exit::from_image(&fs::read(&app_image).unwrap()).unwrap()
    );
    let header = root.join("header.image");
    let signature = root.join("signature.image");
    for (kind, source, dest) in [
        ("header", "macho_header.bina", &header),
        ("signature", "macho_signature.bina", &signature),
    ] {
        let package = root.join(format!("{kind}.bpk"));
        invoke(&[
            Path::new("bootstrap-native-compile"),
            &seed,
            &emitter,
            &root,
            &sources.join(source),
            &package,
        ]);
        invoke(&[
            Path::new("bootstrap-native-macho-policy-image"),
            &emitter,
            &root,
            &package,
            Path::new(kind),
            dest,
        ]);
    }
    let full_native = root.join("full.native");
    invoke(&[
        Path::new("bootstrap-native-app-executable-full-native"),
        Path::new("--trust-native"),
        &app_image,
        &full_native,
        &image,
        &header,
        &signature,
    ]);
    assert_eq!(
        fs::read(&full_native).unwrap(),
        fs::read(&executable).unwrap()
    );
    let rejected_policy = root.join("rejected-policy.native");
    let result = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            Path::new("bootstrap-native-app-executable-full-native"),
            Path::new("--trust-native"),
            &app_image,
            &rejected_policy,
            &image,
            &signature,
            &header,
        ])
        .env("PATH", &empty_path)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!rejected_policy.exists());
    let output_source = root.join("output.bina");
    let output_package = root.join("output.bpk");
    let output_image = root.join("output.image");
    let output_native = root.join("output.native");
    fs::write(
        &output_source,
        "pub fn output()->Bytes { bytes(0x0042ff0a) } fn main()->Int {0}",
    )
    .unwrap();
    invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &root,
        &output_source,
        &output_package,
    ]);
    invoke(&[
        Path::new("bootstrap-native-app-image"),
        &emitter,
        &root,
        &output_package,
        Path::new("output"),
        &output_image,
    ]);
    invoke(&[
        Path::new("bootstrap-native-app-executable-full-native"),
        Path::new("--trust-native"),
        &output_image,
        &output_native,
        &image,
        &header,
        &signature,
    ]);
    let reference_output = root.join("output-reference");
    invoke(&[
        Path::new("bootstrap-native-app-executable"),
        Path::new("--trust-native"),
        &output_image,
        &reference_output,
    ]);
    assert_eq!(
        fs::read(&output_native).unwrap(),
        fs::read(&reference_output).unwrap()
    );
    fs::remove_file(&output_image).unwrap();
    fs::remove_file(&output_package).unwrap();
    fs::remove_file(&output_source).unwrap();
    let filter_source = root.join("filter.bina");
    let filter_package = root.join("filter.bpk");
    let filter_image = root.join("filter.image");
    let filter_native = root.join("filter.native");
    fs::write(
        &filter_source,
        "pub fn filter(input:Bytes)->Bytes { input } fn main()->Int {0}",
    )
    .unwrap();
    invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &root,
        &filter_source,
        &filter_package,
    ]);
    invoke(&[
        Path::new("bootstrap-native-app-image"),
        &emitter,
        &root,
        &filter_package,
        Path::new("filter"),
        &filter_image,
    ]);
    invoke(&[
        Path::new("bootstrap-native-app-executable-full-native"),
        Path::new("--trust-native"),
        &filter_image,
        &filter_native,
        &image,
        &header,
        &signature,
    ]);
    let filter_reference = root.join("filter-reference");
    invoke(&[
        Path::new("bootstrap-native-app-executable"),
        Path::new("--trust-native"),
        &filter_image,
        &filter_reference,
    ]);
    assert_eq!(
        fs::read(&filter_native).unwrap(),
        fs::read(&filter_reference).unwrap()
    );
    fs::remove_file(&filter_reference).unwrap();
    fs::remove_file(&filter_image).unwrap();
    fs::remove_file(&filter_package).unwrap();
    fs::remove_file(&filter_source).unwrap();
    fs::remove_file(&header).unwrap();
    fs::remove_file(&signature).unwrap();
    let isolated = root.join("isolated");
    fs::create_dir(&isolated).unwrap();
    let relocated = isolated.join("app");
    fs::rename(&full_native, &relocated).unwrap();
    let relocated_filter = isolated.join("filter");
    fs::rename(&filter_native, &relocated_filter).unwrap();
    let relocated_output = isolated.join("output");
    fs::rename(&output_native, &relocated_output).unwrap();
    fs::remove_file(&app_image).unwrap();
    fs::remove_file(&image).unwrap();
    let output = Command::new(&relocated_output)
        .env_clear()
        .env("PATH", &empty_path)
        .current_dir(&isolated)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, [0, 0x42, 0xff, 0x0a]);
    for len in [0usize, 1, 4097, 65536, 65537] {
        let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        let mut child = Command::new(&relocated_filter)
            .env_clear()
            .env("PATH", &empty_path)
            .current_dir(&isolated)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let sent = data.clone();
        let writer = std::thread::spawn(move || std::io::Write::write_all(&mut input, &sent));
        let result = child.wait_with_output().unwrap();
        writer.join().unwrap().unwrap();
        if len <= 65536 {
            assert_eq!(
                result.status.code(),
                Some(0),
                "input length {len}: {result:?}"
            );
            assert_eq!(result.stdout, data, "input length {len}");
        } else {
            assert_eq!(result.status.code(), Some(125));
            assert!(result.stdout.is_empty());
        }
    }

    assert_eq!(
        Command::new(&relocated)
            .env_clear()
            .env("PATH", &empty_path)
            .current_dir(&isolated)
            .status()
            .unwrap()
            .code(),
        Some(42)
    );
}
