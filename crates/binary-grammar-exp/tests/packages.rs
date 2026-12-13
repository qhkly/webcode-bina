use binary_grammar_exp::{
    compiler,
    packages::{LoadedPackage, PackageLock, PackageStore},
    persist,
};
use binary_storage::Store;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
static ID: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "bina-pkg-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn source(path: &Path, value: i64) {
    let world = compiler::parse_graph(
        &compiler::source_to_graph(&format!("fn main() -> Int {{ {value} }}")).unwrap(),
    )
    .unwrap();
    let mut store = Store::in_memory();
    persist::install(&mut store, &world).unwrap();
    store.save_final_state(path).unwrap();
}
fn result(p: &LoadedPackage) -> String {
    compiler::check_world(&persist::load(p.graph().unwrap()).unwrap())
        .unwrap()
        .run()
        .unwrap()
        .to_string()
}
#[test]
fn versions_and_contexts_share_only_immutable_payloads() {
    let d = Temp::new();
    let a = d.0.join("one.bnet");
    let b = d.0.join("two.bnet");
    let c = d.0.join("wrapper.bnet");
    source(&a, 10);
    source(&b, 20);
    source(&c, 30);
    let cache = d.0.join("cache");
    let mut store = PackageStore::open(&cache).unwrap();
    let h1 = store.publish(&a).unwrap();
    let h2 = store.publish(&b).unwrap();
    let h3 = store.publish(&c).unwrap();
    assert_eq!(store.publish(&a).unwrap(), h1);
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 3);
    let lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage order wrapper 1.0.0 {h3}\npackage goods wrapper 1.0.0 {h3}\npackage util1 util 1.0.0 {h1}\npackage util2 util 2.0.0 {h2}\nroot order order\nroot goods goods\ndep order util util1\ndep goods util util2\n")).unwrap();
    assert_eq!(
        PackageLock::parse(&lock.encode().unwrap())
            .unwrap()
            .encode()
            .unwrap(),
        lock.encode().unwrap()
    );
    assert_eq!(store.resident_payloads(), 0);
    let order = store.load(&lock, None, "order").unwrap();
    let goods = store.load(&lock, None, "goods").unwrap();
    assert!(order.shares_payload(&goods));
    assert_eq!(store.resident_payloads(), 1);
    let u1 = store.load_dependency(&lock, &order, "util").unwrap();
    let u2 = store.load_dependency(&lock, &goods, "util").unwrap();
    assert_eq!(result(&u1), "10");
    assert_eq!(result(&u2), "20");
    assert_eq!(u1.metadata().version, "1.0.0");
    assert_eq!(u2.metadata().version, "2.0.0");
    assert!(!u1.shares_payload(&u2));
    assert_eq!(store.resident_payloads(), 3);
    assert!(store.load(&lock, None, "util").is_err());
    let project_b = PackageLock::parse(&format!(
        "BINA-LOCK 1\npackage util util 1.0.0 {h1}\nroot util util\n"
    ))
    .unwrap();
    let other = store.load(&project_b, None, "util").unwrap();
    assert!(u1.shares_payload(&other));
    assert_eq!(store.resident_payloads(), 3);
    assert!(store.load_dependency(&project_b, &order, "util").is_err());
    let checkout = d.0.join("dev.bnet");
    u1.checkout(&checkout).unwrap();
    assert!(u1.checkout(&checkout).is_err());
    source(&checkout, 999);
    assert_eq!(result(&u1), "10");
    assert_eq!(
        fs::read(cache.join(format!("{h1}.bnet"))).unwrap(),
        fs::read(&a).unwrap()
    );
    drop(order);
    drop(goods);
    drop(u1);
    drop(u2);
    drop(other);
    assert_eq!(store.resident_payloads(), 0);
}
#[test]
fn lock_rejects_invalid_graphs_and_conflicting_releases() {
    let h = "a".repeat(64);
    let other = "b".repeat(64);
    let a = format!("BINA-LOCK 1\npackage a util 1.0.0 {h}\nroot a a\n");
    assert!(PackageLock::parse(&format!("{a}dep a self a\n"))
        .unwrap_err()
        .contains("cyclic"));
    assert!(PackageLock::parse(&format!("{a}dep a missing b\n")).is_err());
    assert!(PackageLock::parse(&format!("{a}root a a\n")).is_err());
    assert!(
        PackageLock::parse(&format!("{a}package b util 1.0.0 {other}\nroot b b\n"))
            .unwrap_err()
            .contains("conflicting")
    );
    assert!(
        PackageLock::parse(&format!("{a}package b util 2.0.0 {other}\n"))
            .unwrap_err()
            .contains("unreachable")
    );
    assert!(PackageLock::parse("BINA-LOCK 1\npackage x x latest invalid\nroot x x\n").is_err());
}
#[test]
fn lazy_loading_rejects_missing_corrupt_or_substituted_blobs() {
    let d = Temp::new();
    let source_path = d.0.join("source.bnet");
    source(&source_path, 42);
    let cache = d.0.join("cache");
    let mut store = PackageStore::open(&cache).unwrap();
    let h = store.publish(&source_path).unwrap();
    let missing = "f".repeat(64);
    let lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage a util 1.0.0 {h}\npackage b missing 1.0.0 {missing}\nroot a a\ndep a b b\n")).unwrap();
    let loaded = store.load(&lock, None, "a").unwrap();
    assert_eq!(result(&loaded), "42");
    assert!(store.load_dependency(&lock, &loaded, "b").is_err());
    drop(loaded);
    fs::write(cache.join(format!("{h}.bnet")), b"bad").unwrap();
    assert!(store
        .load(&lock, None, "a")
        .err()
        .unwrap()
        .contains("hash mismatch"));
    assert!(store.publish(&source_path).is_err());
}

#[test]
fn package_cli_publishes_checks_out_and_runs_selected_graph() {
    use std::process::Command;
    let d = Temp::new();
    let file = d.0.join("source.bnet");
    source(&file, 42);
    let cache = d.0.join("cache");
    let lock = d.0.join("bina.lock");
    let dev = d.0.join("dev.bnet");
    let call = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_bina"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let hash = call(&[
        "package-publish",
        cache.to_str().unwrap(),
        file.to_str().unwrap(),
    ]);
    fs::write(
        &lock,
        format!("BINA-LOCK 1\npackage util util 1.0.0 {hash}\nroot util util\n"),
    )
    .unwrap();
    assert!(call(&["package-check", lock.to_str().unwrap()]).contains(&hash));
    let before = fs::read(&lock).unwrap();
    let revision = call(&["package-revision", lock.to_str().unwrap()]);
    let test_args = |rev: &str, expected: &str| {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .args([
                "package-test",
                cache.to_str().unwrap(),
                lock.to_str().unwrap(),
                rev,
                "-",
                "util",
                "-",
                expected,
            ])
            .output()
            .unwrap()
    };
    let pass = test_args(&revision, "42");
    assert!(pass.status.success(), "{:?}", pass);
    let report = String::from_utf8(pass.stdout).unwrap();
    assert!(report.contains(&format!("revision {revision}\n")));
    assert!(report.contains("expected 42\nactual 42\nstatus passed\n"));
    let fail = test_args(&revision, "43");
    assert!(!fail.status.success());
    assert!(String::from_utf8(fail.stdout)
        .unwrap()
        .contains("status failed"));
    let stale = test_args(&"0".repeat(64), "42");
    assert!(!stale.status.success());
    assert!(stale.stdout.is_empty());
    assert_eq!(fs::read(&lock).unwrap(), before);

    assert_eq!(
        call(&[
            "package-run",
            cache.to_str().unwrap(),
            lock.to_str().unwrap(),
            "util"
        ]),
        "42"
    );
    call(&[
        "package-checkout",
        cache.to_str().unwrap(),
        lock.to_str().unwrap(),
        "util",
        dev.to_str().unwrap(),
    ]);
    assert_eq!(call(&["run", dev.to_str().unwrap()]), "42");
}

#[test]
fn exported_interface_is_graph_authoritative_and_type_checked() {
    use compiler::{FunctionSignature, Ty, Val};
    let text = "fn hidden(a: Int) -> Int { a + 1 } pub fn inc(a: Int) -> Int { hidden(a) } pub fn ready(a: Int, b: Bool) -> Bool { a > 0 && b } fn main() -> Int { 0 }";
    let graph = compiler::source_to_graph(text).unwrap();
    assert!(graph.contains("export_role export_yes"));
    let world = compiler::parse_graph(&graph).unwrap();
    let mut store = Store::in_memory();
    persist::install(&mut store, &world).unwrap();
    let restored = Store::from_checkpoint(&store.export_checkpoint().unwrap()).unwrap();
    let checked = compiler::check_world(&persist::load(&restored).unwrap()).unwrap();
    assert_eq!(
        checked.exports(),
        vec![
            FunctionSignature {
                name: "inc".into(),
                parameters: vec![Ty::Int],
                returns: Ty::Int
            },
            FunctionSignature {
                name: "ready".into(),
                parameters: vec![Ty::Int, Ty::Bool],
                returns: Ty::Bool
            },
        ]
    );
    assert_eq!(
        checked.call_export("inc", &[Val::Int(41)]).unwrap(),
        Val::Int(42)
    );
    assert_eq!(
        checked
            .call_export("ready", &[Val::Int(1), Val::Bool(true)])
            .unwrap(),
        Val::Bool(true)
    );
    assert!(checked.call_export("inc", &[Val::Bool(true)]).is_err());
    assert!(checked.call_export("inc", &[]).is_err());
    assert!(checked.call_export("hidden", &[Val::Int(41)]).is_err());
    assert!(checked.call_export("main", &[]).is_err());
    assert!(checked.call_export("inc", &[Val::Int(i64::MAX)]).is_err());
    assert!(compiler::check_source("pub fn main() -> Int { 0 }").is_err());
    assert!(
        compiler::check_source("pub fn invalid(a: Int) -> Bool { a } fn main() -> Int { 0 }")
            .is_err()
    );
    assert!(compiler::check_source("fn main() -> Int { 0 }")
        .unwrap()
        .exports()
        .is_empty());
    let rec = compiler::check_source(
        "pub fn loopforever(a: Int) -> Int { loopforever(a) } fn main() -> Int { 0 }",
    )
    .unwrap();
    assert!(rec
        .call_export("loopforever", &[Val::Int(1)])
        .unwrap_err()
        .contains("budget"));
}

#[test]
fn selected_dependency_context_calls_correct_export_version() {
    use compiler::Val;
    let d = Temp::new();
    let cache = d.0.join("cache");
    let mut packages = PackageStore::open(&cache).unwrap();
    let publish = |name: &str, offset: i64| {
        let path = d.0.join(name);
        let world = compiler::parse_graph(
            &compiler::source_to_graph(&format!(
                "pub fn add(a: Int) -> Int {{ a + {offset} }} fn main() -> Int {{ 0 }}"
            ))
            .unwrap(),
        )
        .unwrap();
        let mut store = Store::in_memory();
        persist::install(&mut store, &world).unwrap();
        store.save_final_state(&path).unwrap();
        path
    };
    let a = packages.publish(&publish("v1.bnet", 1)).unwrap();
    let b = packages.publish(&publish("v2.bnet", 2)).unwrap();
    let lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage app1 app 1.0.0 {a}\npackage app2 app 1.0.0 {a}\npackage util1 util 1.0.0 {a}\npackage util2 util 2.0.0 {b}\nroot order app1\nroot goods app2\ndep app1 util util1\ndep app2 util util2\n")).unwrap();
    let order = packages.load(&lock, None, "order").unwrap();
    let goods = packages.load(&lock, None, "goods").unwrap();
    let u1 = packages.load_dependency(&lock, &order, "util").unwrap();
    let u2 = packages.load_dependency(&lock, &goods, "util").unwrap();
    assert_eq!(u1.interface().unwrap(), u2.interface().unwrap());
    assert_eq!(u1.call("add", &[Val::Int(40)]).unwrap(), Val::Int(41));
    assert_eq!(u2.call("add", &[Val::Int(40)]).unwrap(), Val::Int(42));
    assert!(packages.load(&lock, None, "util").is_err());
    let lock_path = d.0.join("bina.lock");
    fs::write(&lock_path, lock.encode().unwrap()).unwrap();
    let invoke = |owner: &str, name: &str, arg: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_bina"))
            .args([
                "package-call",
                cache.to_str().unwrap(),
                lock_path.to_str().unwrap(),
                owner,
                "util",
                name,
                arg,
            ])
            .output()
            .unwrap()
    };
    let first = invoke("app1", "add", "40");
    let second = invoke("app2", "add", "40");
    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(String::from_utf8(first.stdout).unwrap().trim(), "41");
    assert_eq!(String::from_utf8(second.stdout).unwrap().trim(), "42");
    assert!(!invoke("app2", "add", "true").status.success());
    assert!(!invoke("-", "add", "40").status.success());
}

#[test]
fn source_imports_link_transitive_versions_and_native_binary_without_source() {
    use std::process::Command;
    let d = Temp::new();
    let cache = d.0.join("cache");
    let mut packages = PackageStore::open(&cache).unwrap();
    let publish = |name: &str, code: &str| {
        let path = d.0.join(name);
        let graph = compiler::source_to_graph(code).unwrap();
        let world = compiler::parse_graph(&graph).unwrap();
        let mut store = Store::in_memory();
        persist::install(&mut store, &world).unwrap();
        store.save_final_state(&path).unwrap();
        let hash = packages.publish(&path).unwrap();
        fs::remove_file(path).unwrap();
        hash
    };
    let one = publish("one.bnet", "fn hidden(x: Int) -> Int { x + 1 } pub fn add(x: Int) -> Int { hidden(x) } fn main() -> Int { 0 }");
    let two = publish("two.bnet", "fn hidden(x: Int) -> Int { x + 2 } pub fn add(x: Int) -> Int { hidden(x) } fn main() -> Int { 0 }");
    let wrap = publish("wrap.bnet", "import util.add(x: Int) -> Int; pub fn total(x: Int) -> Int { util.add(x) } fn main() -> Int { 0 }");
    let app_code = "import order.total(x: Int) -> Int; import goods.total(x: Int) -> Int; fn main() -> Int { order.total(10) * 100 + goods.total(10) }";
    let app = publish("app.bnet", app_code);
    let lock = PackageLock::parse(&format!(
        "BINA-LOCK 1\npackage app app 1.0.0 {app}\npackage order wrapper 1.0.0 {wrap}\npackage goods wrapper 1.0.0 {wrap}\npackage one util 1.0.0 {one}\npackage two util 2.0.0 {two}\nroot app app\ndep app order order\ndep app goods goods\ndep order util one\ndep goods util two\n"
    )).unwrap();
    let local = compiler::check_source(app_code).unwrap();
    assert!(local.run().is_err());
    assert!(local.require_linked().is_err());
    assert!(local.emit_rust().contains("compile_error!"));
    let linked = packages.link(&lock, None, "app").unwrap();
    assert_eq!(linked.run().unwrap().to_string(), "1112");
    assert!(linked.imports().is_empty());
    assert!(linked.exports().is_empty());
    assert_eq!(
        linked.emit_rust(),
        packages.link(&lock, None, "app").unwrap().emit_rust()
    );
    let lock_path = d.0.join("bina.lock");
    fs::write(&lock_path, lock.encode().unwrap()).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            "package-run",
            cache.to_str().unwrap(),
            lock_path.to_str().unwrap(),
            "app",
        ])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "1112");
    let exe = d.0.join(if cfg!(windows) {
        "linked.exe"
    } else {
        "linked"
    });
    let build = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            "package-build",
            cache.to_str().unwrap(),
            lock_path.to_str().unwrap(),
            "app",
            exe.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    drop(packages);
    fs::remove_dir_all(cache).unwrap();
    fs::remove_file(lock_path).unwrap();
    let native = Command::new(exe).output().unwrap();
    assert!(native.status.success());
    assert_eq!(String::from_utf8_lossy(&native.stdout).trim(), "1112");
}

#[test]
fn linker_rejects_unlocked_private_or_incompatible_imports() {
    let d = Temp::new();
    let mut packages = PackageStore::open(&d.0.join("cache")).unwrap();
    let publish = |name: &str, code: &str| {
        let path = d.0.join(name);
        let world = compiler::parse_graph(&compiler::source_to_graph(code).unwrap()).unwrap();
        let mut store = Store::in_memory();
        persist::install(&mut store, &world).unwrap();
        store.save_final_state(&path).unwrap();
        packages.publish(&path).unwrap()
    };
    let dep=publish("dep.bnet","fn hidden(x: Int) -> Int { x } pub fn add(x: Int) -> Int { hidden(x) } fn main() -> Int { 0 }");
    let good = publish(
        "good.bnet",
        "import util.add(x: Int) -> Int; fn main() -> Int { util.add(1) }",
    );
    let bad = publish(
        "bad.bnet",
        "import util.add(x: Bool) -> Int; fn main() -> Int { util.add(true) }",
    );
    let private = publish(
        "private.bnet",
        "import util.hidden(x: Int) -> Int; fn main() -> Int { util.hidden(1) }",
    );
    let lock = |app: &str| {
        PackageLock::parse(&format!("BINA-LOCK 1\npackage app app 1.0.0 {app}\npackage dep util 1.0.0 {dep}\nroot app app\ndep app util dep\n")).unwrap()
    };
    assert!(packages
        .link(&lock(&bad), None, "app")
        .err()
        .unwrap()
        .contains("signature mismatch"));
    assert!(packages
        .link(&lock(&private), None, "app")
        .err()
        .unwrap()
        .contains("not exported"));
    let missing = PackageLock::parse(&format!(
        "BINA-LOCK 1\npackage app app 1.0.0 {good}\nroot app app\n"
    ))
    .unwrap();
    assert!(packages
        .link(&missing, None, "app")
        .err()
        .unwrap()
        .contains("undeclared dependency"));
    assert!(compiler::check_source(
        "import util.add(x: Int) -> Int; fn main() -> Int { util.add(true) }"
    )
    .is_err());
    assert!(compiler::check_source("fn main() -> Int { util.add(1) }").is_err());
}

#[test]
fn compiled_ir_revalidates_types_and_does_not_retain_source_graph() {
    use compiler::Val;
    let p=compiler::check_source("fn hidden(x: Int) -> Int { x + 1 } pub fn inc(x: Int) -> Int { hidden(x) } pub fn flag(x: Bool) -> Bool { if x { false } else { true } } fn main() -> Int { 0 }").unwrap();
    let bytes = compiler::compile_package(&p).unwrap();
    assert!(bytes.starts_with(compiler::COMPILED_MAGIC));
    assert!(!bytes.windows(6).any(|w| w == b"hidden"));
    let decoded = compiler::load_compiled_package(&bytes).unwrap();
    assert_eq!(decoded.exports(), p.exports());
    assert_eq!(
        decoded.call_export("inc", &[Val::Int(41)]).unwrap(),
        Val::Int(42)
    );
    assert_eq!(
        decoded.call_export("flag", &[Val::Bool(true)]).unwrap(),
        Val::Bool(false)
    );
    assert!(decoded.call_export("hidden", &[Val::Int(41)]).is_err());
    assert_eq!(compiler::compile_package(&decoded).unwrap(), bytes);
    for n in 0..bytes.len() {
        assert!(
            compiler::load_compiled_package(&bytes[..n]).is_err(),
            "accepted truncated IR at {n}"
        );
    }
    let mut extra = bytes.clone();
    extra.push(0);
    assert!(compiler::load_compiled_package(&extra).is_err());
    let mut bad = bytes.clone();
    bad[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(compiler::load_compiled_package(&bad).is_err());
    // A well-formed opcode sequence with the wrong operand type must fail.
    let mut bad =
        compiler::compile_package(&compiler::check_source("fn main() -> Int { 1 + 2 }").unwrap())
            .unwrap();
    assert_eq!(bad[20], 5);
    assert_eq!(bad[21], 0);
    bad[21] = 9; // Int + Int becomes Int && Int
    assert!(compiler::load_compiled_package(&bad).is_err());
}

#[test]
fn compiled_and_source_packages_mix_after_original_graphs_are_deleted() {
    use std::process::Command;
    let d = Temp::new();
    let cache = d.0.join("cache");
    let mut store = PackageStore::open(&cache).unwrap();
    let publish = |name: &str, code: &str, compiled: bool| {
        let path = d.0.join(format!("{name}.bnet"));
        let world = compiler::parse_graph(&compiler::source_to_graph(code).unwrap()).unwrap();
        let mut graph = Store::in_memory();
        persist::install(&mut graph, &world).unwrap();
        graph.save_final_state(&path).unwrap();
        let hash = if compiled {
            let out = d.0.join(format!("{name}.bpk"));
            let result = Command::new(env!("CARGO_BIN_EXE_bina"))
                .args([
                    "package-compile-ir",
                    path.to_str().unwrap(),
                    out.to_str().unwrap(),
                ])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(binary_grammar_exp::packages::compile_ir_source_file(&path, &out).is_err());
            let hash = store.publish(&out).unwrap();
            assert_eq!(store.publish(&out).unwrap(), hash);
            fs::remove_file(out).unwrap();
            hash
        } else {
            store.publish(&path).unwrap()
        };
        fs::remove_file(path).unwrap();
        hash
    };
    let one = publish(
        "one",
        "pub fn add(x: Int) -> Int { x + 1 } fn main() -> Int { 0 }",
        true,
    );
    let two = publish(
        "two",
        "pub fn add(x: Int) -> Int { x + 2 } fn main() -> Int { 0 }",
        false,
    );
    let wrap=publish("wrap","import util.add(x: Int) -> Int; pub fn total(x: Int) -> Int { util.add(x) } fn main() -> Int { 0 }",true);
    let app=publish("app","import order.total(x: Int) -> Int; import goods.total(x: Int) -> Int; fn main() -> Int { order.total(10) * 100 + goods.total(10) }",false);
    let lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage app app 1.0.0 {app}\npackage order wrapper 1.0.0 {wrap}\npackage goods wrapper 1.0.0 {wrap}\npackage one util 1.0.0 {one}\npackage two util 2.0.0 {two}\nroot app app\ndep app order order\ndep app goods goods\ndep order util one\ndep goods util two\n")).unwrap();
    assert!(!cache.join(format!("{one}.bnet")).exists());
    assert!(cache.join(format!("{one}.bpk")).exists());
    let a = store.load(&lock, Some("app"), "order").unwrap();
    let b = store.load(&lock, Some("app"), "goods").unwrap();
    assert!(a.is_compiled() && a.graph().is_none());
    assert!(a.shares_payload(&b));
    assert_eq!(a.interface().unwrap()[0].name, "total");
    let checkout = d.0.join("forbidden.bnet");
    assert!(a.checkout(&checkout).is_err());
    assert!(!checkout.exists());
    assert_eq!(
        store
            .link(&lock, None, "app")
            .unwrap()
            .run()
            .unwrap()
            .to_string(),
        "1112"
    );
    let lock_path = d.0.join("bina.lock");
    fs::write(&lock_path, lock.encode().unwrap()).unwrap();
    let exe = d.0.join(if cfg!(windows) { "mixed.exe" } else { "mixed" });
    let result = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            "package-build",
            cache.to_str().unwrap(),
            lock_path.to_str().unwrap(),
            "app",
            exe.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    drop(a);
    drop(b);
    drop(store);
    fs::remove_dir_all(cache).unwrap();
    fs::remove_file(lock_path).unwrap();
    let out = Command::new(exe).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "1112");
}

#[test]
fn native_exports_link_two_versions_without_source() {
    use std::process::Command;
    let d = Temp::new();
    let mut objects = Vec::new();
    let mut declarations = String::new();
    let mut calls = Vec::new();
    for (digit, value) in [('a', 1), ('b', 2)] {
        let namespace = digit.to_string().repeat(64);
        let program = compiler::check_source(&format!(
            "pub fn add(x: Int) -> Int {{ x + {value} }} fn main() -> Int {{ 0 }}"
        ))
        .unwrap();
        assert!(program.emit_native_library_rust("invalid").is_err());
        let code = program.emit_native_library_rust(&namespace).unwrap();
        let source = d.0.join(format!("{digit}.rs"));
        let object = d.0.join(format!("{digit}.o"));
        fs::write(&source, code).unwrap();
        assert!(Command::new("rustc")
            .args([
                "--edition=2021",
                "--crate-type=lib",
                "--emit=obj",
                "-O",
                "-C",
                "panic=abort",
                "-C",
                "overflow-checks=yes",
                "--crate-name"
            ])
            .arg(format!("native_{digit}"))
            .arg(&source)
            .arg("-o")
            .arg(&object)
            .status()
            .unwrap()
            .success());
        fs::remove_file(source).unwrap();
        let symbol = format!("bina_{namespace}_0");
        declarations.push_str(&format!("extern \"C\" {{ fn {symbol}(x: i64) -> i64; }}\n"));
        calls.push(format!("assert_eq!({symbol}(40), {});", 40 + value));
        objects.push(object);
    }
    let caller = d.0.join("caller.rs");
    let exe = d.0.join(format!("caller{}", std::env::consts::EXE_SUFFIX));
    fs::write(
        &caller,
        format!(
            "{declarations} fn main() {{ unsafe {{ {} }} }}",
            calls.join(" ")
        ),
    )
    .unwrap();
    let mut rustc = Command::new("rustc");
    rustc
        .args(["--edition=2021", "-C", "panic=abort"])
        .arg(&caller)
        .arg("-o")
        .arg(&exe);
    for object in &objects {
        rustc
            .arg("-C")
            .arg(format!("link-arg={}", object.display()));
    }
    assert!(rustc.status().unwrap().success());
    for object in objects {
        fs::remove_file(object).unwrap();
    }
    assert!(Command::new(exe).status().unwrap().success());
}

#[test]
fn native_bpk_default_compilation_and_mixed_link_without_source() {
    use binary_grammar_exp::{native_package::NativePackage, packages::compile_source_file};
    use std::process::Command;
    let d = Temp::new();
    let cache = d.0.join("cache");
    let mut store = PackageStore::open(&cache).unwrap();
    let graph = |name: &str, code: &str| {
        let path = d.0.join(name);
        let world = compiler::parse_graph(&compiler::source_to_graph(code).unwrap()).unwrap();
        let mut graph = Store::in_memory();
        persist::install(&mut graph, &world).unwrap();
        graph.save_final_state(&path).unwrap();
        path
    };
    let src=graph("one.bnet","fn hidden(x: Int) -> Int { x + 1 } pub fn add(x: Int) -> Int { hidden(x) } fn main() -> Int { 0 }");
    let compiled = d.0.join("one.bpk");
    let cli = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            "package-compile",
            src.to_str().unwrap(),
            compiled.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let data = fs::read(&compiled).unwrap();
    assert!(data.starts_with(binary_grammar_exp::native_package::MAGIC));
    let package = NativePackage::decode(&data).unwrap();
    assert_eq!(package.exports()[0].name, "add");
    assert_eq!(
        package.target(),
        binary_grammar_exp::native_package::host_target().unwrap()
    );
    assert_eq!(package.encode().unwrap(), data);
    assert!(compile_source_file(&src, &compiled).is_err());
    assert!(NativePackage::decode(&data[..data.len() - 1]).is_err());
    let mut broken = data.clone();
    let mid = broken.len() / 2;
    broken[mid] ^= 1;
    assert!(NativePackage::decode(&broken).is_err());
    let one = store.publish(&compiled).unwrap();
    fs::remove_file(&src).unwrap();
    fs::remove_file(&compiled).unwrap();

    // Compile a package whose implementation imports a source dependency.
    // The exact locked source closure is included in its native object.
    let dep = graph(
        "two.bnet",
        "pub fn add(x: Int) -> Int { x + 2 } fn main() -> Int { 0 }",
    );
    let wrapper=graph("wrap.bnet","import util.add(x: Int) -> Int; pub fn add(x: Int) -> Int { util.add(x) } fn main() -> Int { 0 }");
    let dh = store.publish(&dep).unwrap();
    let wh = store.publish(&wrapper).unwrap();
    let build_lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage wrap wrap 2.0.0 {wh}\npackage util util 2.0.0 {dh}\nroot wrap wrap\ndep wrap util util\n")).unwrap();
    let second = d.0.join("two.bpk");
    store
        .compile_linked(&build_lock, None, "wrap", &second)
        .unwrap();
    let two = store.publish(&second).unwrap();
    fs::remove_file(dep).unwrap();
    fs::remove_file(wrapper).unwrap();
    fs::remove_file(second).unwrap();
    fs::remove_file(cache.join(format!("{dh}.bnet"))).unwrap();
    fs::remove_file(cache.join(format!("{wh}.bnet"))).unwrap();
    let src=graph("app.bnet","import a.add(x: Int) -> Int; import b.add(x: Int) -> Int; fn main() -> Int { a.add(10) * 100 + b.add(10) }");
    let app = store.publish(&src).unwrap();
    let lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage app app 1.0.0 {app}\npackage a util 1.0.0 {one}\npackage b util 2.0.0 {two}\nroot app app\ndep app a a\ndep app b b\n")).unwrap();
    let a = store.load(&lock, Some("app"), "a").unwrap();
    assert!(a.is_compiled() && a.graph().is_none());
    assert_eq!(a.interface().unwrap(), package.exports());
    assert!(a.checkout(&d.0.join("no.bnet")).is_err());
    assert!(store.link(&lock, None, "app").is_err());
    assert_eq!(store.run(&lock, None, "app").unwrap(), "1112");
    let bad_src = graph(
        "bad.bnet",
        "import a.add(x: Bool) -> Int; fn main() -> Int { a.add(true) }",
    );
    let bad = store.publish(&bad_src).unwrap();
    let bad_lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage app app 1.0.0 {bad}\npackage a util 1.0.0 {one}\nroot app app\ndep app a a\n")).unwrap();
    let invalid = d.0.join("invalid-exe");
    assert!(store
        .build_native(&bad_lock, None, "app", &invalid)
        .unwrap_err()
        .contains("signature mismatch"));
    assert!(!invalid.exists());

    let path = d.0.join("bina.lock");
    fs::write(&path, lock.encode().unwrap()).unwrap();
    let exe = d.0.join(format!("native{}", std::env::consts::EXE_SUFFIX));
    let build = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            "package-build",
            cache.to_str().unwrap(),
            path.to_str().unwrap(),
            "app",
            exe.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(store.build_native(&lock, None, "app", &exe).is_err());
    drop(a);
    drop(store);
    fs::remove_file(src).unwrap();
    fs::remove_dir_all(cache).unwrap();
    fs::remove_file(path).unwrap();
    let result = Command::new(exe).output().unwrap();
    assert!(result.status.success());
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "1112");
}

#[test]
fn native_bpk_external_imports_share_code_but_keep_distinct_contexts() {
    use binary_grammar_exp::{native_package::NativePackage, packages::compile_source_file};
    use std::process::Command;
    let d = Temp::new();
    let cache = d.0.join("cache");
    let mut store = PackageStore::open(&cache).unwrap();
    let graph = |name: &str, code: &str| {
        let path = d.0.join(name);
        let world = compiler::parse_graph(&compiler::source_to_graph(code).unwrap()).unwrap();
        let mut graph = Store::in_memory();
        persist::install(&mut graph, &world).unwrap();
        graph.save_final_state(&path).unwrap();
        path
    };
    let publish_native = |src: &Path, dest: &Path, store: &PackageStore| {
        compile_source_file(src, dest).unwrap();
        let hash = store.publish(dest).unwrap();
        fs::remove_file(src).unwrap();
        fs::remove_file(dest).unwrap();
        hash
    };
    let one = graph("one.bnet", "pub fn add(x: Int) -> Int { x + 1 } pub fn ready() -> Bool { true } fn main() -> Int { 0 }");
    let h1 = store.publish(&one).unwrap();
    fs::remove_file(one).unwrap();
    let two = graph("two.bnet", "pub fn add(x: Int) -> Int { x + 2 } pub fn ready() -> Bool { false } fn main() -> Int { 0 }");
    let h2 = publish_native(&two, &d.0.join("two.bpk"), &store);
    // The wrapper is compiled without its dependencies present or linked.
    let wrapper = graph("wrapper.bnet", "import util.add(x: Int) -> Int; import util.ready() -> Bool; pub fn add(x: Int) -> Int { if util.ready() { util.add(x) * 10 } else { util.add(x) } } fn main() -> Int { 0 }");
    let hw = publish_native(&wrapper, &d.0.join("wrapper.bpk"), &store);
    let bytes = fs::read(cache.join(format!("{hw}.bpk"))).unwrap();
    let metadata = NativePackage::decode(&bytes).unwrap();
    assert_eq!(metadata.imports().len(), 2);
    assert_eq!(metadata.exports()[0].name, "add");
    assert_eq!(metadata.encode().unwrap(), bytes);
    let entry = graph("entry.bnet", "import a.add(x: Int) -> Int; import b.add(x: Int) -> Int; fn main() -> Int { a.add(10) * 100 + b.add(10) }");
    let he = store.publish(&entry).unwrap();
    let lock_text = format!("BINA-LOCK 1\npackage app app 1.0.0 {he}\npackage a wrapper 1.0.0 {hw}\npackage b wrapper 1.0.0 {hw}\npackage u1 util 1.0.0 {h1}\npackage u2 util 2.0.0 {h2}\nroot app app\ndep app a a\ndep app b b\ndep a util u1\ndep b util u2\n");
    let lock = PackageLock::parse(&lock_text).unwrap();
    let a = store.load(&lock, Some("app"), "a").unwrap();
    let b = store.load(&lock, Some("app"), "b").unwrap();
    assert!(a.shares_payload(&b));
    assert!(a.graph().is_none());
    assert_eq!(store.run(&lock, None, "app").unwrap(), "11012");
    let path = d.0.join("bina.lock");
    fs::write(&path, lock.encode().unwrap()).unwrap();
    let exe = d.0.join(format!("mixed{}", std::env::consts::EXE_SUFFIX));
    let build = Command::new(env!("CARGO_BIN_EXE_bina"))
        .args([
            "package-build",
            cache.to_str().unwrap(),
            path.to_str().unwrap(),
            "app",
            exe.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    // Missing bindings and type-incompatible source dependencies are rejected.
    let bad = graph("bad.bnet", "pub fn add(x: Bool) -> Int { if x { 1 } else { 0 } } pub fn ready() -> Bool { true } fn main() -> Int { 0 }");
    let bad_hash = store.publish(&bad).unwrap();
    let wrong = PackageLock::parse(&lock_text.replace(&h1, &bad_hash)).unwrap();
    let invalid = d.0.join("invalid");
    assert!(store
        .build_native(&wrong, None, "app", &invalid)
        .unwrap_err()
        .contains("signature mismatch"));
    assert!(!invalid.exists());
    // Keep u1 reachable through an unrelated root, but remove the required alias.
    let missing =
        PackageLock::parse(&lock_text.replace("dep a util u1\n", "root unused u1\n")).unwrap();
    assert!(store.build_native(&missing, None, "app", &invalid).is_err());
    assert!(!invalid.exists());
    drop(a);
    drop(b);
    drop(store);
    fs::remove_file(entry).unwrap();
    fs::remove_file(bad).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir_all(cache).unwrap();
    let output = Command::new(exe).output().unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "11012");
}

#[test]
fn package_info_is_read_only_paged_and_distinguishes_native() {
    let d = Temp::new();
    let src = d.0.join("util.bnet");
    let world=compiler::parse_graph(&compiler::source_to_graph("fn private(x: Int) -> Int { x } pub fn add(x: Int) -> Int { private(x) + 1 } pub fn ready() -> Bool { true } fn main() -> Int { 0 }").unwrap()).unwrap();
    let mut graph = Store::in_memory();
    persist::install(&mut graph, &world).unwrap();
    graph.save_final_state(&src).unwrap();
    let cache = d.0.join("cache");
    let store = PackageStore::open(&cache).unwrap();
    let bpk = d.0.join("util.bpk");
    binary_grammar_exp::packages::compile_source_file(&src, &bpk).unwrap();
    let a = store.publish(&src).unwrap();
    let b = store.publish(&bpk).unwrap();
    let lock = d.0.join("bina.lock");
    fs::write(
        &lock,
        format!(
            "BINA-LOCK 1\npackage a util 1.0.0 {a}\npackage b util 2.0.0 {b}\nroot a a\nroot b b\n"
        ),
    )
    .unwrap();
    let info = |cache: &std::path::Path, alias: &str, offset: &str, limit: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("package-info")
            .arg(cache)
            .arg(&lock)
            .args(["-", alias, offset, limit])
            .output()
            .unwrap()
    };
    let source = info(&cache, "a", "0", "1");
    assert!(
        source.status.success(),
        "{}",
        String::from_utf8_lossy(&source.stderr)
    );
    let text = String::from_utf8(source.stdout).unwrap();
    assert!(
        text.contains("kind bnet\n")
            && text.contains("exports 2\n")
            && text.contains("fn add Int Int\n")
    );
    assert!(!text.contains("private") && !text.contains("fn ready"));
    let native = info(&cache, "b", "1", "1");
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let text = String::from_utf8(native.stdout).unwrap();
    assert!(
        text.contains("kind bpk-native\n")
            && text.contains("fn ready Bool\n")
            && !text.contains("fn add")
    );
    assert!(!info(&cache, "a", "0", "33").status.success());
    let missing = d.0.join("missing");
    assert!(!info(&missing, "a", "0", "1").status.success());
    assert!(!missing.exists());
}

#[test]
fn stage_development_and_upgrade_keep_original_lock_and_other_instances() {
    use binary_grammar_exp::packages::StageRequest;
    use std::process::Command;
    let d = Temp::new();
    let cache = d.0.join("cache");
    let mut store = PackageStore::open(&cache).unwrap();
    let graph = |name: &str, code: &str| {
        let path = d.0.join(name);
        let world = compiler::parse_graph(&compiler::source_to_graph(code).unwrap()).unwrap();
        let mut graph = Store::in_memory();
        persist::install(&mut graph, &world).unwrap();
        graph.save_final_state(&path).unwrap();
        path
    };
    let util = graph(
        "util.bnet",
        "pub fn add(x: Int) -> Int { x + 1 } fn main() -> Int { 0 }",
    );
    let h = store.publish(&util).unwrap();
    let wrapper=graph("wrapper.bnet","import util.add(x: Int) -> Int; pub fn add(x: Int) -> Int { util.add(x) } fn main() -> Int { 0 }");
    let w = d.0.join("wrapper.bpk");
    binary_grammar_exp::packages::compile_source_file(&wrapper, &w).unwrap();
    let hw = store.publish(&w).unwrap();
    let app=graph("app.bnet","import a.add(x: Int) -> Int; import b.add(x: Int) -> Int; fn main() -> Int { a.add(10) * 100 + b.add(10) }");
    let ha = store.publish(&app).unwrap();
    let original = d.0.join("bina.lock");
    fs::write(&original,format!("BINA-LOCK 1\npackage app app 1.0.0 {ha}\npackage a wrapper 1.0.0 {hw}\npackage b wrapper 1.0.0 {hw}\npackage u1 util 1.0.0 {h}\npackage u2 util 1.0.0 {h}\nroot app app\ndep app a a\ndep app b b\ndep a util u1\ndep b util u2\n")).unwrap();
    let base = PackageLock::read(&original).unwrap();
    let rev = base.revision().unwrap();
    let lock_before = fs::read(&original).unwrap();
    let cache_before = fs::read(cache.join(format!("{h}.bnet"))).unwrap();
    let copy = d.0.join("development.bnet");
    let checkout = |revision: &str| {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("package-checkout-checked")
            .arg(&cache)
            .arg(&original)
            .args(["a", "util", revision])
            .arg(&copy)
            .output()
            .unwrap()
    };
    assert!(!checkout("stale").status.success());
    assert!(!copy.exists());
    assert!(checkout(&rev).status.success());
    assert!(!checkout(&rev).status.success());
    let updated = graph(
        "updated.bnet",
        "pub fn add(x: Int) -> Int { x + 9 } fn main() -> Int { 0 }",
    );
    // Edit only the checked-out copy; the immutable original is untouched.
    fs::copy(&updated, &copy).unwrap();
    let candidate = d.0.join("development.lock");
    let cli = Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("package-stage-development")
        .arg(&cache)
        .arg(&original)
        .args(["a", "util", "1.0.1-dev.1", &rev])
        .arg(&copy)
        .arg(&candidate)
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let dev = PackageLock::read(&candidate).unwrap();
    assert_eq!(dev.packages["u1"].version, "1.0.1-dev.1");
    assert_eq!(dev.packages["u2"].sha256, h);
    assert_ne!(dev.packages["u1"].sha256, h);
    assert_eq!(store.run(&base, None, "app").unwrap(), "1111");
    assert_eq!(store.run(&dev, None, "app").unwrap(), "1911");
    let upgrade = d.0.join("upgrade.lock");
    let native = d.0.join("updated.bpk");
    binary_grammar_exp::packages::compile_source_file(&updated, &native).unwrap();
    let target = store.publish(&native).unwrap();
    store
        .stage_upgrade(
            &base,
            StageRequest {
                owner: Some("a"),
                alias: "util",
                version: "2.0.0",
                expected_revision: &rev,
                destination: &upgrade,
            },
            &target,
        )
        .unwrap();
    let next = PackageLock::read(&upgrade).unwrap();
    assert_eq!(next.packages["u1"].version, "2.0.0");
    assert_eq!(store.run(&next, None, "app").unwrap(), "1911");
    assert_eq!(fs::read(&original).unwrap(), lock_before);
    assert_eq!(
        fs::read(cache.join(format!("{h}.bnet"))).unwrap(),
        cache_before
    );
    let invalid = d.0.join("invalid.lock");
    let bad = graph(
        "bad.bnet",
        "pub fn add(x: Bool) -> Int { if x { 1 } else { 0 } } fn main() -> Int { 0 }",
    );
    let request = |version, revision, destination| StageRequest {
        owner: Some("a"),
        alias: "util",
        version,
        expected_revision: revision,
        destination,
    };
    let count = fs::read_dir(&cache).unwrap().count();
    assert!(store
        .stage_development(&base, request("1.0.1-dev.2", &rev, &invalid), &bad)
        .unwrap_err()
        .contains("incompatible public signature"));
    assert!(!invalid.exists());
    assert_eq!(fs::read_dir(&cache).unwrap().count(), count);
    assert!(store
        .stage_development(&base, request("1.0.1-dev.2", "stale", &invalid), &copy)
        .is_err());
    assert!(store
        .stage_development(&base, request("1.0.1-dev.2", &rev, &candidate), &copy)
        .is_err());
    assert!(store
        .stage_upgrade(&base, request("0.9.0", &rev, &invalid), &target)
        .is_err());
    assert!(!invalid.exists());
    assert_eq!(fs::read(&original).unwrap(), lock_before);

    // Competing processes may fail on either the writer lock or the stale
    // active revision, but exactly one may promote this candidate.
    let new_rev = next.revision().unwrap();
    let backup_a = d.0.join("backup-a.lock");
    let backup_b = d.0.join("backup-b.lock");
    let switch = |from: &Path, old: &str, new: &str, backup: &Path| {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("package-switch")
            .arg(&cache)
            .arg(&original)
            .arg(from)
            .arg(old)
            .arg(new)
            .arg(backup)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut a = switch(&upgrade, &rev, &new_rev, &backup_a);
    let mut b = switch(&upgrade, &rev, &new_rev, &backup_b);
    let a_ok = a.wait().unwrap().success();
    let b_ok = b.wait().unwrap().success();
    assert_ne!(a_ok, b_ok);
    let backup = if a_ok { &backup_a } else { &backup_b };
    assert_eq!(fs::read(backup).unwrap(), lock_before);
    let promoted = PackageLock::read(&original).unwrap();
    assert_eq!(promoted.revision().unwrap(), new_rev);
    assert_eq!(store.run(&promoted, None, "app").unwrap(), "1911");

    let rejected = d.0.join("rejected.lock");
    assert!(!switch(backup, &rev, &rev, &rejected)
        .wait()
        .unwrap()
        .success());
    assert!(!switch(backup, &new_rev, "stale", &rejected)
        .wait()
        .unwrap()
        .success());
    assert!(!switch(backup, &new_rev, &rev, backup)
        .wait()
        .unwrap()
        .success());
    assert!(!rejected.exists());
    let mut bad_topology = promoted.clone();
    bad_topology.roots.insert("extra".into(), "u2".into());
    fs::write(&invalid, bad_topology.encode().unwrap()).unwrap();
    assert!(!switch(
        &invalid,
        &new_rev,
        &bad_topology.revision().unwrap(),
        &rejected
    )
    .wait()
    .unwrap()
    .success());
    let bad_digest = store.publish(&bad).unwrap();
    let mut incompatible = promoted.clone();
    incompatible.packages.get_mut("u1").unwrap().sha256 = bad_digest;
    fs::write(&invalid, incompatible.encode().unwrap()).unwrap();
    assert!(!switch(
        &invalid,
        &new_rev,
        &incompatible.revision().unwrap(),
        &rejected
    )
    .wait()
    .unwrap()
    .success());
    assert_eq!(
        PackageLock::read(&original).unwrap().revision().unwrap(),
        new_rev
    );
    assert!(!rejected.exists());
    // Roll back using the identical promotion mechanism and save the version
    // being rolled back, so a later explicit redo remains possible.
    let redo = d.0.join("redo.lock");
    assert!(switch(backup, &new_rev, &rev, &redo)
        .wait()
        .unwrap()
        .success());
    assert_eq!(
        PackageLock::read(&redo).unwrap().revision().unwrap(),
        new_rev
    );
    let rolled_back = PackageLock::read(&original).unwrap();
    assert_eq!(rolled_back.revision().unwrap(), rev);
    assert_eq!(store.run(&rolled_back, None, "app").unwrap(), "1111");
    assert_eq!(
        fs::read(cache.join(format!("{h}.bnet"))).unwrap(),
        cache_before
    );
}

#[test]
fn reusable_shipping_tool_is_compiled_tested_and_invoked_from_exact_lock() {
    use std::process::Command;
    let d = Temp::new();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/tools/shipping-quote");
    let source = root.join("tool.bnet");
    let before = fs::read(&source).unwrap();
    let cache = d.0.join("cache");
    let lock = d.0.join("tool.lock");
    let native = d.0.join("tool.bpk");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .args(args)
            .output()
            .unwrap()
    };
    let ok = |args: &[&str]| {
        let out = run(args);
        assert!(
            out.status.success(),
            "{:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let c = cache.to_str().unwrap();
    let l = lock.to_str().unwrap();
    let hash = ok(&["package-publish", c, source.to_str().unwrap()]);
    fs::write(
        &lock,
        format!("BINA-LOCK 1\npackage shipping shipping 1.0.0 {hash}\nroot shipping shipping\n"),
    )
    .unwrap();
    let revision = ok(&["package-revision", l]);
    let signature = ok(&["package-interface", c, l, "-", "shipping"]);
    assert_eq!(signature, "quote(Int, Int) -> Int");
    for (grams, zone, expected) in [
        ("1", "1", "500"),
        ("1000", "1", "500"),
        ("1001", "1", "700"),
        ("1500", "2", "1200"),
        ("20000", "2", "4800"),
        ("0", "1", "-1"),
        ("20001", "2", "-1"),
        ("1000", "3", "-1"),
        ("9223372036854775807", "1", "-1"),
        ("-9223372036854775808", "1", "-1"),
    ] {
        let report = ok(&[
            "package-test",
            c,
            l,
            &revision,
            "-",
            "shipping",
            "quote",
            expected,
            grams,
            zone,
        ]);
        assert!(report.ends_with("status passed"));
        let actual = ok(&[
            "package-invoke",
            c,
            l,
            &revision,
            "-",
            "shipping",
            "quote",
            grams,
            zone,
        ]);
        assert_eq!(
            actual,
            format!("BINA-PACKAGE-INVOKE 1\nrevision {revision}\nresult {expected}")
        );
    }
    for (rev, function, args) in [
        ("stale", "quote", vec!["1000", "1"]),
        (revision.as_str(), "extra", vec!["1000"]),
        (revision.as_str(), "quote", vec!["true", "1"]),
        (revision.as_str(), "quote", vec!["01000", "1"]),
        (revision.as_str(), "quote", vec!["1000"]),
    ] {
        let mut cmd = vec!["package-invoke", c, l, rev, "-", "shipping", function];
        cmd.extend(args);
        let out = run(&cmd);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    // Compile the trusted authored graph to a native artifact. Automatic
    // invocation and tests must not silently execute native code.
    ok(&[
        "package-compile",
        source.to_str().unwrap(),
        native.to_str().unwrap(),
    ]);
    let digest = ok(&["package-publish", c, native.to_str().unwrap()]);
    fs::write(
        &lock,
        format!("BINA-LOCK 1\npackage shipping shipping 1.0.1 {digest}\nroot shipping shipping\n"),
    )
    .unwrap();
    let native_rev = ok(&["package-revision", l]);
    assert!(!run(&[
        "package-invoke",
        c,
        l,
        &native_rev,
        "-",
        "shipping",
        "quote",
        "1000",
        "1"
    ])
    .status
    .success());
    assert!(!run(&[
        "package-test",
        c,
        l,
        &native_rev,
        "-",
        "shipping",
        "quote",
        "500",
        "1000",
        "1"
    ])
    .status
    .success());
    assert!(!run(&[
        "package-test",
        c,
        l,
        &native_rev,
        "-",
        "shipping",
        "-",
        "700"
    ])
    .status
    .success());
    assert_eq!(fs::read(source).unwrap(), before);
}
