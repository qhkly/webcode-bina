use binary_grammar_exp::compiler::{check_source, Bytes, Val};

const SOURCE: &str = include_str!("../../../examples/bootstrap/native_call_protocol.bina");

fn cases() -> Vec<(&'static str, i64, Vec<u8>, Val)> {
    let mut cases = Vec::new();
    for count in [-1, 0, 1, 17, 4096, 4097] {
        for index in [0u64, 1, 16, 17, 4095, 4096, 65536, u64::MAX] {
            let expected = if count > 0 && count <= 4096 && index < count as u64 {
                index as i64
            } else {
                -1
            };
            cases.push((
                "entry_index",
                count,
                index.to_le_bytes().to_vec(),
                Val::Int(expected),
            ));
        }
    }
    for tag in [-1, 0, 1, 2, 3, 4] {
        for word in [0u64, 1, 2, 255, 256, 65535, 65536, 65537, 1 << 63, u64::MAX] {
            cases.push((
                "value_valid",
                tag,
                word.to_le_bytes().to_vec(),
                Val::Bool(match tag {
                    0 => true,
                    1 => word <= 1,
                    2 => word <= 65536,
                    3 => word != 0,
                    _ => false,
                }),
            ));
        }
    }
    for len in 0..=9 {
        if len != 8 {
            cases.push(("entry_index", 1, vec![0; len], Val::Int(-1)));
            cases.push(("value_valid", 0, vec![0; len], Val::Bool(false)));
        }
    }
    cases
}

#[test]
fn native_call_protocol_matches_wire_bounds() {
    let p = check_source(SOURCE).unwrap();
    for (name, tag, data, expected) in cases() {
        assert_eq!(
            p.call_export(
                name,
                &[Val::Int(tag), Val::Bytes(Bytes::new(&data).unwrap())]
            )
            .unwrap(),
            expected,
            "{name}: {tag}, {data:?}"
        );
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
#[test]
fn native_call_protocol_self_hosted() {
    use std::{
        fs,
        io::{Read, Write},
        path::Path,
        process::{Command, Stdio},
    };
    let root = std::env::temp_dir().join(format!("bina-native-protocol-{}", std::process::id()));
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
    let empty = root.join("empty");
    fs::create_dir(&empty).unwrap();
    let invoke = |args: &[&Path]| {
        let r = Command::new(env!("CARGO_BIN_EXE_bina"))
            .args(args)
            .env("PATH", &empty)
            .output()
            .unwrap();
        assert!(
            r.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
    };
    invoke(&[Path::new("bootstrap-seed"), &sources, &seed]);
    invoke(&[Path::new("bootstrap-emitter"), &sources, &seed, &emitter]);
    let package = root.join("protocol.bpk");
    invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &root,
        &sources.join("native_call_protocol.bina"),
        &package,
    ]);
    let protocol = root.join("protocol.image");
    invoke(&[
        Path::new("bootstrap-native-protocol-image"),
        &emitter,
        &root,
        &package,
        &protocol,
    ]);
    let metadata_package = root.join("metadata.bpk");
    let metadata = root.join("metadata.image");
    invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &root,
        &sources.join("native_image_format.bina"),
        &metadata_package,
    ]);
    invoke(&[
        Path::new("bootstrap-native-metadata-image"),
        &emitter,
        &root,
        &metadata_package,
        &metadata,
    ]);
    for name in ["entry_index", "value_valid"] {
        let image = root.join(name);
        invoke(&[
            Path::new("bootstrap-native-app-image"),
            &emitter,
            &root,
            &package,
            Path::new(name),
            &image,
        ]);
        let mut child = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
            .arg("--trusted-image")
            .arg(&image)
            .arg("--protocol-image")
            .arg(&protocol)
            .arg("--metadata-image")
            .arg(&metadata)
            .env("PATH", &empty)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        for (_, tag, data, expected) in cases().into_iter().filter(|(n, _, _, _)| *n == name) {
            input.write_all(&0u64.to_le_bytes()).unwrap();
            input.write_all(&tag.to_le_bytes()).unwrap();
            input.write_all(&(data.len() as u64).to_le_bytes()).unwrap();
            input.write_all(&data).unwrap();
            input.flush().unwrap();
            let mut word = [0; 8];
            output.read_exact(&mut word).unwrap();
            assert_eq!(u64::from_le_bytes(word), 0);
            output.read_exact(&mut word).unwrap();
            let expected = match expected {
                Val::Int(n) => n,
                Val::Bool(b) => i64::from(b),
                _ => unreachable!(),
            };
            assert_eq!(
                i64::from_le_bytes(word),
                expected,
                "{name}: {tag}, {data:?}"
            );
        }
        drop(input);
        assert!(child.wait().unwrap().success());
    }
    // The runner itself must reject malformed wire inputs before invoking the target.
    let target = root.join("entry_index");
    for words in [vec![1u64], vec![0, 1, 65537], vec![0, 1, u64::MAX]] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
            .arg("--trusted-image")
            .arg(&target)
            .arg("--protocol-image")
            .arg(&protocol)
            .arg("--metadata-image")
            .arg(&metadata)
            .env("PATH", &empty)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        for word in words {
            input.write_all(&word.to_le_bytes()).unwrap();
        }
        drop(input);
        let result = child.wait_with_output().unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
    }
    let result = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
        .arg("--trusted-image")
        .arg(&target)
        .arg("--protocol-image")
        .arg(&metadata)
        .env("PATH", &empty)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!result.status.success());
}
