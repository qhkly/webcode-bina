//! Bina CLI: file I/O and native toolchain adapter.
use binary_grammar_exp::{compiler, persist};
use binary_storage::Store;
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
fn cli() -> R<()> {
    let a: Vec<_> = env::args().skip(1).collect();
    if a.len() < 2 {
        return Err("usage: bina check|run|graph|build <file.bina|file.wml|store-dir> [output]; bina store <file.bina|file.wml> <new-dir>".into());
    }
    let path = Path::new(&a[1]);
    let world = if path.is_dir() {
        let s = Store::open(path).map_err(|e| format!("{e:?}"))?;
        persist::load(&s).map_err(|e| format!("{e:?}"))?
    } else {
        let s = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let s = if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("bina" | "bpl")
        ) {
            compiler::source_to_graph(&s)?
        } else {
            s
        };
        compiler::parse_graph(&s)?
    };
    let expr = compiler::check_world(&world)?;
    match a[0].as_str() {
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
        "check" if a.len() == 2 => println!("OK: {:?}", expr.ty()),
        "run" if a.len() == 2 => println!("{}", expr.run()?),
        "store" if a.len() == 3 && !path.is_dir() => {
            let dest = Path::new(&a[2]);
            fs::create_dir(dest).map_err(|e| e.to_string())?;
            let mut s = Store::open(dest).map_err(|e| format!("{e:?}"))?;
            persist::install(&mut s, &world).map_err(|e| format!("{e:?}"))?;
            println!("stored checked graph");
        }
        "build" if a.len() == 3 => {
            let out = Path::new(&a[2]);
            if out.exists() {
                return Err("output already exists".into());
            }
            // Generated solely from verified primitive operations and parsed numeric/boolean literals.
            // Never interpolate graph labels as arbitrary Rust source.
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
        }
        _ => return Err("invalid command or arguments".into()),
    }
    Ok(())
}
