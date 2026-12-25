#![cfg(any(target_os = "macos", target_os = "linux"))]
use std::{
    fs,
    io::{Read, Write},
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
struct Fixture {
    root: PathBuf,
    app: PathBuf,
    store: PathBuf,
    socket: PathBuf,
    audit: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(format!(
            "/tmp/bds-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let app =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system/mall.bapp");
        Self {
            app,
            store: root.join("store"),
            socket: root.join("sock"),
            audit: root.join("audit"),
            root,
        }
    }
    fn cli(&self, words: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app")
            .arg(&self.app)
            .arg(&self.store)
            .args(words)
            .output()
            .unwrap()
    }
    fn query(&self, words: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-query-local")
            .arg(&self.socket)
            .args(words)
            .output()
            .unwrap()
    }
    fn start(&self) -> Worker {
        let f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.audit)
            .unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-serve-local")
            .arg(&self.app)
            .arg(&self.store)
            .arg(&self.socket)
            .arg("stock")
            .stdout(Stdio::null())
            .stderr(f)
            .spawn()
            .unwrap();
        let mut worker = Worker(child);
        let t = Instant::now();
        loop {
            assert!(
                worker.0.try_wait().unwrap().is_none(),
                "{}",
                fs::read_to_string(&self.audit).unwrap()
            );
            let o = self.query(&["status"]);
            if o.status.success() {
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(5),
                "{}",
                fs::read_to_string(&self.audit).unwrap()
            );
            thread::sleep(Duration::from_millis(25));
        }
        worker
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn ok(o: Output) -> String {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().to_owned()
}
fn reject(o: Output, reason: &str) {
    assert!(!o.status.success());
    assert!(
        String::from_utf8_lossy(&o.stderr).contains(reason),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(o.stdout.is_empty());
}
#[test]
fn same_mall_semantics_independent_process_and_restart() {
    let f = Fixture::new();
    assert_eq!(ok(f.cli(&["init"])), r#"{"result":"initialized"}"#);
    assert_eq!(
        ok(f.cli(&["reserve", "tea", "req-a"])),
        r#"{"result":"created"}"#
    );
    let direct = ok(f.cli(&["stock", "tea"]));
    assert_eq!(direct, r#"{"stock":1}"#);
    let direct_cup = ok(f.cli(&["stock", "cup"]));
    let w = f.start();
    let pid = w.0.id();
    let status = ok(f.query(&["status"]));
    assert!(status.contains("ready"));
    assert_eq!(ok(f.query(&["stock", "tea"])), direct);
    assert_eq!(ok(f.query(&["stock", "cup"])), direct_cup);
    reject(f.query(&["reserve", "tea", "req-b"]), "not authorized");
    reject(f.query(&["orders"]), "not authorized");
    reject(f.query(&["stock", "req-a"]), "query rejected");
    assert_eq!(ok(f.query(&["status"])), status);
    // Client process dies while an incomplete connection temporarily occupies server;
    // disconnect releases it, service remains the same process and answers anew.
    let mut incomplete = UnixStream::connect(&f.socket).unwrap();
    incomplete.write_all(b"stock").unwrap();
    let mut client = Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("app-query-local")
        .arg(&f.socket)
        .args(["stock", "tea"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(80));
    client.kill().unwrap();
    let _ = client.wait().unwrap();
    drop(incomplete);
    let mut oversized = UnixStream::connect(&f.socket).unwrap();
    oversized.write_all(&vec![b'x'; 4097]).unwrap();
    oversized.write_all(b"\n").ok();
    let mut reply = String::new();
    oversized.read_to_string(&mut reply).ok();
    assert!(reply.contains("request budget"), "{reply}");
    assert_eq!(ok(f.query(&["stock", "tea"])), direct);
    assert_eq!(w.0.id(), pid);
    assert_eq!(ok(f.query(&["status"])), status);
    // A connected but silent peer cannot hold the service forever.
    let mut stalled = UnixStream::connect(&f.socket).unwrap();
    stalled
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let mut response = String::new();
    stalled.read_to_string(&mut response).unwrap();
    assert!(response.contains("transport read timeout"), "{response}");
    assert_eq!(ok(f.query(&["stock", "tea"])), direct);
    // Service owns the Store; no hidden same-process fallback or competing writer.
    assert!(!f.cli(&["stock", "tea"]).status.success());
    drop(w);
    reject(f.query(&["stock", "tea"]), "service unavailable");
    let w = f.start();
    assert_ne!(w.0.id(), pid);
    assert_eq!(ok(f.query(&["stock", "tea"])), direct);
    assert_eq!(ok(f.query(&["status"])), status);
    drop(w);
    assert_eq!(ok(f.cli(&["stock", "tea"])), direct);
    let audit = fs::read_to_string(&f.audit).unwrap();
    assert!(
        audit.contains("operation=stock outcome=ok")
            && audit.contains("operation=denied outcome=rejected")
            && audit.contains("operation=stock outcome=rejected")
            && audit.contains("operation=invalid outcome=rejected")
    );
    assert!(!audit.contains("req-a") && !audit.contains("req-b"));
}
#[test]
fn rejects_public_socket_path_and_write_grant() {
    let f = Fixture::new();
    ok(f.cli(&["init"]));
    let serve = |socket: &Path, op: &str| {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-serve-local")
            .arg(&f.app)
            .arg(&f.store)
            .arg(socket)
            .arg(op)
            .output()
            .unwrap()
    };
    reject(serve(&f.socket, "reserve"), "read-only operations");
    let public = f.root.join("public");
    fs::create_dir(&public).unwrap();
    fs::set_permissions(&public, fs::Permissions::from_mode(0o755)).unwrap();
    reject(serve(&public.join("sock"), "stock"), "must be private");
    fs::write(&f.socket, "preserve").unwrap();
    reject(serve(&f.socket, "stock"), "non-owned socket path");
    assert_eq!(fs::read_to_string(&f.socket).unwrap(), "preserve");
}
