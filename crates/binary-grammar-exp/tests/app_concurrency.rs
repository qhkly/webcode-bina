use binary_storage::Store;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
static SERIAL: AtomicUsize = AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "bina-app-concurrency-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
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
fn command(store: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_bina"));
    c.arg("app")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system/mall.bapp"))
        .arg(store)
        .args(args);
    c
}
fn call(store: &Path, args: &[&str]) -> Output {
    command(store, args).output().unwrap()
}
fn ok(out: Output, expected: &str) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), expected);
}
fn busy(out: &Output) -> bool {
    !out.status.success()
        && out.stdout.is_empty()
        && String::from_utf8_lossy(&out.stderr).contains("writer.lock held")
}
#[test]
fn competing_processes_cannot_oversell_last_unit() {
    let requests = ["req-a", "req-b", "req-c", "req-d"];
    let mut lock_busy = 0;
    let mut sold_out = 0;
    for _ in 0..20 {
        let tmp = Temp::new();
        let store = tmp.0.join("store");
        ok(call(&store, &["init"]), r#"{"result":"initialized"}"#);
        let jobs: Vec<_> = requests
            .iter()
            .map(|r| {
                command(&store, &["reserve", "cup", r])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        let mut winners = vec![];
        let mut losers = vec![];
        for (i, child) in jobs.into_iter().enumerate() {
            let out = child.wait_with_output().unwrap();
            if busy(&out) {
                lock_busy += 1;
                losers.push(i);
            } else {
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                match String::from_utf8_lossy(&out.stdout).trim() {
                    r#"{"result":"created"}"# => winners.push(i),
                    r#"{"result":"sold-out"}"# => {
                        sold_out += 1;
                        losers.push(i)
                    }
                    other => panic!("unexpected outcome {other}"),
                }
            }
        }
        assert_eq!(winners.len(), 1);
        assert_eq!(losers.len(), 3);
        for i in losers {
            ok(
                call(&store, &["reserve", "cup", requests[i]]),
                r#"{"result":"sold-out"}"#,
            );
        }
        ok(
            call(&store, &["reserve", "cup", requests[winners[0]]]),
            r#"{"result":"already-created"}"#,
        );
        ok(call(&store, &["stock", "cup"]), r#"{"stock":0}"#);
        ok(call(&store, &["stock", "tea"]), r#"{"stock":2}"#);
        ok(call(&store, &["orders"]), r#"{"orders":1}"#);
    }
    println!(
        "20 rounds, 80 initial attempts: created=20 lock-busy={lock_busy} sold-out={sold_out}"
    );
}
struct Holder(Child);
impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
#[test]
#[ignore = "explicit child-process helper, invoked by recovery test"]
fn hold_store_with_incomplete_wal_tail() {
    let Some(dir) = std::env::var_os("BINA_TEST_CRASH_STORE") else {
        return;
    };
    let dir = PathBuf::from(dir);
    assert_eq!(dir.file_name().and_then(|x| x.to_str()), Some("store"));
    assert!(dir
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.starts_with("bina-app-concurrency-")));
    assert_eq!(
        dir.parent()
            .unwrap()
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    let store = Store::open(&dir).unwrap();
    // Simulated short WAL header, not a targeted physical power-loss instant.
    let mut wal = OpenOptions::new()
        .append(true)
        .open(dir.join("wal/current.log"))
        .unwrap();
    wal.write_all(&[0x20, 0, 0]).unwrap();
    wal.sync_data().unwrap();
    fs::write(dir.join("test-holder-ready"), b"ready").unwrap();
    loop {
        std::hint::black_box(&store);
        thread::sleep(Duration::from_secs(1));
    }
}
#[test]
fn killed_lock_holder_and_torn_tail_preserve_committed_order() {
    let tmp = Temp::new();
    let store = tmp.0.join("store");
    ok(call(&store, &["init"]), r#"{"result":"initialized"}"#);
    ok(
        call(&store, &["reserve", "cup", "req-a"]),
        r#"{"result":"created"}"#,
    );
    let wal = store.join("wal/current.log");
    let clean_len = fs::metadata(&wal).unwrap().len();
    let mut holder = Holder(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "hold_store_with_incomplete_wal_tail",
            ])
            .env("BINA_TEST_CRASH_STORE", &store)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    while !store.join("test-holder-ready").exists() {
        assert!(
            holder.0.try_wait().unwrap().is_none(),
            "holder exited before readiness"
        );
        assert!(Instant::now() < deadline, "holder readiness timed out");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::metadata(&wal).unwrap().len(), clean_len + 3);
    assert!(busy(&call(&store, &["reserve", "tea", "req-b"])));
    holder.0.kill().unwrap();
    assert!(!holder.0.wait().unwrap().success());
    ok(call(&store, &["orders"]), r#"{"orders":1}"#);
    assert_eq!(fs::metadata(&wal).unwrap().len(), clean_len);
    ok(
        call(&store, &["reserve", "cup", "req-a"]),
        r#"{"result":"already-created"}"#,
    );
    ok(
        call(&store, &["reserve", "cup", "req-c"]),
        r#"{"result":"sold-out"}"#,
    );
    ok(
        call(&store, &["reserve", "tea", "req-b"]),
        r#"{"result":"created"}"#,
    );
    ok(call(&store, &["stock", "tea"]), r#"{"stock":1}"#);
    ok(call(&store, &["orders"]), r#"{"orders":2}"#);
}
