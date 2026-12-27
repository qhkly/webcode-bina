//! Bina CLI: file I/O and native toolchain adapter.
use binary_core::NodeId;
use binary_grammar_exp::{compiler, editor, grammar::FactSpec, packages, persist, semantics};
use binary_storage::Store;
use std::io::Read;
use std::{env, fs, path::Path, process::Command};
type R<T> = Result<T, String>;
fn main() -> std::process::ExitCode {
    match cli() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bina: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
// The local checked-IR loader uses the decoder's existing 64 MiB bound.
// Native .bpk formats are rejected by load_compiled_package; no native process
// launch, filesystem/graph capability or dependency-store link is involved.
fn run_local_checked_package(path: &Path, explicit: bool) -> R<()> {
    const MAX_CHECKED_PACKAGE: u64 = 64 * 1024 * 1024;
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_CHECKED_PACKAGE {
        return Err("invalid or oversized local checked package".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("expected regular checked package".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_CHECKED_PACKAGE + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_CHECKED_PACKAGE {
        return Err("local checked package exceeds loader budget".into());
    }
    println!("{}", binary_grammar_exp::collections::run_compiled(&bytes, explicit)?);
    Ok(())
}

fn load_io_package(path:&Path)->R<compiler::Program>{
    if !fs::metadata(path).map_err(|e|e.to_string())?.is_file() {
        return Err("expected regular checked package".into());
    }
    let file = fs::File::open(path).map_err(|e|e.to_string())?;
    if !file.metadata().map_err(|e|e.to_string())?.is_file() {
        return Err("expected regular checked package".into());
    }
    let mut data = Vec::new();
    file.take(1024*1024+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len() > 1024*1024 { return Err("checked package exceeds IO loader budget".into()); }
    compiler::load_compiled_package(&data)
}

fn cli() -> R<()> {
    let a: Vec<_> = env::args().skip(1).collect();
    if a.len() < 2 {
        return Err("usage: bina check|run|graph|build <file.bina|file.wml|file.bnet|store-dir> [output]; bina run <checked.bpk>; bina store <file.bina|file.wml> <new-dir>; bina store-file <program> <new.bnet>; bina inspect <store-dir|file.bnet>; bina propose-int <store-dir> <statement-id> <expected-object-id> <value> <new-dir>; bina check-json <source.bina|source.bpl>; bina run-collections <source.bina|checked.bpk>; bina run-stdio <checked-program.bpk>; bina app <declaration.bapp> <store-dir> <operation> [inputs]".into());
    }
    if matches!(a[0].as_str(), "run" | "run-collections") && a.len()==2
        && Path::new(&a[1]).extension().and_then(|x|x.to_str())==Some("bpk") {
        return run_local_checked_package(Path::new(&a[1]), a[0]=="run-collections");
    }
    if a[0] == "run-collections" {
        if a.len()!=2 || Path::new(&a[1]).extension().and_then(|x|x.to_str())!=Some("bina") {
            return Err("usage: bina run-collections <source.bina|checked.bpk>".into());
        }
        let mut bytes=Vec::new();
        fs::File::open(&a[1]).map_err(|e|e.to_string())?
            .take((compiler::MAX_SOURCE_BYTES+1) as u64).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
        if bytes.len()>compiler::MAX_SOURCE_BYTES {return Err("source too large".into());}
        let source=String::from_utf8(bytes).map_err(|_|"source must be UTF-8")?;
        println!("{}",binary_grammar_exp::collections::run_source(&source,&a[1])?);
        return Ok(());
    }
    #[cfg(any(target_os="macos",target_os="linux"))]
    if a[0] == "app-serve-local" {
        let [_, declaration,dir,socket,operations @ ..]=a.as_slice() else{return Err("usage: bina app-serve-local <declaration> <store> <private-socket> <readonly-operation>...".into());};
        return binary_grammar_exp::app::local_service::serve(Path::new(declaration),Path::new(dir),Path::new(socket),operations);
    }
    #[cfg(any(target_os="macos",target_os="linux"))]
    if a[0] == "app-query-local" {
        let [_,socket,words @ ..]=a.as_slice() else{return Err("usage: bina app-query-local <private-socket> <operation> [inputs]".into());};
        println!("{}",binary_grammar_exp::app::local_service::query(Path::new(socket),words)?);return Ok(());
    }
    if a[0] == "app-interface-publication" {
        let [_,declaration,dir]=a.as_slice() else{return Err("usage: bina app-interface-publication <declaration> <store>".into());};
        println!("{}",binary_grammar_exp::app::publication::status(Path::new(declaration),Path::new(dir))?);return Ok(());
    }
    if a[0] == "app-interface-publish" {
        let [_,declaration,dir,expected,ops @ ..]=a.as_slice() else{return Err("usage: bina app-interface-publish <declaration> <store> <expected-epoch> [readonly-operation...]".into());};
        let epoch=expected.parse::<u64>().map_err(|_|"invalid publication epoch")?;
        println!("{}",binary_grammar_exp::app::publication::publish(Path::new(declaration),Path::new(dir),epoch,ops)?);return Ok(());
    }
    if a[0] == "app-serve-http-local" {
        let [_,declaration,dir,port,operations @ ..]=a.as_slice() else{return Err("usage: bina app-serve-http-local <declaration> <store> <loopback-port> <readonly-operation>...".into());};
        let port=port.parse::<u16>().map_err(|_|"invalid loopback port")?;
        return binary_grammar_exp::app::http_service::serve(Path::new(declaration),Path::new(dir),port,operations);
    }
    if a[0] == "app-serve-http-command-pilot" {
        let [_,declaration,dir,port,command,reads @ ..]=a.as_slice() else{return Err("usage: bina app-serve-http-command-pilot <declaration> <store> <loopback-port> <declared-command> <readonly-operation>...".into());};
        let port=port.parse::<u16>().map_err(|_|"invalid loopback port")?;
        return binary_grammar_exp::app::http_service::serve_command_pilot(Path::new(declaration),Path::new(dir),port,command,reads);
    }
    if a[0] == "app-session" {
        let (declaration,dir,shadow,hot,cache,compile)=match a.as_slice(){
            [_,declaration,dir]=>(declaration,dir,false,false,false,false),
            [_,declaration,dir,flag]if flag=="--native-shadow"=>(declaration,dir,true,false,false,true),
            [_,declaration,dir,flag]if flag=="--native-hot"=>(declaration,dir,false,true,false,true),
            [_,declaration,dir,flag]if flag=="--native-hot-cache"=>(declaration,dir,false,true,true,true),
            [_,declaration,dir,flag]if flag=="--native-hot-cache-load"=>(declaration,dir,false,true,true,false),
            _=>return Err("usage: bina app-session <declaration.bapp> <store-dir> [--native-shadow|--native-hot|--native-hot-cache|--native-hot-cache-load]".into()),
        };
        binary_grammar_exp::app::run_session_with_native_cache(Path::new(declaration),Path::new(dir),std::io::stdin().lock(),std::io::stdout().lock(),shadow,hot,cache,compile)?;
        return Ok(());
    }
    if a[0] == "app-evolve" {
        let (old,new,dir,shared)=match a.as_slice(){
            [_,old,new,dir]=>(old,new,dir,false),
            [_,old,new,dir,flag] if flag=="--shared-defaults"=>(old,new,dir,true),
            _=>return Err("usage: bina app-evolve <old.bapp> <new.bapp> <store-dir> [--shared-defaults]".into()),
        };
        println!("{}", binary_grammar_exp::app::evolve_cli_with_defaults(Path::new(old),Path::new(new),Path::new(dir),shared)?);
        return Ok(());
    }
    if a[0] == "app-current" {
        let [_,dir,operation,tail @ ..]=a.as_slice() else {
            return Err("usage: bina app-current <store-dir> <operation> [--raw-text] <declaration.bapp>... -- [inputs]".into());
        };
        let split=tail.iter().position(|s|s=="--").ok_or("app-current requires -- before inputs")?;
        let raw_text=tail.first().is_some_and(|arg|arg=="--raw-text");
        let declarations=tail[usize::from(raw_text)..split].iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
        println!("{}",binary_grammar_exp::app::run_current_cli(&declarations,Path::new(dir),operation,&tail[split+1..],raw_text)?);
        return Ok(());
    }
    if a[0] == "app" {
        let [_, declaration, dir, operation, args @ ..] = a.as_slice() else {
            return Err("usage: bina app <declaration.bapp> <store-dir> <operation> [inputs]".into());
        };
        println!("{}", binary_grammar_exp::app::run_cli(Path::new(declaration), Path::new(dir), operation, args)?);
        return Ok(());
    }
    if a[0] == "check-json" {
        if a.len() != 2 {return Err("usage: bina check-json <source.bina|source.bpl>".into());}
        return check_json(&a[1]);
    }
    if a[0] == "network-diff" {
        if a.len()!=7 {return Err("usage: bina network-diff <before.bnet> <after.bnet> <before-sha|-> <after-sha|-> <offset> <limit>".into());}
        let offset=a[5].parse::<u64>().map_err(|_|"invalid diff offset")?;
        let limit=a[6].parse::<usize>().map_err(|_|"invalid diff limit")?;
        return network_diff(Path::new(&a[1]),Path::new(&a[2]),&a[3],&a[4],offset,limit);
    }
    if matches!(a[0].as_str(), "network-stats" | "profile-run" | "profile-system") && a.len() == 2 {
        return observe_network(Path::new(&a[1]), a[0] != "network-stats", a[0] == "profile-system");
    }
    if a[0] == "bootstrap-seed" || a[0] == "bootstrap-rebuild" {
        use binary_grammar_exp::bootstrap::{build_compiler, BootstrapMode};
        match a.as_slice() {
            [cmd, sources, output] if cmd == "bootstrap-seed" => {
                build_compiler(Path::new(sources), Path::new(output), BootstrapMode::Seed)?;
            }
            [cmd, sources, previous, output] if cmd == "bootstrap-rebuild" => {
                build_compiler(Path::new(sources), Path::new(output), BootstrapMode::Rebuild(Path::new(previous)))?;
            }
            _ => return Err("usage: bina bootstrap-seed <source-dir> <new-dir>; bina bootstrap-rebuild <source-dir> <previous-dir> <new-dir>".into()),
        }
        println!("built checked compiler {}", a.last().unwrap());
        return Ok(());
    }
    if a[0] == "bootstrap-emitter" {
        let [_, sources, previous, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-emitter <source-dir> <compiler-dir> <new-dir>".into());
        };
        binary_grammar_exp::bootstrap::build_emitter(
            Path::new(sources), Path::new(previous), Path::new(output),
        )?;
        println!("built checked emitter {output}");
        return Ok(());
    }
    if a[0] == "bootstrap-native-rebuild" {
        let [_, sources, compiler, emitter, scratch, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-rebuild <source-dir> <compiler-dir> <emitter-dir> <scratch-dir> <new-generation-dir>".into());
        };
        binary_grammar_exp::bootstrap::rebuild_native(
            Path::new(sources), Path::new(compiler), Path::new(emitter),
            Path::new(scratch), Path::new(output),
        )?;
        println!("built native compiler and emitter generation {output}");
        return Ok(());
    }
    if a[0] == "bootstrap-native-prepare" {
        let [_, compiler, emitter, scratch, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-prepare <compiler-dir> <emitter-dir> <scratch-dir> <new-bundle-dir>".into());
        };
        binary_grammar_exp::bootstrap::prepare_native(
            Path::new(compiler), Path::new(emitter), Path::new(scratch), Path::new(output),
        )?;
        println!("prepared native compiler {output}");
        return Ok(());
    }
    if a[0] == "bootstrap-native-pipeline-rebuild" {
        let [_, trust, sources, previous, scratch, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-pipeline-rebuild --trust-native <sources-dir> <previous-executable> <scratch-dir> <new-executable>".into());
        };
        if trust != "--trust-native" {return Err("only trusted local compiler executables may be run".into());}
        binary_grammar_exp::bootstrap::rebuild_native_pipeline(Path::new(sources), Path::new(previous), Path::new(scratch), Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-standalone-phase" {
        let [_, trust, sources, compiler, emitter, workspace, phase] = a.as_slice() else {
            return Err("usage: bina bootstrap-standalone-phase --trust-native <sources-dir> <compiler-native> <emitter-native> <workspace-dir> <phase:1..4>".into());
        };
        if trust != "--trust-native" {return Err("only trusted local executables may be run".into());}
        let phase = phase.parse::<u8>().map_err(|_| "invalid standalone rebuild phase")?;
        binary_grammar_exp::bootstrap::apply_standalone_rebuild_phase(
            Path::new(sources), Path::new(compiler), Path::new(emitter), Path::new(workspace), phase,
        )?;
        return Ok(());
    }
    if a[0] == "bootstrap-standalone-rebuild" {
        let mut args = a.as_slice();
        let require_native_plan = args.last().is_some_and(|arg| arg == "--require-native-plan");
        let require_native_link = args.last().is_some_and(|arg| arg == "--require-native-link");
        if require_native_link || require_native_plan { args = &args[..args.len()-1]; }
        let [_, trust, sources, compiler, emitter, scratch, output] = args else {
            return Err("usage: bina bootstrap-standalone-rebuild --trust-native <sources-dir> <compiler-native> <emitter-native> <scratch-dir> <new-directory> [--require-native-link|--require-native-plan]".into());
        };
        if trust != "--trust-native" {return Err("only trusted local executables may be run".into());}
        if require_native_plan {
            let worker = std::env::current_exe().map_err(|e| e.to_string())?;
            return binary_grammar_exp::bootstrap::rebuild_standalone_toolchain_supervised(
                Path::new(sources), Path::new(compiler), Path::new(emitter), Path::new(scratch),
                Path::new(output), &worker,
            );
        }
        let rebuild = if require_native_link {
            binary_grammar_exp::bootstrap::rebuild_standalone_toolchain_native_link
        } else {
            binary_grammar_exp::bootstrap::rebuild_standalone_toolchain
        };
        rebuild(Path::new(sources),Path::new(compiler),Path::new(emitter),Path::new(scratch),Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-standalone-emitter" {
        let [_, trust, emitter, compiler, source, scratch, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-standalone-emitter --trust-native <emitter-dir> <compiler-native> <controller.bina> <scratch-dir> <new-executable>".into());
        };
        if trust != "--trust-native" {return Err("only trusted local executables may be run".into());}
        binary_grammar_exp::bootstrap::build_standalone_emitter(Path::new(emitter),Path::new(compiler),Path::new(source),Path::new(scratch),Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-standalone-emit" {
        let [_, trust, emitter, scratch, input, export, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-standalone-emit --trust-native <emitter-native> <scratch-dir> <input.bpk> <export> <new.image>".into());
        };
        if trust != "--trust-native" {return Err("only trusted local executables may be run".into());}
        binary_grammar_exp::bootstrap::emit_with_standalone_emitter(Path::new(emitter),Path::new(scratch),Path::new(input),export,Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-native-pipeline" {
        let [_, compiler, emitter, scratch, source, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-pipeline <compiler-dir> <emitter-dir> <scratch-dir> <pipeline.bina> <new-executable>".into());
        };
        binary_grammar_exp::bootstrap::build_native_pipeline(Path::new(compiler), Path::new(emitter), Path::new(scratch), Path::new(source), Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-native-compile-stages" {
        let [_, trust, image, scratch, input, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-compile-stages --trust-native <compiler.image> <scratch-dir> <source.bina> <new.bpk>".into());
        };
        if trust != "--trust-native" { return Err("only trusted local compiler images may be executed".into()); }
        binary_grammar_exp::bootstrap::compile_standalone_stages_file(Path::new(image), Path::new(scratch), Path::new(input), Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-native-compile-prepared" {
        let [_, trust, compiler, bundle, scratch, input, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-compile-prepared --trust-native <compiler-dir> <bundle-dir> <scratch-dir> <source.bina> <new.bpk>".into());
        };
        if trust != "--trust-native" {
            return Err("prepared native executable requires --trust-native; use only a trusted local bundle".into());
        }
        binary_grammar_exp::bootstrap::compile_prepared_file(
            Path::new(compiler), Path::new(bundle), Path::new(scratch),
            Path::new(input), Path::new(output),
        )?;
        println!("compiled prepared native checked package {output}");
        return Ok(());
    }
    if a[0] == "bootstrap-native-app-executable" {
        let (trust, input, output, sha256_image) = match a.as_slice() {
            [_, trust, input, output] => (trust, input, output, None),
            [_, trust, input, output, flag, image] if flag == "--sha256-image" =>
                (trust, input, output, Some(Path::new(image))),
            _ => return Err("usage: bina bootstrap-native-app-executable --trust-native <input.image> <new-executable> [--sha256-image <trusted-sha256.image>]".into()),
        };
        if trust != "--trust-native" {
            return Err("executable requires --trust-native; only use trusted local images".into());
        }
        binary_grammar_exp::macho_exit::write_executable_with(Path::new(input), Path::new(output), sha256_image)?;
        println!("built macOS ARM64 executable {output}");
        return Ok(());
    }
    if a[0] == "bootstrap-native-macho-policy-image" {
        let [_, emitter, scratch, input, kind, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-macho-policy-image <emitter-dir> <scratch-dir> <policy.bpk> <header|signature> <new.image>".into());
        };
        binary_grammar_exp::bootstrap::build_native_macho_policy_image(Path::new(emitter), Path::new(scratch), Path::new(input), kind, Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-native-app-executable-full-native" {
        let [_, trust, input, output, sha, header, signature] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-app-executable-full-native --trust-native <input.image> <new-executable> <sha256.image> <header.image> <signature.image>".into());
        };
        if trust != "--trust-native" { return Err("only trusted local images may be executed".into()); }
        binary_grammar_exp::macho_exit::write_executable_with_policies(Path::new(input), Path::new(output), Some(Path::new(sha)), Some((Path::new(header), Path::new(signature))))?;
        return Ok(());
    }
    if a[0] == "bootstrap-native-sha256-image" {
        let [_, emitter, scratch, input, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-sha256-image <emitter-dir> <scratch-dir> <sha256.bpk> <new.image>".into());
        };
        binary_grammar_exp::bootstrap::build_native_sha256_image(
            Path::new(emitter), Path::new(scratch), Path::new(input), Path::new(output),
        )?;
        println!("built trusted native SHA-256 image {output}");
        return Ok(());
    }
    if a[0] == "bootstrap-native-app-image" {
        let [_, emitter, scratch, input, export, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-app-image <emitter-dir> <scratch-dir> <input.bpk> <export> <new.image>".into());
        };
        binary_grammar_exp::bootstrap::build_native_application_image(
            Path::new(emitter), Path::new(scratch), Path::new(input), export, Path::new(output),
        )?;
        println!("built trusted native application image {output}");
        return Ok(());
    }
    if a[0] == "bootstrap-native-protocol-image" {
        let [_, emitter, scratch, input, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-protocol-image <emitter-dir> <scratch-dir> <policy.bpk> <new.image>".into());
        };
        binary_grammar_exp::bootstrap::build_native_protocol_image(Path::new(emitter), Path::new(scratch), Path::new(input), Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-native-metadata-image" {
        let [_, emitter, scratch, input, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-metadata-image <emitter-dir> <scratch-dir> <policy.bpk> <new.image>".into());
        };
        binary_grammar_exp::bootstrap::build_native_metadata_image(Path::new(emitter), Path::new(scratch), Path::new(input), Path::new(output))?;
        return Ok(());
    }
    if a[0] == "bootstrap-native-compile" {
        let [_, compiler, emitter, scratch, input, output] = a.as_slice() else {
            return Err("usage: bina bootstrap-native-compile <compiler-dir> <emitter-dir> <scratch-dir> <source.bina> <new.bpk>".into());
        };
        binary_grammar_exp::bootstrap::compile_native_file(
            Path::new(compiler), Path::new(emitter), Path::new(scratch),
            Path::new(input), Path::new(output),
        )?;
        println!("compiled native checked package {output}");
        return Ok(());
    }
    if a[0] == "run-stdio" {
        use std::io::IsTerminal;
        if a.len()!=2 {return Err("usage: bina run-stdio <checked-program.bpk>".into());}
        let program=load_io_package(Path::new(&a[1]))?;
        let stdin=std::io::stdin(); let stdout=std::io::stdout();
        let terminal=stdin.is_terminal();
        if terminal && program.imports().iter().any(|i|i.alias=="io" && matches!(i.name.as_str(),"read"|"read_int")){
            return Err("run-stdio input requires a noninteractive pipe or redirected stdin".into());
        }
        let mut input=stdin.lock();let mut output=stdout.lock();
        let grant=if terminal {None} else {Some(&mut input as &mut dyn Read)};
        // No println of the returned Val: stdout is guest bytes only.
        binary_grammar_exp::host_io::run_stdio(&program,grant,&mut output)?;
        return Ok(());
    }
    if a[0] == "run-io" {
        if a.len() != 4 {
            return Err("usage: bina run-io <program.bpk> <input-file> <new-output-file>".into());
        }
        let program=load_io_package(Path::new(&a[1]))?;
        let value = binary_grammar_exp::host_io::run_io_file(&program,Path::new(&a[2]),Path::new(&a[3]))?;
        println!("{value}");
        return Ok(());
    }
    if a[0] == "package-compile-direct" {
        if a.len() != 6 {
            return Err("usage: bina package-compile-direct <cache> <lock> <compiler-alias> <source.bina> <new.bpk>".into());
        }
        let lock = packages::PackageLock::read(Path::new(&a[2]))?;
        let mut store = packages::PackageStore::open(Path::new(&a[1]))?;
        let policy = store.link(&lock, None, &a[3])?;
        binary_grammar_exp::host_io::compile_direct_file(&policy, Path::new(&a[4]), Path::new(&a[5]))?;
        println!("compiled checked package {}", a[5]);
        return Ok(());
    }
    if a[0].starts_with("package-") {
        return package_cli(&a);
    }
    let path = Path::new(&a[1]);
    let is_network_file = path.extension().and_then(|e| e.to_str()) == Some("bnet");
    if a[0] == "edit-session" && a.len() == 2 {
        return edit_session(path);
    }
    let snapshot_mode = matches!(a[0].as_str(), "inspect-snapshot" | "commit-int");
    let snapshot = if snapshot_mode {
        if !is_network_file {
            return Err("snapshot commands require .bnet".into());
        }
        let mut bytes = Vec::new();
        std::io::stdin()
            .take(64 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 64 * 1024 * 1024 {
            return Err("snapshot too large".into());
        }
        Some(bytes)
    } else {
        None
    };
    let mut world = if let Some(bytes) = &snapshot {
        let store = Store::from_checkpoint(bytes).map_err(|e| e.to_string())?;
        persist::load(&store).map_err(|e| e.to_string())?
    } else if is_network_file {
        let store = Store::open_final_state(path).map_err(|e| e.to_string())?;
        persist::load(&store).map_err(|e| e.to_string())?
    } else if path.is_dir() {
        let s = Store::open(path).map_err(|e| format!("{e:?}"))?;
        persist::load(&s).map_err(|e| format!("{e:?}"))?
    } else {
        let s = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let s = if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("bina" | "bpl")
        ) {
            if a[0]=="run" && a.len()==2 {
                println!("{}",binary_grammar_exp::collections::run_source_auto(&s,&a[1])?);
                return Ok(());
            }
            if a[0] == "check" && a.len() == 2 {
                let checked = compiler::check_source_diagnostic(&s).map_err(|d| {
                    match d.span {
                        Some(span) => format!(
                            "{}\n  --> {}:{}:{}", d.message, path.display(),
                            span.start_line, span.start_column
                        ),
                        None => d.message,
                    }
                })?;
                print_checked_type(&checked);
                return Ok(());
            }
            compiler::source_to_graph(&s)?
        } else {
            s
        };
        compiler::parse_graph(&s)?
    };
    let expr = compiler::check_world(&world)?;
    match a[0].as_str() {
        "debug-session" | "debug-session-v2" if a.len() == 2 => {
            debug_session(&expr, a[0] == "debug-session-v2")?;
        }

        "graph"
            if a.len() == 2
                && matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("bina" | "bpl")
                ) =>
        {
            print!(
                "{}",
                compiler::source_to_graph(&fs::read_to_string(path).map_err(|e| e.to_string())?)?
            );
        }
        "inspect" | "inspect-snapshot" if a.len() == 2 && (path.is_dir() || is_network_file) => {
            let labels = world.label_bindings();
            let mut statements = world.all_statements();
            statements.sort();
            println!(
                "nodes={} links={}",
                world.graph.node_count(),
                world.graph.links().count()
            );
            for stmt in statements {
                if !semantics::is_current(&world, stmt) {
                    continue;
                }
                let f = world.cached_fact(stmt).map_err(|e| format!("{e:?}"))?;
                if !editor::plain(&f) {
                    continue;
                }
                let describe = |n: NodeId| {
                    let names = labels
                        .iter()
                        .filter(|(_, id)| *id == n)
                        .map(|(k, _)| k.as_str())
                        .collect::<Vec<_>>();
                    format!("{}:{:?}", n.0, names)
                };
                println!(
                    "fact {} {} {} {}",
                    stmt.0,
                    describe(f.subject),
                    describe(f.predicate),
                    describe(f.object)
                );
            }
        }
        "propose-int" | "commit-int"
            if (a[0] == "propose-int" && a.len() == 6 && (path.is_dir() || is_network_file))
                || (a[0] == "commit-int" && a.len() == 5 && is_network_file) =>
        {
            let statement = NodeId(a[2].parse().map_err(|_| "invalid statement id")?);
            let expected = NodeId(a[3].parse().map_err(|_| "invalid expected object id")?);
            let value: i64 = a[4].parse().map_err(|_| "invalid i64 literal")?;
            if a[0] == "commit-int" {
                let bytes = snapshot.as_ref().ok_or("missing base snapshot")?;
                let store = editor::replace_integer(bytes, statement, expected, value)?;
                store
                    .save_final_state_if_unchanged(path, Some(bytes))
                    .map_err(|e| e.to_string())?;
                println!("committed fact {}", statement.0);
                return Ok(());
            }
            let (f, new) = editor::prepare_integer(&mut world, statement, expected, value)?;
            world.forget(statement);
            let added = world
                .assert_fact_raw(FactSpec::new(f.subject, f.predicate, new).superseding(statement));
            compiler::check_world(&world)?;
            let dest = Path::new(&a[5]);
            if dest.extension().and_then(|e| e.to_str()) == Some("bnet") {
                let mut store = Store::in_memory();
                persist::install(&mut store, &world).map_err(|e| e.to_string())?;
                store
                    .save_final_state_if_unchanged(dest, None)
                    .map_err(|e| e.to_string())?;
            } else {
                fs::create_dir(dest).map_err(|e| e.to_string())?;
                let mut store = Store::open(dest).map_err(|e| format!("{e:?}"))?;
                persist::install(&mut store, &world).map_err(|e| format!("{e:?}"))?;
            }
            println!(
                "candidate checked: fact {} -> {}, subject {}, value {} -> {}",
                statement.0, added.0, f.subject.0, expected.0, new.0
            );
        }
        "check" if a.len() == 2 => print_checked_type(&expr),
        "run" if a.len() == 2 => println!("{}", expr.run()?),
        "store-file" if a.len() == 3 => {
            let dest = Path::new(&a[2]);
            if dest.extension().and_then(|e| e.to_str()) != Some("bnet") {
                return Err("final-state output must end in .bnet".into());
            }
            let mut store = Store::in_memory();
            persist::install(&mut store, &world).map_err(|e| e.to_string())?;
            store
                .save_final_state_if_unchanged(dest, None)
                .map_err(|e| e.to_string())?;
            println!("stored checked final-state graph");
        }
        "store" if a.len() == 3 && !path.is_dir() => {
            let dest = Path::new(&a[2]);
            fs::create_dir(dest).map_err(|e| e.to_string())?;
            let mut s = Store::open(dest).map_err(|e| format!("{e:?}"))?;
            persist::install(&mut s, &world).map_err(|e| format!("{e:?}"))?;
            println!("stored checked graph");
        }
        "build" if a.len() == 3 => {
            build_native(&expr, Path::new(&a[2]))?;
        }
        _ => return Err("invalid command or arguments".into()),
    }
    Ok(())
}

/// Local resident editor protocol; one bounded command per line.
/// Read one bounded snapshot and bind all reported metrics to its bytes.
fn read_network_snapshot(path: &Path) -> R<(Store, String, usize)> {
    use sha2::{Digest, Sha256};
    const MAX_SNAPSHOT: u64 = 64 * 1024 * 1024;
    if path.extension().and_then(|v| v.to_str()) != Some("bnet") {
        return Err("observation requires a saved .bnet snapshot".into());
    }
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_SNAPSHOT {
        return Err("invalid or oversized network snapshot".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(MAX_SNAPSHOT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_SNAPSHOT {
        return Err("network snapshot too large".into());
    }
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let store = Store::from_checkpoint(&bytes).map_err(|e| e.to_string())?;
    Ok((store, digest, bytes.len()))
}

/// Process-wide OS counters, sampled around interpreter evaluation.
/// Peak RSS is a process lifetime high-water mark, not an interval maximum.
#[derive(Clone, Copy)]
struct ProcessUsage {
    user_us: u64,
    system_us: u64,
    peak_rss_bytes: u64,
}
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn process_usage() -> R<ProcessUsage> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: getrusage writes a platform-defined rusage into valid,
    // aligned storage. Only read the initialized fields after success.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 {
        return Err(format!(
            "getrusage failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let usage = unsafe { usage.assume_init() };
    fn micros(value: libc::timeval) -> R<u64> {
        let seconds = u64::try_from(value.tv_sec).map_err(|_| "negative CPU seconds")?;
        let fraction = u64::try_from(value.tv_usec).map_err(|_| "negative CPU microseconds")?;
        if fraction >= 1_000_000 {
            return Err("invalid CPU microseconds".into());
        }
        seconds
            .checked_mul(1_000_000)
            .and_then(|n| n.checked_add(fraction))
            .ok_or_else(|| "CPU time overflow".into())
    }
    let rss = u64::try_from(usage.ru_maxrss).map_err(|_| "negative peak RSS")?;
    #[cfg(target_os = "linux")]
    let rss = rss.checked_mul(1024).ok_or("peak RSS overflow")?;
    Ok(ProcessUsage {
        user_us: micros(usage.ru_utime)?,
        system_us: micros(usage.ru_stime)?,
        peak_rss_bytes: rss,
    })
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn process_usage() -> R<ProcessUsage> {
    Err("system profiling currently supports macOS and Linux only".into())
}
fn observe_network(path: &Path, run: bool, system: bool) -> R<()> {
    // Fail closed before loading or executing on unsupported platforms.
    if system {
        process_usage()?;
    }
    let (store, digest, size) = read_network_snapshot(path)?;
    let world = persist::load(&store).map_err(|e| e.to_string())?;
    let nodes = world.graph.node_count();
    let links = world.graph.links().count();
    println!("BINA-NETWORK-STATS 1");
    println!("sha256 {digest}");
    println!("snapshot_bytes {size}");
    println!("nodes {nodes}");
    println!("links {links}");
    if !run {
        return Ok(());
    }
    // Compile separately: profile timing covers interpreter evaluation only.
    let program = compiler::check_world(&world)?;
    let usage_before = if system { Some(process_usage()?) } else { None };
    let start = std::time::Instant::now();
    let (result, stats) = program.profile_run();
    let elapsed = start.elapsed().as_nanos();
    let system_usage = if let Some(before) = usage_before {
        let after = process_usage()?;
        let user = after
            .user_us
            .checked_sub(before.user_us)
            .ok_or("CPU counter regressed")?;
        let kernel = after
            .system_us
            .checked_sub(before.system_us)
            .ok_or("CPU counter regressed")?;
        if after.peak_rss_bytes < before.peak_rss_bytes {
            return Err("RSS high-water mark regressed".into());
        }
        Some((user, kernel, before.peak_rss_bytes, after.peak_rss_bytes))
    } else {
        None
    };
    println!("BINA-EXECUTION-STATS 1");
    println!("expressions {}", stats.expressions);
    println!("calls {}", stats.calls);
    println!("max_call_depth {}", stats.max_call_depth);
    println!("peak_live_bindings {}", stats.peak_live_bindings);
    println!("elapsed_ns {elapsed}");
    let mut visits = stats.node_visits.into_iter().collect::<Vec<_>>();
    visits.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    println!("visited_nodes {}", visits.len());
    for (node, count) in visits.into_iter().take(32) {
        println!("hot_node {} {count}", node.0);
    }
    if let Some((user, kernel, before, after)) = system_usage {
        println!("BINA-PROCESS-USAGE 1");
        println!("platform {}", std::env::consts::OS);
        println!("cpu_user_us {user}");
        println!("cpu_system_us {kernel}");
        println!("peak_rss_before_bytes {before}");
        println!("peak_rss_after_bytes {after}");
    }
    match result {
        Ok(value) => {
            println!("result {value}");
            println!("status passed");
            Ok(())
        }
        Err(error) => {
            let message = error
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect::<String>();
            println!("error {message}");
            println!("status failed");
            Err(error)
        }
    }
}

/// Compare physical graph identities, not semantic equivalence. Both
/// snapshots are loaded once; pagination is pinned to their exact bytes.
fn network_diff(
    before: &Path,
    after: &Path,
    expected_before: &str,
    expected_after: &str,
    offset: u64,
    limit: usize,
) -> R<()> {
    use sha2::{Digest, Sha256};
    if !(1..=32).contains(&limit) {
        return Err("diff limit must be 1..32".into());
    }
    if (expected_before == "-") != (expected_after == "-")
        || (offset != 0 && expected_before == "-")
    {
        return Err("pagination requires both exact snapshot digests".into());
    }
    let (left, ld, ls) = read_network_snapshot(before)?;
    let (right, rd, rs) = read_network_snapshot(after)?;
    if expected_before != "-" && (ld != expected_before || rd != expected_after) {
        return Err("snapshot changed; restart comparison".into());
    }
    if left.kernel_info() != right.kernel_info() {
        return Err("incompatible snapshot kernel metadata".into());
    }
    let a = left.graph();
    let b = right.graph();
    // Keep only the requested page in memory. Graph iterators for links
    // are already ordered; sort the unordered node IDs once.
    struct Page {
        offset: u64,
        limit: usize,
        total: u64,
        counts: [u64; 6],
        records: Vec<String>,
    }
    impl Page {
        fn push(&mut self, category: usize, record: impl FnOnce() -> String) {
            if self.total >= self.offset && self.records.len() < self.limit {
                self.records.push(record());
            }
            self.counts[category] += 1;
            self.total += 1;
        }
    }
    fn merge<T: Ord>(
        a: impl Iterator<Item = T>,
        b: impl Iterator<Item = T>,
        mut changed: impl FnMut(bool, T),
    ) {
        let mut a = a.peekable();
        let mut b = b.peekable();
        loop {
            match (a.peek(), b.peek()) {
                (Some(x), Some(y)) => match x.cmp(y) {
                    std::cmp::Ordering::Less => changed(false, a.next().unwrap()),
                    std::cmp::Ordering::Greater => changed(true, b.next().unwrap()),
                    std::cmp::Ordering::Equal => {
                        a.next();
                        b.next();
                    }
                },
                (Some(_), None) => {
                    for v in a {
                        changed(false, v);
                    }
                    break;
                }
                (None, Some(_)) => {
                    for v in b {
                        changed(true, v);
                    }
                    break;
                }
                (None, None) => break,
            }
        }
    }
    let mut page = Page {
        offset,
        limit,
        total: 0,
        counts: [0; 6],
        records: Vec::new(),
    };
    let mut an = a.nodes().collect::<Vec<_>>();
    an.sort_unstable();
    let mut bn = b.nodes().collect::<Vec<_>>();
    bn.sort_unstable();
    merge(an.into_iter(), bn.into_iter(), |added, id| {
        page.push(if added { 0 } else { 1 }, || {
            format!("node {} {}", if added { "added" } else { "removed" }, id.0)
        });
    });
    merge(a.links(), b.links(), |added, (from, to)| {
        page.push(if added { 2 } else { 3 }, || {
            format!(
                "link {} {} {}",
                if added { "added" } else { "removed" },
                from.0,
                to.0
            )
        });
    });
    // Symbol bindings can change independently of physical edges. Use the
    // exact stored label bytes' digest so output is bounded even for long
    // or control-character-containing labels.
    let al = left.symbols().entries();
    let bl = right.symbols().entries();
    let (asym, bsym) = (al.len(), bl.len());
    merge(al.into_iter(), bl.into_iter(), |added, (label, id)| {
        page.push(if added { 4 } else { 5 }, || {
            format!(
                "symbol {} {} {:x}",
                if added { "added" } else { "removed" },
                id.0,
                Sha256::digest(label.as_bytes())
            )
        });
    });
    println!("BINA-NETWORK-DIFF 1");
    println!(
        "before {ld} {ls} {} {} {} {}",
        a.node_count(),
        a.link_count(),
        a.next_id(),
        asym
    );
    println!(
        "after {rd} {rs} {} {} {} {}",
        b.node_count(),
        b.link_count(),
        b.next_id(),
        bsym
    );
    println!(
        "counts {} {} {} {} {} {}",
        page.counts[0],
        page.counts[1],
        page.counts[2],
        page.counts[3],
        page.counts[4],
        page.counts[5]
    );
    println!("page {offset} {limit} {}", page.total);
    for record in &page.records {
        println!("{record}");
    }
    Ok(())
}

/// Synchronous debugger: the interpreter remains suspended inside the
/// observer while commands inspect its actual call frames.
fn debug_session(program: &compiler::Program, located: bool) -> R<()> {
    use std::collections::BTreeSet;
    use std::io::{BufRead, Write};
    enum Mode {
        Step,
        Continue,
        Next(usize),
        Out(usize),
    }
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut out = std::io::stdout().lock();
    let functions = program.debug_functions();
    let nodes = program.debug_nodes();
    let mut node_breaks = BTreeSet::new();
    let mut breaks = BTreeSet::new();
    let mut mode = Mode::Step;
    let mut aborted = false;
    fn reply(out: &mut impl Write, message: &str) -> R<()> {
        writeln!(out, "{message}")
            .and_then(|_| out.flush())
            .map_err(|e| e.to_string())
    }
    let (result, fault) = {
        let mut hook = |event: compiler::DebugEvent<'_>| -> R<()> {
            let depth = event.frames.len();
            let current = event.frames.last().ok_or("missing debug frame")?;
            let breakpoint = (event.entry
                && current.function.is_some_and(|id| breaks.contains(&id)))
                || event.node.is_some_and(|id| node_breaks.contains(&id));
            let stop = breakpoint
                || match mode {
                    Mode::Step => true,
                    Mode::Continue => false,
                    Mode::Next(n) => depth <= n,
                    Mode::Out(n) => depth < n,
                };
            if !stop {
                return Ok(());
            }
            let mut stop = format!(
                "STOP {} {} {} {} {} {}",
                event.sequence,
                if breakpoint {
                    "breakpoint"
                } else if event.sequence == 1 {
                    "entry"
                } else {
                    "step"
                },
                depth,
                current
                    .function
                    .map(|id| id.0.to_string())
                    .unwrap_or("-".into()),
                event.expression,
                event.calls_remaining
            );
            if located {
                stop.push(' ');
                stop.push_str(&event.node.map(|id| id.0.to_string()).unwrap_or("-".into()));
            }
            reply(&mut out, &stop)?;
            loop {
                let mut line = Vec::new();
                let count = (&mut input)
                    .take(257)
                    .read_until(b'\n', &mut line)
                    .map_err(|e| e.to_string())?;
                if count == 0 {
                    aborted = true;
                    return Err("debugger disconnected".into());
                }
                if count > 256 || line.last() != Some(&b'\n') {
                    return Err("debug command exceeds limit or missing newline".into());
                }
                let line =
                    std::str::from_utf8(&line).map_err(|_| "invalid debug command encoding")?;
                let fields = line.split_ascii_whitespace().collect::<Vec<_>>();
                match fields.as_slice() {
                    ["step"] => {
                        mode = Mode::Step;
                        return Ok(());
                    }
                    ["next"] => {
                        mode = Mode::Next(depth);
                        return Ok(());
                    }
                    ["out"] => {
                        mode = Mode::Out(depth);
                        return Ok(());
                    }
                    ["continue"] => {
                        mode = Mode::Continue;
                        return Ok(());
                    }
                    ["quit"] => {
                        aborted = true;
                        return Err("debugger stopped".into());
                    }
                    ["break", id] | ["clear", id] => {
                        let id = id.parse::<u64>().ok().map(NodeId);
                        if let Some(id) = id.filter(|id| functions.binary_search(id).is_ok()) {
                            if fields[0] == "break" {
                                if breaks.len() + node_breaks.len() >= 128 && !breaks.contains(&id)
                                {
                                    reply(&mut out, "ERR breakpoint limit")?;
                                    continue;
                                }
                                breaks.insert(id);
                            } else {
                                breaks.remove(&id);
                            }
                            reply(&mut out, "OK breakpoint")?;
                        } else {
                            reply(&mut out, "ERR unknown function ID")?;
                        }
                    }
                    ["break-node", id] | ["clear-node", id] => {
                        let id = id.parse::<u64>().ok().map(NodeId);
                        if let Some(id) =
                            id.filter(|id| nodes.binary_search_by_key(id, |(id, _)| *id).is_ok())
                        {
                            if fields[0] == "break-node" {
                                if node_breaks.len() + breaks.len() >= 128
                                    && !node_breaks.contains(&id)
                                {
                                    reply(&mut out, "ERR breakpoint limit")?;
                                    continue;
                                }
                                node_breaks.insert(id);
                            } else {
                                node_breaks.remove(&id);
                            }
                            reply(&mut out, "OK breakpoint")?;
                        } else {
                            reply(&mut out, "ERR unknown expression node ID")?;
                        }
                    }
                    ["nodes", offset] => {
                        if let Ok(offset) = offset.parse::<usize>() {
                            let ids = nodes
                                .iter()
                                .skip(offset)
                                .take(32)
                                .map(|(id, kind)| format!("{}:{kind}", id.0))
                                .collect::<Vec<_>>()
                                .join(" ");
                            reply(
                                &mut out,
                                &format!("OK nodes {} {} {}", nodes.len(), offset, ids),
                            )?;
                        } else {
                            reply(&mut out, "ERR invalid offset")?;
                        }
                    }
                    ["location"] => {
                        reply(
                            &mut out,
                            &format!(
                                "OK location {}",
                                event.node.map(|id| id.0.to_string()).unwrap_or("-".into())
                            ),
                        )?;
                    }
                    ["functions", offset] => {
                        if let Ok(offset) = offset.parse::<usize>() {
                            let ids = functions
                                .iter()
                                .skip(offset)
                                .take(32)
                                .map(|id| id.0.to_string())
                                .collect::<Vec<_>>()
                                .join(" ");
                            reply(
                                &mut out,
                                &format!("OK functions {} {} {}", functions.len(), offset, ids),
                            )?;
                        } else {
                            reply(&mut out, "ERR invalid offset")?;
                        }
                    }
                    ["stack"] => {
                        let frames = event
                            .frames
                            .iter()
                            .enumerate()
                            .map(|(i, f)| {
                                format!(
                                    "{}:{}:{}",
                                    i,
                                    f.function.map(|id| id.0.to_string()).unwrap_or("-".into()),
                                    f.bindings.len()
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        reply(&mut out, &format!("OK stack {frames}"))?;
                    }
                    ["vars", frame, offset] => {
                        let frame = frame
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| event.frames.get(i));
                        if let (Some(frame), Ok(offset)) = (frame, offset.parse::<usize>()) {
                            let bindings = frame
                                .bindings
                                .iter()
                                .skip(offset)
                                .take(32)
                                .map(|(id, value)| format!("{}={value}", id.0))
                                .collect::<Vec<_>>()
                                .join(" ");
                            reply(
                                &mut out,
                                &format!(
                                    "OK vars {} {} {}",
                                    frame.bindings.len(),
                                    offset,
                                    bindings
                                ),
                            )?;
                        } else {
                            reply(&mut out, "ERR invalid frame or offset")?;
                        }
                    }
                    _ => reply(&mut out, "ERR unknown debug command")?,
                }
            }
        };
        program.debug_run_with_fault(&mut hook)
    };
    if aborted {
        return reply(&mut out, "END aborted");
    }
    match result {
        Ok(value) => reply(&mut out, &format!("END value {value}")),
        Err(error) => {
            if located {
                if let Some(fault) = fault {
                    // Error messages are emitted as bounded, single-line text.
                    let message = fault
                        .message
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(256)
                        .collect::<String>();
                    reply(
                        &mut out,
                        &format!(
                            "END error {} {} {} {}",
                            fault.node.0,
                            fault
                                .function
                                .map(|id| id.0.to_string())
                                .unwrap_or("-".into()),
                            fault.depth,
                            message
                        ),
                    )?;
                } else {
                    reply(&mut out, "END error")?;
                }
            } else {
                reply(&mut out, "END error")?;
            }
            Err(error)
        }
    }
}

fn edit_session(path: &Path) -> R<()> {
    use std::io::{BufRead, Write};
    let mut session = editor::EditSession::open(path)?;
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    writeln!(out, "OK opened").map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let parts: Vec<_> = line.split_ascii_whitespace().collect();
        let result = (|| -> R<String> {
            match parts.as_slice() {
                ["status"] => Ok(format!(
                    "dirty={} undo={}",
                    session.dirty()?,
                    session.undo_depth()
                )),
                ["run"] => session.run(),
                ["object", id] => Ok(session
                    .object(NodeId(id.parse().map_err(|_| "invalid statement id")?))?
                    .0
                    .to_string()),
                ["set", id, expected, value] => {
                    session.replace(
                        NodeId(id.parse().map_err(|_| "invalid statement id")?),
                        NodeId(expected.parse().map_err(|_| "invalid object id")?),
                        value.parse().map_err(|_| "invalid integer")?,
                    )?;
                    Ok("edited".into())
                }
                ["undo"] => {
                    session.undo()?;
                    Ok("undone".into())
                }
                ["save"] => {
                    session.save()?;
                    Ok("saved".into())
                }
                ["close"] if session.dirty()? => Err("unsaved edits: save or discard".into()),
                ["close"] | ["discard"] => Ok("closed".into()),
                _ => Err("invalid editor command".into()),
            }
        })();
        let close = matches!(parts.as_slice(), ["close"] | ["discard"]) && result.is_ok();
        match result {
            Ok(v) => writeln!(out, "OK {}", v),
            Err(e) => writeln!(out, "ERR {}", e.replace(['\n', '\r'], " ")),
        }
        .map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
        if close {
            return Ok(());
        }
    }
    // EOF/disconnect cannot implicitly save.
    if session.dirty()? {
        Err("editor disconnected with unsaved edits".into())
    } else {
        Ok(())
    }
}

fn package_cli(a: &[String]) -> R<()> {
    match a {
        [command, source, output] if command=="package-compile"=>{
            packages::compile_source_file(Path::new(source),Path::new(output))?;
            println!("compiled package {}",output);
        }
        [command, source, output] if command=="package-compile-ir"=>{
            packages::compile_ir_source_file(Path::new(source),Path::new(output))?;
            println!("compiled legacy IR package {}",output);
        }
        [command, cache, lock, alias, output, rest @ ..] if command=="package-compile-linked"=>{
            let owner=match rest { []=>None,[owner]=>Some(owner.as_str()),_=>return Err("invalid compile arguments".into()) };
            let lock=packages::PackageLock::read(Path::new(lock))?;
            let mut store=packages::PackageStore::open(Path::new(cache))?;
            store.compile_linked(&lock,owner,alias,Path::new(output))?;
            println!("compiled native package {}",output);
        }
        [command, cache, source] if command == "package-publish" => {
            let store = packages::PackageStore::open(Path::new(cache))?;
            println!("{}", store.publish(Path::new(source))?);
        }
        [command, cache, active, candidate, expected_active, expected_candidate, backup]
            if command == "package-switch" => {
            let mut store=packages::PackageStore::open_existing(Path::new(cache))?;
            let revision=store.switch_lock(packages::SwitchRequest {
                active: Path::new(active), candidate: Path::new(candidate),
                expected_active, expected_candidate, backup: Path::new(backup),
            })?;
            println!("{revision}");
        }
        [command, cache, lock, owner, alias, revision, output] if command == "package-checkout-checked" => {
            let base=packages::PackageLock::read(Path::new(lock))?;
            if base.revision()? != *revision { return Err("package lock changed; refresh before checkout".into()); }
            let mut store=packages::PackageStore::open_existing(Path::new(cache))?;
            let package=store.load(&base,if owner=="-" {None}else{Some(owner.as_str())},alias)?;
            package.checkout(Path::new(output))?;
            println!("{revision}");
        }
        [command, lock] if command == "package-revision" => {
            println!("{}", packages::PackageLock::read(Path::new(lock))?.revision()?);
        }
        [command, cache, lock, owner, alias, version, revision, input, output]
            if command == "package-stage-development" || command == "package-stage-upgrade" => {
            let base=packages::PackageLock::read(Path::new(lock))?;
            let mut store=packages::PackageStore::open_existing(Path::new(cache))?;
            let request=packages::StageRequest {
                owner: if owner=="-" {None}else{Some(owner.as_str())},
                alias, version, expected_revision: revision, destination: Path::new(output),
            };
            let result=if command=="package-stage-development" {
                store.stage_development(&base,request,Path::new(input))?
            }else{
                store.stage_upgrade(&base,request,input)?
            };
            println!("{result}");
        }
        [command, lock] if command == "package-check" => {
            let lock = packages::PackageLock::read(Path::new(lock))?;
            print!("{}", lock.encode()?);
        }
        [command, cache, lock, revision, owner, alias, function, args @ ..]
            if command == "package-invoke" => {
            if args.len()>32 { return Err("tool accepts at most 32 arguments".into()); }
            let lock=packages::PackageLock::read(Path::new(lock))?;
            let actual_revision=lock.revision()?;
            if actual_revision != *revision {return Err("package lock changed; refresh before invoke".into());}
            let values=args.iter().map(|arg| match arg.as_str(){
                "true"=>Ok(compiler::Val::Bool(true)), "false"=>Ok(compiler::Val::Bool(false)),
                _=>arg.parse::<i64>().map(compiler::Val::Int).map_err(|_|"expected Int or Bool argument"),
            }).collect::<Result<Vec<_>,_>>()?;
            if values.iter().zip(args).any(|(value,arg)|value.to_string()!=*arg){
                return Err("expected canonical Int or Bool argument".into());
            }
            let owner=if owner=="-"{None}else{Some(owner.as_str())};
            let mut store=packages::PackageStore::open_existing(Path::new(cache))?;
            // No native fallback. The checked interpreter rejects native
            // artifacts in the actual dependency closure being invoked.
            let program=store.link(&lock,owner,alias)?;
            let result=program.call_export(function,&values)?;
            println!("BINA-PACKAGE-INVOKE 1");
            println!("revision {actual_revision}");
            println!("result {result}");
        }
        [command, cache, lock, revision, owner, alias, function, expected, args @ ..]
            if command == "package-test" => {
            let lock = packages::PackageLock::read(Path::new(lock))?;
            let actual_revision = lock.revision()?;
            if actual_revision != *revision {
                return Err("package lock changed; refresh before test".into());
            }
            let parse_value = |arg: &str| match arg {
                "true" => Ok(compiler::Val::Bool(true)),
                "false" => Ok(compiler::Val::Bool(false)),
                _ => arg.parse::<i64>().map(compiler::Val::Int).map_err(|_| "expected Int or Bool value"),
            };
            let expected = parse_value(expected)?.to_string();
            let values = args.iter().map(|arg| parse_value(arg)).collect::<Result<Vec<_>, _>>()?;
            let owner = if owner == "-" { None } else { Some(owner.as_str()) };
            let mut store = packages::PackageStore::open_existing(Path::new(cache))?;
            let actual = if function == "-" {
                if !values.is_empty() { return Err("main test does not accept arguments".into()); }
                // Test automation never falls back to native execution.
                store.link(&lock, owner, alias)?.run()?.to_string()
            } else {
                store.link(&lock, owner, alias)?.call_export(function, &values)?.to_string()
            };
            println!("BINA-PACKAGE-TEST 1");
            println!("revision {actual_revision}");
            println!("expected {expected}");
            println!("actual {actual}");
            if actual != expected {
                println!("status failed");
                return Err("package test assertion failed".into());
            }
            println!("status passed");
        }
        [command, cache, lock, owner, alias, offset, limit] if command == "package-info" => {
            let offset=offset.parse::<usize>().map_err(|_|"invalid offset")?;
            let limit=limit.parse::<usize>().map_err(|_|"invalid limit")?;
            if !(1..=32).contains(&limit) { return Err("package info limit must be 1..32".into()); }
            let lock=packages::PackageLock::read(Path::new(lock))?;
            let mut store=packages::PackageStore::open_existing(Path::new(cache))?;
            let owner=if owner=="-" {None}else{Some(owner.as_str())};
            let p=store.load(&lock,owner,alias)?;
            let exports=p.interface()?;
            println!("BINA-PACKAGE-INFO 1");
            println!("revision {}",p.lock_revision());
            println!("instance {}",p.instance());
            println!("kind {}",p.format_name());
            println!("target {}",p.native_target().unwrap_or("-"));
            println!("exports {}",exports.len());
            for f in exports.iter().skip(offset).take(limit) {
                print!("fn {} {:?}",f.name,f.returns);
                for t in &f.parameters { print!(" {t:?}"); }
                println!();
            }
        }
        [command, cache, lock, owner, alias, rest @ ..] if command == "package-interface" || command == "package-call" => {
            let lock = packages::PackageLock::read(Path::new(lock))?;
            let mut store = packages::PackageStore::open(Path::new(cache))?;
            let owner = if owner == "-" { None } else { Some(owner.as_str()) };
            let package = store.load(&lock, owner, alias)?;
            match (command.as_str(),rest) {
                ("package-interface",[]) => {
                    for f in package.interface()? {
                        let args=f.parameters.iter().map(|t|format!("{t:?}")).collect::<Vec<_>>().join(", ");
                        println!("{}({}) -> {:?}",f.name,args,f.returns);
                    }
                }
                ("package-call",[name,args @ ..]) => {
                    let values=args.iter().map(|arg| match arg.as_str() {
                        "true" => Ok(compiler::Val::Bool(true)),
                        "false" => Ok(compiler::Val::Bool(false)),
                        _ => arg.parse::<i64>().map(compiler::Val::Int).map_err(|_| "expected Int or Bool argument"),
                    }).collect::<Result<Vec<_>,_>>()?;
                    println!("{}", store.link(&lock,owner,alias)?.call_export(name,&values)?);
                }
                _ => return Err("invalid package interface arguments".into()),
            }
        }
        // Link checked Bina modules before emitting one executable. This keeps
        // Bytes inside a single runtime and never loads a native library.
        [command, cache, lock, alias, output, rest @ ..] if command == "package-build-linked" => {
            let owner = match rest {
                [] => None,
                [owner] => Some(owner.as_str()),
                _ => return Err("invalid linked build arguments".into()),
            };
            let lock = packages::PackageLock::read(Path::new(lock))?;
            let mut store = packages::PackageStore::open(Path::new(cache))?;
            let program = store.link(&lock, owner, alias)?;
            build_native(&program, Path::new(output))?;
        }
        [command, cache, lock, alias, output, rest @ ..] if command == "package-build" => {
            let owner=match rest { []=>None, [owner]=>Some(owner.as_str()), _=>return Err("invalid package build arguments".into()) };
            let lock=packages::PackageLock::read(Path::new(lock))?;
            let mut store=packages::PackageStore::open(Path::new(cache))?;
            store.build_native(&lock,owner,alias,Path::new(output))?;
            println!("built {}",output);
        }
        [command, cache, lock, alias, rest @ ..] if command == "package-run" || command == "package-checkout" => {
            let lock = packages::PackageLock::read(Path::new(lock))?;
            let mut store = packages::PackageStore::open(Path::new(cache))?;
            let (owner, output) = match (command.as_str(), rest) {
                ("package-run", []) => (None, None),
                ("package-run", [owner]) => (Some(owner.as_str()), None),
                ("package-checkout", [output]) => (None, Some(output)),
                ("package-checkout", [output, owner]) => (Some(owner.as_str()), Some(output)),
                _ => return Err("invalid package arguments".into()),
            };
            let package = store.load(&lock, owner, alias)?;
            if let Some(output) = output {
                package.checkout(Path::new(output))?;
                println!("checked out {}", package.instance());
            } else {
                println!("{}", store.run(&lock,owner,alias)?);
            }
        }
        _ => return Err("usage: bina package-publish <cache> <source.bnet>; package-check <lock>; package-run <cache> <lock> <alias> [owner]; package-build-linked <cache> <lock> <alias> <output> [owner]; package-checkout <cache> <lock> <alias> <new.bnet> [owner]".into()),
    }
    Ok(())
}

fn build_native(expr: &compiler::Program, out: &Path) -> R<()> {
    if out.exists() {
        return Err("output already exists".into());
    }
    // Generated solely from verified primitive operations and parsed numeric/boolean literals.
    // Never interpolate graph labels as arbitrary Rust source.
    expr.require_linked()?;
    let source = expr.emit_rust();
    use std::io::Write;
    let mut child = Command::new("rustc")
        .args([
            "--crate-name",
            "binary_program",
            "--edition=2021",
            "-O",
            "-C",
            "overflow-checks=yes",
            "-",
            "-o",
        ])
        .arg(out)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .ok_or("missing compiler stdin")?
        .write_all(source.as_bytes())
        .map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("native build failed".into());
    }
    println!("built {}", out.display());
    Ok(())
}

// Keep the small source-check protocol dependency-free. JSON controls and
// user-supplied paths/messages are escaped, not inserted as raw strings.
fn json_string(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c <= '\u{1f}' => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn print_checked_type(expr: &compiler::Program) {
    if expr.imports().is_empty() {
        println!("OK: {:?}", expr.ty());
    } else {
        println!(
            "OK local: {:?}; {} unresolved imports",
            expr.ty(),
            expr.imports().len()
        );
    }
}

fn check_json(file: &str) -> R<()> {
    let path = Path::new(file);
    let checked = (|| {
        if !matches!(path.extension().and_then(|e|e.to_str()), Some("bina" | "bpl")) {
            return Err(compiler::SourceDiagnostic {
                phase: "io", message: "check-json requires a Bina source file".into(), span: None
            });
        }
        let mut bytes = Vec::new();
        fs::File::open(path).and_then(|f| f.take(65537).read_to_end(&mut bytes))
            .map_err(|e| compiler::SourceDiagnostic { phase: "io", message: e.to_string(), span: None })?;
        if bytes.len() > 65536 {
            return Err(compiler::SourceDiagnostic { phase: "lexical", message: "source too large".into(), span: None });
        }
        let source = std::str::from_utf8(&bytes)
            .map_err(|e| compiler::SourceDiagnostic { phase: "io", message: e.to_string(), span: None })?;
        compiler::check_source_diagnostic(source)
    })();
    let file = json_string(file);
    match checked {
        Ok(program) => {
            println!("{{\"ok\":true,\"file\":{},\"result_type\":{},\"unresolved_imports\":{},\"diagnostics\":[]}}",
                file,json_string(&format!("{:?}", program.ty())),program.imports().len());
            Ok(())
        }
        Err(error) => {
            let span = error.span.map(|s|format!(
                "{{\"start_byte\":{},\"end_byte\":{},\"start_line\":{},\"start_column\":{},\"end_line\":{},\"end_column\":{}}}",
                s.start_byte,s.end_byte,s.start_line,s.start_column,s.end_line,s.end_column
            )).unwrap_or_else(||"null".into());
            println!("{{\"ok\":false,\"file\":{},\"diagnostics\":[{{\"severity\":\"error\",\"message\":{},\"phase\":{},\"span\":{}}}]}}",
                file,json_string(&error.message),json_string(error.phase),span);
            Err(error.message)
        }
    }
}
