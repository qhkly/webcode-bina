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
    compiler::check_world(&persist::load(p.graph()).unwrap())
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
