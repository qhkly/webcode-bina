#![cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "support/unique_temp_dir.rs"]
mod unique_temp_dir;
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
    time::{Duration, Instant},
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
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        let root = unique_temp_dir::try_create_in("bds", Path::new("/tmp"), &builder).unwrap();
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
    http_start_mode(f, token, operations, None)
}
// The service appends its readiness record to stderr. The reader may see
// any prefix of that record, even between "address=" and the bound socket.
// Do not interpret the final incomplete line as a readiness signal.
fn http_ready_address(log: &[u8]) -> Result<Option<String>, String> {
    let prefix = b"BINA_HTTP_READY address=";
    for line in log.split_inclusive(|b| *b == b'\n') {
        if !line.ends_with(b"\n") {
            break;
        }
        let Some(fields) = line.strip_prefix(prefix) else {
            continue;
        };
        let fields = std::str::from_utf8(fields).map_err(|e| e.to_string())?;
        let address = fields
            .split_whitespace()
            .next()
            .ok_or("missing readiness address")?;
        let bound: std::net::SocketAddrV4 = address
            .parse()
            .map_err(|_| format!("invalid readiness address {address:?}"))?;
        if *bound.ip() != std::net::Ipv4Addr::LOCALHOST || bound.port() == 0 {
            return Err(format!("unexpected readiness address {bound}"));
        }
        return Ok(Some(bound.to_string()));
    }
    Ok(None)
}

#[test]
fn http_readiness_requires_complete_log_record() {
    let full = b"BINA_HTTP_READY address=127.0.0.1:43123 read_operations=2 command_pilot=true\n";
    for cut in 0..full.len() {
        assert_eq!(http_ready_address(&full[..cut]).unwrap(), None, "prefix {cut}");
    }
    assert_eq!(
        http_ready_address(full).unwrap(),
        Some("127.0.0.1:43123".to_owned())
    );
    assert_eq!(
        http_ready_address(b"other stderr\nBINA_HTTP_READY address=").unwrap(),
        None
    );
    assert_eq!(http_ready_address(b"unrelated \xff\n").unwrap(), None);
    for malformed in [
        &b"BINA_HTTP_READY address=\n"[..],
        &b"BINA_HTTP_READY address=127.0.0.1:0\n"[..],
        &b"BINA_HTTP_READY address=0.0.0.0:43123\n"[..],
        &b"BINA_HTTP_READY address=127.0.0.1:bad\n"[..],
    ] {
        assert!(http_ready_address(malformed).is_err());
    }
}

fn http_start_mode(
    f: &Fixture,
    token: &str,
    operations: &[&str],
    pilot: Option<&str>,
) -> (Worker, String) {
    let log = f.root.join("http-audit");
    let previous = fs::metadata(&log)
        .map(|m| m.len() as usize)
        .unwrap_or_default();
    let err = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_bina"));
    command
        .arg(if pilot.is_some() {
            "app-serve-http-command-pilot"
        } else {
            "app-serve-http-local"
        })
        .arg(&f.app)
        .arg(&f.store)
        .arg("0");
    if let Some(op) = pilot {
        command.arg(op);
    }
    let mut w = Worker(
        command
            .args(operations)
            .env(
                if pilot.is_some() {
                    "BINA_COMMAND_PILOT_TOKEN"
                } else {
                    "BINA_QUERY_TOKEN"
                },
                token,
            )
            .stdout(Stdio::null())
            .stderr(err)
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    let addr = loop {
        assert!(w.0.try_wait().unwrap().is_none());
        let log = fs::read(&log).unwrap();
        if let Some(address) = http_ready_address(&log[previous..]).unwrap() {
            break address;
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

fn publication(f: &Fixture, epoch: Option<u64>, ops: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_bina"));
    c.arg(if epoch.is_some() {
        "app-interface-publish"
    } else {
        "app-interface-publication"
    })
    .arg(&f.app)
    .arg(&f.store);
    if let Some(n) = epoch {
        c.arg(n.to_string()).args(ops);
    }
    c.output().unwrap()
}
fn graph_counts(f: &Fixture) -> (u64, usize, u64) {
    let s = binary_storage::Store::open(&f.store).unwrap();
    (s.commits(), s.graph().node_count(), s.graph().link_count())
}
#[test]
fn persistent_publication_evolves_same_store_without_business_migration() {
    let f = interface_fixture(true, false);
    let initial = graph_counts(&f);
    let direct = ok(f.cli(&["stock", "tea"]));
    let orders_direct = ok(f.cli(&["orders"]));
    let (a, b, anchor) = {
        let s = binary_storage::Store::open(&f.store).unwrap();
        (
            s.symbols().resolve("tea").unwrap(),
            s.symbols().resolve("req-a").unwrap(),
            s.symbols().resolve("biface-service-mall-public").unwrap(),
        )
    };
    assert_eq!(
        ok(publication(&f, None, &[])),
        r#"{"managed":false,"epoch":0,"changed":false,"methods":[]}"#
    );
    reject(
        publication(&f, Some(0), &["reserve"]),
        "read-only operations",
    );
    assert_eq!(graph_counts(&f), initial);
    assert_eq!(
        ok(publication(&f, Some(0), &["stock"])),
        r#"{"managed":true,"epoch":1,"changed":true,"methods":["stock"]}"#
    );
    let p1 = graph_counts(&f);
    assert_eq!(p1.0, initial.0 + 1);
    let token = ephemeral_token();
    let (w, addr) = http_start_ops(&f, &token, &["stock", "orders"]);
    let (_, desc1) = describe(&addr, &token);
    assert!(desc1.contains("\"publication_epoch\":1"));
    assert!(!desc1.contains("orders"));
    let stock = method_version(&desc1, "stock");
    assert_eq!(
        call(&addr, &token, "mall-public", "stock", &stock, "&arg=tea"),
        (200, direct.clone())
    );
    assert_eq!(
        call(&addr, &token, "mall-public", "orders", &stock, "").0,
        403
    );
    // Exclusive Store prevents altering publication under a live service; no
    // client sees a half-swapped policy or performs an arbitrary live edit.
    assert!(
        !publication(&f, Some(1), &["stock", "orders"])
            .status
            .success()
    );
    assert_eq!(describe(&addr, &token).1, desc1);
    drop(w);
    assert_eq!(graph_counts(&f), p1);
    reject(
        publication(&f, Some(1), &["stock", "reserve"]),
        "read-only operations",
    );
    reject(
        publication(&f, Some(1), &["stock", "stock"]),
        "read-only operations",
    );
    reject(
        publication(&f, Some(0), &["stock", "orders"]),
        "epoch mismatch",
    );
    assert_eq!(graph_counts(&f), p1);
    assert!(ok(publication(&f, Some(1), &["stock", "orders"])).contains("\"epoch\":2"));
    let p2 = graph_counts(&f);
    assert_eq!(p2.0, p1.0 + 1);
    assert!(ok(publication(&f, Some(2), &["orders", "stock"])).contains("\"changed\":false"));
    assert_eq!(graph_counts(&f), p2);
    let (w, addr) = http_start_ops(&f, &token, &["stock", "orders"]);
    let (_, desc2) = describe(&addr, &token);
    assert!(desc2.contains("\"publication_epoch\":2"));
    assert_eq!(method_version(&desc2, "stock"), stock);
    let orders = method_version(&desc2, "orders");
    assert_eq!(
        call(&addr, &token, "mall-public", "stock", &stock, "&arg=tea"),
        (200, direct.clone())
    );
    assert_eq!(
        call(&addr, &token, "mall-public", "orders", &orders, ""),
        (200, orders_direct.clone())
    );
    drop(w);
    assert_eq!(graph_counts(&f), p2);
    // The operator's narrower per-process grant still intersects the graph set.
    let (w, addr) = http_start(&f, &token);
    assert!(!describe(&addr, &token).1.contains("orders"));
    assert_eq!(
        call(&addr, &token, "mall-public", "orders", &orders, "").0,
        403
    );
    drop(w);
    assert!(ok(publication(&f, Some(2), &["stock"])).contains("\"epoch\":3"));
    let p3 = graph_counts(&f);
    assert_eq!(p3.0, p2.0 + 1);
    reject(
        publication(&f, Some(1), &["stock", "orders"]),
        "epoch mismatch",
    );
    assert_eq!(graph_counts(&f), p3);
    let (w, addr) = http_start_ops(&f, &token, &["stock", "orders"]);
    assert_eq!(method_version(&describe(&addr, &token).1, "stock"), stock);
    assert_eq!(
        call(&addr, &token, "mall-public", "orders", &orders, "").0,
        403
    );
    assert_eq!(
        call(&addr, &token, "mall-public", "stock", &stock, "&arg=tea"),
        (200, direct.clone())
    );
    drop(w);
    assert!(ok(publication(&f, Some(3), &[])).contains("\"epoch\":4"));
    let p4 = graph_counts(&f);
    let (w, addr) = http_start_ops(&f, &token, &["stock", "orders"]);
    assert!(describe(&addr, &token).1.contains("\"methods\":[]"));
    assert_eq!(
        call(&addr, &token, "mall-public", "stock", &stock, "&arg=tea").0,
        403
    );
    assert_eq!(http(&addr, Some(&token), None).0, 200);
    drop(w);
    assert_eq!(graph_counts(&f), p4);
    let local = f.start();
    reject(f.query(&["stock", "tea"]), "not authorized");
    drop(local);
    assert_eq!(graph_counts(&f), p4);
    assert!(ok(publication(&f, Some(4), &["stock"])).contains("\"epoch\":5"));
    let (w, addr) = http_start_ops(&f, &token, &["stock", "orders"]);
    assert_eq!(
        call(&addr, &token, "mall-public", "stock", &stock, "&arg=tea"),
        (200, direct.clone())
    );
    drop(w);
    assert_eq!(ok(f.cli(&["stock", "tea"])), direct);
    assert_eq!(ok(f.cli(&["orders"])), orders_direct);
    // Two independent local publishers race the same CAS epoch; neither can
    // overwrite the other or produce a partial set. Exactly one commit wins.
    let p5 = graph_counts(&f);
    let spawn = |ops: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-interface-publish")
            .arg(&f.app)
            .arg(&f.store)
            .arg("5")
            .args(ops)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let one = spawn(&["stock", "orders"]);
    let two = spawn(&["orders"]);
    let one = one.wait_with_output().unwrap();
    let two = two.wait_with_output().unwrap();
    assert_ne!(one.status.success(), two.status.success());
    assert_eq!(graph_counts(&f).0, p5.0 + 1);
    let current = ok(publication(&f, None, &[]));
    assert!(current.contains("\"epoch\":6"));
    assert!(current.contains(if one.status.success() {
        "\"methods\":[\"orders\",\"stock\"]"
    } else {
        "\"methods\":[\"orders\"]"
    }));

    let mut s = binary_storage::Store::open(&f.store).unwrap();
    assert_eq!(s.symbols().resolve("tea"), Some(a));
    assert_eq!(s.symbols().resolve("req-a"), Some(b));
    assert_eq!(
        s.symbols().resolve("biface-service-mall-public"),
        Some(anchor)
    );
    let root = s
        .symbols()
        .resolve("biface-publication-root-mall-public")
        .unwrap();
    let v5 = s
        .symbols()
        .resolve("biface-publication-mall-public-6")
        .unwrap();
    let v4 = s
        .symbols()
        .resolve("biface-publication-mall-public-5")
        .unwrap();
    assert!(s.graph().exists(root, v5) && s.graph().exists(v5, v4));
    let mut d = s.builder();
    d.disconnect(root, v5);
    s.commit(&d.build()).unwrap();
    drop(s);
    // Broken managed state can never silently return to the legacy allowlist.
    let before = graph_counts(&f);
    reject(
        publication(&f, Some(6), &["stock"]),
        "publication root invalid",
    );
    let broken = Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("app-serve-http-local")
        .arg(&f.app)
        .arg(&f.store)
        .args(["0", "stock"])
        .env("BINA_QUERY_TOKEN", &token)
        .output()
        .unwrap();
    reject(broken, "publication root invalid");
    assert_eq!(graph_counts(&f), before);
}

const PILOT_SERVICE: &str = "receipt-mall-pilot";
const PILOT_ARGS: &str = "&arg=batch-a&arg=tea&arg=req-a&arg=cup&arg=req-b";

fn command_fixture() -> Fixture {
    let mut f = Fixture::new();
    let dir = f.app.parent().unwrap();
    for name in [
        "mall-command-pilot.bapp",
        "reference-mall-purchase.bina",
        "reference-mall-batch-status.bina",
        "reference-mall-reserve-receipt-single.bina",
        "reference-mall-stock.bina",
        "reference-mall-orders.bina",
    ] {
        fs::copy(dir.join(name), f.root.join(name)).unwrap();
    }
    f.app = f.root.join("mall-command-pilot.bapp");
    ok(f.cli(&["init"]));
    f
}

fn start_pilot(f: &Fixture, token: &str) -> (Worker, String) {
    http_start_mode(
        f,
        token,
        &["batch-status", "stock", "orders"],
        Some("purchase"),
    )
}

fn rejected_start(f: &Fixture, mode: &str, ops: &[&str], token: Option<&str>, message: &str) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_bina"));
    c.arg(mode)
        .arg(&f.app)
        .arg(&f.store)
        .arg("0")
        .args(ops)
        .env_remove("BINA_COMMAND_PILOT_TOKEN")
        .env("BINA_QUERY_TOKEN", ephemeral_token());
    if let Some(token) = token {
        c.env("BINA_COMMAND_PILOT_TOKEN", token);
    }
    // A regression that accidentally starts the service must not hang the suite.
    let mut child = Worker(
        c.stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let t = Instant::now();
    let status = loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            t.elapsed() < Duration::from_secs(3),
            "unexpected listener startup"
        );
        thread::sleep(Duration::from_millis(20));
    };
    let mut err = String::new();
    child
        .0
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert!(!status.success() && err.contains(message), "{err}");
    assert!(!err.contains("BINA_HTTP_READY"), "{err}");
}

fn pilot_call(
    addr: &str,
    token: &str,
    operation: &str,
    version: &str,
    args: &str,
) -> (u16, String) {
    call(addr, token, PILOT_SERVICE, operation, version, args)
}

fn pilot_revision(addr: &str, token: &str) -> u64 {
    let (status, body) = http(addr, Some(token), None);
    assert_eq!(status, 200);
    body.split_once("\"revision\":")
        .unwrap()
        .1
        .trim_end_matches('}')
        .parse()
        .unwrap()
}

fn durable_shape(
    f: &Fixture,
) -> (
    u64,
    u64,
    Vec<binary_core::NodeId>,
    Vec<(binary_core::NodeId, binary_core::NodeId)>,
) {
    let store = binary_storage::Store::open(&f.store).unwrap();
    durable_shape_from_store(&store)
}

fn durable_shape_from_store(
    store: &binary_storage::Store,
) -> (
    u64,
    u64,
    Vec<binary_core::NodeId>,
    Vec<(binary_core::NodeId, binary_core::NodeId)>,
) {
    let mut nodes = store.graph().nodes().collect::<Vec<_>>();
    let mut edges = store.graph().links().collect::<Vec<_>>();
    nodes.sort();
    edges.sort();
    (store.commits(), store.graph().next_id(), nodes, edges)
}

#[test]
fn local_versioned_command_lost_reply_resolves_by_durable_batch_receipt() {
    let f = command_fixture();
    let before = durable_shape(&f);
    let query_token = ephemeral_token();
    let token = ephemeral_token();
    rejected_start(
        &f,
        "app-serve-http-local",
        &["purchase"],
        None,
        "unique read-only operations",
    );
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        None,
        "BINA_COMMAND_PILOT_TOKEN required",
    );
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["reserve", "batch-status"],
        Some(&token),
        "select the declared command",
    );
    let (reader, addr) = http_start_ops(&f, &query_token, &["batch-status"]);
    let desc = describe(&addr, &query_token).1;
    assert!(!desc.contains("\"method\":\"purchase\""));
    assert_eq!(
        pilot_call(&addr, &query_token, "purchase", &"0".repeat(64), PILOT_ARGS).0,
        403
    );
    drop(reader);
    assert_eq!(durable_shape(&f), before);

    let (worker, addr) = start_pilot(&f, &token);
    let (status, desc) = describe(&addr, &token);
    assert_eq!(status, 200);
    assert!(desc.contains("\"local_command_pilot\":true"));
    assert!(
        !desc.contains("buyer-a")
            && !desc.contains("batch-v1")
            && !desc.contains("biface-command-source")
    );
    let purchase = method_version(&desc, "purchase");
    let batch_status = method_version(&desc, "batch-status");
    let stock = method_version(&desc, "stock");
    let orders = method_version(&desc, "orders");
    let revision = pilot_revision(&addr, &token);
    assert_eq!(revision, before.0);
    assert_eq!(
        pilot_call(&addr, &token, "batch-status", &batch_status, "&arg=batch-a"),
        (200, r#"{"result":"unknown"}"#.into())
    );
    assert_eq!(
        pilot_call(&addr, &query_token, "purchase", &purchase, PILOT_ARGS).0,
        401
    );
    assert_eq!(
        http(&addr, Some(&token), Some("operation=purchase&arg=batch-a")).0,
        409
    );
    assert_eq!(
        pilot_call(&addr, &token, "purchase", &stock, PILOT_ARGS).0,
        409
    );
    assert_eq!(
        pilot_call(&addr, &token, "reserve", &purchase, "&arg=tea&arg=req-a").0,
        403
    );
    assert_eq!(
        pilot_call(
            &addr,
            &token,
            "purchase",
            &purchase,
            "&arg=batch-other&arg=tea&arg=req-a&arg=cup&arg=req-b"
        )
        .0,
        400
    );
    assert_eq!(
        pilot_call(
            &addr,
            &token,
            "purchase",
            &purchase,
            "&arg=tea&arg=tea&arg=req-a&arg=cup&arg=req-b"
        )
        .0,
        400
    );
    assert_eq!(pilot_revision(&addr, &token), revision);

    // A real independent Python process sends a complete request and closes
    // without ever reading a response. Its process exits before recovery query.
    // Token is provided only by environment, never process argv.
    let client=Command::new("python3").arg("-c").arg(r#"
import os,socket,sys
addr,version=sys.argv[1:3]
host,port=addr.rsplit(':',1)
body='service=receipt-mall-pilot&operation=purchase&version='+version+'&arg=batch-a&arg=tea&arg=req-a&arg=cup&arg=req-b'
request=('POST /v1/call HTTP/1.1\r\nHost: '+addr+'\r\nAuthorization: Bearer '+os.environ['BINA_COMMAND_PILOT_TOKEN']+'\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: '+str(len(body))+'\r\n\r\n'+body)
s=socket.create_connection((host,int(port)),timeout=3)
s.sendall(request.encode('ascii'))
s.shutdown(socket.SHUT_WR)
s.close()
"#).arg(&addr).arg(&purchase).env("BINA_COMMAND_PILOT_TOKEN",&token).output().unwrap();
    assert!(
        client.status.success(),
        "{}",
        String::from_utf8_lossy(&client.stderr)
    );
    assert!(client.stdout.is_empty());
    assert_eq!(
        pilot_call(&addr, &token, "batch-status", &batch_status, "&arg=batch-a"),
        (200, r#"{"result":"committed"}"#.into())
    );
    assert_eq!(pilot_revision(&addr, &token), revision + 1);
    for _ in 0..2 {
        assert_eq!(
            pilot_call(&addr, &token, "purchase", &purchase, PILOT_ARGS),
            (200, r#"{"orders":2}"#.into())
        );
    }
    assert_eq!(
        pilot_call(&addr, &token, "stock", &stock, "&arg=tea"),
        (200, r#"{"stock":1}"#.into())
    );
    assert_eq!(
        pilot_call(&addr, &token, "stock", &stock, "&arg=cup"),
        (200, r#"{"stock":0}"#.into())
    );
    assert_eq!(
        pilot_call(&addr, &token, "orders", &orders, ""),
        (200, r#"{"orders":2}"#.into())
    );
    assert_eq!(
        pilot_call(
            &addr,
            &token,
            "purchase",
            &purchase,
            "&arg=batch-a&arg=tea&arg=req-c&arg=cup&arg=req-d"
        ),
        (400, r#"{"error":"command_rejected"}"#.into())
    );
    // Second-item shortage after staging tea must roll back that first item.
    assert_eq!(
        pilot_call(
            &addr,
            &token,
            "purchase",
            &purchase,
            "&arg=batch-b&arg=tea&arg=req-c&arg=cup&arg=req-d"
        )
        .0,
        400
    );
    assert_eq!(
        pilot_call(&addr, &token, "batch-status", &batch_status, "&arg=batch-b"),
        (200, r#"{"result":"unknown"}"#.into())
    );
    assert_eq!(
        pilot_call(&addr, &token, "stock", &stock, "&arg=tea"),
        (200, r#"{"stock":1}"#.into())
    );
    assert_eq!(pilot_revision(&addr, &token), revision + 1);
    drop(worker);
    let committed = durable_shape(&f);
    assert_eq!(committed.0, revision + 1);
    assert_eq!(
        ok(f.cli(&["batch-status", "batch-a"])),
        r#"{"result":"committed"}"#
    );
    let (worker, addr) = start_pilot(&f, &token);
    assert_eq!(describe(&addr, &token).1, desc);
    assert_eq!(
        pilot_call(&addr, &token, "batch-status", &batch_status, "&arg=batch-a"),
        (200, r#"{"result":"committed"}"#.into())
    );
    assert_eq!(
        pilot_call(&addr, &token, "purchase", &purchase, PILOT_ARGS),
        (200, r#"{"orders":2}"#.into())
    );
    assert_eq!(pilot_revision(&addr, &token), revision + 1);
    drop(worker);
    assert_eq!(durable_shape(&f), committed);
    let audit = fs::read_to_string(f.root.join("http-audit")).unwrap();
    assert!(audit.contains("operation=purchase outcome=ok"));
    for private in [&token, &query_token, "batch-a", "req-a", "req-b", "buyer-a"] {
        assert!(!audit.contains(private), "audit leaked private argument");
    }
}

#[test]
fn local_command_pilot_pins_source_serializes_clients_and_respects_publication() {
    let f = command_fixture();
    let token = ephemeral_token();
    let before = durable_shape(&f);
    let source = f.root.join("reference-mall-purchase.bina");
    let original = fs::read(&source).unwrap();
    fs::write(&source, b"fn main()->Int {99}").unwrap();
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        Some(&token),
        "source digest mismatch",
    );
    fs::write(&source, &original).unwrap();
    let (worker, addr) = start_pilot(&f, &token);
    let desc = describe(&addr, &token).1;
    let version = method_version(&desc, "purchase");
    // Active service holds the verified Program, not a fresh mutable source.
    fs::write(&source, b"fn main()->Int {99}").unwrap();
    let launch = || {
        Command::new("python3").arg("-c").arg(r#"
import os,sys,urllib.request,urllib.parse
addr,version=sys.argv[1:3]
params=[('service','receipt-mall-pilot'),('operation','purchase'),('version',version)]
params += [('arg',value) for value in ('batch-a','tea','req-a','cup','req-b')]
request=urllib.request.Request('http://'+addr+'/v1/call',data=urllib.parse.urlencode(params).encode('ascii'),headers={'Authorization':'Bearer '+os.environ['BINA_COMMAND_PILOT_TOKEN'],'Content-Type':'application/x-www-form-urlencoded'})
with urllib.request.urlopen(request,timeout=4) as answer:
    assert answer.status==200
    print(answer.read().decode('utf-8'))
"#).arg(&addr).arg(&version).env("BINA_COMMAND_PILOT_TOKEN",&token).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    };
    let a = launch();
    let b = launch();
    for result in [a.wait_with_output().unwrap(), b.wait_with_output().unwrap()] {
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&result.stdout).trim(),
            r#"{"orders":2}"#
        );
    }
    assert_eq!(pilot_revision(&addr, &token), before.0 + 1);
    drop(worker);
    let committed = durable_shape(&f);
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        Some(&token),
        "source digest mismatch",
    );
    fs::write(&source, &original).unwrap();
    assert_eq!(durable_shape(&f), committed);
    // Read publication never grants a command. Pilot refuses a managed Store.
    let p = publication(&f, Some(0), &["batch-status"]);
    assert!(p.status.success(), "{}", String::from_utf8_lossy(&p.stderr));
    let published = durable_shape(&f);
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        Some(&token),
        "disabled for managed publication",
    );
    assert_eq!(durable_shape(&f), published);
}

#[test]
fn local_command_marker_is_required_in_authoritative_interface_graph() {
    let f = command_fixture();
    let token = ephemeral_token();
    let (worker, addr) = start_pilot(&f, &token);
    let version = method_version(&describe(&addr, &token).1, "purchase");
    drop(worker);
    let mut store = binary_storage::Store::open(&f.store).unwrap();
    let authority = store
        .symbols()
        .resolve(&format!("biface-authority-{version}"))
        .unwrap();
    let marker = store
        .symbols()
        .resolve("biface-local-command-pilot")
        .unwrap();
    assert!(store.graph().exists(authority, marker));
    let mut delta = store.builder();
    delta.disconnect(authority, marker);
    store.commit(&delta.build()).unwrap();
    drop(store);
    let corrupt = durable_shape(&f);
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        Some(&token),
        "interface graph shape mismatch",
    );
    assert_eq!(durable_shape(&f), corrupt);
}

const DYNAMIC_SERVICE: &str = "dynamic-mall-pilot";
const DBATCH: &str = "9f17e2d4e8a54d3fb23f72eea5b6107c";
const DREQ1: &str = "9f17e2d4e8a54d3fb23f72eea5b6107d";
const DREQ2: &str = "9f17e2d4e8a54d3fb23f72eea5b6107e";
const DBATCH2: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const DREQ3: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const DREQ4: &str = "cccccccccccccccccccccccccccccccc";
fn dynamic_args(batch: &str, one: &str, two: &str) -> String {
    format!("&arg={batch}&arg=tea&arg={one}&arg=cup&arg={two}")
}
fn dynamic_command_fixture() -> Fixture {
    let mut f = Fixture::new();
    let dir = f.app.parent().unwrap();
    for name in [
        "mall-dynamic-command-pilot.bapp",
        "reference-mall-dynamic-purchase.bina",
        "reference-mall-dynamic-status.bina",
        "reference-mall-stock.bina",
        "reference-mall-orders.bina",
    ] {
        fs::copy(dir.join(name), f.root.join(name)).unwrap();
    }
    let purchase = fs::read_to_string(f.root.join("reference-mall-dynamic-purchase.bina")).unwrap();
    let status = fs::read_to_string(f.root.join("reference-mall-dynamic-status.bina")).unwrap();
    fs::write(
        f.root.join("dynamic-other.bina"),
        purchase.replace("buyer-a", "buyer-b"),
    )
    .unwrap();
    fs::write(
        f.root.join("dynamic-v2.bina"),
        purchase.replace("batch-v1", "batch-v2"),
    )
    .unwrap();
    fs::write(
        f.root.join("dynamic-status-other.bina"),
        status.replace("buyer-a", "buyer-b"),
    )
    .unwrap();
    f.app = f.root.join("mall-dynamic-command-pilot.bapp");
    let mut raw = fs::read_to_string(&f.app).unwrap();
    // Separately trusted local operations, never remotely enabled as commands.
    raw.push_str("op purchase-other dynamic-other.bina KeyIdentity,Product,KeyIdentity,Product,KeyIdentity available,reserved,open,buyer-b,batch-v1,first,second stock:w,orders:r orders:2 2 orders\nvalue-use purchase-other mall-keys 3 order-batch,request\ninterface-version purchase-other 1\n");
    raw.push_str("op purchase-v2 dynamic-v2.bina KeyIdentity,Product,KeyIdentity,Product,KeyIdentity available,reserved,open,buyer-a,batch-v2,first,second stock:w,orders:r orders:2 2 orders\nvalue-use purchase-v2 mall-keys 3 order-batch,request\ninterface-version purchase-v2 2\n");
    raw.push_str("value-domain extra-keys KeyIdentity buyer-b\nop status-extra dynamic-status-other.bina KeyIdentity buyer-b,batch-v1,batch-v2,first,second stock:r,orders:r - 0 result=0:unknown,1:committed\nvalue-use status-extra extra-keys 0 -\ninterface-version status-extra 1\n");
    fs::write(&f.app, raw).unwrap();
    ok(f.cli(&["init"]));
    f
}
fn dcall(addr: &str, token: &str, method: &str, version: &str, args: &str) -> (u16, String) {
    call(addr, token, DYNAMIC_SERVICE, method, version, args)
}
fn dshape(
    f: &Fixture,
) -> (
    (
        u64,
        u64,
        Vec<binary_core::NodeId>,
        Vec<(binary_core::NodeId, binary_core::NodeId)>,
    ),
    Vec<(binary_core::NodeId, String)>,
) {
    // Inspect graph and labels from the same exclusive snapshot, without
    // dropping and reacquiring the writer gate between the two observations.
    let store = binary_storage::Store::open(&f.store).unwrap();
    let shape = durable_shape_from_store(&store);
    let mut labels = shape
        .2
        .iter()
        .flat_map(|n| {
            store
                .symbols()
                .labels_of(*n)
                .iter()
                .map(|l| (*n, l.clone()))
        })
        .collect::<Vec<_>>();
    labels.sort();
    (shape, labels)
}
fn dynamic_client(addr: &str, token: &str, lost: bool) -> Child {
    // Real independent Python client discovers the native graph contract and
    // uses the advertised service, version, parameter encoding and order.
    Command::new("python3").arg("-c").arg(r#"
import os,sys,urllib.request,urllib.parse,json,socket
addr,mode=sys.argv[1:3]
token=os.environ['BINA_COMMAND_PILOT_TOKEN']
headers={'Authorization':'Bearer '+token}
with urllib.request.urlopen(urllib.request.Request('http://'+addr+'/v1/interface',headers=headers),timeout=4) as response:
    description=json.load(response)
assert description['service']=='dynamic-mall-pilot'
assert {m['method'] for m in description['methods']}=={'purchase','stock','orders','batch-status'}
method=next(m for m in description['methods'] if m['method']=='purchase')
assert method['local_command_pilot'] is True
assert [p['type'] for p in method['params']]==['KeyIdentity','Product','KeyIdentity','Product','KeyIdentity']
assert [p['position'] for p in method['params'] if p.get('encoding')=='key128-lower-hex']==[0,2,4]
status=next(m for m in description['methods'] if m['method']=='batch-status')
domain=method['params'][0]['value_domain']
assert len(domain)==64 and all(c in '0123456789abcdef' for c in domain)
assert all(method['params'][i]['value_domain']==domain for i in (0,2,4))
assert all('value_domain' not in method['params'][i] for i in (1,3))
assert status['params']==[{'position':0,'type':'KeyIdentity','encoding':'key128-lower-hex','value_domain':domain}]
args=['9f17e2d4e8a54d3fb23f72eea5b6107c','tea','9f17e2d4e8a54d3fb23f72eea5b6107d','cup','9f17e2d4e8a54d3fb23f72eea5b6107e']
params=[('service',description['service']),('operation',method['method']),('version',method['version'])]
params += [('arg',arg) for arg in args]
body=urllib.parse.urlencode(params).encode('ascii')
if mode=='lost':
    host,port=addr.rsplit(':',1)
    wire=('POST /v1/call HTTP/1.1\r\nHost: '+addr+'\r\nAuthorization: Bearer '+token+'\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: '+str(len(body))+'\r\n\r\n').encode('ascii')+body
    s=socket.create_connection((host,int(port)),timeout=3)
    s.sendall(wire)
    s.shutdown(socket.SHUT_WR)
    s.close()
else:
    headers['Content-Type']='application/x-www-form-urlencoded'
    request=urllib.request.Request('http://'+addr+'/v1/call',data=body,headers=headers)
    with urllib.request.urlopen(request,timeout=4) as response:
        assert response.status==200
        print(response.read().decode('utf-8'))
"#).arg(addr).arg(if lost{"lost"}else{"normal"}).env("BINA_COMMAND_PILOT_TOKEN",token)
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}
#[test]
fn dynamic_native_key_wire_lost_reply_and_exact_atomic_recovery() {
    let f = dynamic_command_fixture();
    let initial = dshape(&f);
    let token = ephemeral_token();
    let other_token = ephemeral_token();
    rejected_start(
        &f,
        "app-serve-http-local",
        &["batch-status"],
        None,
        "local application only",
    );
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "status-extra"],
        Some(&token),
        "read domain must match",
    );
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase-other", "batch-status"],
        Some(&token),
        "select the declared command",
    );
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        None,
        "BINA_COMMAND_PILOT_TOKEN required",
    );
    assert_eq!(dshape(&f), initial);
    let (worker, addr) = start_pilot(&f, &token);
    let (status, desc) = describe(&addr, &token);
    assert_eq!(status, 200);
    assert!(desc.contains("\"encoding\":\"key128-lower-hex\""));
    for private in [
        "mall-keys",
        "mall-key-scope",
        "bval-members",
        "buyer-a",
        "order-batch",
        "purchase-other",
        "status-extra",
    ] {
        assert!(!desc.contains(private), "private contract metadata exposed");
    }
    let purchase = method_version(&desc, "purchase");
    let batch_status = method_version(&desc, "batch-status");
    let stock = method_version(&desc, "stock");
    let orders = method_version(&desc, "orders");
    let args = dynamic_args(DBATCH, DREQ1, DREQ2);
    let revision = pilot_revision(&addr, &token);
    assert_eq!(revision, initial.0.0);
    assert_eq!(
        dcall(
            &addr,
            &token,
            "batch-status",
            &batch_status,
            &format!("&arg={DBATCH}")
        ),
        (200, r#"{"result":"unknown"}"#.into())
    );
    assert_eq!(
        dcall(&addr, &other_token, "purchase", &purchase, &args).0,
        401
    );
    assert_eq!(dcall(&addr, &token, "purchase", &stock, &args).0, 409);
    assert_eq!(
        call(&addr, &token, "wrong-service", "purchase", &purchase, &args).0,
        403
    );
    assert_eq!(
        dcall(&addr, &token, "purchase-other", &purchase, &args).0,
        403
    );
    assert_eq!(
        http(&addr, Some(&token), Some("operation=purchase&arg=a")).0,
        409
    );
    for invalid in [
        DBATCH.to_uppercase(),
        "123".into(),
        format!("0x{DBATCH}"),
        "text%3Ae88cb6".into(),
        "f".repeat(33),
        "a".repeat(81),
    ] {
        assert_eq!(
            dcall(
                &addr,
                &token,
                "purchase",
                &purchase,
                &dynamic_args(&invalid, DREQ1, DREQ2)
            )
            .0,
            400
        );
    }
    assert_eq!(
        dcall(
            &addr,
            &token,
            "purchase",
            &purchase,
            &dynamic_args(DBATCH, "tea", DREQ2)
        )
        .0,
        400
    );
    assert_eq!(
        dcall(&addr, &token, "batch-status", &batch_status, "&arg=xyz").0,
        400
    );
    let huge = format!(
        "POST /v1/call HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 4097\r\n\r\n"
    );
    assert_eq!(http_raw(&addr, &huge).0, 413);
    assert_eq!(
        dcall(&addr, &token, "purchase", &purchase, &"&arg=a".repeat(65)).0,
        400
    );
    assert_eq!(pilot_revision(&addr, &token), revision);
    let lost = dynamic_client(&addr, &token, true)
        .wait_with_output()
        .unwrap();
    assert!(
        lost.status.success(),
        "{}",
        String::from_utf8_lossy(&lost.stderr)
    );
    assert!(lost.stdout.is_empty());
    assert_eq!(
        dcall(
            &addr,
            &token,
            "batch-status",
            &batch_status,
            &format!("&arg={DBATCH}")
        ),
        (200, r#"{"result":"committed"}"#.into())
    );
    assert_eq!(
        dcall(&addr, &token, "stock", &stock, "&arg=tea"),
        (200, r#"{"stock":1}"#.into())
    );
    assert_eq!(
        dcall(&addr, &token, "stock", &stock, "&arg=cup"),
        (200, r#"{"stock":0}"#.into())
    );
    assert_eq!(
        dcall(&addr, &token, "orders", &orders, ""),
        (200, r#"{"orders":2}"#.into())
    );
    assert_eq!(pilot_revision(&addr, &token), revision + 1);
    drop(worker);
    let committed = dshape(&f);
    assert_eq!(
        committed.1, initial.1,
        "new key should not be a symbol alias"
    );
    {
        let s = binary_storage::Store::open(&f.store).unwrap();
        let members = s.symbols().resolve("bval-members-mall-keys").unwrap();
        assert_eq!(s.graph().outgoing(members).len(), 3);
    }
    let (worker, addr) = start_pilot(&f, &token);
    assert_eq!(describe(&addr, &token).1, desc);
    assert_eq!(
        dcall(&addr, &token, "purchase", &purchase, &args),
        (200, r#"{"orders":2}"#.into())
    );
    assert_eq!(
        dcall(
            &addr,
            &token,
            "purchase",
            &purchase,
            &dynamic_args(DBATCH, DREQ3, DREQ4)
        ),
        (400, r#"{"error":"command_rejected"}"#.into())
    );
    // Three fresh key identities plus first item are staged before the second
    // item fails. None may survive a failed command or its later status query.
    assert_eq!(
        dcall(
            &addr,
            &token,
            "purchase",
            &purchase,
            &dynamic_args(DBATCH2, DREQ3, DREQ4)
        )
        .0,
        400
    );
    assert_eq!(
        dcall(
            &addr,
            &token,
            "batch-status",
            &batch_status,
            &format!("&arg={DBATCH2}")
        ),
        (200, r#"{"result":"unknown"}"#.into())
    );
    assert_eq!(
        dcall(&addr, &token, "stock", &stock, "&arg=tea"),
        (200, r#"{"stock":1}"#.into())
    );
    assert_eq!(pilot_revision(&addr, &token), revision + 1);
    drop(worker);
    assert_eq!(dshape(&f), committed);
    let audit = fs::read_to_string(f.root.join("http-audit")).unwrap();
    assert!(audit.contains("operation=purchase outcome=ok"));
    for private in [
        token.as_str(),
        other_token.as_str(),
        DBATCH,
        DREQ1,
        DREQ2,
        DBATCH2,
        DREQ3,
        DREQ4,
    ] {
        assert!(
            !audit.contains(private),
            "audit leaked key input or credential"
        );
    }
}
#[test]
fn dynamic_native_key_wire_rejects_other_buyer_and_business_version() {
    for operation in ["purchase-other", "purchase-v2"] {
        let f = dynamic_command_fixture();
        assert_eq!(
            ok(f.cli(&["batch-status", DBATCH])),
            r#"{"result":"unknown"}"#
        );
        assert_eq!(
            ok(f.cli(&[operation, DBATCH, "tea", DREQ1, "cup", DREQ2])),
            r#"{"orders":2}"#
        );
        let committed = dshape(&f);
        let token = ephemeral_token();
        let (worker, addr) = start_pilot(&f, &token);
        let desc = describe(&addr, &token).1;
        let version = method_version(&desc, "purchase");
        let query = method_version(&desc, "batch-status");
        assert_eq!(
            dcall(
                &addr,
                &token,
                "purchase",
                &version,
                &dynamic_args(DBATCH, DREQ1, DREQ2)
            ),
            (400, r#"{"error":"command_rejected"}"#.into())
        );
        let status = dcall(
            &addr,
            &token,
            "batch-status",
            &query,
            &format!("&arg={DBATCH}"),
        );
        if operation == "purchase-other" {
            assert_eq!(status, (400, r#"{"error":"query_rejected"}"#.into()));
        } else {
            assert_eq!(status, (200, r#"{"result":"committed"}"#.into()));
        }
        drop(worker);
        assert_eq!(dshape(&f), committed);
    }
}
#[test]
fn independent_dynamic_python_clients_commit_once_with_no_predefined_keys() {
    let f = dynamic_command_fixture();
    let initial = dshape(&f);
    let token = ephemeral_token();
    let (worker, addr) = start_pilot(&f, &token);
    let a = dynamic_client(&addr, &token, false);
    let b = dynamic_client(&addr, &token, false);
    for result in [a.wait_with_output().unwrap(), b.wait_with_output().unwrap()] {
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&result.stdout).trim(),
            r#"{"orders":2}"#
        );
    }
    assert_eq!(pilot_revision(&addr, &token), initial.0.0 + 1);
    drop(worker);
    let committed = dshape(&f);
    assert_eq!(committed.1, initial.1);
    let (worker, addr) = start_pilot(&f, &token);
    let result = dynamic_client(&addr, &token, false)
        .wait_with_output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    drop(worker);
    assert_eq!(dshape(&f), committed);
}
#[test]
fn dynamic_pilot_authority_graph_encoding_and_field_grants_are_mandatory() {
    for (prefix, label) in [
        ("biface-param-", "biface-encoding-key128-lower-hex"),
        ("biface-value-field-", "order-batch"),
    ] {
        let f = dynamic_command_fixture();
        let token = ephemeral_token();
        let (worker, addr) = start_pilot(&f, &token);
        let version = method_version(&describe(&addr, &token).1, "purchase");
        drop(worker);
        let mut store = binary_storage::Store::open(&f.store).unwrap();
        let owner = store
            .symbols()
            .resolve(&format!("{prefix}{version}-0"))
            .unwrap();
        let target = store.symbols().resolve(label).unwrap();
        assert!(store.graph().exists(owner, target));
        let mut delta = store.builder();
        delta.disconnect(owner, target);
        store.commit(&delta.build()).unwrap();
        drop(store);
        let corrupt = dshape(&f);
        rejected_start(
            &f,
            "app-serve-http-command-pilot",
            &["purchase", "batch-status"],
            Some(&token),
            "interface graph shape mismatch",
        );
        assert_eq!(dshape(&f), corrupt);
    }
}

#[test]
fn dynamic_pilot_requires_explicit_marker_and_unmanaged_intact_domain() {
    let f = dynamic_command_fixture();
    let token = ephemeral_token();
    let initial = dshape(&f);
    let raw = fs::read_to_string(&f.app).unwrap();
    let marker = raw
        .lines()
        .find(|l| l.starts_with("interface-command "))
        .unwrap();
    fs::write(&f.app, raw.replace(marker, "")).unwrap();
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        Some(&token),
        "requires explicit command pilot",
    );
    fs::write(&f.app, &raw).unwrap();
    assert_eq!(dshape(&f), initial);
    // Ordinary Unix transport shares the same fail-closed read-service boundary.
    let mut unix = Worker(
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-serve-local")
            .arg(&f.app)
            .arg(&f.store)
            .arg(&f.socket)
            .arg("batch-status")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    let status = loop {
        if let Some(status) = unix.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "unexpected dynamic Unix listener"
        );
        thread::sleep(Duration::from_millis(20));
    };
    let mut error = String::new();
    unix.0
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut error)
        .unwrap();
    assert!(
        !status.success() && error.contains("local application only"),
        "{error}"
    );
    assert_eq!(dshape(&f), initial);
    // Managed publication cannot promote a dynamic command through the
    // existing read-only publication mechanism or bypass a withdrawal.
    let publication = publication(&f, Some(0), &["batch-status"]);
    assert!(
        publication.status.success(),
        "{}",
        String::from_utf8_lossy(&publication.stderr)
    );
    let published = dshape(&f);
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        Some(&token),
        "disabled for managed publication",
    );
    assert_eq!(dshape(&f), published);

    let f = dynamic_command_fixture();
    let mut store = binary_storage::Store::open(&f.store).unwrap();
    let root = store.symbols().resolve("mall-keys").unwrap();
    let members = store.symbols().resolve("bval-members-mall-keys").unwrap();
    let mut delta = store.builder();
    delta.disconnect(root, members);
    store.commit(&delta.build()).unwrap();
    drop(store);
    let corrupt = dshape(&f);
    rejected_start(
        &f,
        "app-serve-http-command-pilot",
        &["purchase", "batch-status"],
        Some(&token),
        "value domain type or scope denied",
    );
    assert_eq!(dshape(&f), corrupt);
}

// A real, local dynamic catalog is populated through Bina, then served only
// through explicitly marked, exact-text read contracts. No alternate schema.
fn text_read_fixture() -> Fixture {
    let mut f=Fixture::new();
    let base=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/dynamic-text");
    for source in ["add.bina","search.bina","same.bina","length.bina"] {
        fs::copy(base.join(source),f.root.join(source)).unwrap();
    }
    f.app=f.root.join("text-catalog.bapp");
    let mut declaration=fs::read_to_string(base.join("catalog.bapp")).unwrap();
    declaration.push_str("\ninterface text-catalog\ninterface-version public-search 1\ninterface-text-read public-search\ninterface-version private-search 1\ninterface-text-read private-search\n");
    // An unrelated local-only Key128 domain may inhabit this same graph.
    declaration.push_str("class LocalRequest\nclass LocalBuyer\nobjects LocalBuyer buyer\nvalue-domain local-requests LocalRequest buyer\n");
    fs::write(&f.app,declaration).unwrap();
    assert_eq!(ok(f.cli(&["init"])),r#"{"result":"initialized"}"#);
    assert_eq!(ok(f.cli(&["public-add","text:e88cb6","tea"])),r#"{"result":"added"}"#);
    assert_eq!(ok(f.cli(&["private-add","text:e88cb6","cup"])),r#"{"result":"added"}"#);
    assert_eq!(ok(f.cli(&["private-add","text:736563726574","cup"])),r#"{"result":"added"}"#);
    assert_eq!(ok(f.cli(&["public-add","text:f09f8db5","cup"])),r#"{"result":"added"}"#);
    f
}

#[test]
fn text_read_native_contract_uses_exact_graph_scope_and_survives_restart() {
    let f=text_read_fixture();
    // A local long value must not make the unchanged versioned short-text read service unavailable.
    let long= format!("text:{}", "设备长文字-原生接口".as_bytes().iter().map(|b|format!("{b:02x}")).collect::<String>());
    assert_eq!(ok(f.cli(&["public-add",&long,"tea"])),r#"{"result":"added"}"#);
    reject(f.cli(&["public-search",&long]),"15");
    let token=ephemeral_token();let before=dshape(&f);
    let (w,addr)=http_start_ops(&f,&token,&["public-search"]);
    let (status,desc)=describe(&addr,&token);assert_eq!(status,200);assert!(desc.contains("\"encoding\":\"text15-utf8-lower-hex\""),"{desc}");
    assert!(desc.contains("\"value_domain\":\""));assert!(!desc.contains("private-search")&&!desc.contains("public-add")&&!desc.contains("public-words")&&!desc.contains("local-requests"));
    let version=method_version(&desc,"public-search");let domain=desc.split_once("\"value_domain\":\"").unwrap().1.split('"').next().unwrap().to_owned();assert_eq!(domain.len(),64);
    // An independent generic client consumes the actual graph-derived
    // description before choosing how to encode a Unicode keyword.
    let client=Command::new("python3").arg("-c").arg(r#"
import json, os, sys, urllib.request, urllib.parse
root='http://'+sys.argv[1]
headers={'Authorization':'Bearer '+os.environ['BINA_TEST_TOKEN']}
with urllib.request.urlopen(urllib.request.Request(root+'/v1/interface',headers=headers),timeout=3) as r:
    description=json.load(r)
m=description['methods'][0]
assert m['method']=='public-search' and m['params'][0]['encoding']=='text15-utf8-lower-hex'
assert len(m['params'][0]['value_domain'])==64
for keyword, expected in [('茶',1), ('🍵',2), ('never declared',0)]:
    arg='text:'+keyword.encode('utf-8').hex()
    body=urllib.parse.urlencode([('service',description['service']),('operation',m['method']),('version',m['version']),('arg',arg)]).encode()
    with urllib.request.urlopen(urllib.request.Request(root+'/v1/call',data=body,headers={**headers,'Content-Type':'application/x-www-form-urlencoded'}),timeout=3) as r:
        assert json.load(r)=={'matches':expected}
"#).arg(&addr).env("BINA_TEST_TOKEN",&token).output().unwrap();
    assert!(client.status.success(),"{}",String::from_utf8_lossy(&client.stderr));
    let query=|args:&str|call(&addr,&token,"text-catalog","public-search",&version,args);
    assert_eq!(query("&arg=text%3Ae88cb6"),(200,r#"{"matches":1}"#.into()));
    assert_eq!(query("&arg=text%3Af09f8db5"),(200,r#"{"matches":2}"#.into()));
    assert_eq!(query("&arg=text%3A736563726574"),(200,r#"{"matches":0}"#.into()));
    assert_eq!(query("&arg=text%3A756e6b6e6f776e"),(200,r#"{"matches":0}"#.into()));
    for arg in ["&arg=text%3AE88CB6","&arg=text%3A","&arg=text%3Aff","&arg=text%3A00","&arg=text%3A31323334353637383930313233343536","&arg=00000000000000000000000000000001","&arg=text%3Ae88cb6&arg=text%3Ae88cb6","&arg=text%3Ae88cb6&value_domain=other"] {assert_eq!(query(arg).0,400,"{arg}");}
    assert_eq!(call(&addr,&token,"text-catalog","public-search",&"0".repeat(64),"&arg=text%3Ae88cb6").0,409);
    assert_eq!(call(&addr,&token,"text-catalog","private-search",&version,"&arg=text%3Ae88cb6").0,403);
    assert_eq!(call(&addr,&token,"text-catalog","public-add",&version,"&arg=text%3Ae88cb6&arg=cup").0,403);
    assert_eq!(describe(&addr,&"0".repeat(64)).0,401);
    assert_eq!(http(&addr,Some(&token),Some("operation=public-search&arg=tea")).0,409);
    assert_eq!(http(&addr,Some(&token),Some("operation=public-search&arg=text%3Ae88cb6")).0,400);
    drop(w);assert_eq!(dshape(&f),before);
    // A later independently selected private method sees its own identity;
    // the public method/version cannot address that value domain.
    let (w,addr)=http_start_ops(&f,&token,&["private-search"]);let private_desc=describe(&addr,&token).1;
    let private_version=method_version(&private_desc,"private-search");let private_domain=private_desc.split_once("\"value_domain\":\"").unwrap().1.split('"').next().unwrap();
    assert_ne!(domain,private_domain);assert_ne!(version,private_version);assert!(!private_desc.contains("public-search"));
    assert_eq!(call(&addr,&token,"text-catalog","private-search",&private_version,"&arg=text%3Ae88cb6"),(200,r#"{"matches":2}"#.into()));
    assert_eq!(call(&addr,&token,"text-catalog","private-search",&version,"&arg=text%3Ae88cb6").0,409);
    drop(w);assert_eq!(dshape(&f),before);
    let (w,addr)=http_start_ops(&f,&token,&["public-search"]);assert_eq!(describe(&addr,&token).1,desc);assert_eq!(call(&addr,&token,"text-catalog","public-search",&version,"&arg=text%3Ae88cb6").0,200);drop(w);
    assert_eq!(dshape(&f),before);
    // Even edited executable source cannot smuggle a value insertion through
    // the zero-quota declaration. Unknown input remains unknown after failure.
    let source=f.root.join("search.bina");let original=fs::read_to_string(&source).unwrap();
    fs::write(&source,"import keys.input(index:Int)->Bytes;\nimport keys.intern(value:Bytes)->Ref;\nfn main()->Int {let key:Bytes=keys.input(1);let forged:Ref=keys.intern(key);1}\n").unwrap();
    reject(f.cli(&["public-search","text:666f72676564"]),"intern");
    let (w,addr)=http_start_ops(&f,&token,&["public-search"]);
    assert_eq!(call(&addr,&token,"text-catalog","public-search",&version,"&arg=text%3A666f72676564").0,400);drop(w);
    fs::write(&source,original).unwrap();assert_eq!(dshape(&f),before);
    assert_eq!(ok(f.cli(&["public-search","text:666f72676564"])),r#"{"matches":0}"#);
    // Publication cannot reintroduce hidden methods; a legitimate managed
    // publication on this same store retains the public version and revokes it.
    assert!(publication(&f,Some(0),&["public-search"]).status.success());let published=dshape(&f);
    let (w,addr)=http_start_ops(&f,&token,&["public-search","private-search"]);
    let d=describe(&addr,&token).1;assert_eq!(method_version(&d,"public-search"),version);assert!(!d.contains("private-search"));drop(w);assert_eq!(dshape(&f),published);
    assert!(publication(&f,Some(1),&[]).status.success());let revoked=dshape(&f);
    let (w,addr)=http_start_ops(&f,&token,&["public-search"]);assert_eq!(call(&addr,&token,"text-catalog","public-search",&version,"&arg=text%3Ae88cb6").0,403);drop(w);assert_eq!(dshape(&f),revoked);
    let audit=fs::read_to_string(f.root.join("http-audit")).unwrap();assert!(!audit.contains(&token)&&!audit.contains("e88cb6")&&!audit.contains("736563726574"));
}

#[test]
fn text_read_interface_does_not_upgrade_local_writers_or_unversioned_transports() {
    let f=text_read_fixture();let before=dshape(&f);
    rejected_start(&f,"app-serve-http-local",&["public-add"],None,"read-only operations");
    rejected_start(&f,"app-serve-http-local",&["public-same"],None,"read-only operations");
    reject(Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-serve-local").arg(&f.app).arg(&f.store).arg(&f.socket).arg("public-search").output().unwrap(),"local application only");
    rejected_start(&f,"app-serve-http-command-pilot",&["public-add","public-search"],Some(&ephemeral_token()),"local application only");
    assert!(!publication(&f,Some(0),&["public-add"]).status.success());assert!(!publication(&f,Some(0),&["public-same"]).status.success());
    assert_eq!(dshape(&f),before);
    let original=fs::read_to_string(&f.app).unwrap();
    for (text,reason) in [
        (original.replace("interface-text-read public-search\n","").replace("interface-text-read private-search\n",""),"text domains are local only"),
        (original.replace("interface-version public-search 1\n",""),"explicit version"),
        (original.replace("interface-text-read public-search","interface-text-read public-add"),"explicit version"),
        (original.replace("interface-text-read public-search","interface-text-read public-add\ninterface-version public-add 1"),"zero write authority"),
        (original.replace("value-use public-search public-words 0 -","value-query public-search public-words"),"exact text domain"),
        (format!("{original}\ninterface-command public-add {}\n","0".repeat(64)),"without a command"),
    ] {fs::write(&f.app,text).unwrap();reject(f.cli(&["init"]),reason);}
    fs::write(&f.app,original).unwrap();assert_eq!(dshape(&f),before);
}

#[test]
fn text_read_graph_encoding_and_domain_authority_must_be_intact() {
    for label in ["biface-encoding-text15-utf8-lower-hex","bval-members-public-words"] {
        let f=text_read_fixture();let token=ephemeral_token();let (w,addr)=http_start_ops(&f,&token,&["public-search"]);let version=method_version(&describe(&addr,&token).1,"public-search");drop(w);
        let mut store=binary_storage::Store::open(&f.store).unwrap();let target=store.symbols().resolve(label).unwrap();let owner=store.symbols().resolve(&if label.starts_with("biface") {format!("biface-param-{version}-0")} else {"public-words".to_owned()}).unwrap();
        let mut delta=store.builder();delta.disconnect(owner,target);store.commit(&delta.build()).unwrap();drop(store);let corrupt=dshape(&f);
        rejected_start(&f,"app-serve-http-local",&["public-search"],None,if label.starts_with("biface"){"interface graph shape mismatch"}else{"domain"});assert_eq!(dshape(&f),corrupt);
    }
}
