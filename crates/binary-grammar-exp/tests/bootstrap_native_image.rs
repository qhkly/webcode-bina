use binary_grammar_exp::{
    compiler::{check_source, Bytes, Val},
    native_image::{self, Entry},
};

const SOURCE: &str = include_str!("../../../examples/bootstrap/native_image_format.bina");

fn cases() -> Vec<(&'static str, Vec<u8>, i64)> {
    let valid = Entry {
        arity: 2,
        types: [2, 1, 0, 0, 0, 0, 0, 0],
        result: 2,
        code: vec![0; 4],
    };
    let image = native_image::encode(&[valid]).unwrap();
    let mut cases = Vec::new();
    for len in 0..12 {
        cases.push(("image_count", image[..len].to_vec(), -1));
    }
    for count in [0u32, 1, 4096, 4097, u32::MAX] {
        let mut h = image[..12].to_vec();
        h[8..].copy_from_slice(&count.to_le_bytes());
        cases.push((
            "image_count",
            h,
            if (1..=4096).contains(&count) {
                count as i64
            } else {
                -1
            },
        ));
    }
    let mut bad = image[..12].to_vec();
    bad[0] ^= 1;
    cases.push(("image_count", bad, -1));
    for len in 0..14 {
        cases.push(("entry_size", image[12..12 + len].to_vec(), -1));
    }
    for size in [0u32, 1, 4, 8, 252, 256, 524288, 524289, u32::MAX] {
        let mut h = image[12..26].to_vec();
        h[10..].copy_from_slice(&size.to_le_bytes());
        let expected = if size > 0 && size <= 524288 && size % 4 == 0 {
            size as i64
        } else {
            -1
        };
        cases.push(("entry_size", h, expected));
    }
    for (offset, value) in [(0, 9), (1, 4), (3, 1), (9, 4)] {
        let mut h = image[12..26].to_vec();
        h[offset] = value;
        cases.push(("entry_size", h, -1));
    }
    let mut h = image[12..26].to_vec();
    h[1] = 3;
    h[9] = 3;
    cases.push(("entry_size", h, 4));
    cases
}

#[test]
fn native_image_metadata_matches_format() {
    let program = check_source(SOURCE).unwrap();
    for (name, data, expected) in cases() {
        assert_eq!(
            program
                .call_export(name, &[Val::Bytes(Bytes::new(&data).unwrap())])
                .unwrap(),
            Val::Int(expected),
            "{name}: {data:?}"
        );
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
#[test]
fn native_image_metadata_self_hosted() {
    use std::{
        fs,
        io::{Read, Write},
        path::Path,
        process::{Command, Stdio},
    };
    let root = std::env::temp_dir().join(format!("bina-image-format-{}", std::process::id()));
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
    let package = root.join("format.bpk");
    invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &root,
        &sources.join("native_image_format.bina"),
        &package,
    ]);
    let metadata = root.join("metadata.image");
    invoke(&[
        Path::new("bootstrap-native-metadata-image"),
        &emitter,
        &root,
        &package,
        &metadata,
    ]);
    for name in ["image_count", "entry_size"] {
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
            .arg("--metadata-image")
            .arg(&metadata)
            .env("PATH", &empty)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        for (_, data, expected) in cases().into_iter().filter(|(n, _, _)| *n == name) {
            input.write_all(&0u64.to_le_bytes()).unwrap();
            input.write_all(&(data.len() as u64).to_le_bytes()).unwrap();
            input.write_all(&data).unwrap();
            input.flush().unwrap();
            let mut word = [0; 8];
            output.read_exact(&mut word).unwrap();
            assert_eq!(u64::from_le_bytes(word), 0);
            output.read_exact(&mut word).unwrap();
            assert_eq!(i64::from_le_bytes(word), expected, "{name}: {data:?}");
        }
        drop(input);
        assert!(child.wait().unwrap().success());
    }
    let target = root.join("image_count");
    let bytes = fs::read(&target).unwrap();
    let mut bad = bytes.clone();
    bad[0] ^= 1;
    let malformed = root.join("malformed.image");
    fs::write(&malformed, bad).unwrap();
    let swapped = root.join("swapped.image");
    let mut entries = native_image::decode(&fs::read(&metadata).unwrap()).unwrap();
    entries.reverse();
    fs::write(&swapped, native_image::encode(&entries).unwrap()).unwrap();
    let truncated = root.join("truncated.image");
    fs::write(&truncated, &bytes[..bytes.len() - 1]).unwrap();
    let r = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
        .arg("--trusted-image")
        .arg(&metadata)
        .arg("--metadata-image")
        .arg(&metadata)
        .env("PATH", &empty)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    for (input, policy) in [
        (&malformed, &metadata),
        (&target, &target),
        (&target, &swapped),
        (&truncated, &metadata),
    ] {
        let r = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
            .arg("--trusted-image")
            .arg(input)
            .arg("--metadata-image")
            .arg(policy)
            .env("PATH", &empty)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!r.status.success());
        assert!(r.stdout.is_empty());
    }
}
