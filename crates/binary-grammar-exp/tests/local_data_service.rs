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

fn ephemeral_token() -> String {
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")
        .unwrap()
        .read_exact(&mut bytes)
        .unwrap();
    bytes.iter().map(|x| format!("{x:02x}")).collect()
}
fn http_start(f: &Fixture, token: &str) -> (Worker, String) {
    http_start_ops(f, token, &["stock"])
}
fn http_start_ops(f: &Fixture, token: &str, operations: &[&str]) -> (Worker, String) {
    let log = f.root.join("http-audit");
    let previous = fs::read_to_string(&log).unwrap_or_default().len();
    let err = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .unwrap();
    let mut w = Worker(
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-serve-http-local")
            .arg(&f.app)
            .arg(&f.store)
            .arg("0")
            .args(operations)
            .env("BINA_QUERY_TOKEN", token)
            .stdout(Stdio::null())
            .stderr(err)
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    let addr = loop {
        assert!(w.0.try_wait().unwrap().is_none());
        let log = fs::read_to_string(&log).unwrap();
        if let Some(line) = log[previous..]
            .lines()
            .find(|l| l.contains("BINA_HTTP_READY address="))
        {
            break line
                .split_whitespace()
                .nth(1)
                .unwrap()
                .strip_prefix("address=")
                .unwrap()
                .to_owned();
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(20));
    };
    assert!(addr.starts_with("127.0.0.1:"));
    (w, addr)
}
fn http_raw(addr: &str, request: &str) -> (u16, String) {
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    let _ = s.read_to_string(&mut response);
    let (header, body) = response
        .split_once("\r\n\r\n")
        .expect("complete HTTP response");
    assert!(header.starts_with("HTTP/1.1 "));
    let status = header
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let size = header
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert_eq!(body.len(), size);
    assert!(header.contains("Content-Type: application/json"));
    (status, body.to_owned())
}
fn http(addr: &str, token: Option<&str>, body: Option<&str>) -> (u16, String) {
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let request = match body {
        None => format!("GET /v1/status HTTP/1.1\r\nHost: {addr}\r\n{auth}\r\n"),
        Some(body) => format!(
            "POST /v1/query HTTP/1.1\r\nHost: {addr}\r\n{auth}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    };
    http_raw(addr, &request)
}
#[test]
fn http_same_authority_and_value_after_restart() {
    let f = Fixture::new();
    ok(f.cli(&["init"]));
    ok(f.cli(&["reserve", "tea", "req-a"]));
    let direct = ok(f.cli(&["stock", "tea"]));
    let local = f.start();
    let status = ok(f.query(&["status"]));
    assert_eq!(ok(f.query(&["stock", "tea"])), direct);
    drop(local);
    let token = ephemeral_token();
    let (w, addr) = http_start(&f, &token);
    assert_eq!(http(&addr, Some(&token), None), (200, status.clone()));
    assert_eq!(
        http(&addr, Some(&token), Some("operation=stock&arg=tea")),
        (200, direct.clone())
    );
    assert_eq!(http(&addr, None, None).0, 401);
    assert_eq!(
        http(
            &addr,
            Some(&ephemeral_token()),
            Some("operation=stock&arg=tea")
        )
        .0,
        401
    );
    assert_eq!(http(&addr, Some(&token), Some("operation=orders")).0, 403);
    assert_eq!(
        http(
            &addr,
            Some(&token),
            Some("operation=reserve&arg=tea&arg=req-b")
        )
        .0,
        403
    );
    assert_eq!(
        http(&addr, Some(&token), Some("operation=stock&arg=req-a")).0,
        400
    );
    assert_eq!(
        http(
            &addr,
            Some(&token),
            Some("operation=stock&operation=orders&arg=tea")
        )
        .0,
        400
    );
    let bad = |header: &str| {
        http_raw(
            &addr,
            &format!(
                "POST /v1/query HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/x-www-form-urlencoded\r\n{header}\r\n"
            ),
        )
    };
    assert_eq!(bad("Content-Length: 1\r\nContent-Length: 2\r\n").0, 400);
    assert_eq!(bad("Transfer-Encoding: chunked\r\n").0, 400);
    assert_eq!(bad("Content-Length: 5000\r\n").0, 413);
    assert_eq!(
        bad("Origin: https://other.invalid\r\nContent-Length: 0\r\n").0,
        400
    );
    let mut silent = std::net::TcpStream::connect(&addr).unwrap();
    silent
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let mut timed = String::new();
    silent.read_to_string(&mut timed).unwrap();
    assert!(timed.starts_with("HTTP/1.1 408"));
    // Abrupt client disconnect and normal new connection do not affect the store.
    let mut disconnected = std::net::TcpStream::connect(&addr).unwrap();
    disconnected.write_all(b"GET /v1/").unwrap();
    drop(disconnected);
    assert_eq!(http(&addr, Some(&token), None), (200, status.clone()));
    assert!(!f.cli(&["stock", "tea"]).status.success());
    drop(w);
    assert!(std::net::TcpStream::connect(&addr).is_err());
    let changed = ephemeral_token();
    let (w, addr) = http_start(&f, &changed);
    assert_eq!(http(&addr, Some(&token), None).0, 401);
    assert_eq!(http(&addr, Some(&changed), None), (200, status));
    assert_eq!(
        http(&addr, Some(&changed), Some("operation=stock&arg=tea")),
        (200, direct.clone())
    );
    drop(w);
    assert_eq!(ok(f.cli(&["stock", "tea"])), direct);
    let audit = fs::read_to_string(f.root.join("http-audit")).unwrap();
    assert!(
        audit.contains("principal=configured-token operation=stock outcome=ok")
            && audit.contains("operation=denied outcome=rejected")
            && audit.contains("unauthenticated")
    );
    assert!(
        !audit.contains(&token)
            && !audit.contains(&changed)
            && !audit.contains("req-a")
            && !audit.contains("req-b")
    );
}
#[test]
fn http_requires_token_and_read_only_allowlist() {
    let f = Fixture::new();
    ok(f.cli(&["init"]));
    let cmd = |token: Option<&str>, op: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bina"));
        c.arg("app-serve-http-local")
            .arg(&f.app)
            .arg(&f.store)
            .args(["0", op])
            .env_remove("BINA_QUERY_TOKEN");
        if let Some(t) = token {
            c.env("BINA_QUERY_TOKEN", t);
        }
        c.output().unwrap()
    };
    reject(cmd(None, "stock"), "TOKEN required");
    reject(cmd(Some("not-token"), "stock"), "64 hex");
    reject(
        cmd(Some(&ephemeral_token()), "reserve"),
        "read-only operations",
    );
}

fn interface_fixture(add_orders: bool, incompatible: bool) -> Fixture {
    let mut f = Fixture::new();
    let base = f.app.parent().unwrap().to_owned();
    let raw = fs::read_to_string(&f.app).unwrap();
    let mut declaration = raw
        .lines()
        .filter(|line| add_orders || !line.starts_with("op orders "))
        .collect::<Vec<_>>()
        .join("\n");
    if incompatible {
        declaration = declaration.replace(
            "stock:r,orders:r - 0 stock",
            "stock:r,orders:r - 0 available",
        );
        declaration.push_str("\ninterface-version stock 2");
    }
    declaration.push_str("\ninterface mall-public\n");
    f.app = f.root.join("mall-interface.bapp");
    fs::write(&f.app, declaration).unwrap();
    for name in [
        "reference-mall-stock.bina",
        "reference-mall-orders.bina",
        "reference-mall-reserve.bina",
    ] {
        fs::copy(base.join(name), f.root.join(name)).unwrap();
    }
    ok(f.cli(&["init"]));
    ok(f.cli(&["reserve", "tea", "req-a"]));
    f
}
fn describe(addr: &str, token: &str) -> (u16, String) {
    http_raw(
        addr,
        &format!(
            "GET /v1/interface HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\n\r\n"
        ),
    )
}
fn method_version(desc: &str, method: &str) -> String {
    let prefix = format!("\"method\":\"{method}\",\"version\":\"");
    let version = desc
        .split_once(&prefix)
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    assert_eq!(version.len(), 64);
    version.to_owned()
}
fn call(
    addr: &str,
    token: &str,
    service: &str,
    method: &str,
    version: &str,
    args: &str,
) -> (u16, String) {
    let body = format!("service={service}&operation={method}&version={version}{args}");
    http_raw(
        addr,
        &format!(
            "POST /v1/call HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    )
}
#[test]
fn public_interface_dynamic_versions_and_graph_authority() {
    let old = interface_fixture(false, false);
    let token = ephemeral_token();
    let (w, addr) = http_start(&old, &token);
    let status = http(&addr, Some(&token), None).1;
    let (code, desc) = describe(&addr, &token);
    assert_eq!(code, 200);
    assert!(
        desc.contains("\"service\":\"mall-public\"")
            && desc.contains("\"type\":\"Product\"")
            && desc.contains("\"kind\":\"Int\",\"field\":\"stock\"")
    );
    assert!(
        !desc.contains("reserve")
            && !desc.contains("orders")
            && !desc.contains("reference-mall")
            && !desc.contains("req-a")
            && !desc.contains("biface-")
    );
    let version = method_version(&desc, "stock");
    assert_eq!(
        call(&addr, &token, "mall-public", "stock", &version, "&arg=tea"),
        (200, r#"{"stock":1}"#.into())
    );
    assert_eq!(
        http(&addr, Some(&token), Some("operation=stock&arg=tea")).0,
        409
    );
    assert_eq!(
        call(
            &addr,
            &token,
            "mall-public",
            "reserve",
            &version,
            "&arg=tea&arg=req-b"
        )
        .0,
        403
    );
    assert_eq!(
        call(
            &addr,
            &token,
            "wrong-service",
            "stock",
            &version,
            "&arg=tea"
        )
        .0,
        403
    );
    assert_eq!(
        call(
            &addr,
            &token,
            "mall-public",
            "stock",
            &version,
            "&arg=req-a"
        )
        .0,
        400
    );
    assert_eq!(
        http_raw(
            &addr,
            &format!("GET /v1/interface HTTP/1.1\r\nHost: {addr}\r\n\r\n")
        )
        .0,
        401
    );
    assert_eq!(http(&addr, Some(&token), None).1, status);
    drop(w);
    let (w, addr) = http_start(&old, &token);
    assert_eq!(describe(&addr, &token).1, desc);
    assert_eq!(http(&addr, Some(&token), None).1, status);
    drop(w);
    // A separate graph initialized from a truly additive Bina declaration has
    // the same service/method identity, same stock signature, and new orders.
    let added = interface_fixture(true, false);
    let (w, addr) = http_start_ops(&added, &token, &["stock", "orders"]);
    let new_status = http(&addr, Some(&token), None).1;
    let (_, new_desc) = describe(&addr, &token);
    assert_ne!(new_desc, desc);
    assert_eq!(method_version(&new_desc, "stock"), version);
    assert_eq!(
        call(&addr, &token, "mall-public", "stock", &version, "&arg=tea"),
        (200, r#"{"stock":1}"#.into())
    );
    let orders = method_version(&new_desc, "orders");
    assert_eq!(
        call(&addr, &token, "mall-public", "orders", &orders, ""),
        (200, r#"{"orders":1}"#.into())
    );
    assert!(!new_desc.contains("reserve"));
    drop(w);
    // Revoking an already discovered method overrides its existing version.
    let (w, addr) = http_start(&added, &token);
    assert_eq!(describe(&addr, &token).1, desc);
    assert_eq!(
        call(&addr, &token, "mall-public", "orders", &orders, "").0,
        403
    );
    assert_eq!(http(&addr, Some(&token), None).1, new_status);
    drop(w);
    let changed = interface_fixture(true, true);
    let (w, addr) = http_start_ops(&changed, &token, &["stock", "orders"]);
    let (_, changed_desc) = describe(&addr, &token);
    let new_version = method_version(&changed_desc, "stock");
    assert_ne!(new_version, version);
    assert_eq!(method_version(&changed_desc, "orders"), orders);
    assert_eq!(
        call(&addr, &token, "mall-public", "stock", &version, "&arg=tea"),
        (409, r#"{"error":"version_mismatch"}"#.into())
    );
    assert_eq!(
        call(
            &addr,
            &token,
            "mall-public",
            "stock",
            &new_version,
            "&arg=tea"
        ),
        (200, r#"{"available":1}"#.into())
    );
    assert!(changed_desc.contains("\"revision\":\"2\""));
    drop(w);
    // This is not a declaration hot migration. Old Store stays bound and refuses
    // incompatible declaration regardless of the stable public service identity.
    let wrong = Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("app-serve-http-local")
        .arg(&changed.app)
        .arg(&old.store)
        .args(["0", "stock"])
        .env("BINA_QUERY_TOKEN", &token)
        .output()
        .unwrap();
    reject(wrong, "not bound");
    let mut store = binary_storage::Store::open(&old.store).unwrap();
    let signature = store
        .symbols()
        .resolve(&format!("biface-signature-{version}"))
        .unwrap();
    let param = store
        .symbols()
        .resolve(&format!("biface-param-{version}-0"))
        .unwrap();
    assert!(store.graph().exists(signature, param));
    let product = store.symbols().resolve("Product").unwrap();
    assert!(store.graph().exists(param, product));
    let mut delta = store.builder();
    delta.disconnect(param, product);
    store.commit(&delta.build()).unwrap();
    drop(store);
    let corrupt = Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("app-serve-http-local")
        .arg(&old.app)
        .arg(&old.store)
        .args(["0", "stock"])
        .env("BINA_QUERY_TOKEN", &token)
        .output()
        .unwrap();
    reject(corrupt, "interface graph shape mismatch");
}
