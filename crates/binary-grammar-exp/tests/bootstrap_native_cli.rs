#![cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]

use binary_grammar_exp::{compiler, packages::PackageLock};
use std::{fs, path::Path, process::Command};

#[test]
fn persisted_native_compiler_cli() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "bina-native-cli-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let seed = dir.join("compiler");
    let emitter = dir.join("emitter");
    let sample = dir.join("sample.bina");
    let output = dir.join("sample.bpk");
    let cli = env!("CARGO_BIN_EXE_bina");
    let no_tools = dir.join("empty-path");
    fs::create_dir(&no_tools).unwrap();
    let invoke = |args: &[&Path]| {
        Command::new(cli)
            .args(args)
            .env("PATH", &no_tools)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    let seed_result = invoke(&[Path::new("bootstrap-seed"), &src, &seed]);
    assert!(
        seed_result.status.success(),
        "{}",
        String::from_utf8_lossy(&seed_result.stderr)
    );
    let result = invoke(&[Path::new("bootstrap-emitter"), &src, &seed, &emitter]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        PackageLock::read(&emitter.join("bina.lock"))?
            .packages
            .len(),
        5
    );
    let code = "pub fn answer(x:Int)->Int{x+2} pub fn app()->Int{answer(40)} fn main()->Int{let x:Int=40;answer(x)}";
    fs::write(&sample, code).unwrap();
    let result = invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &dir,
        &sample,
        &output,
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(&output).unwrap();
    assert_eq!(
        bytes,
        compiler::compile_package(&compiler::check_source(code)?)?
    );
    assert_eq!(
        compiler::load_compiled_package(&bytes)?.run()?,
        compiler::Val::Int(42)
    );
    let result = invoke(&[
        Path::new("bootstrap-native-compile"),
        &seed,
        &emitter,
        &dir,
        &sample,
        &output,
    ]);
    assert!(!result.status.success());
    assert_eq!(fs::read(&output).unwrap(), bytes);

    // A checked application can be emitted and executed without rustc or clang.
    let app_image = dir.join("app.image");
    let build_app = |export: &str| {
        invoke(&[
            Path::new("bootstrap-native-app-image"),
            &emitter,
            &dir,
            &output,
            Path::new(export),
            &app_image,
        ])
    };
    assert!(!build_app("missing").status.success());
    assert!(!app_image.exists());
    let result = build_app("answer");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let image_bytes = fs::read(&app_image).unwrap();
    assert!(!build_app("answer").status.success());
    assert_eq!(fs::read(&app_image).unwrap(), image_bytes);
    let mut child = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
        .arg("--trusted-image")
        .arg(&app_image)
        .env("PATH", &no_tools)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let mut input = child.stdin.take().unwrap();
        input.write_all(&0u64.to_le_bytes()).unwrap();
        input.write_all(&40u64.to_le_bytes()).unwrap();
    }
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(
        result.stdout,
        [0u64.to_le_bytes(), 42u64.to_le_bytes()].concat()
    );

    #[cfg(target_os = "macos")]
    {
        let scalar_image = dir.join("scalar.image");
        let result = invoke(&[
            Path::new("bootstrap-native-app-image"),
            &emitter,
            &dir,
            &output,
            Path::new("app"),
            &scalar_image,
        ]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let exe = dir.join("standalone");
        let bad = invoke(&[
            Path::new("bootstrap-native-app-executable"),
            Path::new("--trust-native"),
            &app_image,
            &exe,
        ]);
        assert!(!bad.status.success());
        assert!(!exe.exists());
        let bad = invoke(&[
            Path::new("bootstrap-native-app-executable"),
            Path::new("--no-trust"),
            &scalar_image,
            &exe,
        ]);
        assert!(!bad.status.success());
        assert!(!exe.exists());
        let args = [
            Path::new("bootstrap-native-app-executable"),
            Path::new("--trust-native"),
            &scalar_image,
            &exe,
        ];
        let result = invoke(&args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let standalone = fs::read(&exe).unwrap();
        // The header policy itself must compile with the self-hosted compiler
        // and produce the same bytes on the ARM64 CPU, not just in the interpreter.
        let header_package = dir.join("header.bpk");
        let header_image = dir.join("header.image");
        let header_source = src.join("macho_header.bina");
        let result = invoke(&[
            Path::new("bootstrap-native-compile"),
            &seed,
            &emitter,
            &dir,
            &header_source,
            &header_package,
        ]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let result = invoke(&[
            Path::new("bootstrap-native-app-image"),
            &emitter,
            &dir,
            &header_package,
            Path::new("macho_header"),
            &header_image,
        ]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let scalar =
            binary_grammar_exp::native_image::decode(&fs::read(&scalar_image).unwrap()).unwrap();
        let code_len = 48 + scalar[0].code.len();
        let text_size = (1024 + code_len + 16383) & !16383;
        let sig_size = standalone.len() - text_size;
        let mut header = Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
            .arg("--trusted-image")
            .arg(&header_image)
            .env("PATH", &no_tools)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            let mut input = header.stdin.take().unwrap();
            for v in [0, code_len as u64, text_size as u64, sig_size as u64] {
                input.write_all(&v.to_le_bytes()).unwrap();
            }
        }
        let result = header.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            result.stdout,
            [
                0u64.to_le_bytes().as_slice(),
                424u64.to_le_bytes().as_slice(),
                &standalone[..424]
            ]
            .concat()
        );
        assert!(!invoke(&args).status.success());
        assert_eq!(fs::read(&exe).unwrap(), standalone);
        // Copy just the executable into an empty directory and remove its image.
        let alone = dir.join("alone");
        fs::create_dir(&alone).unwrap();
        let copy = alone.join("app");
        fs::rename(&exe, &copy).unwrap();
        fs::remove_file(&scalar_image).unwrap();
        let status = Command::new(&copy)
            .current_dir(&alone)
            .env_clear()
            .env("PATH", &no_tools)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(42));
    }

    // Each rebuild is a new process, reads only the immediately preceding
    // checked packages, and generates both compiler and emitter from source.
    let compiler_count = binary_grammar_exp::bootstrap::compiler_sources(&src)?.len();
    let mut previous_compiler = seed;
    let mut previous_emitter = emitter;
    for generation in 1..=2 {
        let next = dir.join(format!("native-{generation}"));
        let result = invoke(&[
            Path::new("bootstrap-native-rebuild"),
            &src,
            &previous_compiler,
            &previous_emitter,
            &dir,
            &next,
        ]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let next_compiler = next.join("compiler");
        let next_emitter = next.join("emitter");
        for (previous, current, count) in [
            (&previous_compiler, &next_compiler, compiler_count),
            (&previous_emitter, &next_emitter, 5),
        ] {
            let old = PackageLock::read(&previous.join("bina.lock"))?;
            let new = PackageLock::read(&current.join("bina.lock"))?;
            assert_eq!(old.encode()?, new.encode()?);
            assert_eq!(new.packages.len(), count);
            for package in new.packages.values() {
                let file = format!("{}.bpk", package.sha256);
                assert_eq!(
                    fs::read(previous.join("cache").join(&file)).unwrap(),
                    fs::read(current.join("cache").join(&file)).unwrap(),
                );
            }
        }
        fs::remove_dir_all(previous_compiler).unwrap();
        fs::remove_dir_all(previous_emitter).unwrap();
        previous_compiler = next_compiler;
        previous_emitter = next_emitter;
    }
    let fresh_output = dir.join("final.bpk");
    let result = invoke(&[
        Path::new("bootstrap-native-compile"),
        &previous_compiler,
        &previous_emitter,
        &dir,
        &sample,
        &fresh_output,
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read(&fresh_output).unwrap(), bytes);

    // Persist actual machine-code executable, not just checked BPKs.
    let bundle = dir.join("prepared");
    let result = invoke(&[
        Path::new("bootstrap-native-prepare"),
        &previous_compiler,
        &previous_emitter,
        &dir,
        &bundle,
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::remove_dir_all(&previous_emitter).unwrap();
    let prepared_output = dir.join("prepared.bpk");
    let prepared = |trust: &str| {
        Command::new(cli)
            .arg("bootstrap-native-compile-prepared")
            .arg(trust)
            .arg(&previous_compiler)
            .arg(&bundle)
            .arg(&dir)
            .arg(&sample)
            .arg(&prepared_output)
            .current_dir(&dir)
            .env("PATH", &no_tools)
            .output()
            .unwrap()
    };
    assert!(!prepared("--no-trust").status.success());
    assert!(!prepared_output.exists());
    let result = prepared("--trust-native");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read(&prepared_output).unwrap(), bytes);
    fs::remove_file(&prepared_output).unwrap();

    let image = bundle.join("runner.image");
    let good_image = fs::read(&image).unwrap();
    #[cfg(target_os = "macos")]
    {
        let standalone = dir.join("standalone.bpk");
        let compile_stages = |trust: &str| {
            invoke(&[
                Path::new("bootstrap-native-compile-stages"),
                Path::new(trust),
                &image,
                &dir,
                &sample,
                &standalone,
            ])
        };
        assert!(!compile_stages("--no-trust").status.success());
        assert!(!standalone.exists());
        let result = compile_stages("--trust-native");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(fs::read(&standalone).unwrap(), bytes);
        assert!(!compile_stages("--trust-native").status.success());
        fs::remove_file(&standalone).unwrap();
        // Run an actual compiler stage directly, without the compiler driver.
        use binary_grammar_exp::native_image;
        use std::io::Write;
        use std::process::Stdio;
        let mut stages = native_image::decode(&good_image)?;
        let scan_image = dir.join("scan.image");
        fs::write(&scan_image, native_image::encode(&[stages.remove(0)])?).unwrap();
        let scan = dir.join("scan.native");
        let result = invoke(&[
            Path::new("bootstrap-native-app-executable"),
            Path::new("--trust-native"),
            &scan_image,
            &scan,
        ]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        fs::remove_file(&scan_image).unwrap();
        for frame in [
            vec![],
            65537u64.to_le_bytes().to_vec(),
            vec![0; 17],
            vec![0; 15],
        ] {
            let mut child = Command::new(&scan)
                .env_clear()
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut input = child.stdin.take().unwrap();
            input.write_all(&frame).unwrap();
            drop(input);
            let result = child.wait_with_output().unwrap();
            assert_eq!(result.status.code(), Some(125));
            assert!(result.stdout.is_empty());
        }
        let wrong = dir.join("wrong-stages.image");
        fs::write(&wrong, native_image::encode(&stages)?).unwrap();
        let result = invoke(&[
            Path::new("bootstrap-native-compile-stages"),
            Path::new("--trust-native"),
            &wrong,
            &dir,
            &sample,
            &standalone,
        ]);
        assert!(!result.status.success());
        assert!(!standalone.exists());
    }
    let mut damaged_image = good_image.clone();
    damaged_image[0] ^= 1;
    fs::write(&image, damaged_image).unwrap();
    let result = prepared("--trust-native");
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("manifest mismatch"));
    assert!(!prepared_output.exists());
    fs::write(&image, good_image).unwrap();
    // Corruption must not execute the bundle or publish an output.
    let runner = bundle.join("runner.native");
    let mut damaged = fs::read(&runner).unwrap();
    damaged[0] ^= 1;
    fs::write(&runner, damaged).unwrap();
    let result = prepared("--trust-native");
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("manifest mismatch"));
    assert!(!prepared_output.exists());
    Ok(())
}
