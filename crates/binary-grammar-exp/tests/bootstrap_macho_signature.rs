use binary_grammar_exp::{
    compiler::{self, Bytes, Val},
    macho_exit,
    native_image::{self, Entry},
};
use sha2::{Digest, Sha256};

const POLICY: &str = include_str!("../../../examples/bootstrap/macho_signature.bina");

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
#[test]
fn signature_policy_self_hosted_native_execution() {
    use std::{
        fs,
        io::Write,
        path::Path,
        process::{Command, Stdio},
    };
    let root = std::env::temp_dir().join(format!("bina-macho-signature-{}", std::process::id()));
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
    let package = root.join("signature.bpk");
    let image = root.join("signature.image");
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
            "{}",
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
        &sources.join("macho_signature.bina"),
        &package,
    ]);
    invoke(&[
        Path::new("bootstrap-native-app-image"),
        &emitter,
        &root,
        &package,
        Path::new("signature_finish"),
        &image,
    ]);
    let policy = compiler::check_source(POLICY).unwrap();
    for n in [16384u64, 540672] {
        let hashes: Vec<u8> = (0..n / 4096 * 32).map(|i| (i % 251) as u8).collect();
        let Val::Bytes(expected) = policy
            .call_export(
                "signature_finish",
                &[Val::Int(n as i64), Val::Bytes(Bytes::new(&hashes).unwrap())],
            )
            .unwrap()
        else {
            panic!("expected bytes")
        };
        let mut child = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
            .arg("--trusted-image")
            .arg(&image)
            .env("PATH", &empty_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let mut input = child.stdin.take().unwrap();
            for v in [0, n, hashes.len() as u64] {
                input.write_all(&v.to_le_bytes()).unwrap();
            }
            input.write_all(&hashes).unwrap();
        }
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            result.stdout,
            [
                0u64.to_le_bytes().as_slice(),
                (expected.as_slice().len() as u64).to_le_bytes().as_slice(),
                expected.as_slice()
            ]
            .concat()
        );
    }
}

#[test]
fn bina_signature_matches_reference_at_page_boundaries() {
    let program = compiler::check_source(POLICY).unwrap();
    for n in [4, 16, 15312, 15316, 65536, 524288] {
        let image = native_image::encode(&[Entry {
            arity: 0,
            result: 0,
            types: [0; 8],
            code: vec![0; n],
        }])
        .unwrap();
        let exe = macho_exit::from_image(&image).unwrap();
        let text_size = (1024 + 48 + n + 16383) & !16383;
        let hashes: Vec<u8> = exe[..text_size]
            .chunks(4096)
            .flat_map(|p| Sha256::digest(p))
            .collect();
        let actual = program
            .call_export(
                "signature_finish",
                &[
                    Val::Int(text_size as i64),
                    Val::Bytes(Bytes::new(&hashes).unwrap()),
                ],
            )
            .unwrap();
        let Val::Bytes(bytes) = actual else {
            panic!("expected bytes")
        };
        assert_eq!(bytes.as_slice(), &exe[text_size..], "code size {n}");
        assert_eq!(
            program
                .call_export("signature_size", &[Val::Int(text_size as i64)])
                .unwrap(),
            Val::Int(bytes.as_slice().len() as i64)
        );
    }
    for n in [-1, 0, 16383, 16385, 540673] {
        let result = program
            .call_export("signature_size", &[Val::Int(n)])
            .unwrap();
        assert_eq!(result, Val::Int(0));
    }
    let Val::Bytes(result) = program
        .call_export(
            "signature_finish",
            &[Val::Int(16384), Val::Bytes(Bytes::new(&[0; 127]).unwrap())],
        )
        .unwrap()
    else {
        panic!("expected bytes")
    };
    assert!(result.as_slice().is_empty());
}
