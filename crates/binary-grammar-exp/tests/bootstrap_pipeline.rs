#![cfg(all(target_arch = "aarch64", target_os = "macos"))]
use sha2::Digest;
use binary_grammar_exp::{bootstrap, compiler};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

// The Rust test supplies the seed pair, but it never acts as phase worker.
fn verify_rust_free_rebuild(
    root: &Path, sources: &Path, compiler: &Path, emitter: &Path,
) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let gate = root.join("deny-rust-worker");
    fs::write(&gate, br#"#!/bin/sh
printf '%s\n' "$7" > "$6/requested-rust-phase"
exit 125
"#).unwrap();
    fs::set_permissions(&gate, fs::Permissions::from_mode(0o700)).unwrap();
    let tools = ["compiler.native", "emitter.native"];
    let expected = [fs::read(compiler).unwrap(), fs::read(emitter).unwrap()];
    let mut previous = [compiler.to_path_buf(), emitter.to_path_buf()];
    for generation in 1..=3 {
        let stage = root.join(format!("rust-free-stage-{generation}"));
        let output = root.join(format!("rust-free-generation-{generation}"));
        fs::create_dir_all(stage.join("ready")).unwrap();
        let result = Command::new(&previous[1]).arg("rebuild-phases").arg(&gate)
            .arg(sources).arg(&previous[0]).arg(&stage).arg(&output)
            .env_clear().current_dir(&stage).stdin(Stdio::null()).output()
            .map_err(|e|format!("launch Rust-free generation {generation}: {e}"))?;
        match fs::read_to_string(stage.join("requested-rust-phase")) {
            Ok(phase) => return Err(format!("Rust-free generation {generation}: Rust worker requested for phase {}",phase.trim())),
            Err(e) if e.kind()==std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(format!("read Rust-worker trace: {e}")),
        }
        if !result.status.success() {
            return Err(format!("Rust-free generation {generation}: native supervisor failed ({})",result.status));
        }
        for (i,tool) in tools.iter().enumerate() {
            previous[i]=output.join(tool);
            let bytes=fs::read(&previous[i]).map_err(|e|format!("Rust-free generation {generation}: {tool}: {e}"))?;
            if bytes!=expected[i] {return Err(format!("Rust-free generation {generation}: {tool} differs from seed"));}
        }
    }
    Ok(())
}

#[test]
fn standalone_pipeline_rebuilds_two_generations() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!(
        "bina-pipeline-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let seed = root.join("seed");
    let emitter = root.join("emitter");
    let first = root.join("first");
    let second = root.join("second");
    let third = root.join("third");
    bootstrap::build_compiler(&sources, &seed, bootstrap::BootstrapMode::Seed)?;
    bootstrap::build_emitter(&sources, &seed, &emitter)?;
    bootstrap::build_native_pipeline(
        &seed,
        &emitter,
        &root,
        &sources.join("compile_pipeline.bina"),
        &first,
    )?;
    fs::remove_dir_all(&seed).unwrap();
    fs::remove_dir_all(&emitter).unwrap();
    bootstrap::rebuild_native_pipeline(&sources, &first, &root, &second)?;
    bootstrap::rebuild_native_pipeline(&sources, &second, &root, &third)?;
    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
    assert_eq!(fs::read(&second).unwrap(), fs::read(&third).unwrap());
    fs::remove_file(&first).unwrap();
    fs::remove_file(&second).unwrap();
    let isolated = root.join("isolated");
    fs::create_dir(&isolated).unwrap();
    let executable = isolated.join("compiler");
    fs::rename(&third, &executable).unwrap();
    let compile = |source: &str| {
        let mut child = Command::new(&executable)
            .env_clear()
            .current_dir(&isolated)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(source.as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "{:?}", result.status);
        result.stdout
    };
    let sample = "pub fn answer(x:Int)->Int{x+2} fn main()->Int{answer(40)}";
    let bytes = compile(sample);
    assert_eq!(
        bytes,
        compiler::compile_package(&compiler::check_source(sample)?)?
    );
    assert_eq!(
        compiler::load_compiled_package(&bytes)?.run()?,
        compiler::Val::Int(42)
    );
    for (name, source) in bootstrap::compiler_sources(&sources)? {
        assert_eq!(
            compile(&source),
            compiler::compile_package(&compiler::check_source(&source)?)?,
            "{name}"
        );
    }
    let source = fs::read_to_string(sources.join("compile_pipeline.bina")).unwrap();
    assert_eq!(
        compile(&source),
        compiler::compile_package(&compiler::check_source(&source)?)?
    );
    let refs=include_str!("../../../examples/order-system/reference-typed.bina");
    assert_eq!(compile(refs),compiler::compile_package(&compiler::check_source(refs)?)?);
    assert!(compile("import env.get()->Ref; fn main()->Int{env.get()+1}").is_empty());
    assert!(compile("fn main()->Ref{1}").is_empty());
    assert!(compile("fn main()->Int{unknown}").is_empty());
    Ok(())
}

#[test]
#[ignore = "standalone self-hosting research: BEMIT17 exceeds the 512 KiB ARM64 unit budget; run explicitly"]
fn standalone_compiler_and_emitter_rebuild_together() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!(
        "bina-pair-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let seed = root.join("seed");
    let seed_emitter = root.join("seed-emitter");
    let first = root.join("first");
    fs::create_dir(&first).unwrap();
    let compiler = first.join("compiler.native");
    let emitter = first.join("emitter.native");
    bootstrap::build_compiler(&sources, &seed, bootstrap::BootstrapMode::Seed)?;
    bootstrap::build_emitter(&sources, &seed, &seed_emitter)?;
    bootstrap::build_native_pipeline(
        &seed,
        &seed_emitter,
        &root,
        &sources.join("compile_pipeline.bina"),
        &compiler,
    )?;
    bootstrap::build_standalone_emitter(
        &seed_emitter,
        &compiler,
        &sources.join("native_emitter_dispatch.bina"),
        &root,
        &emitter,
    )?;
    if std::env::var_os("BINA_VERIFY_RUST_FREE").is_none() {
        // Build and run the link-table helper with the generated Bina pair.
        // It is intentionally not linked into the size-constrained emitter.
        let src=sources.join("link_target_plan.bina");
        let package=root.join("link-target-plan.bpk");
        compiler::check_source(&fs::read_to_string(&src).unwrap()).map_err(|e|format!("reference parse of native linker: {e}"))?;
        let built=Command::new(&compiler).arg(&src).arg(&package).env_clear().output().unwrap();
        assert!(built.status.success(),"Bina link helper compile: {:?}",built.status);
        let built=Command::new(&emitter).arg("emit-executable").arg(&package)
            .arg("link_targets").env_clear().output().unwrap();
        assert!(built.status.success() && !built.stdout.is_empty(),"Bina link helper emit");
        let linker=root.join("link-target-plan");
        fs::write(&linker,built.stdout).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&linker,fs::Permissions::from_mode(0o700)).unwrap();
        let run=|input:&[u8]| {
            let mut child=Command::new(&linker).env_clear().stdin(Stdio::piped())
                .stdout(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            let output=child.wait_with_output().unwrap();
            assert!(output.status.success());
            output.stdout
        };
        // The newest native parser reads the actual line-based rebuild recipes.
        let manifest_source=sources.join("rebuild_recipe_plan.bina");
        let manifest_package=root.join("rebuild-recipe-plan.bpk");
        let built=Command::new(&compiler).arg(&manifest_source).arg(&manifest_package).env_clear().output().unwrap();
        assert!(built.status.success(),"Bina rebuild manifest parser compile");
        let built=Command::new(&emitter).arg("emit-executable").arg(&manifest_package)
            .arg("parse_recipe_manifest").env_clear().output().unwrap();
        assert!(built.status.success()&&!built.stdout.is_empty(),"Bina rebuild manifest parser emit");
        let manifest=root.join("rebuild-recipe-plan");
        fs::write(&manifest,built.stdout).unwrap();
        fs::set_permissions(&manifest,fs::Permissions::from_mode(0o700)).unwrap();
        let parse_manifest=|input:&[u8]|{
            let mut child=Command::new(&manifest).env_clear().stdin(Stdio::piped())
                .stdout(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            let output=child.wait_with_output().unwrap();
            assert!(output.status.success());
            output.stdout
        };
        assert_eq!(parse_manifest(b"R app run\nM app app.bina\nD app x app\n"),
            [&[9,b'R',3][..],b"app",&[3],b"run",&[b'M',3],b"app",&[8],b"app.bina",&[b'D',3],b"app",&[1],b"x",&[3],b"app"].concat());
        assert!(parse_manifest(b"R app run").is_empty());
        assert!(parse_manifest(b"M app ../a.bina\n").is_empty());
        assert!(parse_manifest(b"D app x\n").is_empty());
        assert!(parse_manifest(b"X app run\n").is_empty());
        let row=|id:u64,target:u16|[id.to_le_bytes().as_slice(),target.to_be_bytes().as_slice()].concat();
        let locals=row(7,2);
        let imports=row(19,4096);
        let frame=[&[0,1][..],&locals,&imports].concat();
        assert_eq!(run(&frame),[&[1][..],&locals,&imports].concat());
        assert_eq!(run(&[0,0]),[1]);
        let second=[&[0,1][..],&row(7,4096)].concat();
        let batch=[&[255,254,0,22][..],&frame,&[0,12],&second].concat();
        assert_eq!(run(&batch),[&[3][..],&locals,&imports,&second[2..]].concat());
        assert!(run(&batch[..batch.len()-1]).is_empty());
        let mut malformed=batch.clone();
        *malformed.last_mut().unwrap()=1;
        assert!(run(&malformed).is_empty(),"failure in one module rejects the entire batch");
        let edge_plan = [255,255,0,5,0,3,0,2,0,1,0,3,0,2,0,1,0,3];
        assert_eq!(run(&edge_plan),[4,1,2,3,0,0]);
        let mut bad_edge=edge_plan;
        bad_edge[9]=6;
        assert!(run(&bad_edge).is_empty());
        assert!(run(&edge_plan[..edge_plan.len()-1]).is_empty());
        assert!(run(&[255,255,0,5,0,0]).is_empty());
        let body=[&[0][..],&42i64.to_le_bytes()].concat();
        let assemble=[&[255,252,1,1,3,0,2][..],b"run",&[0,0],&body].concat();
        let assembled=run(&assemble);
        assert_eq!(assembled.first(),Some(&7));
        let simple=compiler::load_compiled_package(&assembled[1..])?;
        simple.require_linked()?;
        assert_eq!(simple.call_export("run",&[])?,compiler::Val::Int(42));
        let job=[&[255,249,1,1,3,0,2][..],b"run",&[0,0],&[0,1,1],&[0,9,0,0],&body].concat();
        assert_eq!(run(&job),assembled);
        assert!(run(&job[..job.len()-1]).is_empty());
        let mut bad_job=job.clone();
        bad_job[2]=2;
        assert!(run(&bad_job).is_empty());
        let header=[&[255,249,2,1,3,0,4][..],b"run",&[0,0,0,0],&[0,2,1,2]].concat();
        let first_body=[&[3][..],&19u64.to_le_bytes(),&[0,0]].concat();
        let target=[&19u64.to_le_bytes()[..],&[0,2]].concat();
        let dense_job=[&header[..],&[0,11,0,10],&first_body,&target,&[0,9,0,0],&body].concat();
        let native=run(&dense_job);
        assert_eq!(native.first(),Some(&7));
        let dense_result=compiler::load_compiled_package(&native[1..])?;
        assert_eq!(dense_result.call_export("run",&[])?,compiler::Val::Int(42));
        let whole_src=sources.join("link_whole_plan.bina");
        let whole_package=root.join("link-whole-plan.bpk");
        compiler::check_source(&fs::read_to_string(&whole_src).unwrap()).map_err(|e|format!("reference parse of whole linker: {e}"))?;
        let built=Command::new(&compiler).arg(&whole_src).arg(&whole_package).env_clear().output().unwrap();
        assert!(built.status.success(),"Bina whole link planner compile: {:?}",built.status);
        let built=Command::new(&emitter).arg("emit-executable").arg(&whole_package)
            .arg("whole_link").env_clear().output().unwrap();
        assert!(built.status.success() && !built.stdout.is_empty(),"Bina whole link planner emit");
        let whole_exe=root.join("link-whole-plan");
        fs::write(&whole_exe,built.stdout).unwrap();
        fs::set_permissions(&whole_exe,fs::Permissions::from_mode(0o700)).unwrap();
        let stage=|input:&[u8]| {
            let mut child=Command::new(&whole_exe).env_clear().stdin(Stdio::piped())
                .stdout(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            let output=child.wait_with_output().unwrap();
            assert!(output.status.success());
            output.stdout
        };
        let run_whole=|frame:&[u8]|{
            let graph=stage(frame);
            if !graph.starts_with(&[255,255]) {return Vec::new();}
            let dense=run(&graph);
            if dense.first()!=Some(&4) {return Vec::new();}
            let request=[&[255,247][..],&(dense.len() as u16).to_be_bytes(),&dense,frame].concat();
            let job=stage(&request);
            if !job.starts_with(&[255,249]) {return Vec::new();}
            run(&job)
        };
        // The root has original ordinal two, calls original ordinal
        // three, and ordinal one is unreachable. Native whole linking
        // constructs the graph and removes the first row itself.
        let target3=[&19u64.to_le_bytes()[..],&[0,3]].concat();
        let dead=[&[0,2,0,9,0,0,0,0][..],&body].concat();
        let live=[&[0,2,0,11,0,10,0,0][..],&first_body,&target3].concat();
        let whole=[&[255,248,0,3,0,2,3][..],b"run",&dead,&live,&dead].concat();
        assert_eq!(run_whole(&whole),native);
        assert!(run_whole(&whole[..whole.len()-1]).is_empty());
        let mut invalid_whole=whole.clone();
        invalid_whole[10+dead.len()+live.len()-1]=4;
        assert!(run_whole(&invalid_whole).is_empty());
        let mut invalid_root=whole.clone();
        invalid_root[5]=0;
        assert!(run_whole(&invalid_root).is_empty());
        assert!(run_whole(&[&whole[..],&[0]].concat()).is_empty());
        let mut bad_target=dense_job.clone();
        bad_target[header.len()+4+first_body.len()+9]=3;
        assert!(run(&bad_target).is_empty());
        let parts_request=[&[255,251,1,1,3,0,2][..],b"run",&[0,0]].concat();
        let parts=run(&parts_request);
        assert_eq!(parts.first(),Some(&8));
        let split=parts.len()-9;
        assert_eq!([&parts[1..split],&body,&parts[split..]].concat(),assembled[1..]);
        assert!(run(&[&parts_request[..],&body[..]].concat()).is_empty());
        let mut bad_package=assemble.clone();
        bad_package[11]=4;
        assert!(run(&bad_package).is_empty());
        let call=[&[3][..],&19u64.to_le_bytes(),&[0,0]].concat();
        let pairs=[&19u64.to_le_bytes()[..],&2u64.to_le_bytes()].concat();
        let request=[&[255,253,0,11][..],&call,&pairs].concat();
        assert_eq!(run(&request),[&[6,3][..],&2u64.to_le_bytes(),&[0,0]].concat());
        assert!(run(&request[..request.len()-1]).is_empty());
        let bad=[&[255,253,0,11][..],&call,&7u64.to_le_bytes(),&2u64.to_le_bytes()].concat();
        assert!(run(&bad).is_empty());
        let dense=[&[183,0,10][..],&19u64.to_le_bytes(),&[0,1,2]].concat();
        assert_eq!(run(&[&[255,253,0,11][..],&call,&dense].concat()),
            [&[6,3][..],&2u64.to_le_bytes(),&[0,0]].concat());
        for invalid in [
            [&[0,1][..],&locals,&row(7,2)].concat(),
            [&[0,1][..],&row(0,1)].concat(),
            [&[0,1][..],&row(7,0)].concat(),
            [&[0,1][..],&row(7,4097)].concat(),
            [&[0,2][..],&locals].concat(),
            frame[..frame.len()-1].to_vec(),
        ] { assert!(run(&invalid).is_empty()); }
    }
    if std::env::var_os("BINA_VERIFY_RUST_FREE").is_none() {
        let src=sources.join("link_bind_plan.bina");
        let package=root.join("link-bind-plan.bpk");
        let built=Command::new(&compiler).arg(&src).arg(&package).env_clear().output().unwrap();
        assert!(built.status.success(),"native import binder compilation: {:?}",built.status);
        let built=Command::new(&emitter).arg("emit-executable").arg(&package)
            .arg("bind_modules").env_clear().output().unwrap();
        assert!(built.status.success() && !built.stdout.is_empty(),"native import binder emission");
        let linker=root.join("link-bind-plan");
        fs::write(&linker,built.stdout).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&linker,fs::Permissions::from_mode(0o700)).unwrap();
        let fixtures:&[(&[u8],&[u8])]=&[
            (&[0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0],&[9,15,0,0,0,0,0,0,0,0,2,19,0,0,0,0,0,0,0,16,0,0,0,0,0,0,0,0,3,99,0,0,0,0,0,0,0]),
            (&[255,255,0,40,0,2,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3],&[9,15,0,0,0,0,0,0,0,0,2,19,0,0,0,0,0,0,0,16,0,0,0,0,0,0,0,0,3,99,0,0,0,0,0,0,0,15,0,0,0,0,0,0,0,0,2,19,0,0,0,0,0,0,0,16,0,0,0,0,0,0,0,0,3,99,0,0,0,0,0,0,0]),
            (&[255,255,0,40,0,2,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,1,0,0,1],&[9,15,0,0,0,0,0,0,0,0,2,19,0,0,0,0,0,0,0,16,0,0,0,0,0,0,0,0,3,99,0,0,0,0,0,0,0]),
            (&[255,255,0,40,0,2,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,0],&[]),
            (&[255,255,0,40,0,2,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0],&[]),
            (&[255,255,0,40,0,1,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3],&[]),
            (&[255,255,0,40,0,2,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0],&[]),

            (&[0,37,0,4,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0],&[]),
            (&[0,37,0,12,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,1,97,0,3,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0,0],&[]),
            (&[0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,0,0,99,0,0,0,0,0,0,0],&[]),
            (&[0,37,0,8,1,15,0,0,0,0,0,0,0,1,97,3,114,117,110,1,0,1,16,0,0,0,0,0,0,0,1,98,5,111,116,104,101,114,1,2,0,1,97,0,2,1,98,0,3,0,2,0,15,3,114,117,110,2,0,1,19,0,0,0,0,0,0,0,0,3,0,17,5,111,116,104,101,114,2,2,0,99,0,0,0,0,0,0],&[]),
            (&[0,1,0,0,1],&[9]),
        ];
        for &(input,expected) in fixtures {
            let mut child=Command::new(&linker).env_clear().stdin(Stdio::piped())
                .stdout(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            let output=child.wait_with_output().unwrap();
            assert!(output.status.success());
            assert_eq!(output.stdout,expected);
        }
    }
    let expected_compiler = fs::read(&compiler).unwrap();
    let expected_emitter = fs::read(&emitter).unwrap();
    fs::remove_dir_all(&seed).unwrap();
    fs::remove_dir_all(&seed_emitter).unwrap();
    if std::env::var_os("BINA_VERIFY_RUST_FREE").is_some() {
        return verify_rust_free_rebuild(&root,&sources,&compiler,&emitter);
    }
    let second = root.join("second");
    bootstrap::rebuild_standalone_toolchain_native_plan(&sources, &compiler, &emitter, &root, &second)?;
    fs::remove_dir_all(&first).unwrap();
    let third = root.join("third");
    let next = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args(["bootstrap-standalone-rebuild", "--trust-native"])
        .arg(&sources)
        .arg(second.join("compiler.native"))
        .arg(second.join("emitter.native"))
        .arg(&root)
        .arg(&third)
        .arg("--require-native-plan")
        .output().unwrap();
    assert!(next.status.success(), "strict native plan CLI: {}", String::from_utf8_lossy(&next.stderr));
    assert_eq!(
        fs::read(third.join("compiler.native")).unwrap(),
        expected_compiler
    );
    assert_eq!(
        fs::read(third.join("emitter.native")).unwrap(),
        expected_emitter
    );
    assert_eq!(
        fs::read(second.join("compiler.native")).unwrap(),
        expected_compiler
    );
    assert_eq!(
        fs::read(second.join("emitter.native")).unwrap(),
        expected_emitter
    );
    let compiler = third.join("compiler.native");
    let emitter = third.join("emitter.native");
    let sample = "pub fn answer()->Int{42} fn main()->Int{answer()}";
    let mut child = Command::new(&compiler)
        .env_clear()
        .current_dir(&third)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(sample.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(
        result.stdout,
        binary_grammar_exp::compiler::compile_package(
            &binary_grammar_exp::compiler::check_source(sample)?
        )?
    );
    let source_path = root.join("sample source.bina");
    fs::write(&source_path, sample).unwrap();
    let run_file = |path: &Path| {
        Command::new(&compiler).arg(path).env_clear().current_dir(&third)
            .stdin(Stdio::null()).output().unwrap()
    };
    let from_file = run_file(&source_path);
    assert!(from_file.status.success(), "native path mode: {}", from_file.status);
    assert_eq!(from_file.stdout, result.stdout);
    let write_file = |source: &Path, dest: &Path| {
        Command::new(&compiler).arg(source).arg(dest).env_clear().current_dir(&third)
            .stdin(Stdio::null()).output().unwrap()
    };
    let native_output = root.join("native output.bpk");
    let written = write_file(&source_path, &native_output);
    assert!(written.status.success(), "native package write: {}", written.status);
    assert!(written.stdout.is_empty());
    assert_eq!(fs::read(&native_output).unwrap(), result.stdout);
    assert!(!write_file(&source_path, &native_output).status.success());
    assert_eq!(fs::read(&native_output).unwrap(), result.stdout);
    let bad_source = root.join("bad-source.bina");
    fs::write(&bad_source, [0xff, 0xfe]).unwrap();
    let rejected_output = root.join("rejected-output.bpk");
    assert!(!write_file(&bad_source, &rejected_output).status.success());
    assert!(!rejected_output.exists());
    // The paired rebuild recognizes this marker and must use the native
    // writer for the second and third generations, not the legacy writer.
    assert_eq!(&expected_compiler[2020..2028], b"BINAWR05");
    let write_raw = |mode: &str, bytes: &[u8], dest: &Path| {
        let mut child = Command::new(&compiler)
            .args(["write-executable", mode]).arg(dest).env_clear()
            .current_dir(&third).stdin(Stdio::piped()).stdout(Stdio::piped())
            .spawn().unwrap();
        let sent = child.stdin.take().unwrap().write_all(bytes);
        let output = child.wait_with_output().unwrap();
        if output.status.success() { sent.unwrap(); }
        output
    };
    let write_executable = |bytes, dest| write_raw("-", bytes, dest);
    let package_out = root.join("native linked package write");
    assert!(write_raw("p", &result.stdout, &package_out).status.success());
    assert_eq!(fs::read(&package_out).unwrap(), result.stdout);
    assert!(!write_raw("p", &result.stdout, &package_out).status.success());
    assert_eq!(fs::read(&package_out).unwrap(), result.stdout);
    let bad_package_out = root.join("rejected native package");
    assert!(!write_raw("p", &expected_emitter, &bad_package_out).status.success());
    assert!(!bad_package_out.exists());
    let exe_out = root.join("native executable write");
    assert!(write_executable(&expected_emitter, &exe_out).status.success());
    assert_eq!(fs::read(&exe_out).unwrap(), expected_emitter);
    assert!(!write_executable(&expected_compiler, &exe_out).status.success());
    assert_eq!(fs::read(&exe_out).unwrap(), expected_emitter);
    let rejected_executable = root.join("rejected executable");
    assert!(!write_executable(b"not a Mach-O", &rejected_executable).status.success());
    assert!(!rejected_executable.exists());
    let mut oversized = expected_emitter.clone();
    oversized.resize((1 << 20) + 1, 0);
    assert!(!write_executable(&oversized, &rejected_executable).status.success());
    assert!(!rejected_executable.exists());
    let staged = root.join("staged-pair");
    let existing = root.join("existing-pair");
    let published = root.join("published-pair");
    fs::create_dir(&staged).unwrap();
    fs::create_dir(&existing).unwrap();
    fs::write(staged.join("compiler.native"), &expected_compiler).unwrap();
    fs::write(staged.join("emitter.native"), &expected_emitter).unwrap();
    let publish = |target: &Path| Command::new(&compiler)
        .arg("publish-pair").arg(&staged).arg(target)
        .env_clear().current_dir(&third).stdin(Stdio::null()).output().unwrap();
    assert!(!publish(&existing).status.success());
    assert_eq!(fs::read_dir(&existing).unwrap().count(), 0);
    assert!(staged.exists());
    assert!(publish(&published).status.success());
    assert!(!staged.exists());
    assert_eq!(fs::read(published.join("compiler.native")).unwrap(), expected_compiler);
    assert_eq!(fs::read(published.join("emitter.native")).unwrap(), expected_emitter);
    let handoff = |flag: &str, next: &Path| {
        Command::new(&compiler).arg(flag).arg(next).arg(&source_path)
            .env_clear().current_dir(&third).stdin(Stdio::null()).output().unwrap()
    };
    let next_compiler = second.join("compiler.native");
    let chained = handoff("--handoff-compiler", &next_compiler);
    assert!(chained.status.success(), "native compiler handoff: {}", chained.status);
    assert_eq!(chained.stdout, result.stdout);
    assert!(!handoff("--wrong-mode", &next_compiler).status.success());
    assert!(!handoff("--handoff-compiler", &root.join("missing-compiler")).status.success());
    let supervise = |next: &Path, source: &Path| {
        Command::new(&compiler).arg("run-compiler").arg(next).arg(source)
            .env_clear().current_dir(&third).stdin(Stdio::null()).output().unwrap()
    };
    let supervised = supervise(&next_compiler, &source_path);
    assert!(supervised.status.success(), "native child wait: {}", supervised.status);
    assert_eq!(supervised.stdout, result.stdout);
    // The stdin/stdout compiler's invalid-source convention is no package.
    // Preserve both its status and empty output when supervised.
    let empty = supervise(&next_compiler, &bad_source);
    let direct_empty = run_file(&bad_source);
    assert_eq!(empty.status, direct_empty.status);
    assert!(empty.stdout.is_empty() && direct_empty.stdout.is_empty());
    assert_eq!(supervise(&next_compiler, &root.join("missing-source.bina")).status.code(), Some(125));
    assert_eq!(supervise(&root.join("missing-compiler"), &source_path).status.code(), Some(125));
    let supervise_package = |source: &Path, dest: &Path| {
        Command::new(&compiler).arg("run-compiler").arg(&next_compiler)
            .arg(source).arg(dest).env_clear().current_dir(&third)
            .stdin(Stdio::null()).output().unwrap()
    };
    let supervised_package = root.join("supervised-package.bpk");
    assert!(supervise_package(&source_path, &supervised_package).status.success());
    assert_eq!(fs::read(&supervised_package).unwrap(), result.stdout);
    let failed_package = root.join("supervised-failure.bpk");
    assert_eq!(supervise_package(&bad_source, &failed_package).status.code(), Some(125));
    assert!(!failed_package.exists());
    assert_eq!(supervise_package(&source_path, &supervised_package).status.code(), Some(125));
    assert_eq!(fs::read(&supervised_package).unwrap(), result.stdout);
    let batch = |jobs: &[(&Path, &Path)]| {
        let mut command = Command::new(&compiler);
        command.arg("run-compiler").arg(&next_compiler);
        for (source, dest) in jobs { command.arg(source).arg(dest); }
        command.env_clear().current_dir(&third).stdin(Stdio::null()).output().unwrap()
    };
    let first_package = root.join("batch-first.bpk");
    let second_package = root.join("batch-second.bpk");
    assert!(batch(&[(&source_path, &first_package), (&source_path, &second_package)]).status.success());
    assert_eq!(fs::read(&first_package).unwrap(), result.stdout);
    assert_eq!(fs::read(&second_package).unwrap(), result.stdout);
    use std::os::unix::ffi::OsStrExt;
    let plan_file=root.join("native-source-batch.plan");
    let plan_a=root.join("plan-first.bpk");
    let plan_b=root.join("plan-second.bpk");
    let pack_plan=|jobs:&[(&Path,&Path)]|{
        let mut plan=vec![jobs.len() as u8];
        for (source,dest) in jobs {
            for path in [source,dest] {plan.extend_from_slice(path.as_os_str().as_bytes());plan.push(0);}
        }
        plan
    };
    let run_plan=|path:&Path| Command::new(&compiler).arg("load-compiler-plan").arg(&next_compiler).arg(path)
        .env_clear().current_dir(&third).stdin(Stdio::null()).output().unwrap();
    fs::write(&plan_file,pack_plan(&[(&source_path,&plan_a),(&source_path,&plan_b)])).unwrap();
    assert!(run_plan(&plan_file).status.success(),"native file-driven compiler batch");
    assert_eq!(fs::read(&plan_a).unwrap(),result.stdout);
    assert_eq!(fs::read(&plan_b).unwrap(),result.stdout);
    let rejected=root.join("plan-rejected.bpk");
    let mut malformed=pack_plan(&[(&source_path,&rejected)]);
    malformed.push(1);
    fs::write(&plan_file,&malformed).unwrap();
    assert_eq!(run_plan(&plan_file).status.code(),Some(125));
    assert!(!rejected.exists(),"validate entire plan before spawning children");
    malformed.truncate(malformed.len()-2);
    fs::write(&plan_file,&malformed).unwrap();
    assert_eq!(run_plan(&plan_file).status.code(),Some(125));
    assert!(!rejected.exists());
    fs::write(&plan_file,pack_plan(&[(&source_path,&plan_a)])).unwrap();
    assert_eq!(run_plan(&plan_file).status.code(),Some(125));
    assert_eq!(fs::read(&plan_a).unwrap(),result.stdout);
    let before_error = root.join("batch-before-error.bpk");
    let failed = root.join("batch-failed.bpk");
    let after_error = root.join("batch-after-error.bpk");
    let stopped = batch(&[(&source_path, &before_error), (&bad_source, &failed), (&source_path, &after_error)]);
    assert_eq!(stopped.status.code(), Some(125));
    assert_eq!(fs::read(&before_error).unwrap(), result.stdout);
    assert!(!failed.exists() && !after_error.exists());
    fs::remove_dir_all(&second).unwrap();
    assert!(!run_file(&root.join("missing.bina")).status.success());
    assert!(!run_file(&root).status.success());
    fs::write(&source_path, [0xff, 0xfe]).unwrap();
    assert!(run_file(&source_path).stdout.is_empty());
    fs::write(&source_path, vec![b' '; 65537]).unwrap();
    assert!(!run_file(&source_path).status.success());
    let bpk = root.join("sample.bpk");
    fs::write(&bpk, result.stdout).unwrap();
    {
        use std::io::Read;
        let mut child = Command::new(&emitter).arg("session").env_clear()
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        for (op, expected) in [
            (6, b"BEMIT17\x02\x04\x01\x03".as_slice()),
            (255, b"".as_slice()),
            (6, b"BEMIT17\x02\x04\x01\x03".as_slice()),
        ] {
            input.write_all(&[1]).unwrap();
            input.write_all(&3u64.to_le_bytes()).unwrap();
            input.write_all(&[op, 0, 0]).unwrap();
            input.write_all(&[0; 32]).unwrap();
            let mut header = [0; 8];
            output.read_exact(&mut header).unwrap();
            assert_eq!(u64::from_le_bytes(header), expected.len() as u64);
            let mut data = vec![0; expected.len()];
            output.read_exact(&mut data).unwrap();
            assert_eq!(data, expected);
            assert!(child.try_wait().unwrap().is_none());
        }
        drop(input);
        assert!(child.wait().unwrap().success());
    }
    {
        let package = |declared: u32, arity: u32, body: &[u8]| {
            let mut child = Command::new(&emitter).arg("package-machine").env_clear()
                .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let mut frame = declared.to_le_bytes().to_vec();
            frame.extend_from_slice(&arity.to_le_bytes());
            frame.extend_from_slice(body);
            let sent = child.stdin.take().unwrap().write_all(&frame);
            let out = child.wait_with_output().unwrap();
            if out.status.success() { sent.unwrap(); }
            out
        };
        let instruction = [0xc0, 0x03, 0x5f, 0xd6];
        let image = package(4, 1, &instruction);
        assert!(image.status.success());
        assert_eq!(&image.stdout[..4], &[0xcf, 0xfa, 0xed, 0xfe]);
        assert_eq!(image.stdout.len(), 16640);
        assert!(!package(5, 1, &instruction).status.success());
        assert!(!package(8, 1, &instruction).status.success());
        assert!(!package(4, 0, &instruction).status.success());
    }
    {
        let run = |mode: &str, frame: &[u8]| {
            let mut child = Command::new(&emitter).arg(mode).env_clear()
                .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let sent = child.stdin.take().unwrap().write_all(frame);
            let output = child.wait_with_output().unwrap();
            if output.status.success() { sent.unwrap(); }
            output
        };
        let checked = compiler::compile_package(&compiler::check_source(
            "pub fn identity(value:Bytes)->Bytes{value} fn main()->Int{0}",
        )?)?;
        let request = |name: &[u8]| {
            let mut input=(checked.len() as u32).to_le_bytes().to_vec();
            input.extend_from_slice(&[name.len() as u8,0,0,0]);
            input.extend_from_slice(name);
            input.extend_from_slice(&checked);
            input
        };
        let generated = run("emit-machine", &request(b"identity"));
        assert!(generated.status.success(), "standalone Bina machine emission: {}", generated.status);
        assert_eq!(&generated.stdout[..3], &[2,2,2]);
        assert!(!run("emit-machine", &request(b"not_present")).status.success());
        let linked = root.join("native-emit-input.ir");
        fs::write(&linked, &checked).unwrap();
        let emit_file = |path: &Path, export: &str| Command::new(&emitter)
            .arg("emit-machine").arg(path).arg(export).env_clear()
            .stdin(Stdio::null()).output().unwrap();
        let from_file = emit_file(&linked, "identity");
        assert!(from_file.status.success(), "standalone Bina file emission: {}", from_file.status);
        assert_eq!(from_file.stdout, generated.stdout);
        for (path, name) in [(&linked, "not_present"), (&root, "identity"),
                            (&root.join("does-not-exist.ir"), "identity")] {
            let rejected = emit_file(path, name);
            assert!(!rejected.status.success());
            assert!(rejected.stdout.is_empty());
        }
        let malformed = root.join("native-emit-malformed.ir");
        fs::write(&malformed, [0u8; 20]).unwrap();
        assert!(!emit_file(&malformed, "identity").status.success());
        fs::write(&malformed, vec![0u8; 65_535]).unwrap();
        assert!(!emit_file(&malformed, "identity").status.success());
        let code = &from_file.stdout[3..];
        let mut package = (code.len() as u32).to_le_bytes().to_vec();
        package.extend_from_slice(&1u32.to_le_bytes());
        package.extend_from_slice(code);
        let image = run("package-machine", &package);
        assert!(image.status.success());
        let emit_executable = |path: &Path, name: &str| Command::new(&emitter)
            .arg("emit-executable").arg(path).arg(name).env_clear()
            .stdin(Stdio::null()).output().unwrap();
        let combined = emit_executable(&linked, "identity");
        assert!(combined.status.success(), "native executable from linked file: {}", combined.status);
        assert_eq!(combined.stdout, image.stdout);
        for (path, name) in [(&linked, "not_present"), (&malformed, "identity")] {
            let failure = emit_executable(path, name);
            assert!(!failure.status.success());
            assert!(failure.stdout.is_empty());
        }
        let arena_workspace = root.join("native-arena-phase");
        let arena_ready = arena_workspace.join("ready");
        fs::create_dir_all(&arena_ready).unwrap();
        let unit = arena_workspace.join("compiler.bpk");
        fs::write(&unit, [0u8; 20]).unwrap();
        let phase = || Command::new(env!("CARGO_BIN_EXE_bina"))
            .args(["bootstrap-standalone-phase", "--trust-native"])
            .arg(&root).arg(&compiler).arg(&emitter).args(["native-arena-phase", "3"])
            .current_dir(&root).output().unwrap();
        let failure = phase();
        assert!(!failure.status.success());
        let problem = String::from_utf8_lossy(&failure.stderr);
        assert!(problem.contains("native rebuild emission"), "{problem}");
        assert_eq!(fs::read_dir(&arena_ready).unwrap().count(), 0);

        let phase_unit = compiler::compile_package(&compiler::check_source(
            "pub fn compile_pipeline(value:Bytes)->Bytes{value} fn main()->Int{0}",
        )?)?;
        fs::write(&unit, &phase_unit).unwrap();
        let name = b"compile_pipeline";
        let mut arena_request = (phase_unit.len() as u32).to_le_bytes().to_vec();
        arena_request.extend_from_slice(&[name.len() as u8,1,0,0]);
        arena_request.extend_from_slice(name);
        arena_request.extend_from_slice(&phase_unit);
        let arena_code = run("emit-machine", &arena_request);
        assert!(arena_code.status.success());
        assert_eq!(&arena_code.stdout[..3], &[2,2,2]);
        let arena_code = &arena_code.stdout[3..];
        let mut arena_package = (arena_code.len() as u32).to_le_bytes().to_vec();
        arena_package.extend_from_slice(&1u32.to_le_bytes());
        arena_package.extend_from_slice(arena_code);
        let expected_arena = run("package-machine", &arena_package);
        assert!(expected_arena.status.success());
        let staged = phase();
        assert!(staged.status.success(), "relative native rebuild path: {}",
            String::from_utf8_lossy(&staged.stderr));
        assert_eq!(fs::read(arena_ready.join("compiler.native")).unwrap(), expected_arena.stdout);

        let file_phase = root.join("bina-only-emit-phase");
        let phase_sources = file_phase.join("fixtures");
        let phase_stage = file_phase.join("stage");
        let pair = file_phase.join("pair");
        fs::create_dir_all(&phase_sources).unwrap();
        fs::create_dir_all(phase_stage.join("ready")).unwrap();
        let phases = [
            ("compiler", "compile_pipeline", "value:Bytes", "value"),
            ("emitter", "emit_stage", "a:Bytes,b:Bytes,c:Bytes,d:Bytes,e:Bytes", "a"),
        ];
        let mut expected_pair = Vec::new();
        for (role, export, params, result) in phases {
            let text = format!("pub fn {export}({params})->Bytes{{{result}}} fn main()->Int{{0}}");
            let bytes = compiler::compile_package(&compiler::check_source(&text)?)?;
            let fixture = phase_sources.join(format!("{role}.bpk"));
            fs::write(&fixture, bytes).unwrap();
            let direct = Command::new(&emitter).arg("emit-executable").arg(&fixture)
                .args([export,"--arena"]).output().unwrap();
            assert!(direct.status.success(), "native {role} fixture: {}", direct.status);
            expected_pair.push((role, direct.stdout));
        }
        let link_only = file_phase.join("link-only");
        fs::write(&link_only, r#"#!/bin/sh
case "$7" in
  1) /bin/cp "$3/compiler.bpk" "$6/compiler.bpk" ;;
  2) /bin/cp "$3/emitter.bpk" "$6/emitter.bpk" ;;
  *) exit 42 ;;
esac
"#).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&link_only, fs::Permissions::from_mode(0o700)).unwrap();
        let supervise = |stage: &Path, target: &Path| Command::new(&emitter)
            .arg("rebuild-phases").arg(&link_only).arg(&phase_sources).arg(&compiler)
            .arg(stage).arg(target).env_clear().stdin(Stdio::null()).output().unwrap();
        let preexisting = phase_stage.join("ready/compiler.native");
        fs::write(&preexisting,b"keep existing output").unwrap();
        assert!(!supervise(&phase_stage,&pair).status.success());
        assert!(!pair.exists());
        assert_eq!(fs::read(&preexisting).unwrap(), b"keep existing output");
        assert!(phase_stage.join("ready/emitter.native").is_file(),
            "native emitter phase completed before the expected compiler output conflict");
        let fresh_stage = file_phase.join("fresh-stage");
        fs::create_dir_all(fresh_stage.join("ready")).unwrap();
        let result = supervise(&fresh_stage,&pair);
        assert!(result.status.success(), "Bina-only emit phases: {}", result.status);
        for (role, expected) in expected_pair {
            let target = pair.join(format!("{role}.native"));
            assert_eq!(fs::read(&target).unwrap(), expected);
            assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o700);
        }

        let binary = root.join("test-native-emission");
        fs::write(&binary, combined.stdout).unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        let mut child = Command::new(&binary).env_clear()
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let expected = b"native emission compiled and ran";
        child.stdin.take().unwrap().write_all(expected).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, expected);
    }
    // Exercise the new protocol directly, independently of the host adapter.
    let invoke = |op: [u8; 3], args: &[&[u8]]| {
        let mut child = Command::new(&emitter)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        for data in std::iter::once(op.as_slice())
            .chain((0..4).map(|i| args.get(i).copied().unwrap_or(&[])))
        {
            input.write_all(&(data.len() as u64).to_le_bytes()).unwrap();
            input.write_all(data).unwrap();
        }
        drop(input);
        let r = child.wait_with_output().unwrap();
        assert!(r.status.success(), "operation {:?}: {}",op,r.status);
        r.stdout
    };
    assert_eq!(invoke([6, 0, 0], &[]), b"BEMIT17\x02\x04\x01\x03");
    let first = [1, b'a', 1, 0];
    let second = [1, b'b', 1, 1];
    let mut symbols = first.to_vec();
    symbols.extend_from_slice(&7u64.to_le_bytes());
    symbols.extend_from_slice(&second);
    symbols.extend_from_slice(&19u64.to_le_bytes());
    let mut keys = vec![0, 4];
    keys.extend_from_slice(&second);
    keys.push(4);
    keys.extend_from_slice(&first);
    let mut expected = vec![1];
    expected.extend_from_slice(&19u64.to_le_bytes());
    expected.extend_from_slice(&7u64.to_le_bytes());
    assert_eq!(invoke([10, 0, 0], &[&[], &[0]]), [1]);
    assert_eq!(invoke([10, 0, 0], &[&symbols, &keys]), expected);
    assert!(invoke([10, 0, 0], &[&symbols, &keys[..keys.len()-1]]).is_empty());
    keys[3] = b'x';
    assert!(invoke([10, 0, 0], &[&symbols, &keys]).is_empty());
    assert_eq!(invoke([22, 0, 0], &[&[], &[2]]), [2]);
    assert_eq!(invoke([22, 0, 0], &[&[], &[3]]), [3]);
    let empty_tables = *b"BINAIR01\0\0\0\0\0\0\0\0\0\0\0\0";
    assert_eq!(invoke([22, 0, 0], &[&empty_tables, &[3]]), [3,0,20]);
    assert!(invoke([22, 0, 0], &[&empty_tables[..19], &[3]]).is_empty());
    let literal = [0,0,0,0,0,0,0,0,0];
    let mut two = literal.to_vec();
    two.extend_from_slice(&literal);
    assert_eq!(invoke([22, 0, 0], &[&two, &[2]]), [2,0,9,0,18]);
    assert_eq!(invoke([22, 0, 0], &[&two[..17], &[2]]), [2,0,9]);
    assert_eq!(invoke([20, 0, 0], &[&[], &[0]]), [2]);
    let mut call = vec![3];
    call.extend_from_slice(&19u64.to_le_bytes());
    call.extend_from_slice(&[0, 0]);
    let mut call_table=vec![4];
    call_table.extend_from_slice(&19u64.to_le_bytes());
    call_table.extend_from_slice(&[0,0]);
    let mut header = b"BINAIR01".to_vec();
    header.extend_from_slice(&1u32.to_le_bytes());
    header.extend_from_slice(&[0;8]);
    header.extend_from_slice(&19u64.to_le_bytes());
    header.extend_from_slice(&[1,2,1]);
    header.extend_from_slice(&77u64.to_le_bytes());
    let mut signature=vec![4];
    signature.extend_from_slice(&19u64.to_le_bytes());
    signature.extend_from_slice(&[1,1,2]);
    assert_eq!(invoke([22,0,0], &[&header,&[4]]), signature);
    assert_eq!(invoke([22,0,0], &[&call,&[5],&call_table]), [2,0,11]);
    let mut wrong_arity=call.clone();
    wrong_arity[10]=1;
    wrong_arity.extend_from_slice(&literal);
    assert_eq!(invoke([22,0,0], &[&wrong_arity,&[5],&call_table]), [2]);
    let mut wrong_type=call.clone();
    wrong_type[9]=1;
    assert_eq!(invoke([22,0,0], &[&wrong_type,&[5],&call_table]), [2]);
    let mut typed_call=call.clone();
    typed_call[10]=2;
    typed_call.extend_from_slice(&literal);
    typed_call.extend_from_slice(&[1,0]);
    let mut typed_signature=call_table.clone();
    typed_signature[9]=2;
    typed_signature.extend_from_slice(&[0,1]);
    assert_eq!(invoke([22,0,0], &[&typed_call,&[5],&typed_signature]), [2,0,22]);
    *typed_signature.last_mut().unwrap()=2;
    assert_eq!(invoke([22,0,0], &[&typed_call,&[5],&typed_signature]), [2]);
    let mut nested=call.clone();
    nested[10]=1;
    let mut inner=call.clone();
    inner[1..9].copy_from_slice(&21u64.to_le_bytes());
    inner[9]=1;
    nested.extend_from_slice(&inner);
    let mut nested_sigs=call_table.clone();
    nested_sigs[9]=1;
    nested_sigs.push(1);
    nested_sigs.extend_from_slice(&21u64.to_le_bytes());
    nested_sigs.extend_from_slice(&[0,1]);
    assert_eq!(invoke([22,0,0], &[&nested,&[5],&nested_sigs]), [2,0,22]);
    nested_sigs[11]=0;
    assert_eq!(invoke([22,0,0], &[&nested,&[5],&nested_sigs]), [2]);
    let mut bad_add=vec![5,0,1,0];
    bad_add.extend_from_slice(&literal);
    assert_eq!(invoke([22,0,0], &[&bad_add,&[5],&[4]]), [2]);
    let mut good_add=vec![5,0];
    good_add.extend_from_slice(&literal);
    good_add.extend_from_slice(&literal);
    assert_eq!(invoke([22,0,0], &[&good_add,&[5],&[4]]), [2,0,20]);
    let mut bad_branch=vec![6];
    bad_branch.extend_from_slice(&literal);
    bad_branch.extend_from_slice(&literal);
    bad_branch.extend_from_slice(&literal);
    assert_eq!(invoke([22,0,0], &[&bad_branch,&[5],&[4]]), [2]);
    let mut good_if=vec![6,1,0];
    good_if.extend_from_slice(&literal);
    good_if.extend_from_slice(&literal);
    assert_eq!(invoke([22,0,0], &[&good_if,&[5],&[4]]), [2,0,21]);
    let mut bad_if=good_if[..12].to_vec();
    bad_if.extend_from_slice(&[1,1]);
    assert_eq!(invoke([22,0,0], &[&bad_if,&[5],&[4]]), [2]);
    let mut bad_loop=vec![9];
    bad_loop.extend_from_slice(&19u64.to_le_bytes());
    bad_loop.extend_from_slice(&literal);
    bad_loop.extend_from_slice(&[1,0,1,1]);
    assert_eq!(invoke([22,0,0], &[&bad_loop,&[5],&[4]]), [2]);
    let mut bad_slice=vec![10,7,0,0,0,0,1,0];
    bad_slice.extend_from_slice(&literal);
    assert_eq!(invoke([22,0,0], &[&bad_slice,&[5],&[4]]), [2]);
    let mut good_loop=bad_loop[..20].to_vec();
    good_loop.extend_from_slice(&literal);
    let mut good_slice=vec![10,7,0,0,0,0];
    good_slice.extend_from_slice(&literal);
    good_slice.extend_from_slice(&literal);
    let truncated=&good_if[..good_if.len()-1];
    let verdicts=|body:&[u8]| {
        let mut package=empty_tables.to_vec();
        package.extend_from_slice(body);
        let rust=binary_grammar_exp::compiler::load_compiled_package(&package).is_ok();
        let table=invoke([22,0,0], &[&package,&[4]]);
        let start=invoke([22,0,0], &[&package,&[3]]);
        assert_eq!(start,[3,0,20]);
        let range=invoke([22,0,0], &[&package[20..],&[5],&table]);
        let native=range.len()==3 && range[0]==2 &&
            u16::from_be_bytes([range[1],range[2]]) as usize==body.len();
        let lexical=invoke([22,0,0], &[body,&[8]]);
        (rust,native && lexical==[1])
    };
    for (name,body,accept) in [
        ("integer addition",good_add.as_slice(),true),
        ("boolean passed to addition",bad_add.as_slice(),false),
        ("matching branches",good_if.as_slice(),true),
        ("non-boolean condition",bad_branch.as_slice(),false),
        ("different branch types",bad_if.as_slice(),false),
        ("loop keeps state type",good_loop.as_slice(),true),
        ("loop changes state type",bad_loop.as_slice(),false),
        ("byte slice with integer offsets",good_slice.as_slice(),true),
        ("byte slice with a boolean offset",bad_slice.as_slice(),false),
        ("truncated expression",truncated,false),
    ] {
        assert_eq!(verdicts(body),(accept,accept),"{name}: Rust and Bina verdicts");
    }
    let mut unbound=vec![2];
    unbound.extend_from_slice(&77u64.to_le_bytes());
    unbound.push(0);
    assert_eq!(verdicts(&unbound),(false,false),"unknown local at root");
    let mut bound_local=vec![4];
    bound_local.extend_from_slice(&77u64.to_le_bytes());
    bound_local.extend_from_slice(&literal);
    bound_local.extend_from_slice(&unbound);
    assert_eq!(verdicts(&bound_local),(true,true),"introduced local");
    let mut self_init=bound_local[..9].to_vec();
    self_init.extend_from_slice(&unbound);
    self_init.extend_from_slice(&literal);
    assert_eq!(verdicts(&self_init),(false,false),"local is out of scope in its initializer");
    let function_verdicts=|id:u64,ty:u8| {
        let mut pkg=b"BINAIR01".to_vec();
        pkg.extend_from_slice(&1u32.to_le_bytes());
        pkg.extend_from_slice(&[0;8]);
        pkg.extend_from_slice(&19u64.to_le_bytes());
        pkg.extend_from_slice(&[1,ty,0]);
        pkg.extend_from_slice(&id.to_le_bytes());
        let header_end=pkg.len();
        pkg.extend_from_slice(&unbound);
        pkg.extend_from_slice(&literal);
        let rust=compiler::load_compiled_package(&pkg).is_ok();
        let seeds=invoke([22,0,0], &[&pkg[..header_end],&[11]]);
        assert_eq!(seeds.len(),11);
        assert_eq!(&seeds[..2],&[11,1]);
        assert_eq!(seeds[10],ty);
        let native=invoke([22,0,0], &[&pkg[header_end..header_end+unbound.len()],&[12],&seeds[2..]])==[1];
        (rust,native)
    };
    assert_eq!(function_verdicts(77,0),(true,true),"function parameter is in scope");
    assert_eq!(function_verdicts(78,0),(false,false),"undefined local inside function");
    assert_eq!(function_verdicts(77,1),(false,false),"parameter type cannot be relabeled as Int");
    for (return_tag, accepted) in [(0, true), (1, false), (2, false)] {
        let mut pkg=b"BINAIR01".to_vec();
        pkg.extend_from_slice(&1u32.to_le_bytes());
        pkg.extend_from_slice(&[0;8]);
        pkg.extend_from_slice(&19u64.to_le_bytes());
        pkg.extend_from_slice(&[0,return_tag]);
        pkg.extend_from_slice(&literal);
        pkg.extend_from_slice(&literal);
        let rust=compiler::load_compiled_package(&pkg).is_ok();
        let native=invoke([22,0,0], &[&literal,&[13],&[return_tag]])==[1];
        assert_eq!((rust,native),(accepted,accepted),"literal return must match the signature");
    }
    assert_eq!(invoke([22,0,0], &[&bound_local,&[13],&[0]]), [2],
        "unknown result must not be reported as checked");
    let mut mistyped_local=bound_local.clone();
    *mistyped_local.last_mut().unwrap()=1;
    assert_eq!(verdicts(&mistyped_local),(false,false),"local type cannot be relabeled as Bool");
    let mut repeated = vec![5, 0];
    repeated.extend_from_slice(&call);
    repeated.extend_from_slice(&call);
    let mut bindings = 19u64.to_le_bytes().to_vec();
    bindings.extend_from_slice(&42u16.to_be_bytes());
    let mut bound = vec![2];
    bound.extend_from_slice(&bindings);
    assert_eq!(invoke([20, 0, 0], &[&repeated, &bindings]), bound);
    assert_eq!(invoke([20, 0, 0], &[&[], &[0, 0]]), [3]);
    assert_eq!(invoke([20, 0, 0], &[&[], &[0, 0, 0]]), [4]);
    assert_eq!(invoke([20, 0, 0], &[&[0,1,0,1,1], &[0, 0, 0]]), [4,0,1,0,2,3]);
    assert!(invoke([20, 0, 0], &[&[0,2,1], &[0, 0, 0]]).is_empty());
    assert!(invoke([20, 0, 0], &[&[1;255], &[0, 0, 0]]).is_empty());
    let rows_mode = [0,0,0,0];
    assert_eq!(invoke([20,0,0], &[&[], &rows_mode]), [5]);
    let mut rows_input = vec![2,0,0,1,2,2];
    rows_input.extend_from_slice(&42u64.to_le_bytes());
    let mut rows_expected = vec![5];
    rows_expected.extend_from_slice(&1u64.to_le_bytes());
    rows_expected.extend_from_slice(&rows_input[1..3]);
    rows_expected.extend_from_slice(&2u64.to_le_bytes());
    rows_expected.extend_from_slice(&rows_input[3..]);
    assert_eq!(invoke([20,0,0], &[&rows_input, &rows_mode]), rows_expected);
    assert!(invoke([20,0,0], &[&rows_input[..rows_input.len()-1], &rows_mode]).is_empty());
    assert!(invoke([20,0,0], &[&[1,0,4], &rows_mode]).is_empty());

    let mut relocation = vec![183, 0, 10];
    relocation.extend_from_slice(&bindings);
    relocation.extend_from_slice(&[0; 41]);
    relocation.push(3);
    let mut changed = call.clone();
    changed[1..9].copy_from_slice(&3u64.to_le_bytes());
    assert_eq!(invoke([7, 0, 0], &[&call, &relocation]), changed);
    *relocation.last_mut().unwrap()=0;
    assert!(invoke([7, 0, 0], &[&call, &relocation]).is_empty());
    bindings[0] = 7;
    assert!(invoke([20, 0, 0], &[&repeated, &bindings]).is_empty());
    let phase_plan = [2, 4, 1, 3];
    for (i, step) in phase_plan.iter().enumerate() {
        assert_eq!(invoke([6, 1, 0], &[&phase_plan[..i]]), [*step]);
    }
    assert!(invoke([6, 1, 0], &[&phase_plan]).is_empty());
    assert_eq!(invoke([6, 1, 0], &[&[2, 3]]), [0xff]);
    assert_eq!(invoke([6, 1, 0], &[&[2, 4, 1, 3, 1]]), [0xff]);
    let expr = [3,7,0,0,0,0,0,0,0,0,1,3,9,0,0,0,0,0,0,0,0,0];
    assert_eq!(invoke([20,0,0], &[&expr]), [1,7,0,0,0,0,0,0,0,9,0,0,0,0,0,0,0]);
    assert_eq!(invoke([20,0,0], &[&[1,1]]), [1]);
    assert!(invoke([20,0,0], &[&expr[..expr.len()-1]]).is_empty());
    assert!(invoke([20,0,0], &[&[1,1,1,1]]).is_empty());
    let page: Vec<u8> = (0..4096).map(|i| (i * 137) as u8).collect();
    assert_eq!(invoke([18,0,0], &[&page[..1552], &page[1552..]]), page);
    assert_eq!(invoke([18,0,0], &[&[1,2], &[3]]), [&[1,2,3][..], &[0;4093]].concat());
    assert_eq!(invoke([18,0,0], &[]), vec![0;4096]);
    assert!(invoke([18,0,0], &[&page, &[1]]).is_empty());
    let combined = invoke([23,0,0], &[&page[..1552], &page[1552..]]);
    assert_eq!(combined.len(), 4096 + 32);
    assert_eq!(&combined[..4096], &page);
    let mut rolling = combined[4096..].to_vec();
    let padding = invoke([16,0,0], &[&4096u32.to_le_bytes()]);
    for block in page[512..].chunks_exact(512).chain(std::iter::once(&padding[32..])) {
        rolling = invoke([24,0,0], &[&rolling, block]);
        assert_eq!(rolling.len(), 32);
    }
    assert_eq!(rolling, sha2::Sha256::digest(&page).to_vec());
    assert!(invoke([23,0,0], &[&page, &[1]]).is_empty());
    let setup = invoke([16,0,0], &[&4096u32.to_le_bytes()]);
    assert_eq!(setup.len(),96);
    let mut state = setup[..32].to_vec();
    for block in page.chunks_exact(256).chain(std::iter::once(&setup[32..])) {
        state = invoke([15,0,0], &[&state,block]);
        assert_eq!(state.len(),32);
    }
    assert_eq!(state, sha2::Sha256::digest(&page).to_vec());
    assert!(invoke([15,0,0], &[&state,&[0;65]]).is_empty());
    let layout = invoke([13,1,0], &[&4u32.to_le_bytes()]);
    assert_eq!(layout.len(), 8 + 2028);
    assert_eq!(&layout[layout.len() - 8..], b"BINAWR05");
    assert_eq!(&layout[..4], &16384u32.to_le_bytes());
    assert_eq!(&layout[4..8], &256u32.to_le_bytes());
    assert!(invoke([13,0,0], &[&4u32.to_le_bytes()]).is_empty());
    assert!(invoke([13,1,0], &[&[4]]).is_empty());
    assert_eq!(invoke([14,0,0], &[&16384u32.to_le_bytes(), &[0;128]]).len(), 256);
    assert!(invoke([14,0,0], &[&16384u32.to_le_bytes(), &[0;127]]).is_empty());
    let frame = [4,0,8,0,0,0,0,0,0,0,42,12,0,0];
    assert_eq!(invoke([11,0,0], &[&frame]), [1,0,42,0,0,0,0,0,0,0,6]);
    assert!(invoke([11,0,0], &[&frame[..frame.len()-1]]).is_empty());
    assert_eq!(invoke([12,0,0], &[&42i64.to_be_bytes(), &[4]]), [0,42,0,0,0,0,0,0,0]);
    assert!(invoke([12,0,0], &[&[0], &[4]]).is_empty());
    assert_eq!(invoke([11,0,0], &[]), [1]);
    let large = vec![0xab;1024];
    assert_eq!(invoke([12,0,0], &[&large, &[7]]), large);
    let ids = [10u64.to_le_bytes(), 90u64.to_le_bytes()].concat();
    let expected = [
        10u64.to_le_bytes(),
        65535u64.to_le_bytes(),
        90u64.to_le_bytes(),
        65536u64.to_le_bytes(),
    ]
    .concat();
    assert_eq!(
        invoke([8, 0, 0], &[&ids, &65535u32.to_le_bytes()]),
        expected
    );
    assert!(invoke([8, 0, 0], &[&ids, &65536u32.to_le_bytes()]).is_empty());
    // Reversed edges require multiple passes; a disconnected cycle stays pruned.
    let edges = [0, 2, 0, 3, 0, 1, 0, 2, 0, 4, 0, 5, 0, 5, 0, 4, 0, 3, 0, 1];
    assert_eq!(invoke([9, 0, 0], &[&edges, &[0, 5, 0, 1]]), [1, 1, 1, 0, 0]);
    assert!(invoke([9, 0, 0], &[&edges, &[0, 4, 0, 1]]).is_empty());
    assert!(invoke([9, 0, 0], &[&edges[..19], &[0, 5, 0, 1]]).is_empty());
    let key = [1, b'f', 2, 0, 2];
    let mut symbols = key.to_vec();
    symbols.extend_from_slice(&42u64.to_le_bytes());
    assert_eq!(invoke([10, 0, 0], &[&symbols, &key]), 42u64.to_le_bytes());
    assert!(invoke([10, 0, 0], &[&symbols, &[1, b'f', 2, 0, 1]]).is_empty());
    assert!(invoke([10, 0, 0], &[&symbols[..symbols.len() - 1], &key]).is_empty());
    assert!(invoke([10, 0, 0], &[&[symbols.clone(), symbols].concat(), &key]).is_empty());
    let old = 42u64.to_le_bytes();
    let new = 253u64.to_le_bytes();
    let mapping = [old, new].concat();
    let mut body = vec![3];
    body.extend_from_slice(&old);
    body.extend_from_slice(&[0, 1, 0]);
    body.extend_from_slice(&old);
    let mut expected = body.clone();
    expected[1..9].copy_from_slice(&new);
    assert_eq!(invoke([7, 0, 0], &[&body, &mapping]), expected);
    assert!(invoke([7, 0, 0], &[&body, &mapping[..15]]).is_empty());
    assert!(invoke([7, 0, 0], &[&body[..body.len() - 1], &mapping]).is_empty());
    assert!(invoke([7, 0, 0], &[&body, &[1; 16]]).is_empty());
    let pkg = fs::read(&bpk).unwrap();
    assert_eq!(invoke([17,0,0], &[&pkg,b"answer"]), [1,1,0]);
    assert!(invoke([17,0,0], &[&pkg,b"absent"]).is_empty());
    assert!(invoke([17,0,0], &[&pkg[..20],b"answer"]).is_empty());
    let mut invalid = pkg.clone();
    invalid[12] = 1;
    assert!(invoke([17,0,0], &[&invalid,b"answer"]).is_empty());
    let mixed = compiler::compile_package(&compiler::check_source(
        "pub fn f(a:Bytes,b:Bool,c:Int)->Bytes{if b{a}else{byte_push(a,c)}} pub fn g()->Bool{true} fn main()->Int{0}"
    )?)?;
    let imports = compiler::compile_package(&compiler::check_source(
        "import alpha.a()->Int; import beta.b(x:Int)->Int; pub fn run()->Int{beta.b(alpha.a())} fn main()->Int{0}"
    )?)?;
    assert_eq!(invoke([19,0,0], &[&imports]), b"\x01\x05alpha\x04beta");
    assert_eq!(invoke([19,0,0], &[&mixed]), b"\x01");
    let raw_imports=invoke([22,0,0], &[&imports,&[1]]);
    assert_eq!(raw_imports[0],1);
    assert!(raw_imports.windows(6).any(|w|w==b"\x05alpha"));
    assert!(raw_imports.windows(5).any(|w|w==b"\x04beta"));
    assert_eq!(invoke([22,0,0], &[&mixed,&[1]]),[1]);
    assert!(invoke([22,0,0], &[&imports[..20],&[1]]).is_empty());
    let ranges = invoke([22,0,0], &[&mixed]);
    assert_eq!(ranges.len(),17);
    assert_eq!(ranges[0],1);
    let span = |r:&[u8],i|u16::from_be_bytes([r[i],r[i+1]]) as usize;
    let mut previous = 0;
    for r in ranges[1..].chunks_exact(8) {
        let (h,e,b,z)=(span(r,0),span(r,2),span(r,4),span(r,6));
        assert!(h>=20 && h+10<=e && e<=b && b<z && z<=mixed.len());
        if previous!=0 { assert_eq!(previous,b); }
        previous=z;
        assert_eq!(invoke([20,0,0], &[&mixed[b..z]]),[1]);
    }
    assert!(invoke([22,0,0], &[&mixed[..mixed.len()-1]]).is_empty());
    assert!(invoke([22,0,0], &[b"invalid"]).is_empty());
    let symbols = invoke([21,0,0], &[&mixed]);
    assert_eq!(symbols[0],1);
    let key = [1,b'f',4,2,1,0,2];
    assert_eq!(invoke([10,0,0], &[&symbols[1..],&key]).len(),8);
    assert!(invoke([21,0,0], &[&mixed[..20]]).is_empty());
    assert!(invoke([21,0,0], &[b"invalid"]).is_empty());
    assert!(invoke([19,0,0], &[&imports[..20]]).is_empty());
    assert!(invoke([19,0,0], &[b"invalid"]).is_empty());
    let request = invoke([17,0,0], &[&mixed,b"f"]);
    assert_eq!(request[0],2);
    assert_eq!(&request[2..], &[2,1,0,2]);
    let request = invoke([17,0,0], &[&mixed,b"g"]);
    assert_eq!(request[0],2);
    assert_eq!(&request[2..], &[1]);

    assert!(invoke([5, 1, 0], &[&pkg, &[0], &[0, 0, 255]]).is_empty());
    assert!(invoke([5, 1, 2], &[&pkg, &[0], &[]]).is_empty());
    assert!(invoke([5, 1, 0], &[&[], &[0], &[]]).is_empty());
    let image = root.join("sample.image");
    bootstrap::emit_with_standalone_emitter(&emitter, &root, &bpk, "answer", &image)?;
    let app = root.join("sample.native");
    binary_grammar_exp::macho_exit::write_executable(&image, &app)?;
    fs::remove_dir_all(&third).unwrap();
    fs::remove_file(bpk).unwrap();
    fs::remove_file(image).unwrap();
    assert_eq!(
        Command::new(app).env_clear().status().unwrap().code(),
        Some(42)
    );
    Ok(())
}

#[test]
#[ignore = "standalone self-hosting research: BEMIT17 exceeds the 512 KiB ARM64 unit budget; run explicitly"]
fn oversized_linked_emitter_runs_with_function_windows() -> Result<(), String> {
    let root = std::env::temp_dir().join(format!(
        "bina-large-emitter-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
    ));
    fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let _cleanup = Cleanup(root.clone());
    let sources = root.join("src");
    fs::create_dir(&sources).unwrap();
    let canonical = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    for entry in fs::read_dir(canonical).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file() {
            fs::copy(entry.path(), sources.join(entry.file_name())).unwrap();
        }
    }

    // Reproduce the real 65,597-byte linked emitter from the batch
    // rollout: keep the same arithmetic, but use its original unrolled
    // header helper. The previous seed export path rejected this fixture.
    let header_path = sources.join("macho_header.bina");
    let header = fs::read_to_string(&header_path).unwrap();
    let (_, remainder) = header.split_once("fn le32").unwrap();
    let mut original = String::from("fn div256(n:Int)->Int {\n");
    for bit in (0..12).rev() {
        let prev = if bit == 11 { "0".into() } else { format!("q{}", bit + 1) };
        let step = 1 << bit;
        original.push_str(&format!(
            "    let q{bit}:Int=if n>=({prev}+{step})*256 {{ {prev}+{step} }} else {{ {prev} }};\n"
        ));
    }
    original.push_str("    q0\n}\nfn le32");
    fs::write(header_path, original + remainder).unwrap();

    let seed = root.join("seed");
    let emitter_seed = root.join("seed-emitter");
    let compiler = root.join("compiler.native");
    let executable = root.join("emitter.native");
    bootstrap::build_compiler(&sources, &seed, bootstrap::BootstrapMode::Seed)?;
    bootstrap::build_emitter(&sources, &seed, &emitter_seed)?;
    bootstrap::build_native_pipeline(
        &seed, &emitter_seed, &root, &sources.join("compile_pipeline.bina"), &compiler,
    )?;
    bootstrap::build_standalone_emitter(
        &emitter_seed, &compiler, &sources.join("native_emitter_dispatch.bina"),
        &root, &executable,
    )?;

    let next = root.join("next");
    fs::remove_dir_all(&seed).unwrap();
    fs::remove_dir_all(&emitter_seed).unwrap();
    if std::env::var_os("BINA_VERIFY_RUST_FREE").is_some() {
        return verify_rust_free_rebuild(&root,&sources,&compiler,&executable);
    }
    let staged = root.join("phase-work");
    let ready = staged.join("ready");
    fs::create_dir(&staged).unwrap();
    fs::create_dir(&ready).unwrap();
    let phase = |code: u8| Command::new(env!("CARGO_BIN_EXE_bina"))
        .args(["bootstrap-standalone-phase", "--trust-native"])
        .arg(&sources).arg(&compiler).arg(&executable).arg(&staged).arg(code.to_string())
        .output().unwrap();
    let out_of_order = phase(4);
    assert!(!out_of_order.status.success());
    assert!(String::from_utf8_lossy(&out_of_order.stderr).contains("missing linked unit"));
    assert!(!ready.join("emitter.native").exists());
    let run = |worker: &Path, output: &Path| Command::new(&executable)
        .arg("rebuild-phases").arg(worker).arg(&sources).arg(&compiler).arg(&staged)
        .arg(output).stdin(Stdio::null()).output().unwrap();
    assert!(!run(&root.join("missing-phase-worker"), &next).status.success());
    assert!(!next.exists());
    assert_eq!(fs::read_dir(&ready).unwrap().count(), 0);
    let result = run(Path::new(env!("CARGO_BIN_EXE_bina")), &next);
    assert!(result.status.success(), "native phase supervisor: {}", String::from_utf8_lossy(&result.stderr));
    assert!(!ready.exists());
    assert_eq!(fs::read(next.join("compiler.native")).unwrap(), fs::read(&compiler).unwrap());
    assert_eq!(fs::read(next.join("emitter.native")).unwrap(), fs::read(&executable).unwrap());
    let executable = next.join("emitter.native");

    let call = |opcode: [u8; 3], args: &[&[u8]]| {
        let mut child = Command::new(&executable).env_clear().current_dir(&root)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut frame = Vec::new();
        for field in std::iter::once(&opcode[..]).chain(args.iter().copied())
            .chain(std::iter::repeat(&[][..])).take(5)
        {
            frame.extend_from_slice(&(field.len() as u64).to_le_bytes());
            frame.extend_from_slice(field);
        }
        child.stdin.take().unwrap().write_all(&frame).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        out.stdout
    };
    assert!(call([6, 0, 0], &[]).starts_with(b"BEMIT17"));
    let unit = staged.join("emitter.bpk");
    let linked = fs::read(&unit).unwrap();
    assert!(linked.len() > 65_534);
    let scan_file = |path: &Path, offset:u64, mode:u8| {
        let mut child = Command::new(&executable).arg("scan-linked-window").arg(path)
            .env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let data=[offset.to_le_bytes().as_slice(),&[mode]].concat();
        let sent=child.stdin.take().unwrap().write_all(&data);
        let output=child.wait_with_output().unwrap();
        if output.status.success() {sent.unwrap();}
        output
    };
    let head = scan_file(&unit,0,3);
    assert!(head.status.success(), "native file directory scan: {}", head.status);
    assert_eq!(head.stdout,call([22,0,0], &[&linked[..65_533],&[3]]));
    let start=u16::from_be_bytes(head.stdout[1..3].try_into().unwrap()) as usize;
    let native=scan_file(&unit,start as u64,2);
    assert!(native.status.success(), "native file body scan: {}", native.status);
    assert_eq!(native.stdout,call([22,0,0], &[&linked[start..(start+65_533).min(linked.len())],&[2]]));
    assert!(native.stdout.len()>1);
    let beyond=scan_file(&unit,linked.len() as u64,2);
    assert!(!beyond.status.success() && beyond.stdout.is_empty());
    let invalid=scan_file(&unit,0,9);
    assert!(!invalid.status.success() && invalid.stdout.is_empty());
    let directory=scan_file(&root,0,3);
    assert!(!directory.status.success() && directory.stdout.is_empty());

    let page: Vec<_> = (0..4096).map(|i| (i * 137) as u8).collect();
    assert_eq!(call([18, 0, 0], &[&page[..2004], &page[2004..]]), page);
    let layout = call([13, 1, 0], &[&4u32.to_le_bytes()]);
    assert_eq!(layout.len(), 2036);
    assert_eq!(&layout[layout.len() - 8..], b"BINAWR05");
    Ok(())
}
