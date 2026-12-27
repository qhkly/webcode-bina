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
            "reference-mall-reserve-pair.bina",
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

fn batch_fixture(quota: &str, writes: usize, split_scope: bool) -> Fixture {
    let mut f = Fixture::new();
    f.source = f.root.join("reference-mall-reserve-pair.bina");
    let raw = fs::read_to_string(&f.app).unwrap();
    let raw = if split_scope {
        raw.replace("collection stock StockUnit tea-one tea-two cup-one","collection tea-stock StockUnit tea-one tea-two\ncollection cup-stock StockUnit cup-one").replace("stock:r,orders:r","tea-stock:r,cup-stock:r,orders:r").replace("stock:w,orders:r","tea-stock:w,cup-stock:w,orders:r")
    } else {
        raw
    };
    let stocks = "\n";
    let scope = if split_scope {
        "tea-stock:w,cup-stock:r,orders:r"
    } else {
        "stock:w,orders:r"
    };
    fs::write(&f.app,format!("{raw}{stocks}op reserve-pair reference-mall-reserve-pair.bina Product,RequestIdentity,Product,RequestIdentity available,reserved,open {scope} {quota} {writes} orders\n")).unwrap();
    f.ok(&["init"], r#"{"result":"initialized"}"#);
    f
}
#[test]
fn two_item_root_creates_two_stable_orders_and_rolls_back_all_failures() {
    let f = batch_fixture("orders:2", 2, false);
    let initial = f.snapshot();
    let original = fs::read_to_string(&f.source).unwrap();
    // App argument aliases preserve identity; business rules still reject
    // insufficient stock and duplicate request identities atomically.
    f.error(
        &["reserve-pair", "cup", "req-a", "cup", "req-b"],
        "batch stock unavailable",
    );
    assert_eq!(f.snapshot(), initial);
    f.error(
        &["reserve-pair", "tea", "req-a", "cup", "req-a"],
        "duplicate batch request",
    );
    assert_eq!(f.snapshot(), initial);
    {
        let same_product = batch_fixture("orders:2", 2, false);
        let before = same_product.snapshot();
        same_product.ok(&["reserve-pair", "tea", "req-a", "tea", "req-b"], r#"{"orders":2}"#);
        assert_eq!(same_product.snapshot().commits,before.commits+1);
        same_product.ok(&["stock","tea"],r#"{"stock":0}"#);
        same_product.ok(&["orders"],r#"{"orders":2}"#);
    }
    // Separate real Store: cup already consumed; first tea reservation is
    // staged and the second sees no cup. Both newly staged effects disappear.
    {
        let sold = batch_fixture("orders:2", 2, false);
        sold.ok(&["reserve", "cup", "req-d"], r#"{"result":"created"}"#);
        let before = sold.snapshot();
        sold.error(
            &["reserve-pair", "tea", "req-a", "cup", "req-b"],
            "batch stock unavailable",
        );
        assert_eq!(sold.snapshot(), before);
        sold.ok(&["stock", "tea"], r#"{"stock":2}"#);
        sold.ok(&["orders"], r#"{"orders":1}"#);
    }
    // Complete both child allocations then fail on an explicit root invariant.
    let marker = "let separate:Bool=";
    let bad = original.replace(
        marker,
        "let stopped:Bool=assert(false,\"batch after two abort\"); let separate:Bool=",
    );
    assert_ne!(bad, original);
    fs::write(&f.source, bad).unwrap();
    f.error(
        &["reserve-pair", "tea", "req-a", "cup", "req-b"],
        "batch after two abort",
    );
    assert_eq!(f.snapshot(), initial);
    let third = original.replace(
        marker,
        "let third:Ref=create_order(refs.get(first,\"unit\"),product_one,request_one); let separate:Bool=",
    );
    fs::write(&f.source, third).unwrap();
    f.error(
        &["reserve-pair", "tea", "req-a", "cup", "req-b"],
        "ungranted reference capability",
    );
    assert_eq!(f.snapshot(), initial);
    // First construction is valid, second attempts a mismatched nominal unit.
    let bad=original.replace("    refs.create(\"order-product\",product,\"unit\",unit,","    let target:Ref=if request==refs.input(4){product}else{unit}; refs.create(\"order-product\",product,\"unit\",target,");
    assert_ne!(bad, original);
    fs::write(&f.source, bad).unwrap();
    f.error(
        &["reserve-pair", "tea", "req-a", "cup", "req-b"],
        "invalid constructor field or value type",
    );
    assert_eq!(f.snapshot(), initial);
    fs::write(&f.source, &original).unwrap();
    f.ok(
        &["reserve-pair", "tea", "req-a", "cup", "req-b"],
        r#"{"orders":2}"#,
    );
    let committed = f.snapshot();
    assert_eq!(committed.commits, initial.commits + 1);
    f.ok(&["stock", "tea"], r#"{"stock":1}"#);
    f.ok(&["stock", "cup"], r#"{"stock":0}"#);
    f.ok(&["orders"], r#"{"orders":2}"#);
    // Reopened durable graph: two distinct order IDs, correct request/product
    // associations and their different actual reserved StockUnit identities.
    {
        use binary_grammar_exp::typed_reference_io::{Vocabulary, inspect_property};
        let s = Store::open(&f.store).unwrap();
        let id = |label: &str| s.symbols().resolve(label).unwrap();
        let vocabulary = Vocabulary {
            instance_of: id("instance-of"),
            has_field: id("has-field"),
            value_type: id("value-type"),
        };
        let get = |owner, field: &str| {
            inspect_property(&s, s.commits(), vocabulary, owner, id(field), 16384)
                .unwrap()
                .value
        };
        let rows = s.graph().outgoing(id("orders"));
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0], rows[1]);
        assert!(rows.iter().all(|r| !initial.nodes.contains(r)));
        let first = *rows
            .iter()
            .find(|r| get(**r, "request") == id("req-a"))
            .unwrap();
        let second = *rows
            .iter()
            .find(|r| get(**r, "request") == id("req-b"))
            .unwrap();
        assert_eq!(get(first, "order-product"), id("tea"));
        assert_eq!(get(second, "order-product"), id("cup"));
        let u1 = get(first, "unit");
        let u2 = get(second, "unit");
        assert_ne!(u1, u2);
        assert_eq!(get(u1, "stock-status"), id("reserved"));
        assert_eq!(get(u2, "stock-status"), id("reserved"));
    }
    // A committed request for the second item aborts the staged first new order.
    f.error(
        &["reserve-pair", "tea", "req-c", "cup", "req-b"],
        "batch request already exists",
    );
    assert_eq!(f.snapshot(), committed);
    f.error(
        &["reserve-pair", "tea", "req-a", "cup", "req-b"],
        "batch request already exists",
    );
    assert_eq!(f.snapshot(), committed);
    // Legacy single reservation unchanged, including idempotent same request.
    f.ok(&["reserve", "tea", "req-c"], r#"{"result":"created"}"#);
    let last = f.snapshot();
    assert_eq!(last.commits, committed.commits + 1);
    f.ok(
        &["reserve", "tea", "req-c"],
        r#"{"result":"already-created"}"#,
    );
    assert_eq!(f.snapshot(), last);
    f.ok(&["orders"], r#"{"orders":3}"#);
}
#[test]
fn multi_create_requires_explicit_quota_and_second_item_authority() {
    for (quota, writes, split, reason) in [
        ("orders", 2, false, "ungranted reference capability"),
        ("orders:2", 1, false, "reference write budget"),
        ("orders:2", 2, true, "reference slot is read-only"),
    ] {
        let f = batch_fixture(quota, writes, split);
        let before = f.snapshot();
        f.error(&["reserve-pair", "tea", "req-a", "cup", "req-b"], reason);
        assert_eq!(f.snapshot(), before);
        f.ok(&["stock", "tea"], r#"{"stock":2}"#);
        f.ok(&["stock", "cup"], r#"{"stock":1}"#);
        f.ok(&["orders"], r#"{"orders":0}"#);
    }
    let root = Fixture::new();
    let raw = fs::read_to_string(&root.app).unwrap();
    for quota in ["orders:0", "orders:65", "orders:64"] {
        let app = format!(
            "{raw}\nop reserve-pair reference-mall-reserve-pair.bina Product,RequestIdentity,Product,RequestIdentity available,reserved,open stock:w,orders:r {quota} 2 orders\n"
        );
        assert!(binary_grammar_exp::app::App::parse(&app).is_err());
    }
}
#[test]
fn batch_concurrency_and_resident_failure_preserve_single_commit() {
    let f = batch_fixture("orders:2", 2, false);
    let initial = f.snapshot();
    let spawn = |a: &str, b: &str| {
        f.command()
            .args(["reserve-pair", "tea", a, "cup", b])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let one = spawn("req-a", "req-b");
    let two = spawn("req-c", "req-d");
    let mut successes = 0;
    for (out, a, b) in [
        (one.wait_with_output().unwrap(), "req-a", "req-b"),
        (two.wait_with_output().unwrap(), "req-c", "req-d"),
    ] {
        let out = if !out.status.success()
            && String::from_utf8_lossy(&out.stderr).contains("writer.lock held")
        {
            f.run(&["reserve-pair", "tea", a, "cup", b])
        } else {
            out
        };
        if out.status.success() {
            successes += 1;
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                r#"{"orders":2}"#
            );
        } else {
            assert!(out.stdout.is_empty());
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("batch stock unavailable"),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
    assert_eq!(successes, 1);
    assert_eq!(f.snapshot().commits, initial.commits + 1);
    f.ok(&["stock", "tea"], r#"{"stock":1}"#);
    f.ok(&["stock", "cup"], r#"{"stock":0}"#);
    f.ok(&["orders"], r#"{"orders":2}"#);
    let f = batch_fixture("orders:2", 2, false);
    let initial = f.snapshot();
    let mut child = Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("app-session")
        .arg(&f.app)
        .arg(&f.store)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"reserve-pair tea req-a cup req-b\nreserve-pair tea req-c cup req-d\nquit\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        r#"{"orders":2}"#
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("batch stock unavailable"));
    assert_eq!(f.snapshot().commits, initial.commits + 1);
    f.ok(&["stock", "tea"], r#"{"stock":1}"#);
    f.ok(&["stock", "cup"], r#"{"stock":0}"#);
    f.ok(&["orders"], r#"{"orders":2}"#);
}

fn receipt_fixture() -> Fixture {
    let f = Fixture::new();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
    for name in [
        "mall-receipts.bapp",
        "reference-mall-purchase.bina",
        "reference-mall-batch-status.bina",
        "reference-mall-reserve-receipt-single.bina",
    ] {
        fs::copy(examples.join(name), f.root.join(name)).unwrap();
    }
    // Alternative business-authority and semantic version use the same Bina
    // source with different fixed grants, not a caller-provided domain/version.
    let purchase = fs::read_to_string(f.root.join("reference-mall-purchase.bina")).unwrap();
    let query = fs::read_to_string(f.root.join("reference-mall-batch-status.bina")).unwrap();
    fs::write(
        f.root.join("purchase-other.bina"),
        purchase.replace("buyer-a", "buyer-b"),
    )
    .unwrap();
    fs::write(
        f.root.join("purchase-v2.bina"),
        purchase.replace("batch-v1", "batch-v2"),
    )
    .unwrap();
    fs::write(
        f.root.join("batch-status-other.bina"),
        query.replace("buyer-a", "buyer-b"),
    )
    .unwrap();
    let mut declaration = fs::read_to_string(f.root.join("mall-receipts.bapp")).unwrap();
    declaration.push_str("op purchase-other purchase-other.bina BatchIdentity,Product,RequestIdentity,Product,RequestIdentity available,reserved,open,buyer-b,batch-v1,first,second batches:r,stock:w,orders:r orders:2 2 orders\n");
    declaration.push_str("op purchase-v2 purchase-v2.bina BatchIdentity,Product,RequestIdentity,Product,RequestIdentity available,reserved,open,buyer-a,batch-v2,first,second batches:r,stock:w,orders:r orders:2 2 orders\n");
    declaration.push_str("op batch-status-other batch-status-other.bina BatchIdentity buyer-b,batch-v1,batch-v2,first,second batches:r,stock:r,orders:r - 0 result=0:unknown,1:committed\n");
    fs::write(&f.app, declaration).unwrap();
    f.ok(&["init"], r#"{"result":"initialized"}"#);
    f
}

#[test]
fn receipt_survives_lost_reply_and_exact_replay_without_a_second_commit() {
    let f = receipt_fixture();
    let initial = f.snapshot();
    f.ok(&["batch-status", "batch-a"], r#"{"result":"unknown"}"#);
    assert_eq!(f.snapshot(), initial);
    // An independent client completes the command while its reply is discarded.
    // Later processes cannot rely on an earlier process's in-memory result.
    let command = ["purchase", "batch-a", "tea", "req-a", "cup", "req-b"];
    let lost = f
        .command()
        .args(command)
        .stdout(Stdio::null())
        .output()
        .unwrap();
    assert!(
        lost.status.success(),
        "{}",
        String::from_utf8_lossy(&lost.stderr)
    );
    assert!(lost.stdout.is_empty());
    let committed = f.snapshot();
    assert_eq!(committed.commits, initial.commits + 1);
    f.ok(&["batch-status", "batch-a"], r#"{"result":"committed"}"#);
    f.ok(&command, r#"{"orders":2}"#);
    f.ok(&["stock", "tea"], r#"{"stock":1}"#);
    f.ok(&["stock", "cup"], r#"{"stock":0}"#);
    f.ok(&["orders"], r#"{"orders":2}"#);
    assert_eq!(f.snapshot(), committed);
    let cases = [
        (
            ["purchase", "batch-a", "tea", "req-c", "cup", "req-b"],
            "batch replay conflict",
        ),
        (
            ["purchase", "batch-a", "cup", "req-b", "tea", "req-a"],
            "batch replay conflict",
        ),
        (
            ["purchase", "batch-a", "cup", "req-a", "tea", "req-b"],
            "batch replay conflict",
        ),
        (
            ["purchase-v2", "batch-a", "tea", "req-a", "cup", "req-b"],
            "batch replay conflict",
        ),
        (
            ["purchase-other", "batch-a", "tea", "req-a", "cup", "req-b"],
            "batch domain denied",
        ),
        (
            ["purchase", "batch-other", "tea", "req-a", "cup", "req-b"],
            "batch domain denied",
        ),
        (
            ["purchase", "batch-b", "tea", "req-a", "cup", "req-b"],
            "batch request already exists",
        ),
        (
            ["purchase", "batch-b", "tea", "req-c", "cup", "req-d"],
            "batch stock unavailable",
        ),
    ];
    for (args, err) in cases {
        f.error(&args, err);
        assert_eq!(f.snapshot(), committed);
    }
    f.error(&["batch-status-other", "batch-a"], "batch domain denied");
    f.error(&["batch-status", "batch-other"], "batch domain denied");
    f.ok(&["batch-status", "batch-b"], r#"{"result":"unknown"}"#);
    f.ok(
        &["reserve", "tea", "req-a"],
        r#"{"result":"request-conflict"}"#,
    );
    assert_eq!(f.snapshot(), committed);
    // Receipt fields and stable order IDs exist in the durable graph itself,
    // not a process-local cache or a separate Rust business record.
    {
        use binary_grammar_exp::typed_reference_io::{Vocabulary, inspect_property};
        let store = Store::open(&f.store).unwrap();
        let id = |label: &str| store.symbols().resolve(label).unwrap();
        let vocab = Vocabulary {
            instance_of: id("instance-of"),
            has_field: id("has-field"),
            value_type: id("value-type"),
        };
        let get = |owner, field: &str| {
            inspect_property(&store, store.commits(), vocab, owner, id(field), 16384)
                .unwrap()
                .value
        };
        let rows = store.graph().outgoing(id("orders"));
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0], rows[1]);
        for (slot, product, request) in [("first", "tea", "req-a"), ("second", "cup", "req-b")] {
            let order = *rows
                .iter()
                .find(|o| get(**o, "batch-slot") == id(slot))
                .unwrap();
            assert_eq!(get(order, "order-batch"), id("batch-a"));
            assert_eq!(get(order, "batch-version"), id("batch-v1"));
            assert_eq!(get(order, "order-product"), id(product));
            assert_eq!(get(order, "request"), id(request));
        }
    }
}

#[test]
fn receipt_failed_pair_and_independent_orders_cannot_create_false_success() {
    let f = receipt_fixture();
    f.ok(&["reserve", "cup", "req-b"], r#"{"result":"created"}"#);
    let before = f.snapshot();
    f.error(
        &["purchase", "batch-a", "tea", "req-a", "cup", "req-c"],
        "batch stock unavailable",
    );
    f.ok(&["stock", "tea"], r#"{"stock":2}"#);
    f.ok(&["batch-status", "batch-a"], r#"{"result":"unknown"}"#);
    assert_eq!(f.snapshot(), before);
    f.ok(&["reserve", "tea", "req-a"], r#"{"result":"created"}"#);
    let singles = f.snapshot();
    f.error(
        &["purchase", "batch-a", "tea", "req-a", "cup", "req-b"],
        "batch request already exists",
    );
    f.ok(&["batch-status", "batch-a"], r#"{"result":"unknown"}"#);
    f.ok(
        &["reserve", "tea", "req-a"],
        r#"{"result":"already-created"}"#,
    );
    assert_eq!(f.snapshot(), singles);
}

#[test]
fn concurrent_identical_receipt_requests_commit_once() {
    let f = receipt_fixture();
    let initial = f.snapshot();
    let args = ["purchase", "batch-a", "tea", "req-a", "cup", "req-b"];
    let a = f
        .command()
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let b = f
        .command()
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut success = 0;
    for result in [a.wait_with_output().unwrap(), b.wait_with_output().unwrap()] {
        if result.status.success() {
            success += 1;
            assert_eq!(
                String::from_utf8_lossy(&result.stdout).trim(),
                r#"{"orders":2}"#
            );
        } else {
            // Store's existing cross-process lock refuses simultaneous open;
            // this is retryable, not a second transaction.
            assert!(result.stdout.is_empty());
            assert!(String::from_utf8_lossy(&result.stderr).contains("writer.lock held"));
        }
    }
    assert!(success >= 1);
    // Retry from either client after lock release, with the original batch ID.
    f.ok(&args, r#"{"orders":2}"#);
    let committed = f.snapshot();
    assert_eq!(committed.commits, initial.commits + 1);
    f.ok(&["batch-status", "batch-a"], r#"{"result":"committed"}"#);
    f.ok(&["orders"], r#"{"orders":2}"#);
    f.ok(&["stock", "tea"], r#"{"stock":1}"#);
    f.ok(&["stock", "cup"], r#"{"stock":0}"#);
    assert_eq!(f.snapshot(), committed);
}

#[test]
fn receipt_other_domain_and_version_can_commit_but_cannot_be_replayed_as_old() {
    {
        let f = receipt_fixture();
        f.ok(
            &[
                "purchase-other",
                "batch-other",
                "tea",
                "req-a",
                "cup",
                "req-b",
            ],
            r#"{"orders":2}"#,
        );
        let after = f.snapshot();
        f.ok(
            &["batch-status-other", "batch-other"],
            r#"{"result":"committed"}"#,
        );
        f.error(&["batch-status", "batch-other"], "batch domain denied");
        f.error(
            &["purchase", "batch-other", "tea", "req-a", "cup", "req-b"],
            "batch domain denied",
        );
        f.ok(
            &[
                "purchase-other",
                "batch-other",
                "tea",
                "req-a",
                "cup",
                "req-b",
            ],
            r#"{"orders":2}"#,
        );
        assert_eq!(f.snapshot(), after);
    }
    {
        let f = receipt_fixture();
        f.ok(
            &["purchase-v2", "batch-a", "tea", "req-a", "cup", "req-b"],
            r#"{"orders":2}"#,
        );
        let after = f.snapshot();
        f.ok(&["batch-status", "batch-a"], r#"{"result":"committed"}"#);
        f.error(
            &["purchase", "batch-a", "tea", "req-a", "cup", "req-b"],
            "batch replay conflict",
        );
        f.ok(
            &["purchase-v2", "batch-a", "tea", "req-a", "cup", "req-b"],
            r#"{"orders":2}"#,
        );
        assert_eq!(f.snapshot(), after);
    }
}

#[test]
fn concurrent_disagreeing_requests_cannot_rebind_committed_batch() {
    let f = receipt_fixture();
    let before = f.snapshot();
    let a = ["purchase", "batch-a", "tea", "req-a", "cup", "req-b"];
    let b = ["purchase", "batch-a", "tea", "req-c", "cup", "req-d"];
    let p = f
        .command()
        .args(a)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let q = f
        .command()
        .args(b)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let x = p.wait_with_output().unwrap();
    let y = q.wait_with_output().unwrap();
    assert_ne!(x.status.success(), y.status.success());
    let (winner, loser, failure) = if x.status.success() {
        (a, b, y)
    } else {
        (b, a, x)
    };
    assert!(failure.stdout.is_empty());
    let error = String::from_utf8_lossy(&failure.stderr);
    assert!(
        error.contains("writer.lock held") || error.contains("batch replay conflict"),
        "{error}"
    );
    let committed = f.snapshot();
    assert_eq!(committed.commits, before.commits + 1);
    f.ok(&winner, r#"{"orders":2}"#);
    f.error(&loser, "batch replay conflict");
    f.ok(&["batch-status", "batch-a"], r#"{"result":"committed"}"#);
    assert_eq!(f.snapshot(), committed);
}

const D_BATCH: &str = "9f17e2d4e8a54d3fb23f72eea5b6107c";
const D_REQ_A: &str = "9f17e2d4e8a54d3fb23f72eea5b6107d";
const D_REQ_B: &str = "9f17e2d4e8a54d3fb23f72eea5b6107e";
const D_BATCH_2: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const D_REQ_C: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const D_REQ_D: &str = "cccccccccccccccccccccccccccccccc";
fn dynamic_fixture(quota: usize) -> Fixture {
    let mut f = Fixture::new();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
    for name in [
        "reference-mall-dynamic-purchase.bina",
        "reference-mall-dynamic-status.bina",
    ] {
        fs::copy(examples.join(name), f.root.join(name)).unwrap();
    }
    f.source = f.root.join("reference-mall-dynamic-purchase.bina");
    let purchase = fs::read_to_string(&f.source).unwrap();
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
    let mut raw = fs::read_to_string(examples.join("mall-dynamic-receipts.bapp"))
        .unwrap()
        .replace(
            "value-use purchase mall-keys 3 ",
            &format!("value-use purchase mall-keys {quota} "),
        );
    raw.push_str("op purchase-other dynamic-other.bina KeyIdentity,Product,KeyIdentity,Product,KeyIdentity available,reserved,open,buyer-b,batch-v1,first,second stock:w,orders:r orders:2 2 orders\nvalue-use purchase-other mall-keys 3 order-batch,request\n");
    raw.push_str("op purchase-v2 dynamic-v2.bina KeyIdentity,Product,KeyIdentity,Product,KeyIdentity available,reserved,open,buyer-a,batch-v2,first,second stock:w,orders:r orders:2 2 orders\nvalue-use purchase-v2 mall-keys 3 order-batch,request\n");
    raw.push_str("op batch-status-other dynamic-status-other.bina KeyIdentity buyer-b,batch-v1,batch-v2,first,second stock:r,orders:r - 0 result=0:unknown,1:committed\nvalue-use batch-status-other mall-keys 0 -\n");
    fs::write(&f.app, raw).unwrap();
    f.ok(&["init"], r#"{"result":"initialized"}"#);
    f
}
fn dynamic_snapshot(f: &Fixture) -> (Snapshot, Vec<(NodeId, String)>) {
    let graph = f.snapshot();
    let s = Store::open(&f.store).unwrap();
    let mut labels = graph
        .nodes
        .iter()
        .flat_map(|n| s.symbols().labels_of(*n).iter().map(|l| (*n, l.clone())))
        .collect::<Vec<_>>();
    labels.sort();
    (graph, labels)
}
#[test]
fn dynamic_mall_unknown_ids_commit_once_and_recover_exactly() {
    let f = dynamic_fixture(3);
    let initial = dynamic_snapshot(&f);
    f.ok(&["batch-status", D_BATCH], r#"{"result":"unknown"}"#);
    f.error(
        &["purchase", "not-a-key", "tea", D_REQ_A, "cup", D_REQ_B],
        "32 lowercase hexadecimal",
    );
    assert_eq!(dynamic_snapshot(&f), initial);
    let args = ["purchase", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B];
    // Real independent CLI delivers no result to this caller.
    let lost = f
        .command()
        .args(args)
        .stdout(Stdio::null())
        .output()
        .unwrap();
    assert!(
        lost.status.success(),
        "{}",
        String::from_utf8_lossy(&lost.stderr)
    );
    assert!(lost.stdout.is_empty());
    let committed = dynamic_snapshot(&f);
    assert_eq!(committed.0.commits, initial.0.commits + 1);
    assert_eq!(committed.1, initial.1);
    f.ok(&["batch-status", D_BATCH], r#"{"result":"committed"}"#);
    f.ok(&args, r#"{"orders":2}"#);
    f.ok(&["stock", "tea"], r#"{"stock":1}"#);
    f.ok(&["stock", "cup"], r#"{"stock":0}"#);
    f.ok(&["orders"], r#"{"orders":2}"#);
    assert_eq!(dynamic_snapshot(&f), committed);
    for (wrong, err) in [
        (
            ["purchase", D_BATCH, "tea", D_REQ_C, "cup", D_REQ_D],
            "batch replay conflict",
        ),
        (
            ["purchase", D_BATCH, "cup", D_REQ_B, "tea", D_REQ_A],
            "batch replay conflict",
        ),
        (
            ["purchase-other", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            "batch domain denied",
        ),
        (
            ["purchase-v2", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            "batch replay conflict",
        ),
        (
            ["purchase", D_BATCH_2, "tea", D_REQ_A, "cup", D_REQ_D],
            "batch request already exists",
        ),
        (
            ["purchase", D_BATCH_2, "tea", D_REQ_C, "cup", D_REQ_D],
            "batch stock unavailable",
        ),
        (
            ["purchase", D_REQ_A, "tea", D_REQ_C, "cup", D_REQ_D],
            "key role conflict",
        ),
        (
            ["purchase", D_BATCH_2, "tea", D_BATCH_2, "cup", D_REQ_D],
            "key role collision",
        ),
    ] {
        f.error(&wrong, err);
        assert_eq!(dynamic_snapshot(&f), committed);
    }
    f.error(&["batch-status-other", D_BATCH], "batch domain denied");
    f.ok(&["batch-status", D_BATCH_2], r#"{"result":"unknown"}"#);
    assert_eq!(dynamic_snapshot(&f), committed);
    // Reopened graph, no key labels. The three anonymous identities remain
    // exact stable nominal refs and both Orders bind them to the same batch.
    let s = Store::open(&f.store).unwrap();
    let id = |n: &str| s.symbols().resolve(n).unwrap();
    let members = s.graph().outgoing(id("bval-members-mall-keys"));
    assert_eq!(members.len(), 3);
    for n in &members {
        assert!(s.symbols().labels_of(*n).is_empty());
    }
    let vocab = binary_grammar_exp::typed_reference_io::Vocabulary {
        instance_of: id("instance-of"),
        has_field: id("has-field"),
        value_type: id("value-type"),
    };
    let get = |owner, field: &str| {
        binary_grammar_exp::typed_reference_io::inspect_property(
            &s,
            s.commits(),
            vocab,
            owner,
            id(field),
            16384,
        )
        .unwrap()
        .value
    };
    let rows = s.graph().outgoing(id("orders"));
    assert_eq!(rows.len(), 2);
    let batch = get(rows[0], "order-batch");
    assert_eq!(batch, get(rows[1], "order-batch"));
    let a = get(rows[0], "request");
    let b = get(rows[1], "request");
    assert_ne!(a, b);
    assert_ne!(batch, a);
    assert_ne!(batch, b);
    assert!(members.contains(&batch) && members.contains(&a) && members.contains(&b));
    assert_eq!(get(rows[0], "order-buyer"), id("buyer-a"));
    assert_eq!(get(rows[1], "order-buyer"), id("buyer-a"));
}
#[test]
fn dynamic_mall_quota_field_grants_and_rollback_are_narrow() {
    {
        let f = dynamic_fixture(2);
        let initial = dynamic_snapshot(&f);
        f.error(
            &["purchase", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            "value intern quota",
        );
        f.ok(&["batch-status", D_BATCH], r#"{"result":"unknown"}"#);
        assert_eq!(dynamic_snapshot(&f), initial);
    }
    {
        let f = dynamic_fixture(3);
        let initial = dynamic_snapshot(&f);
        let source = fs::read_to_string(&f.source).unwrap();
        fs::write(
            &f.source,
            source.replace("\"order-product\",product", "\"order-product\",batch"),
        )
        .unwrap();
        f.error(
            &["purchase", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            "invalid constructor field or value type",
        );
        assert_eq!(dynamic_snapshot(&f), initial);
        fs::write(&f.source,source.replace("let second:Ref=reserve_one(p2,r2,batch,refs.named(\"second\"));","let changed:Bool=refs.set(first,\"request\",r2); let second:Ref=reserve_one(p2,r2,batch,refs.named(\"second\"));")).unwrap();
        f.error(
            &["purchase", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            "reference slot is read-only",
        );
        assert_eq!(dynamic_snapshot(&f), initial);
        fs::write(&f.source, &source).unwrap();
        f.ok(
            &["purchase", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            r#"{"orders":2}"#,
        );
        let created = dynamic_snapshot(&f);
        // A visible old request is not an allowed constructor key unless it
        // is one of this invocation's exact domain-validated inputs.
        fs::write(&f.source,source.replace("\"request\",request,","\"request\",refs.get(refs.select(refs.named(\"order-status\"),refs.named(\"open\"),0),\"request\"),")).unwrap();
        f.error(
            &["purchase", D_BATCH_2, "tea", D_REQ_C, "cup", D_REQ_D],
            "invalid constructor field or value type",
        );
        assert_eq!(dynamic_snapshot(&f), created);
        // The read-only Bina method cannot request an intern capability.
        fs::write(f.root.join("reference-mall-dynamic-status.bina"),"import keys.input(i:Int)->Bytes; import keys.intern(k:Bytes)->Ref; fn main()->Int {let a:Ref=keys.intern(keys.input(1)); 1}").unwrap();
        let denied = f.run(&["batch-status", D_BATCH_2]);
        assert!(!denied.status.success());
        assert_eq!(dynamic_snapshot(&f), created);
    }
}
#[test]
fn dynamic_mall_independent_clients_retry_without_duplicate_graph_ids() {
    let f = dynamic_fixture(3);
    let initial = dynamic_snapshot(&f);
    let args = ["purchase", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B];
    let a = f
        .command()
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let b = f
        .command()
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut good = 0;
    for result in [a.wait_with_output().unwrap(), b.wait_with_output().unwrap()] {
        if result.status.success() {
            good += 1;
            assert_eq!(
                String::from_utf8_lossy(&result.stdout).trim(),
                r#"{"orders":2}"#
            );
        } else {
            assert!(String::from_utf8_lossy(&result.stderr).contains("writer.lock held"));
        }
    }
    assert!(good >= 1);
    let committed = dynamic_snapshot(&f);
    assert_eq!(committed.0.commits, initial.0.commits + 1);
    f.ok(&args, r#"{"orders":2}"#);
    f.ok(&["batch-status", D_BATCH], r#"{"result":"committed"}"#);
    f.ok(&["orders"], r#"{"orders":2}"#);
    assert_eq!(dynamic_snapshot(&f), committed);
}
#[test]
fn dynamic_value_declaration_rejects_implicit_or_unrelated_grants() {
    use binary_grammar_exp::app::App;
    let raw = include_str!("../../../examples/order-system/mall-dynamic-receipts.bapp");
    for invalid in [
        raw.replace("value-use purchase mall-keys 3 order-batch,request", ""),
        raw.replace("order-batch,request", "order-batch,order-product"),
        raw.replace("stock:w,orders:r orders:2", "stock:w,orders:w orders:2"),
        raw.replace(
            "value-use batch-status mall-keys 0 -",
            "value-use batch-status mall-keys 1 order-batch",
        ),
        format!("{raw}\ninterface dangerous\n"),
    ] {
        assert!(App::parse(&invalid).is_err());
    }
}

#[test]
fn dynamic_mall_local_session_only_and_alternate_buyer_version_are_real() {
    {
        let f = dynamic_fixture(3);
        let before = dynamic_snapshot(&f);
        let mut child = Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-session")
            .arg(&f.app)
            .arg(&f.store)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let commands = format!(
            "batch-status {D_BATCH}\npurchase {D_BATCH} tea {D_REQ_A} cup {D_REQ_B}\npurchase {D_BATCH} tea {D_REQ_A} cup {D_REQ_B}\nbatch-status {D_BATCH}\npurchase {D_BATCH_2} tea {D_REQ_C} cup {D_REQ_D}\nquit\n"
        );
        child
            .stdin
            .take()
            .unwrap()
            .write_all(commands.as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(!result.status.success());
        assert_eq!(
            String::from_utf8_lossy(&result.stdout)
                .lines()
                .collect::<Vec<_>>(),
            [
                r#"{"result":"unknown"}"#,
                r#"{"orders":2}"#,
                r#"{"orders":2}"#,
                r#"{"result":"committed"}"#
            ]
        );
        assert!(String::from_utf8_lossy(&result.stderr).contains("batch stock unavailable"));
        let committed = dynamic_snapshot(&f);
        assert_eq!(committed.0.commits, before.0.commits + 1);
        let result = Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-session")
            .arg(&f.app)
            .arg(&f.store)
            .arg("--native-hot")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("native session shortcuts"));
        // Existing HTTP API, even with a read allowlist, must not silently
        // export this experimental declaration before a wire contract exists.
        let mut server = Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app-serve-http-local")
            .arg(&f.app)
            .arg(&f.store)
            .args(["0", "batch-status"])
            .env("BINA_QUERY_TOKEN", "a".repeat(64))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        let status = loop {
            if let Some(exit) = server.try_wait().unwrap() {
                break exit;
            }
            if start.elapsed() > std::time::Duration::from_secs(3) {
                let _ = server.kill();
                let _ = server.wait();
                panic!("unexpected value-domain listener");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let mut error = String::new();
        std::io::Read::read_to_string(&mut server.stderr.take().unwrap(), &mut error).unwrap();
        assert!(
            !status.success() && error.contains("local application only"),
            "{error}"
        );
        assert_eq!(dynamic_snapshot(&f), committed);
    }
    {
        let f = dynamic_fixture(3);
        f.ok(
            &["purchase-other", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            r#"{"orders":2}"#,
        );
        let committed = dynamic_snapshot(&f);
        f.ok(
            &["batch-status-other", D_BATCH],
            r#"{"result":"committed"}"#,
        );
        f.error(&["batch-status", D_BATCH], "batch domain denied");
        f.error(
            &["purchase", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            "batch domain denied",
        );
        assert_eq!(dynamic_snapshot(&f), committed);
    }
    {
        let f = dynamic_fixture(3);
        f.ok(
            &["purchase-v2", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            r#"{"orders":2}"#,
        );
        let committed = dynamic_snapshot(&f);
        f.ok(
            &["purchase-v2", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            r#"{"orders":2}"#,
        );
        f.error(
            &["purchase", D_BATCH, "tea", D_REQ_A, "cup", D_REQ_B],
            "batch replay conflict",
        );
        assert_eq!(dynamic_snapshot(&f), committed);
    }
}
