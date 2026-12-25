use binary_core::NodeId;
use binary_storage::Store;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
struct Fixture {
    root: PathBuf,
    app: PathBuf,
    store: PathBuf,
    source: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "bina-mall-txn-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
        for name in [
            "mall.bapp",
            "reference-mall-stock.bina",
            "reference-mall-reserve.bina",
            "reference-mall-orders.bina",
        ] {
            fs::copy(examples.join(name), root.join(name)).unwrap();
        }
        Self {
            app: root.join("mall.bapp"),
            store: root.join("store"),
            source: root.join("reference-mall-reserve.bina"),
            root,
        }
    }
    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bina"));
        c.arg("app").arg(&self.app).arg(&self.store);
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
    fn ok(&self, args: &[&str], want: &str) {
        let o = self.run(args);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), want, "{args:?}");
    }
    fn error(&self, args: &[&str], message: &str) {
        let o = self.run(args);
        assert!(!o.status.success());
        assert!(o.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&o.stderr).contains(message),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    fn snapshot(&self) -> Snapshot {
        let s = Store::open(&self.store).unwrap();
        let mut nodes = s.graph().nodes().collect::<Vec<_>>();
        nodes.sort();
        let mut edges = s.graph().links().collect::<Vec<_>>();
        edges.sort();
        Snapshot {
            commits: s.commits(),
            next_id: s.graph().next_id(),
            nodes,
            edges,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    commits: u64,
    next_id: u64,
    nodes: Vec<NodeId>,
    edges: Vec<(NodeId, NodeId)>,
}
#[test]
fn nested_mall_methods_share_one_transaction_and_propagate_inner_failure() {
    let f = Fixture::new();
    f.ok(&["init"], r#"{"result":"initialized"}"#);
    let initial = f.snapshot();
    let original = fs::read_to_string(&f.source).unwrap();
    let verify_label = "let stock_ok:Bool=";
    assert!(original.contains(verify_label));
    // Fail from a middle child after the stock is already staged, before order.
    let before_create=original.replace("fn create_order(unit:Ref,product:Ref,request:Ref)->Ref {","fn create_order(unit:Ref,product:Ref,request:Ref)->Ref { let ignored:Bool=assert(false,\"before order abort\");");
    assert_ne!(before_create, original);
    fs::write(&f.source, before_create).unwrap();
    f.error(&["reserve", "tea", "req-a"], "before order abort");
    assert_eq!(f.snapshot(), initial);
    // A later child fails after BOTH stock mutation and durable order creation.
    // Parent binds but does not use that Boolean; the Err still propagates, no
    // ordinary `1` result and no transaction is committed.
    let after_create = original.replace(
        verify_label,
        "let ignored:Bool=assert(false,\"after order abort\"); let stock_ok:Bool=",
    );
    assert_ne!(after_create, original);
    fs::write(&f.source, &after_create).unwrap();
    f.error(&["reserve", "tea", "req-a"], "after order abort");
    assert_eq!(f.snapshot(), initial);
    // Exactly the same inner error through the resident root invocation: the
    // process reports failure and a subsequently opened Store is unchanged.
    let mut session = Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("app-session")
        .arg(&f.app)
        .arg(&f.store)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    session
        .stdin
        .take()
        .unwrap()
        .write_all(b"reserve tea req-a\nquit\n")
        .unwrap();
    let out = session.wait_with_output().unwrap();
    assert!(!out.status.success() && out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("after order abort"));
    assert_eq!(f.snapshot(), initial);
    // Same shared grant: a helper cannot write a differently typed value, and
    // calling a valid mutator again cannot manufacture a fresh write budget.
    let wrong_type = original.replace(
        verify_label,
        "let ignored:Bool=refs.set(unit,\"stock-status\",refs.named(\"open\")); let stock_ok:Bool=",
    );
    fs::write(&f.source, wrong_type).unwrap();
    f.error(&["reserve", "tea", "req-a"], "outside slot contract");
    assert_eq!(f.snapshot(), initial);
    let extra_write = original.replace(
        verify_label,
        "let ignored:Bool=reserve_stock(unit); let stock_ok:Bool=",
    );
    fs::write(&f.source, extra_write).unwrap();
    f.error(&["reserve", "tea", "req-a"], "reference write budget");
    assert_eq!(f.snapshot(), initial);
    // Creation permission is currently one use. A nested method cannot mint
    // another constructor; this explicit limit also rolls back both effects.
    let extra_create = original.replace(
        verify_label,
        "let ignored:Ref=create_order(unit,product,request); let stock_ok:Bool=",
    );
    fs::write(&f.source, extra_create).unwrap();
    f.error(
        &["reserve", "tea", "req-a"],
        "ungranted reference capability",
    );
    assert_eq!(f.snapshot(), initial);
    // Recover by restoring only the source, no Store reinitialization. One
    // successful root commits stock and order together, and later reads use
    // a new process/Store open (durable state, not memory-only snapshot).
    fs::write(&f.source, &original).unwrap();
    f.ok(&["reserve", "tea", "req-a"], r#"{"result":"created"}"#);
    let first = f.snapshot();
    assert_eq!(first.commits, initial.commits + 1);
    assert!(first.nodes.len() > initial.nodes.len());
    f.ok(&["stock", "tea"], r#"{"stock":1}"#);
    f.ok(&["orders"], r#"{"orders":1}"#);
    f.ok(
        &["reserve", "tea", "req-a"],
        r#"{"result":"already-created"}"#,
    );
    f.ok(
        &["reserve", "cup", "req-a"],
        r#"{"result":"request-conflict"}"#,
    );
    assert_eq!(f.snapshot(), first);
    f.ok(&["reserve", "tea", "req-b"], r#"{"result":"created"}"#);
    let second = f.snapshot();
    assert_eq!(second.commits, initial.commits + 2);
    f.ok(&["reserve", "tea", "req-d"], r#"{"result":"sold-out"}"#);
    assert_eq!(f.snapshot(), second);
    // Two independent root callers race the last cup. The existing exclusive
    // writer lock may reject one; retry after unlock must report sold-out.
    let spawn = |request: &str| {
        f.command()
            .args(["reserve", "cup", request])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let first_job = spawn("req-c");
    let second_job = spawn("req-d");
    let responses = [
        (first_job.wait_with_output().unwrap(), "req-c"),
        (second_job.wait_with_output().unwrap(), "req-d"),
    ];
    let mut created = 0;
    for (out, request) in responses {
        let out = if out.status.success() {
            out
        } else {
            assert!(String::from_utf8_lossy(&out.stderr).contains("writer.lock held"));
            f.run(&["reserve", "cup", request])
        };
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        match String::from_utf8_lossy(&out.stdout).trim() {
            r#"{"result":"created"}"# => created += 1,
            r#"{"result":"sold-out"}"# => (),
            other => panic!("{other}"),
        }
    }
    assert_eq!(created, 1);
    f.ok(&["stock", "tea"], r#"{"stock":0}"#);
    f.ok(&["stock", "cup"], r#"{"stock":0}"#);
    f.ok(&["orders"], r#"{"orders":3}"#);
    assert_eq!(f.snapshot().commits, initial.commits + 3);
}
