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
