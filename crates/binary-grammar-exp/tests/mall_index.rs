use std::{path::Path, process::Command};

fn run(app: &Path, root: &Path, args: &[&str]) -> String {
    let out=Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("app").arg(app)
        .arg(root).args(args).output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn same_host_can_switch_actual_mall_layouts_on_existing_store() {
    let path=std::env::temp_dir().join(format!("bina-mall-index-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let scan=path.join("scan");
    let index=path.join("index");
    let examples=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
    let dynamic=path.join("dynamic");
    std::fs::create_dir_all(&dynamic).unwrap();
    for name in ["mall.bapp","reference-mall-stock.bina","reference-mall-reserve.bina","reference-mall-orders.bina"] {
        std::fs::copy(examples.join(name),dynamic.join(name)).unwrap();
    }
    let a=examples.join("mall.bapp");
    let b=dynamic.join("mall.bapp");
    run(&a,&scan,&["init"]);
    run(&b,&index,&["init"]);
    let operations: &[&[&str]]=&[
        &["stock","tea"], &["stock","cup"], &["reserve","tea","req-a"],
        &["reserve","tea","req-a"], &["reserve","cup","req-a"],
        &["stock","tea"], &["reserve","tea","req-b"],
        &["reserve","tea","req-d"], &["reserve","cup","req-c"],
        &["reserve","cup","req-d"], &["orders"], &["stock","cup"], &["stock","tea"],
    ];
    for (i, op) in operations.iter().enumerate() {
        let want=run(&a,&scan,op);
        // Keep the declaration unchanged. Only replace the Bina source files;
        // a declaration edit would deliberately violate the store fingerprint.
        for stem in ["stock","reserve"] {
            let suffix=if i%3==2 {""} else {"-index"};
            let base=format!("reference-mall-{stem}");
            std::fs::copy(examples.join(format!("{base}{suffix}.bina")),dynamic.join(format!("{base}.bina"))).unwrap();
        }
        // Each call is a new process using the same host binary. Switch the
        // declaration on the same persistent graph between ordinary and compact layouts.
        let got=run(&b,&index,op);
        assert_eq!(want,got,"operation {op:?}");
    }
    assert_eq!(run(&a,&scan,&["orders"]),run(&b,&index,&["orders"]));
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn compact_stock_reservation_cannot_oversell() {
    use std::process::Stdio;
    let root=std::env::temp_dir().join(format!("bina-mall-index-race-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&root);
    let app=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system/mall-index.bapp");
    for round in 0..5 {
        let store=root.join(format!("round-{round}"));
        std::fs::create_dir_all(&store).unwrap();
        run(&app,&store,&["init"]);
        let requests=["req-a","req-b","req-c","req-d"];
        let jobs:Vec<_>=requests.iter().map(|req|Command::new(env!("CARGO_BIN_EXE_bina"))
            .arg("app").arg(&app).arg(&store).args(["reserve","cup",req])
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()).collect();
        let results:Vec<_>=jobs.into_iter().map(|job|job.wait_with_output().unwrap()).collect();
        let mut created=0;
        for (out,request) in results.into_iter().zip(requests) {
            let result=if out.status.success() {
                String::from_utf8(out.stdout).unwrap()
            } else {
                assert!(String::from_utf8_lossy(&out.stderr).contains("writer.lock held"));
                run(&app,&store,&["reserve","cup",request])
            };
            match result.trim() {
                r#"{"result":"created"}"#=>created+=1,
                r#"{"result":"sold-out"}"#=>(),
                other=>panic!("unexpected response: {other}"),
            }
        }
        assert_eq!(created,1);
        assert_eq!(run(&app,&store,&["stock","cup"]).trim(),r#"{"stock":0}"#);
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn resident_bina_hash_layout_survives_reads_updates_and_invalidates_on_legacy_write() {
    use std::{io::Write,process::Stdio};
    let root=std::env::temp_dir().join(format!("bina-mall-resident-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let examples=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
    for name in ["reference-mall-stock-session.bina","reference-mall-reserve-session.bina","reference-mall-reserve.bina","reference-mall-orders.bina"] {
        std::fs::copy(examples.join(name),root.join(name)).unwrap();
    }
    let mut declaration=std::fs::read_to_string(examples.join("mall-session.bapp")).unwrap();
    declaration.push_str("op cache-ready ready.bina - - stock:r,orders:r - 0 cache\nop reserve-scan reference-mall-reserve.bina Product,RequestIdentity available,reserved,open stock:w,orders:r orders 1 result=0:sold-out,1:created,2:already-created,3:request-conflict\n");
    let app=root.join("mall.bapp");
    std::fs::write(&app,declaration).unwrap();
    std::fs::write(root.join("ready.bina"),"import cache.size()->Int; fn main()->Int {cache.size()}").unwrap();
    let store=root.join("store");
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&app).arg(&store)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"init\ncache-ready\nstock tea\ncache-ready\nstock tea\nreserve tea req-a\ncache-ready\nstock tea\nreserve-scan tea req-b\ncache-ready\nstock tea\ncache-ready\nreserve tea req-d\nreserve cup req-c\nstock cup\norders\nquit\n").unwrap();
    let out=child.wait_with_output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    let actual=String::from_utf8(out.stdout).unwrap();
    assert_eq!(actual.lines().collect::<Vec<_>>(),vec![
        r#"{"result":"initialized"}"#,r#"{"cache":-1}"#,r#"{"stock":2}"#,r#"{"cache":28}"#,
        r#"{"stock":2}"#,r#"{"result":"created"}"#,r#"{"cache":28}"#,r#"{"stock":1}"#,
        r#"{"result":"created"}"#,r#"{"cache":-1}"#,r#"{"stock":0}"#,r#"{"cache":28}"#,
        r#"{"result":"sold-out"}"#,r#"{"result":"created"}"#,r#"{"stock":0}"#,r#"{"orders":3}"#]);
    // Restart: the graph persists; the volatile index must not.
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&app).arg(&store)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"cache-ready\nstock cup\nstock tea\norders\nquit\n").unwrap();
    let out=child.wait_with_output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8(out.stdout).unwrap().lines().collect::<Vec<_>>(),
       vec![r#"{"cache":-1}"#,r#"{"stock":0}"#,r#"{"stock":0}"#,r#"{"orders":3}"#]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn live_source_change_discards_previous_cache_before_new_definition_executes() {
    use std::{io::{BufRead,BufReader,Write},process::Stdio};
    let root=std::env::temp_dir().join(format!("bina-mall-reload-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let examples=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
    for name in ["reference-mall-stock-session.bina","reference-mall-reserve-session.bina","reference-mall-orders.bina"] {
        std::fs::copy(examples.join(name),root.join(name)).unwrap();
    }
    let mut declaration=std::fs::read_to_string(examples.join("mall-session.bapp")).unwrap();
    declaration.push_str("op cache-ready ready.bina - - stock:r,orders:r - 0 cache\n");
    let app=root.join("mall.bapp");
    std::fs::write(&app,declaration).unwrap();
    let probe=root.join("ready.bina");
    std::fs::write(&probe,"import cache.size()->Int; fn main()->Int {cache.size()}").unwrap();
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&app).arg(root.join("store"))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut input=child.stdin.take().unwrap();
    let mut output=BufReader::new(child.stdout.take().unwrap());
    let mut invoke=|command:&str,expected:&str|{
        writeln!(input,"{command}").unwrap();input.flush().unwrap();
        let mut line=String::new();output.read_line(&mut line).unwrap();
        assert_eq!(line.trim(),expected);
    };
    invoke("init",r#"{"result":"initialized"}"#);
    invoke("stock tea",r#"{"stock":2}"#);
    invoke("cache-ready",r#"{"cache":28}"#);
    // This is a genuine new checked program, not a process restart.
    std::fs::write(&probe,"import cache.size()->Int; fn main()->Int {cache.size()+100}").unwrap();
    invoke("cache-ready",r#"{"cache":99}"#);
    invoke("stock tea",r#"{"stock":2}"#);
    invoke("cache-ready",r#"{"cache":128}"#);
    drop(invoke);
    writeln!(input,"quit").unwrap();drop(input);
    let out=child.wait_with_output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn partition_cache_domains_remain_separate_and_other_domains_invalidate_on_commit() {
    use std::{io::Write,process::Stdio};
    let root=std::env::temp_dir().join(format!("bina-mall-partitions-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let examples=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
    for name in ["reference-mall-stock-session.bina","reference-mall-reserve-session.bina","reference-mall-orders.bina"] {
        std::fs::copy(examples.join(name),root.join(name)).unwrap();
    }
    let original=std::fs::read_to_string(examples.join("mall-session.bapp")).unwrap();
    let mut declaration=original.lines().filter(|l|!l.starts_with("op "))
        .collect::<Vec<_>>().join("\n").replace("collection stock StockUnit tea-one tea-two cup-one",
            "collection tea-stock StockUnit tea-one tea-two\ncollection cup-stock StockUnit cup-one");
    declaration.push_str("\nop stock-tea reference-mall-stock-session.bina Product available tea-stock:r,orders:r - 0 stock\nop stock-cup reference-mall-stock-session.bina Product available cup-stock:r,orders:r - 0 stock\nop ready-tea ready.bina - - tea-stock:r,orders:r - 0 cache\nop ready-cup ready.bina - - cup-stock:r,orders:r - 0 cache\nop reserve-tea reference-mall-reserve-session.bina Product,RequestIdentity available,reserved,open tea-stock:w,orders:r orders 1 result=0:sold-out,1:created,2:already-created,3:request-conflict\n");
    let app=root.join("mall.bapp");
    std::fs::write(&app,declaration).unwrap();
    std::fs::write(root.join("ready.bina"),"import cache.size()->Int; fn main()->Int {cache.size()}").unwrap();
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&app).arg(root.join("store"))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"init\nstock-tea tea\nready-tea\nstock-cup cup\nready-cup\nready-tea\nreserve-tea tea req-a\nready-tea\nready-cup\nstock-tea tea\nstock-cup cup\nquit\n").unwrap();
    let out=child.wait_with_output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8(out.stdout).unwrap().lines().collect::<Vec<_>>(),vec![
        r#"{"result":"initialized"}"#,r#"{"stock":2}"#,r#"{"cache":20}"#,
        r#"{"stock":1}"#,r#"{"cache":12}"#,r#"{"cache":20}"#,
        r#"{"result":"created"}"#,r#"{"cache":20}"#,r#"{"cache":-1}"#,
        r#"{"stock":1}"#,r#"{"stock":1}"#]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn thousand_units_in_ten_bounded_scopes_are_real_persistent_inventory() {
    use std::{io::Write,process::Stdio};
    let root=std::env::temp_dir().join(format!("bina-mall-thousand-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let examples=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
    for name in ["reference-mall-stock-session.bina","reference-mall-reserve-session.bina"] {
        std::fs::copy(examples.join(name),root.join(name)).unwrap();
    }
    let mut decl=String::from("bapp 1\nclass Product\nclass RequestIdentity\nclass StockState\nclass OrderState\nclass S stock-product:Product stock-status:StockState\nclass Order order-product:Product unit:S request:RequestIdentity order-status:OrderState\nobjects RequestIdentity req-a req-b\nobjects StockState available reserved\nobjects OrderState open\nobjects Product p0 p1 p2 p3 p4 p5 p6 p7 p8 p9\n");
    for i in 0..1000 {
        decl.push_str(&format!("object S s{i} stock-product=p{} stock-status=available\n",i%10));
    }
    for p in 0..10 {
        decl.push_str(&format!("collection s{p}c S"));
        for i in (p..1000).step_by(10){decl.push_str(&format!(" s{i}"));}
        decl.push('\n');
    }
    decl.push_str("collection orders Order\n");
    for p in 0..2 {
        decl.push_str(&format!("op stock-p{p} reference-mall-stock-session.bina Product available s{p}c:r,orders:r - 0 stock\nop reserve-p{p} reference-mall-reserve-session.bina Product,RequestIdentity available,reserved,open s{p}c:w,orders:r orders 1 result=0:sold-out,1:created,2:already-created,3:request-conflict\n"));
    }
    assert!(decl.len()<64*1024);
    let app=root.join("mall.bapp");
    std::fs::write(&app,decl).unwrap();
    let store=root.join("store");
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&app).arg(&store)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"init\nstock-p0 p0\nstock-p0 p0\nreserve-p0 p0 req-a\nstock-p0 p0\nstock-p1 p1\nstock-p1 p1\nstock-p0 p0\nreserve-p0 p0 req-b\nstock-p0 p0\nquit\n").unwrap();
    let out=child.wait_with_output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8(out.stdout).unwrap().lines().collect::<Vec<_>>(),vec![
        r#"{"result":"initialized"}"#,r#"{"stock":100}"#,r#"{"stock":100}"#,
        r#"{"result":"created"}"#,r#"{"stock":99}"#,r#"{"stock":100}"#,r#"{"stock":100}"#,
        r#"{"stock":99}"#,r#"{"result":"created"}"#,r#"{"stock":98}"#]);
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&app).arg(&store)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"stock-p0 p0\nstock-p1 p1\nquit\n").unwrap();
    let out=child.wait_with_output().unwrap();
    assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8(out.stdout).unwrap().lines().collect::<Vec<_>>(),vec![r#"{"stock":98}"#,r#"{"stock":100}"#]);
    std::fs::remove_dir_all(root).unwrap();
}
