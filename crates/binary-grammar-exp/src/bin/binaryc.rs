//! Bina CLI: file I/O and native toolchain adapter.
use binary_core::NodeId;
use binary_grammar_exp::{
    compiler,
    grammar::{FactSpec, FactView, Resolution},
    persist, semantics,
};
use binary_pattern::kernel::ROLE_OBJECT;
use binary_storage::{ChangeSet, Op, Store};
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
fn cli() -> R<()> {
    let a: Vec<_> = env::args().skip(1).collect();
    if a.len() < 2 {
        return Err("usage: bina check|run|graph|build <file.bina|file.wml|file.bnet|store-dir> [output]; bina store <file.bina|file.wml> <new-dir>; bina store-file <program> <new.bnet>; bina inspect <store-dir|file.bnet>; bina propose-int <store-dir> <statement-id> <expected-object-id> <value> <new-dir>".into());
    }
    let path = Path::new(&a[1]);
    let is_network_file = path.extension().and_then(|e| e.to_str()) == Some("bnet");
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
                if !plain(&f) {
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
            if !semantics::is_current(&world, statement) {
                return Err("not a current fact".into());
            }
            let f = world.cached_fact(statement).map_err(|e| format!("{e:?}"))?;
            let resolve = |label: &str| match world.resolve(label) {
                Resolution::Unique(n) => Ok(n),
                _ => Err(format!("unknown or ambiguous {label}")),
            };
            if !plain(&f) || f.object != expected || f.predicate != resolve("value")? {
                return Err("stale or nonliteral fact".into());
            }
            let op = resolve("op")?;
            let int = resolve("int")?;
            let kinds: Vec<_> = world
                .all_statements()
                .into_iter()
                .filter(|id| semantics::is_current(&world, *id))
                .filter_map(|id| world.cached_fact(id).ok())
                .filter(|x| x.subject == f.subject && x.base_predicate() == op)
                .collect();
            if kinds.len() != 1 || !plain(&kinds[0]) || kinds[0].object != int {
                return Err("only integer literal values may be proposed".into());
            }
            if matches!(world.resolve(&value.to_string()), Resolution::Ambiguous(_)) {
                return Err("ambiguous literal value".into());
            }
            let new = world.intern(&value.to_string());
            if new == expected {
                return Err("no change".into());
            }
            if a[0] == "commit-int" {
                let bytes = snapshot.as_ref().ok_or("missing base snapshot")?;
                let mut store = Store::from_checkpoint(bytes).map_err(|e| e.to_string())?;
                let bindings: Vec<_> = world
                    .graph
                    .outgoing(statement)
                    .into_iter()
                    .filter(|b| {
                        world.graph.exists(*b, ROLE_OBJECT) && world.graph.exists(*b, expected)
                    })
                    .collect();
                if bindings.len() != 1 {
                    return Err("ambiguous object binding".into());
                }
                let binding = bindings[0];
                if world.graph.incoming(binding) != vec![statement]
                    || world.graph.outgoing(binding).len() != 2
                {
                    return Err("shared or malformed object binding".into());
                }
                // Import only the newly interned value; edit the existing link in memory.
                persist::sync(&mut store, &world).map_err(|e| e.to_string())?;
                let mut changes = ChangeSet::new();
                changes.push(Op::Disconnect(binding, expected));
                changes.push(Op::Connect(binding, new));
                store.commit(&changes).map_err(|e| e.to_string())?;
                let checked = persist::load(&store).map_err(|e| e.to_string())?;
                compiler::check_world(&checked)?;
                let actual = checked
                    .cached_fact(statement)
                    .map_err(|e| format!("{e:?}"))?;
                if actual.object != new {
                    return Err("replacement verification failed".into());
                }
                store
                    .save_final_state_if_unchanged(path, Some(bytes))
                    .map_err(|e| e.to_string())?;
                println!(
                    "committed fact {}: {} -> {}",
                    statement.0, expected.0, new.0
                );
                return Ok(());
            }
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
        "check" if a.len() == 2 => println!("OK: {:?}", expr.ty()),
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

fn plain(f: &FactView) -> bool {
    !f.forgotten
        && !f.is_negated()
        && f.scopes.is_empty()
        && f.conditions.is_empty()
        && f.time.is_none()
        && f.place.is_none()
}
