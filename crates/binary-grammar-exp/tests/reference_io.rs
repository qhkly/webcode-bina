use binary_core::NodeId;
use binary_grammar_exp::{
    compiler::{self, Val},
    reference_io::{run_references, SlotGrant},
};
use binary_storage::Store;

const IMPORTS: &str = "import refs.get(owner:Int,slot:Int)->Int; import refs.set(owner:Int,slot:Int,value:Int)->Bool;";
fn checked(src: &str) -> Result<compiler::Program, String> {
    compiler::check_source(&format!("{IMPORTS} {src}"))
}
fn fixture(store: &mut Store) -> [NodeId; 5] {
    let mut b = store.builder();
    let handles = std::array::from_fn(|_| b.create_node());
    let [owner, slot, old, _, _] = handles;
    b.connect(owner, slot).connect(slot, old);
    b.bind_symbol("order", owner).bind_symbol("amount", slot);
    store.commit(&b.build()).unwrap();
    handles
}

#[test]
fn references_cross_function_boundaries_and_survive_reopen() -> Result<(), String> {
    let mut store = Store::in_memory();
    let handles = fixture(&mut store);
    let grant = SlotGrant {
        owner: handles[0],
        slot: handles[1],
        writable: true,
        targets: &handles[2..4],
    };
    let grants = [
        grant,
        SlotGrant {
            owner: handles[4],
            ..grant
        },
    ];
    let [owner, slot, old, new, _] = handles;
    let p = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-update.bina"
    ))?;
    let package = compiler::compile_package(&p)?;
    let p = compiler::load_compiled_package(&package)?;
    let revision = store.commits();
    let (v, commit) = run_references(&p, &mut store, revision, &handles, &grants[..1], 2, 1)?;
    assert_eq!(v, Val::Int(4));
    assert_eq!(commit.unwrap().ops, 2);
    assert!(store.graph().exists(owner, slot));
    assert!(!store.graph().exists(slot, old));
    assert!(store.graph().exists(slot, new));
    assert!(store.graph().node_exists(old)); // immutable value not overwritten
    let checkpoint = store.export_checkpoint().unwrap();
    let mut restored = Store::from_checkpoint(&checkpoint).unwrap();
    let revision = restored.commits();
    let read = checked("fn main()->Int {refs.get(1,2)}")?;
    let (v, commit) = run_references(&read, &mut restored, revision, &handles, &grants[..1], 1, 0)?;
    assert_eq!(v, Val::Int(4));
    assert!(commit.is_none());
    assert_eq!(restored.symbols().resolve("order"), Some(owner));
    Ok(())
}

#[test]
fn mutation_requires_authority_and_rolls_back_on_failure() -> Result<(), String> {
    let mut store = Store::in_memory();
    let handles = fixture(&mut store);
    let grant = SlotGrant {
        owner: handles[0],
        slot: handles[1],
        writable: true,
        targets: &handles[2..4],
    };
    let grants = [
        grant,
        SlotGrant {
            owner: handles[4],
            ..grant
        },
    ];
    let revision = store.commits();
    let before = store.export_checkpoint().unwrap();
    for (body, calls, writes) in [
        ("let ok:Bool=refs.set(1,2,4); byte_at(bytes(0x),0)", 1, 1),
        ("let ok:Bool=refs.set(1,2,4); refs.get(1,2)", 1, 1),
        ("refs.set(1,2,4)", 1, 0),
        ("refs.set(1,2,2)", 1, 1),
        ("refs.set(1,2,999)", 1, 1),
        ("refs.set(1,2,5)", 1, 1),
        ("refs.get(5,2)", 1, 1),
    ] {
        let ty = if body.starts_with("refs.set") {
            "Bool"
        } else {
            "Int"
        };
        let p = checked(&format!("fn main()->{ty}{{{body}}}"))?;
        assert!(
            run_references(
                &p,
                &mut store,
                revision,
                &handles,
                &grants[..1],
                calls,
                writes
            )
            .is_err(),
            "{body}"
        );
        assert_eq!(store.export_checkpoint().unwrap(), before);
    }
    let p = checked("fn main()->Bool{refs.set(1,2,4)}")?;
    let readonly = [SlotGrant {
        writable: false,
        ..grants[0]
    }];
    assert!(run_references(&p, &mut store, revision, &handles, &readonly, 1, 1).is_err());
    assert!(run_references(&p, &mut store, revision - 1, &handles, &grants[..1], 1, 1).is_err());
    assert!(run_references(&p, &mut store, revision, &handles, &grants, 1, 1).is_err());
    assert_eq!(store.export_checkpoint().unwrap(), before);
    Ok(())
}
#[test]
fn lexical_rebinding_does_not_mutate_graph_and_net_noop_does_not_commit() -> Result<(), String> {
    let mut store = Store::in_memory();
    let handles = fixture(&mut store);
    let grant = SlotGrant {
        owner: handles[0],
        slot: handles[1],
        writable: true,
        targets: &handles[2..4],
    };
    let grants = [
        grant,
        SlotGrant {
            owner: handles[4],
            ..grant
        },
    ];
    let revision = store.commits();
    let before = store.export_checkpoint().unwrap();
    let p=checked("fn redirect(x:Int)->Int{let x:Int=5;x} fn main()->Int{let a:Int=1;let b:Int=redirect(a);if b==5{refs.get(a,2)}else{0}}")?;
    let (v, commit) = run_references(&p, &mut store, revision, &handles, &grants[..1], 1, 0)?;
    assert_eq!(v, Val::Int(3));
    assert!(commit.is_none());
    let p=checked("fn main()->Int{let first:Bool=refs.set(1,2,4);let second:Bool=refs.set(1,2,3);refs.get(1,2)}")?;
    let (v, commit) = run_references(&p, &mut store, revision, &handles, &grants[..1], 3, 2)?;
    assert_eq!(v, Val::Int(3));
    assert!(commit.is_none());
    assert_eq!(store.export_checkpoint().unwrap(), before);
    Ok(())
}

#[test]
fn durable_order_and_old_value_lifetime_after_restart() -> Result<(), String> {
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!("bina-reference-order-{}", std::process::id()));
    std::fs::create_dir(&path).map_err(|e| e.to_string())?;
    let temp = Temp(path);
    let mut store = Store::open(&temp.0).map_err(|e| e.to_string())?;
    let handles = fixture(&mut store);
    let [order, slot, old, new, _] = handles;
    let grants = [SlotGrant {
        owner: order,
        slot,
        writable: true,
        targets: &handles[2..4],
    }];
    let p = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-update.bina"
    ))?;
    let rev = store.commits();
    run_references(&p, &mut store, rev, &handles, &grants, 2, 1)?;
    let rev = store.commits();
    assert!(store
        .reclaim(rev, &[old, new], &[old], 100)
        .unwrap()
        .is_none());
    assert_eq!(
        store.preview_reclaim(rev, &[old, new], &[], 100).unwrap(),
        vec![old]
    );
    store.reclaim(rev, &[old, new], &[], 100).unwrap().unwrap();
    drop(store);
    let store = Store::open(&temp.0).map_err(|e| e.to_string())?;
    assert_eq!(store.symbols().resolve("order"), Some(order));
    assert!(store.graph().exists(order, slot));
    assert!(store.graph().exists(slot, new));
    assert!(!store.graph().node_exists(old));
    assert!(store.builder().peek_next_id() > new.0);
    Ok(())
}

#[test]
fn scoped_scratch_is_generic_bounded_and_invocation_local() -> Result<(), String> {
    let mut store = Store::in_memory();
    let handles = fixture(&mut store);
    let grants = [SlotGrant {
        owner: handles[0], slot: handles[1], writable: true, targets: &handles[2..4],
    }];
    let revision = store.commits();
    let before = store.export_checkpoint().unwrap();
    let imports = "import refs.input(i:Int)->Ref; import refs.ordinal(r:Ref)->Int; import scratch.alloc(n:Int)->Bool; import scratch.read(i:Int)->Int; import scratch.write(i:Int,v:Int)->Bool;";
    let p = compiler::check_source(&format!("{imports} fn main()->Bool {{ let a:Bool=scratch.alloc(2); let r:Ref=refs.input(3); let w:Bool=scratch.write(1,refs.ordinal(r)); a && w && scratch.read(0)==0 && refs.input(scratch.read(1))==r }}"))?;
    let compiled=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for program in [&p,&compiled] {
        let (value,commit)=run_references(program,&mut store,revision,&handles,&grants,32,0)?;
        assert_eq!(value,Val::Bool(true));
        assert!(commit.is_none());
    }
    for body in [
        "scratch.read(0)",
        "let a:Bool=scratch.alloc(2); scratch.read(2)",
        "let a:Bool=scratch.alloc(2); scratch.read(-1)",
        "let a:Bool=scratch.alloc(2); scratch.write(2,7)",
        "let a:Bool=scratch.alloc(2); scratch.alloc(1)",
        "scratch.alloc(65537)",
        "scratch.alloc(100)",
        "let a:Bool=scratch.alloc(1); let w:Bool=scratch.write(0,999); refs.ordinal(refs.input(scratch.read(0)))",
    ] {
        let ty=if body.starts_with("scratch.alloc") || body.ends_with("scratch.alloc(1)") || body.ends_with("scratch.write(2,7)") {"Bool"} else {"Int"};
        let p=compiler::check_source(&format!("{imports} fn main()->{ty} {{{body}}}"))?;
        assert!(run_references(&p,&mut store,revision,&handles,&grants,32,0).is_err(),"{body}");
        assert_eq!(store.export_checkpoint().unwrap(),before);
    }
    Ok(())
}

#[test]
fn projection_preserves_order_and_sees_staged_changes() -> Result<(), String> {
    let mut store=Store::in_memory();
    let handles=fixture(&mut store);
    let grants=[SlotGrant{owner:handles[0],slot:handles[1],writable:true,targets:&handles[2..4]}];
    let revision=store.commits();
    let before=store.export_checkpoint().unwrap();
    let imports="import refs.input(i:Int)->Ref; import refs.rows(f:Ref)->Int; import refs.snapshot(f:Ref,start:Int,capacity:Int)->Int; import refs.set(owner:Ref,field:Ref,value:Ref)->Bool; import scratch.alloc(n:Int)->Bool; import scratch.read(i:Int)->Int;";
    let p=compiler::check_source(&format!("{imports} fn main()->Bool {{let a:Bool=scratch.alloc(2); let field:Ref=refs.input(2); let w:Bool=refs.set(refs.input(1),field,refs.input(4)); let n:Int=refs.snapshot(field,0,1); n==1 && refs.rows(field)==1 && scratch.read(0)==1 && scratch.read(1)==4 && w && a }}"))?;
    let (value,commit)=run_references(&p,&mut store,revision,&handles,&grants,64,1)?;
    assert_eq!(value,Val::Bool(true));
    assert!(commit.is_some());
    let revision=store.commits();
    assert_ne!(before,store.export_checkpoint().unwrap());
    let before=store.export_checkpoint().unwrap();
    for body in [
        "let a:Bool=scratch.alloc(1); refs.snapshot(refs.input(2),0,1)",
        "let a:Bool=scratch.alloc(2); refs.snapshot(refs.input(2),0,0)",
        "let a:Bool=scratch.alloc(2); refs.snapshot(refs.input(2),1,1)",
        "let a:Bool=scratch.alloc(2); refs.snapshot(refs.input(2),-1,1)",
        "let a:Bool=scratch.alloc(2); let w:Bool=refs.set(refs.input(1),refs.input(2),refs.input(3)); refs.snapshot(refs.input(2),0,0)",
    ] {
        let p=compiler::check_source(&format!("{imports} fn main()->Int {{{body}}}"))?;
        assert!(run_references(&p,&mut store,revision,&handles,&grants,64,1).is_err(),"{body}");
        assert_eq!(before,store.export_checkpoint().unwrap());
    }
    Ok(())
}
