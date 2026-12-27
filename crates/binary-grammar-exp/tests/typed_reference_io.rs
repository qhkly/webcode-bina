use binary_core::NodeId;
use binary_grammar_exp::{
    compiler::{self, Val},
    grammar::{FactSpec, World},
    persist,
    typed_reference_io::{
        inspect_property, run_typed_creation, run_typed_references, run_typed_scoped_creation,
        CreateGrant, FieldGrant, PropertyView, Vocabulary,
    },
};
use binary_storage::Store;

const IMPORTS:&str="import refs.get(owner:Int,field:Int)->Int; import refs.set(owner:Int,field:Int,value:Int)->Bool;";
struct Fixture {
    store: Store,
    vocabulary: Vocabulary,
    handles: [NodeId; 5],
    class: NodeId,
    amount_type: NodeId,
}
fn fixture(extra: Option<&str>) -> Fixture {
    fixture_in(Store::in_memory(), extra)
}
fn fixture_in(mut store: Store, extra: Option<&str>) -> Fixture {
    let mut w = World::new();
    let vocabulary = Vocabulary {
        instance_of: w.intern("instance-of"),
        has_field: w.intern("has-field"),
        value_type: w.intern("value-type"),
    };
    let class = w.intern("Order");
    let amount_type = w.intern("Amount");
    let text_type = w.intern("Text");
    let handles = ["order-one", "amount", "100", "200", "invalid-text"].map(|n| w.intern(n));
    let [owner, field, old, new, wrong] = handles;
    w.name(field, "金额");
    w.name(owner, "订单一");
    if extra == Some("homonym") {
        w.name(wrong, "amount");
        w.name(wrong, "order-one");
    }
    for (s, p, o) in [
        (owner, vocabulary.instance_of, class),
        (class, vocabulary.has_field, field),
        (field, vocabulary.value_type, amount_type),
        (old, vocabulary.instance_of, amount_type),
        (new, vocabulary.instance_of, amount_type),
        (wrong, vocabulary.instance_of, text_type),
        (owner, field, old),
    ] {
        w.assert_fact_raw(FactSpec::new(s, p, o));
    }
    if extra == Some("second-field") {
        let field2 = w.intern("currency");
        w.assert_fact_raw(FactSpec::new(class, vocabulary.has_field, field2));
        w.assert_fact_raw(FactSpec::new(field2, vocabulary.value_type, text_type));
    }
    match extra {
        Some("duplicate-value") => {
            w.assert_fact_raw(FactSpec::new(owner, field, new));
        }
        Some("duplicate-type") => {
            w.assert_fact_raw(FactSpec::new(new, vocabulary.instance_of, text_type));
        }
        Some("duplicate-declaration") => {
            w.assert_fact_raw(FactSpec::new(class, vocabulary.has_field, field));
        }
        Some("qualified") => {
            w.assert_fact_raw(FactSpec::new(owner, field, new).given(class));
        }
        _ => {}
    }
    persist::install(&mut store, &w).unwrap();
    Fixture {
        store,
        vocabulary,
        handles,
        class,
        amount_type,
    }
}
fn run(
    f: &mut Fixture,
    body: &str,
    write: bool,
    edges: usize,
) -> Result<(Val, Option<binary_storage::CommitInfo>), String> {
    let p = compiler::check_source(&format!("{IMPORTS} fn main()->Int{{{body}}}"))?;
    let rev = f.store.commits();
    run_typed_references(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[FieldGrant {
            owner: f.handles[0],
            field: f.handles[1],
            writable: write,
        }],
        edges,
        8,
        4,
    )
}
#[test]
fn field_definition_is_shared_and_type_checked() {
    let mut f = fixture(None);
    let [owner, field, old, new, _] = f.handles;
    let rev = f.store.commits();
    assert_eq!(
        inspect_property(&f.store, rev, f.vocabulary, owner, field, 1000).unwrap(),
        PropertyView {
            owner,
            class: f.class,
            field,
            value_type: f.amount_type,
            value: old
        }
    );
    assert!(inspect_property(&f.store, rev - 1, f.vocabulary, owner, field, 1000).is_err());
    assert!(inspect_property(&f.store, rev, f.vocabulary, owner, field, 1).is_err());
    let p = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-update.bina"
    ))
    .unwrap();
    let bpk = compiler::compile_package(&p).unwrap();
    let p = compiler::load_compiled_package(&bpk).unwrap();
    let rev = f.store.commits();
    let (v, c) = run_typed_references(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[FieldGrant {
            owner,
            field,
            writable: true,
        }],
        1000,
        2,
        1,
    )
    .unwrap();
    assert_eq!(v, Val::Int(4));
    assert_eq!(c.unwrap().ops, 2);
    assert!(f.store.graph().node_exists(old));
    assert!(f.store.graph().node_exists(new));
    let saved = f.store.export_checkpoint().unwrap();
    f.store = Store::from_checkpoint(&saved).unwrap();
    assert_eq!(
        run(&mut f, "refs.get(1,2)", false, 1000).unwrap(),
        (Val::Int(4), None)
    );
    assert_eq!(
        inspect_property(
            &f.store,
            f.store.commits(),
            f.vocabulary,
            owner,
            field,
            1000
        )
        .unwrap()
        .value,
        new
    );
    let world = persist::load(&f.store).unwrap();
    let facts: Vec<_> = world
        .all_statements()
        .into_iter()
        .filter_map(|s| world.cached_fact(s).ok())
        .filter(|v| v.subject == owner && v.predicate == field)
        .collect();
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].object, new);
    assert!(world
        .all_statements()
        .into_iter()
        .filter_map(|s| world.cached_fact(s).ok())
        .any(|v| v.subject == f.class
            && v.predicate == f.vocabulary.has_field
            && v.object == field));
    assert!(world
        .all_statements()
        .into_iter()
        .filter_map(|s| world.cached_fact(s).ok())
        .any(|v| v.subject == field
            && v.predicate == f.vocabulary.value_type
            && v.object == f.amount_type));
}
#[test]
fn wrong_type_readonly_and_late_failure_preserve_graph() {
    let mut f = fixture(None);
    let before = f.store.export_checkpoint().unwrap();
    for (body, write, edges) in [
        ("let ok:Bool=refs.set(1,2,5); refs.get(1,2)", true, 1000),
        ("let ok:Bool=refs.set(1,2,4); refs.get(1,2)", false, 1000),
        (
            "let ok:Bool=refs.set(1,2,4); byte_at(bytes(0x),0)",
            true,
            1000,
        ),
        ("refs.get(1,2)", false, 1),
        ("refs.get(1,3)", false, 1000),
        (
            "let ok:Bool=refs.set(1,2,4); let bad:Bool=refs.set(1,2,5); refs.get(1,2)",
            true,
            1000,
        ),
    ] {
        assert!(run(&mut f, body, write, edges).is_err(), "{body}");
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
}
#[test]
fn ambiguous_and_qualified_contracts_rejected() {
    for extra in [
        "duplicate-value",
        "duplicate-type",
        "duplicate-declaration",
        "qualified",
    ] {
        let mut f = fixture(Some(extra));
        let before = f.store.export_checkpoint().unwrap();
        assert!(
            run(&mut f, "refs.get(1,2)", false, 1000).is_err(),
            "{extra}"
        );
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
}

fn durable_root(store: &mut Store) -> NodeId {
    let mut b = store.builder();
    let root = b.create_node();
    b.bind_symbol("orders-root", root);
    store.commit(&b.build()).unwrap();
    root
}
const CREATE: &str = "import refs.create(fields:Bytes)->Int;";
#[test]
fn constructor_return_alias_mutation_and_durable_identity() -> Result<(), String> {
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!("bina-typed-create-{}", std::process::id()));
    std::fs::create_dir(&path).map_err(|e| e.to_string())?;
    let temp = Temp(path);
    let mut f = fixture_in(Store::open(&temp.0).map_err(|e| e.to_string())?, None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let p = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-create.bina"
    ))?;
    let p = compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    let before = f.store.graph().next_id();
    let r = run_typed_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[],
        Some(CreateGrant {
            class: f.class,
            root,
        }),
        2000,
        3,
        1,
    )?;
    assert_eq!(r.value, Val::Int(6));
    assert_eq!(r.handles.len(), 6);
    let owner = r.handles[5];
    assert_eq!(owner, NodeId(before));
    assert_eq!(r.commit.unwrap().commit_id, rev + 1);
    assert!(f.store.graph().exists(root, owner));
    assert_eq!(
        inspect_property(&f.store, rev + 1, f.vocabulary, owner, f.handles[1], 1000)?.value,
        f.handles[3]
    );
    assert_eq!(
        inspect_property(
            &f.store,
            rev + 1,
            f.vocabulary,
            f.handles[0],
            f.handles[1],
            1000
        )?
        .value,
        f.handles[2]
    );
    let Fixture {
        store,
        vocabulary,
        handles,
        class,
        ..
    } = f;
    drop(store);
    let store = Store::open(&temp.0).map_err(|e| e.to_string())?;
    assert_eq!(store.symbols().resolve("orders-root"), Some(root));
    assert!(store.graph().exists(root, owner));
    let view = inspect_property(&store, store.commits(), vocabulary, owner, handles[1], 1000)?;
    assert_eq!(view.class, class);
    assert_eq!(view.value, handles[3]);
    assert!(store
        .preview_reclaim(store.commits(), &[owner], &[], 1000)
        .unwrap()
        .is_empty());
    let world = persist::load(&store).unwrap();
    binary_grammar_exp::grammar::validate(&world).unwrap();
    Ok(())
}

#[test]
fn constructor_rejects_malformed_or_ungranted_operations_without_allocating() -> Result<(), String>
{
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let grant = CreateGrant {
        class: f.class,
        root,
    };
    let before = f.store.export_checkpoint().unwrap();
    for (body, permission, calls, writes) in [
        ("refs.create(bytes(0x02000300))", None, 2, 1),
        ("refs.create(bytes(0x))", Some(grant), 2, 1),
        ("refs.create(bytes(0x02000500))", Some(grant), 2, 1),
        ("refs.create(bytes(0x01000300))", Some(grant), 2, 1),
        ("refs.create(bytes(0x0200ff00))", Some(grant), 2, 1),
        ("refs.create(bytes(0x0200030002000400))", Some(grant), 2, 1),
        (
            "let a:Int=refs.create(bytes(0x02000300)); refs.create(bytes(0x02000400))",
            Some(grant),
            2,
            1,
        ),
        (
            "let a:Int=refs.create(bytes(0x02000300)); byte_at(bytes(0x),0)",
            Some(grant),
            2,
            1,
        ),
        (
            "let a:Int=refs.create(bytes(0x02000300)); refs.get(a,2)",
            Some(grant),
            1,
            1,
        ),
        (
            "let a:Int=refs.create(bytes(0x02000300)); let ok:Bool=refs.set(a,2,4); a",
            Some(grant),
            2,
            0,
        ),
        (
            "let a:Int=refs.create(bytes(0x02000300)); let ok:Bool=refs.set(a,2,5); a",
            Some(grant),
            2,
            1,
        ),
    ] {
        let p = compiler::check_source(&format!("{IMPORTS} {CREATE} fn main()->Int{{{body}}}"))?;
        assert!(
            run_typed_creation(
                &p,
                &mut f.store,
                rev,
                f.vocabulary,
                &f.handles,
                &[],
                permission,
                2000,
                calls,
                writes
            )
            .is_err(),
            "{body}"
        );
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    Ok(())
}

#[test]
fn all_fields_are_required_and_order_independent() -> Result<(), String> {
    let mut f = fixture(Some("second-field"));
    let root = durable_root(&mut f.store);
    let mut handles = f.handles.to_vec();
    let currency = f.store.symbols().resolve("currency").unwrap();
    handles.push(currency);
    let grant = CreateGrant {
        class: f.class,
        root,
    };
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    for pairs in ["02000300", "0200030002000400", "0200030006000400"] {
        let p = compiler::check_source(&format!(
            "{CREATE} fn main()->Int{{refs.create(bytes(0x{pairs}))}}"
        ))?;
        assert!(run_typed_creation(
            &p,
            &mut f.store,
            rev,
            f.vocabulary,
            &handles,
            &[],
            Some(grant),
            2000,
            1,
            0
        )
        .is_err());
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    let p = compiler::check_source(&format!(
        "{CREATE} fn main()->Int{{refs.create(bytes(0x0600050002000300))}}"
    ))?;
    let r = run_typed_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &handles,
        &[],
        Some(grant),
        2000,
        1,
        0,
    )?;
    assert_eq!(r.value, Val::Int(7));
    let owner = r.handles[6];
    assert_eq!(
        inspect_property(&f.store, rev + 1, f.vocabulary, owner, currency, 1000)?.value,
        handles[4]
    );
    assert_eq!(
        inspect_property(&f.store, rev + 1, f.vocabulary, owner, handles[1], 1000)?.value,
        handles[2]
    );
    Ok(())
}

const RETAIN: &str = "import refs.retain(handle:Int)->Bool;";

#[test]
fn temporary_creation_and_mutation_release_without_publishing() -> Result<(), String> {
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    let p = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-create.bina"
    ))?;
    let p = compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for _ in 0..32 {
        let r = run_typed_scoped_creation(
            &p,
            &mut f.store,
            rev,
            f.vocabulary,
            &f.handles,
            &[],
            CreateGrant {
                class: f.class,
                root,
            },
            2000,
            3,
            1,
        )?;
        // Integer ABI has no typed reference escape. The local handle is no
        // longer resolvable once the invocation ends.
        assert_eq!(r.value, Val::Int(6));
        assert_eq!(r.handles, f.handles);
        assert!(r.commit.is_none());
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    Ok(())
}

#[test]
fn explicit_retention_promotes_same_object_with_final_value() -> Result<(), String> {
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let next = f.store.graph().next_id();
    let p = compiler::check_source(&format!(
        "{IMPORTS} {CREATE} {RETAIN} fn make()->Int{{refs.create(bytes(0x02000300))}} fn main()->Int{{let a:Int=make();let b:Bool=refs.set(a,2,4);let c:Bool=refs.retain(a);a}}"
    ))?;
    let p = compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    let r = run_typed_scoped_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[],
        CreateGrant {
            class: f.class,
            root,
        },
        2000,
        3,
        1,
    )?;
    let owner = r.handles[5];
    assert_eq!(owner, NodeId(next));
    assert_eq!(r.value, Val::Int(6));
    assert_eq!(r.commit.unwrap().commit_id, rev + 1);
    assert!(f.store.graph().exists(root, owner));
    let saved = f.store.export_checkpoint().unwrap();
    f.store = Store::from_checkpoint(&saved).unwrap();
    assert_eq!(
        inspect_property(&f.store, rev + 1, f.vocabulary, owner, f.handles[1], 1000)?.value,
        f.handles[3]
    );
    Ok(())
}

#[test]
fn discarded_temporary_does_not_discard_existing_object_updates() -> Result<(), String> {
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let next = f.store.graph().next_id();
    let p=compiler::check_source(&format!(
        "{IMPORTS} {CREATE} fn main()->Int{{let a:Int=refs.create(bytes(0x02000300));let b:Bool=refs.set(a,2,4);let c:Bool=refs.set(1,2,4);refs.get(a,2)}}"
    ))?;
    let r = run_typed_scoped_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[FieldGrant {
            owner: f.handles[0],
            field: f.handles[1],
            writable: true,
        }],
        CreateGrant {
            class: f.class,
            root,
        },
        2000,
        4,
        2,
    )?;
    assert_eq!(r.value, Val::Int(4));
    assert_eq!(r.handles, f.handles);
    assert_eq!(r.commit.unwrap().ops, 2);
    assert_eq!(f.store.graph().next_id(), next);
    assert_eq!(
        inspect_property(
            &f.store,
            rev + 1,
            f.vocabulary,
            f.handles[0],
            f.handles[1],
            1000
        )?
        .value,
        f.handles[3]
    );
    Ok(())
}

#[test]
fn invalid_retention_and_failure_after_promotion_roll_back() -> Result<(), String> {
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    for body in [
        "let a:Int=refs.create(bytes(0x02000300));let b:Bool=refs.retain(1);a",
        "let b:Bool=refs.retain(1);1",
        "let a:Int=refs.create(bytes(0x02000300));let b:Bool=refs.retain(a);let c:Bool=refs.retain(a);a",
        "let a:Int=refs.create(bytes(0x02000300));let b:Bool=refs.retain(a);byte_at(bytes(0x),0)",
    ] {
        let p=compiler::check_source(&format!("{IMPORTS} {CREATE} {RETAIN} fn main()->Int{{{body}}}"))?;
        assert!(run_typed_scoped_creation(
            &p,&mut f.store,rev,f.vocabulary,&f.handles,&[],
            CreateGrant{class:f.class,root},2000,3,1,
        ).is_err(),"{body}");
        assert_eq!(f.store.export_checkpoint().unwrap(),before);
    }
    Ok(())
}

const TYPED: &str = "import refs.input(index:Int)->Ref; import refs.create(fields:Bytes)->Ref; import refs.get(owner:Ref,field:Ref)->Ref; import refs.set(owner:Ref,field:Ref,value:Ref)->Bool; import refs.retain(owner:Ref)->Bool;";

#[test]
fn opaque_reference_survives_function_calls_and_package_roundtrip() -> Result<(), String> {
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let p = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-typed.bina"
    ))?;
    assert_eq!(p.ty(), compiler::Ty::Ref);
    let bpk = compiler::compile_package(&p)?;
    let p = compiler::load_compiled_package(&bpk)?;
    assert_eq!(compiler::compile_package(&p)?, bpk);
    assert!(p.run().is_err());
    let r = run_typed_scoped_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[],
        CreateGrant {
            class: f.class,
            root,
        },
        2000,
        6,
        1,
    )?;
    let owner = r.handles[5];
    assert_eq!(r.value, Val::Ref(owner));
    assert!(f.store.graph().exists(root, owner));
    assert_eq!(
        inspect_property(&f.store, rev + 1, f.vocabulary, owner, f.handles[1], 1000)?.value,
        f.handles[3]
    );
    Ok(())
}

#[test]
fn typed_references_reject_scalar_conversion_and_arithmetic() {
    for (ret, body) in [
        ("Ref", "1"),
        ("Int", "refs.input(1)"),
        ("Int", "refs.input(1)+1"),
        ("Bool", "refs.input(1)==1"),
        ("Bool", "refs.input(1)<refs.input(2)"),
        ("Ref", "refs.get(1,2)"),
        ("Bool", "refs.set(refs.input(1),refs.input(2),4)"),
        ("Ref", "let a:Ref=1;a"),
        ("Ref", "if true {refs.input(1)}else{1}"),
    ] {
        assert!(
            compiler::check_source(&format!("{TYPED} fn main()->{ret}{{{body}}}")).is_err(),
            "{body}"
        );
    }
}

#[test]
fn typed_temporary_escape_is_rejected_and_ordinary_release_is_safe() -> Result<(), String> {
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    for body in [
        "refs.create(bytes(0x02000300))",
        "refs.input(999)",
        "let a:Ref=refs.create(bytes(0x02000300));let ok:Bool=refs.set(a,refs.input(2),refs.input(5));a",
    ] {
        let p=compiler::check_source(&format!("{TYPED} fn main()->Ref{{{body}}}"))?;
        assert!(run_typed_scoped_creation(&p,&mut f.store,rev,f.vocabulary,&f.handles,&[],CreateGrant{class:f.class,root},2000,10,2).is_err(),"{body}");
        assert_eq!(f.store.export_checkpoint().unwrap(),before);
    }
    let p=compiler::check_source(&format!("{TYPED} fn main()->Bool{{let a:Ref=refs.create(bytes(0x02000300));let b:Ref=a;refs.get(b,refs.input(2))==refs.input(3)}}"))?;
    let r = run_typed_scoped_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[],
        CreateGrant {
            class: f.class,
            root,
        },
        2000,
        5,
        0,
    )?;
    assert_eq!(r.value, Val::Bool(true));
    assert!(r.commit.is_none());
    assert_eq!(f.store.export_checkpoint().unwrap(), before);
    Ok(())
}

const NAMED: &str = "import refs.named(name:Bytes)->Ref; import refs.get(owner:Ref,field:Bytes)->Ref; import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;";

#[test]
fn names_and_fields_resolve_to_same_identity_and_commit() -> Result<(), String> {
    let mut f = fixture(None);
    let rev = f.store.commits();
    let [owner, field, _, next, _] = f.handles;
    let p = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-named.bina"
    ))?;
    let p = compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    let r = run_typed_references(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[FieldGrant {
            owner,
            field,
            writable: true,
        }],
        2000,
        4,
        1,
    )?;
    assert_eq!(r.0, Val::Ref(next));
    assert_eq!(r.1.unwrap().ops, 2);
    let p = compiler::check_source(&format!(
        r#"{NAMED} fn main()->Bool{{refs.get(refs.named("订单一"),"金额")==refs.named("200")}}"#
    ))?;
    let r = run_typed_references(
        &p,
        &mut f.store,
        rev + 1,
        f.vocabulary,
        &f.handles,
        &[FieldGrant {
            owner,
            field,
            writable: false,
        }],
        2000,
        3,
        0,
    )?;
    assert_eq!(r, (Val::Bool(true), None));
    Ok(())
}

#[test]
fn names_do_not_bypass_scope_type_or_write_permissions() -> Result<(), String> {
    let mut f = fixture(None);
    let rev = f.store.commits();
    let [owner, field, _, _, _] = f.handles;
    let before = f.store.export_checkpoint().unwrap();
    for (body, writable, limited) in [
        (
            r#"refs.get(refs.named("order-one"),"missing")"#,
            true,
            false,
        ),
        (
            r#"let ok:Bool=refs.set(refs.named("order-one"),"amount",refs.named("200"));refs.named("200")"#,
            false,
            false,
        ),
        (
            r#"let ok:Bool=refs.set(refs.named("order-one"),"amount",refs.named("invalid-text"));refs.named("200")"#,
            true,
            false,
        ),
        (r#"refs.named("invalid-text")"#, true, true),
        ("refs.named(bytes(0xff))", true, false),
        ("refs.named(bytes(0x1f))", true, false),
    ] {
        let p = compiler::check_source(&format!("{NAMED} fn main()->Ref{{{body}}}"))?;
        let handles = if limited {
            &f.handles[..4]
        } else {
            &f.handles[..]
        };
        assert!(
            run_typed_references(
                &p,
                &mut f.store,
                rev,
                f.vocabulary,
                handles,
                &[FieldGrant {
                    owner,
                    field,
                    writable
                }],
                2000,
                5,
                1
            )
            .is_err(),
            "{body}"
        );
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    Ok(())
}

#[test]
fn homonyms_require_scope_disambiguation() -> Result<(), String> {
    let mut f = fixture(Some("homonym"));
    let rev = f.store.commits();
    let [owner, field, old, _, _] = f.handles;
    let p = compiler::check_source(&format!(
        r#"{NAMED} fn main()->Ref{{refs.named("order-one")}}"#
    ))?;
    assert!(run_typed_references(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[],
        2000,
        1,
        0
    )
    .is_err());
    let p = compiler::check_source(&format!(
        r#"{NAMED} import refs.input(index:Int)->Ref; fn main()->Ref{{refs.get(refs.input(1),"amount")}}"#
    ))?;
    let r = run_typed_references(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[FieldGrant {
            owner,
            field,
            writable: false,
        }],
        2000,
        2,
        0,
    )?;
    assert_eq!(r, (Val::Ref(old), None));
    Ok(())
}

#[test]
fn quoted_text_is_existing_bytes_not_another_type() -> Result<(), String> {
    let a = compiler::check_source(r#"fn main()->Bytes {"金额"}"#)?;
    let b = compiler::check_source("fn main()->Bytes {bytes(0xe98791e9a29d)}")?;
    assert_eq!(a.run()?, b.run()?);
    assert_eq!(
        compiler::compile_package(&a)?,
        compiler::compile_package(&b)?
    );
    for bad in [
        "fn main()->Bytes {\"unclosed}",
        r#"fn main()->Bytes {"a\n"}"#,
        r#"fn main()->Bytes {"12345678901234567890123456789"}"#,
    ] {
        assert!(compiler::check_source(bad).is_err(), "{bad}");
    }
    Ok(())
}

const NAMED_CREATE: &str = "import refs.named(name:Bytes)->Ref; import refs.create(field:Bytes,value:Ref)->Ref; import refs.retain(owner:Ref)->Bool;";

#[test]
fn semantic_constructor_matches_legacy_graph_and_package() -> Result<(), String> {
    let mut f = fixture(Some("homonym"));
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    let p = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-create-named.bina"
    ))?;
    let p = compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    let r = run_typed_scoped_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[],
        CreateGrant {
            class: f.class,
            root,
        },
        2000,
        4,
        0,
    )?;
    let owner = r.handles[5];
    assert_eq!(r.value, Val::Ref(owner));
    assert_eq!(
        inspect_property(&f.store, rev + 1, f.vocabulary, owner, f.handles[1], 1000)?.value,
        f.handles[3]
    );
    let after = f.store.export_checkpoint().unwrap();
    f.store = Store::from_checkpoint(&before).unwrap();
    let p=compiler::check_source(&format!("{TYPED} fn main()->Ref{{let a:Ref=refs.create(bytes(0x02000400));let ok:Bool=refs.retain(a);a}}"))?;
    let r = run_typed_scoped_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[],
        CreateGrant {
            class: f.class,
            root,
        },
        2000,
        2,
        0,
    )?;
    assert_eq!(r.value, Val::Ref(owner));
    assert_eq!(f.store.export_checkpoint().unwrap(), after);
    Ok(())
}

#[test]
fn semantic_constructor_checks_permissions_and_rollback() -> Result<(), String> {
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    for body in [
        r#"refs.create("missing",refs.named("200"))"#,
        r#"refs.create("amount",refs.named("invalid-text"))"#,
        r#"refs.create("amount",refs.named("200"))"#,
        r#"let a:Ref=refs.create("amount",refs.named("200"));let ok:Bool=refs.retain(a);refs.named("missing")"#,
    ] {
        let p = compiler::check_source(&format!("{NAMED_CREATE} fn main()->Ref{{{body}}}"))?;
        assert!(
            run_typed_scoped_creation(
                &p,
                &mut f.store,
                rev,
                f.vocabulary,
                &f.handles,
                &[],
                CreateGrant {
                    class: f.class,
                    root
                },
                2000,
                8,
                0
            )
            .is_err(),
            "{body}"
        );
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    let p = compiler::check_source(&format!(
        r#"{NAMED_CREATE} fn main()->Ref{{refs.create("amount",refs.named("200"))}}"#
    ))?;
    assert!(run_typed_references(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &[],
        2000,
        2,
        0
    )
    .is_err());
    assert_eq!(f.store.export_checkpoint().unwrap(), before);
    assert!(compiler::check_source(&format!(
        r#"{NAMED_CREATE} fn main()->Ref{{refs.create("amount",200)}}"#
    ))
    .is_err());
    Ok(())
}

#[test]
fn semantic_constructor_multiple_fields_are_order_independent() -> Result<(), String> {
    let mut f = fixture(Some("second-field"));
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let currency = f.store.symbols().resolve("currency").unwrap();
    let mut handles = f.handles.to_vec();
    handles.push(currency);
    let before = f.store.export_checkpoint().unwrap();
    let imports="import refs.named(name:Bytes)->Ref;import refs.create(first:Bytes,a:Ref,second:Bytes,b:Ref)->Ref;import refs.retain(owner:Ref)->Bool;";
    for fields in [
        r#""amount",refs.named("100"),"amount",refs.named("200")"#,
        r#""currency",refs.named("200"),"amount",refs.named("100")"#,
    ] {
        let p=compiler::check_source(&format!("{imports} fn main()->Ref{{let a:Ref=refs.create({fields});let ok:Bool=refs.retain(a);a}}"))?;
        assert!(run_typed_scoped_creation(
            &p,
            &mut f.store,
            rev,
            f.vocabulary,
            &handles,
            &[],
            CreateGrant {
                class: f.class,
                root
            },
            3000,
            4,
            0
        )
        .is_err());
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    let mut result = None;
    for fields in [
        r#""currency",refs.named("invalid-text"),"amount",refs.named("200")"#,
        r#""amount",refs.named("200"),"currency",refs.named("invalid-text")"#,
    ] {
        f.store = Store::from_checkpoint(&before).unwrap();
        let p=compiler::check_source(&format!("{imports} fn main()->Ref{{let a:Ref=refs.create({fields});let ok:Bool=refs.retain(a);a}}"))?;
        let r = run_typed_scoped_creation(
            &p,
            &mut f.store,
            rev,
            f.vocabulary,
            &handles,
            &[],
            CreateGrant {
                class: f.class,
                root,
            },
            3000,
            4,
            0,
        )?;
        let owner = r.handles[6];
        assert_eq!(r.value, Val::Ref(owner));
        assert_eq!(
            inspect_property(&f.store, rev + 1, f.vocabulary, owner, currency, 1000)?.value,
            handles[4]
        );
        let after = f.store.export_checkpoint().unwrap();
        if let Some(previous) = result.as_ref() {
            assert_eq!(previous, &after);
        }
        result = Some(after);
    }
    Ok(())
}

const CONTRACT_SOURCE: &str = include_str!("../../../examples/bootstrap/reference_contract.bina");

fn exercise_contract_policy(
    policy: &mut dyn binary_grammar_exp::typed_reference_io::TargetPolicy,
) -> Result<(), String> {
    use binary_grammar_exp::typed_reference_io::run_typed_creation_with_policy;
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    let imports="import refs.named(name:Bytes)->Ref; import refs.create(field:Bytes,value:Ref)->Ref; import refs.get(owner:Ref,field:Bytes)->Ref; import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool; import refs.retain(owner:Ref)->Bool;";
    let source = format!(
        r#"{imports} fn main()->Ref{{let old:Ref=refs.named("order-one");let v:Ref=refs.named("200");let changed:Bool=refs.set(old,"amount",v);let new:Ref=refs.create("amount",v);let saved:Bool=refs.retain(new);new}}"#
    );
    let p = compiler::check_source(&source)?;
    let grants = [FieldGrant {
        owner: f.handles[0],
        field: f.handles[1],
        writable: true,
    }];
    let create = CreateGrant {
        class: f.class,
        root,
    };
    f.store.begin_delta_capture().map_err(|e| e.to_string())?;
    let a = run_typed_scoped_creation(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &grants,
        create,
        2000,
        6,
        1,
    )?;
    let expected_delta = f.store.finish_delta_capture().map_err(|e| e.to_string())?;
    let after = f.store.export_checkpoint().unwrap();
    f.store = Store::from_checkpoint(&before).unwrap();
    f.store.begin_delta_capture().map_err(|e| e.to_string())?;
    let b = run_typed_creation_with_policy(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &grants,
        Some(create),
        true,
        2000,
        6,
        1,
        policy,
    )?;
    let actual_delta = f.store.finish_delta_capture().map_err(|e| e.to_string())?;
    assert_eq!(actual_delta, expected_delta);
    let replay =
        Store::from_checkpoint_and_deltas(&before, &[&actual_delta]).map_err(|e| e.to_string())?;
    assert_eq!(replay.export_checkpoint().unwrap(), after);
    assert_eq!(a.value, b.value);
    assert_eq!(a.handles, b.handles);
    assert_eq!(f.store.export_checkpoint().unwrap(), after);
    f.store = Store::from_checkpoint(&before).unwrap();
    let wrong = compiler::check_source(&format!(
        r#"{imports} fn main()->Ref{{let new:Ref=refs.create("amount",refs.named("invalid-text"));let saved:Bool=refs.retain(new);new}}"#
    ))?;
    assert!(run_typed_creation_with_policy(
        &wrong,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &grants,
        Some(create),
        true,
        2000,
        6,
        1,
        policy
    )
    .is_err());
    assert_eq!(f.store.export_checkpoint().unwrap(), before);
    Ok(())
}

#[test]
fn bina_contract_policy_matches_atomic_reference_execution() -> Result<(), String> {
    let mut policy = compiler::check_source(CONTRACT_SOURCE)?;
    exercise_contract_policy(&mut policy)
}

#[test]
fn contract_policy_is_bounded_and_cannot_widen_authority() -> Result<(), String> {
    use binary_grammar_exp::typed_reference_io::{run_typed_creation_with_policy, TargetPolicy};
    use compiler::Bytes;
    let mut policy = compiler::check_source(CONTRACT_SOURCE)?;
    let mut input = Vec::new();
    for i in 0..256 {
        input.extend_from_slice(&(if i % 2 == 0 { u64::MAX } else { 1 }).to_le_bytes());
    }
    assert_eq!(
        policy
            .matching_targets(Bytes::new(&u64::MAX.to_le_bytes())?, Bytes::new(&input)?)?
            .as_slice(),
        (0..256).map(|i| u8::from(i % 2 == 0)).collect::<Vec<_>>()
    );
    for bad in [vec![0; 7], vec![0; 2049], vec![0; 2056]] {
        assert!(policy
            .matching_targets(Bytes::new(&1u64.to_le_bytes())?, Bytes::new(&bad)?)?
            .as_slice()
            .is_empty());
    }
    let mut f = fixture(None);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    let p = compiler::check_source(&format!("{IMPORTS} fn main()->Int{{refs.get(1,2)}}"))?;
    let grants = [FieldGrant {
        owner: f.handles[0],
        field: f.handles[1],
        writable: false,
    }];
    for source in [
        "pub fn matching_targets(t:Bytes,rows:Bytes)->Bytes{bytes(0x01)} fn main()->Int{0}",
        "pub fn matching_targets(t:Bytes,rows:Bytes)->Bytes{bytes(0x01010101)} fn main()->Int{0}",
        "pub fn matching_targets(t:Bytes,rows:Bytes)->Bytes{bytes(0x00000000)} fn main()->Int{0}",
        "pub fn matching_targets(t:Bytes,rows:Bytes)->Bytes{bytes(0x00020200)} fn main()->Int{0}",
        "pub fn matching_targets(t:Bytes,rows:Bytes)->Int{0} fn main()->Int{0}",
    ] {
        let decode = CONTRACT_SOURCE
            .split_once("fn role_value(")
            .unwrap()
            .1
            .rsplit_once("fn main()")
            .unwrap()
            .0;
        let mut bad = compiler::check_source(&format!("{source} fn role_value({decode}"))?;
        assert!(run_typed_creation_with_policy(
            &p,
            &mut f.store,
            rev,
            f.vocabulary,
            &f.handles,
            &grants,
            None,
            false,
            2000,
            1,
            0,
            &mut bad
        )
        .is_err());
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    Ok(())
}

#[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
#[test]
fn native_bina_contract_policy_executes_inside_graph_transaction() -> Result<(), String> {
    use binary_grammar_exp::{
        bootstrap::{self, BootstrapMode},
        native_compiler::NativeReferenceContract,
    };
    use std::path::Path;
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let root = Temp(std::env::temp_dir().join(format!("bina-contract-{}", std::process::id())));
    std::fs::create_dir(&root.0).map_err(|e| e.to_string())?;
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let seed = root.0.join("compiler");
    let emitter = root.0.join("emitter");
    let package = root.0.join("contract.bpk");
    let image = root.0.join("contract.image");
    bootstrap::build_compiler(&sources, &seed, BootstrapMode::Seed)?;
    bootstrap::build_emitter(&sources, &seed, &emitter)?;
    bootstrap::compile_native_file(
        &seed,
        &emitter,
        &root.0,
        &sources.join("reference_contract.bina"),
        &package,
    )?;
    assert_eq!(
        std::fs::read(&package).unwrap(),
        compiler::compile_package(&compiler::check_source(CONTRACT_SOURCE)?)?
    );
    bootstrap::build_native_reference_contract_image(&emitter, &root.0, &package, &image)?;
    std::fs::remove_dir_all(seed).unwrap();
    std::fs::remove_dir_all(emitter).unwrap();
    std::fs::remove_file(package).unwrap();
    let mut policy = NativeReferenceContract::open(&image, &root.0)?;
    exercise_contract_policy(&mut policy)?;
    // One nominal type per invocation, shared between create and update.
    assert_eq!(policy.calls_for("matching_targets"), 2);
    assert_eq!(policy.calls_for("construction_plan"), 1);
    assert_eq!(policy.calls_for("replacement_plan"), 1);
    assert!(policy.calls_for("decode_facts") > 0);
    assert_eq!(policy.calls_for("encode_operations"), 1);
    assert_eq!(policy.calls_for("decode_operations"), 1);
    use binary_grammar_exp::typed_reference_io::TargetPolicy;
    let rows: Vec<u8> = (0..256)
        .flat_map(|i| (if i % 2 == 0 { u64::MAX } else { 1 }).to_le_bytes())
        .collect();
    let mask = policy.matching_targets(
        compiler::Bytes::new(&u64::MAX.to_le_bytes())?,
        compiler::Bytes::new(&rows)?,
    )?;
    assert_eq!(
        mask.as_slice(),
        (0..256).map(|i| u8::from(i % 2 == 0)).collect::<Vec<_>>()
    );
    let rows: Vec<u8> = (0..256u64)
        .flat_map(|i| {
            [
                i.to_le_bytes(),
                (if i % 2 == 0 { i } else { u64::MAX }).to_le_bytes(),
            ]
            .concat()
        })
        .collect();
    let expected: Vec<u8> = (1..=255u8).step_by(2).flat_map(|i| [2, i, 1, i]).collect();
    assert_eq!(
        policy
            .replacement_plan(compiler::Bytes::new(&rows)?)?
            .as_slice(),
        expected
    );

    let mut checked = compiler::check_source(CONTRACT_SOURCE)?;
    for count in [1, 2, 16, 32] {
        for durable in [true, false] {
            assert_eq!(
                policy.construction_plan(count, durable)?.as_slice(),
                checked.construction_plan(count, durable)?.as_slice()
            );
        }
    }

    for bad in [
        vec![0],
        vec![5],
        vec![1; 8],
        vec![3; 16],
        vec![0; 2177],
        vec![1; 1161],
    ] {
        assert_eq!(
            policy
                .decode_operations(compiler::Bytes::new(&bad)?)?
                .as_slice(),
            [255]
        );
        assert_eq!(
            checked
                .decode_operations(compiler::Bytes::new(&bad)?)?
                .as_slice(),
            [255]
        );
    }
    let rows: Vec<u8> = (0..128u64)
        .flat_map(|i| {
            let mut row = vec![3];
            row.extend_from_slice(&i.to_le_bytes());
            row.extend_from_slice(&u64::MAX.to_le_bytes());
            row
        })
        .collect();
    assert_eq!(
        policy
            .decode_operations(compiler::Bytes::new(&rows)?)?
            .as_slice(),
        rows
    );
    exercise_fact_decoder(&mut checked)?;
    exercise_fact_decoder(&mut policy)?;

    Ok(())
}

#[test]
fn replacement_plan_rejects_incomplete_or_extra_edits_atomically() -> Result<(), String> {
    use binary_grammar_exp::typed_reference_io::{run_typed_creation_with_policy, TargetPolicy};
    use compiler::Bytes;
    struct Plan {
        valid: compiler::Program,
        output: Vec<u8>,
    }
    impl TargetPolicy for Plan {
        fn matching_targets(&mut self, expected: Bytes, types: Bytes) -> Result<Bytes, String> {
            self.valid.matching_targets(expected, types)
        }
        fn decode_facts(&mut self, roles: Bytes, rows: Bytes) -> Result<Bytes, String> {
            self.valid.decode_facts(roles, rows)
        }
        fn construction_plan(&mut self, fields: usize, durable: bool) -> Result<Bytes, String> {
            self.valid.construction_plan(fields, durable)
        }
        fn replacement_plan(&mut self, _rows: Bytes) -> Result<Bytes, String> {
            Bytes::new(&self.output)
        }
    }
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    let imports="import refs.named(name:Bytes)->Ref; import refs.create(field:Bytes,value:Ref)->Ref; import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool; import refs.retain(owner:Ref)->Bool;";
    let p = compiler::check_source(&format!(
        r#"{imports} fn main()->Ref{{let a:Ref=refs.named("order-one");let v:Ref=refs.named("200");let ok:Bool=refs.set(a,"amount",v);let b:Ref=refs.create("amount",v);let saved:Bool=refs.retain(b);b}}"#
    ))?;
    let grants = [FieldGrant {
        owner: f.handles[0],
        field: f.handles[1],
        writable: true,
    }];
    for output in [
        vec![],
        vec![2, 0, 1],
        vec![1, 0, 2, 0],
        vec![2, 1, 1, 1],
        vec![2, 0, 1, 0, 2, 0, 1, 0],
        vec![2, 0, 1, 0, 2, 1, 1, 1],
    ] {
        let mut policy = Plan {
            valid: compiler::check_source(CONTRACT_SOURCE)?,
            output,
        };
        assert!(run_typed_creation_with_policy(
            &p,
            &mut f.store,
            rev,
            f.vocabulary,
            &f.handles,
            &grants,
            Some(CreateGrant {
                class: f.class,
                root
            }),
            true,
            2000,
            6,
            1,
            &mut policy
        )
        .is_err());
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    Ok(())
}

#[test]
fn bina_replacement_plan_eliminates_restored_values_and_discarded_temporary_changes(
) -> Result<(), String> {
    use binary_grammar_exp::typed_reference_io::{run_typed_creation_with_policy, TargetPolicy};
    use compiler::Bytes;
    let mut policy = compiler::check_source(CONTRACT_SOURCE)?;
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    let p = compiler::check_source(
        r#"import refs.create(fields:Bytes)->Int; import refs.set(owner:Int,field:Int,value:Int)->Bool; import refs.get(owner:Int,field:Int)->Int; fn main()->Int{let a:Int=refs.create(bytes(0x02000300));let x:Bool=refs.set(a,2,4);let y:Bool=refs.set(1,2,4);let z:Bool=refs.set(1,2,3);refs.get(a,2)}"#,
    )?;
    let grants = [FieldGrant {
        owner: f.handles[0],
        field: f.handles[1],
        writable: true,
    }];
    let r = run_typed_creation_with_policy(
        &p,
        &mut f.store,
        rev,
        f.vocabulary,
        &f.handles,
        &grants,
        Some(CreateGrant {
            class: f.class,
            root,
        }),
        true,
        2000,
        5,
        3,
        &mut policy,
    )?;
    assert_eq!(r.value, Val::Int(4));
    assert!(r.commit.is_none());
    assert_eq!(f.store.export_checkpoint().unwrap(), before);
    let rows: Vec<u8> = (0..256u64)
        .flat_map(|i| {
            [
                i.to_le_bytes(),
                (if i % 2 == 0 { i } else { u64::MAX }).to_le_bytes(),
            ]
            .concat()
        })
        .collect();
    let expected: Vec<u8> = (1..=255u8).step_by(2).flat_map(|i| [2, i, 1, i]).collect();
    assert_eq!(
        policy.replacement_plan(Bytes::new(&rows)?)?.as_slice(),
        expected
    );
    assert_eq!(
        policy.replacement_plan(Bytes::new(&[0; 17])?)?.as_slice(),
        [255]
    );
    Ok(())
}

fn exercise_fact_decoder(
    policy: &mut dyn binary_grammar_exp::typed_reference_io::TargetPolicy,
) -> Result<(), String> {
    use binary_grammar_exp::typed_reference_io::inspect_property_with_policy;
    use binary_pattern::kernel::{ROLE_OBJECT, ROLE_PREDICATE, ROLE_SUBJECT};
    use compiler::Bytes;
    let roles: Vec<u8> = [ROLE_SUBJECT, ROLE_PREDICATE, ROLE_OBJECT]
        .iter()
        .flat_map(|n| n.0.to_le_bytes())
        .collect();
    let row: Vec<u8> = [
        NodeId(u64::MAX),
        ROLE_OBJECT,
        ROLE_SUBJECT,
        NodeId(42),
        NodeId(43),
        ROLE_PREDICATE,
    ]
    .iter()
    .flat_map(|n| n.0.to_le_bytes())
    .collect();
    let rows = row.repeat(64);
    assert_eq!(
        policy
            .decode_facts(Bytes::new(&roles)?, Bytes::new(&rows)?)?
            .as_slice(),
        [3, 4, 0].repeat(64)
    );
    assert_eq!(
        policy
            .decode_facts(Bytes::new(&roles)?, Bytes::new(&[0; 49])?)?
            .as_slice(),
        [255]
    );
    let f = fixture(None);
    let rev = f.store.commits();
    assert_eq!(
        inspect_property_with_policy(
            &f.store,
            rev,
            f.vocabulary,
            f.handles[0],
            f.handles[1],
            2000,
            policy
        )?,
        inspect_property(
            &f.store,
            rev,
            f.vocabulary,
            f.handles[0],
            f.handles[1],
            2000
        )?
    );
    assert!(inspect_property_with_policy(
        &f.store,
        rev,
        f.vocabulary,
        f.handles[0],
        f.handles[1],
        1,
        policy
    )
    .is_err());
    for extra in [
        "duplicate-value",
        "duplicate-type",
        "duplicate-declaration",
        "qualified",
    ] {
        let f = fixture(Some(extra));
        let reference = inspect_property(
            &f.store,
            f.store.commits(),
            f.vocabulary,
            f.handles[0],
            f.handles[1],
            2000,
        );
        let decoded = inspect_property_with_policy(
            &f.store,
            f.store.commits(),
            f.vocabulary,
            f.handles[0],
            f.handles[1],
            2000,
            policy,
        );
        assert_eq!(decoded, reference, "{extra}");
        if extra != "duplicate-type" {
            assert!(decoded.is_err(), "{extra}");
        }
    }
    Ok(())
}

#[test]
fn bina_fact_decoder_matches_reference_reads_and_rejects_bad_layouts() -> Result<(), String> {
    let mut policy = compiler::check_source(CONTRACT_SOURCE)?;
    exercise_fact_decoder(&mut policy)
}

#[test]
fn invalid_fact_decoder_cannot_change_identity_or_publish_edits() -> Result<(), String> {
    use binary_grammar_exp::typed_reference_io::{run_typed_creation_with_policy, TargetPolicy};
    use compiler::Bytes;
    struct Bad {
        result: Vec<u8>,
    }
    impl TargetPolicy for Bad {
        fn matching_targets(&mut self, _: Bytes, _: Bytes) -> Result<Bytes, String> {
            Err("unexpected target selection".into())
        }
        fn decode_facts(&mut self, _: Bytes, rows: Bytes) -> Result<Bytes, String> {
            Bytes::new(&self.result.repeat(rows.as_slice().len() / 48))
        }
    }
    let mut f = fixture(None);
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    let grants = [FieldGrant {
        owner: f.handles[0],
        field: f.handles[1],
        writable: true,
    }];
    let p = compiler::check_source(&format!("{IMPORTS} fn main()->Bool{{refs.set(1,2,4)}}"))?;
    for result in [vec![], vec![0, 0, 0], vec![255, 1, 2], vec![1, 2, 6]] {
        let mut policy = Bad { result };
        let err = run_typed_creation_with_policy(
            &p,
            &mut f.store,
            rev,
            f.vocabulary,
            &f.handles,
            &grants,
            None,
            false,
            2000,
            1,
            1,
            &mut policy,
        )
        .unwrap_err();
        assert!(
            err.contains("fact decoder") || err.contains("property role"),
            "{err}"
        );
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    Ok(())
}

const FIND: &str = "import refs.named(name:Bytes)->Ref; import refs.find(field:Bytes,value:Ref)->Ref; import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;";

#[test]
fn property_query_create_update_and_restart() -> Result<(), String> {
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!(
        "bina-property-query-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&path).map_err(|e| e.to_string())?;
    let temp = Temp(path);
    let mut f = fixture_in(Store::open(&temp.0).map_err(|e| e.to_string())?, None);
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let create = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-create-named.bina"
    ))?;
    let created = run_typed_scoped_creation(
        &create, &mut f.store, rev, f.vocabulary, &f.handles, &[],
        CreateGrant { class: f.class, root }, 2000, 4, 0,
    )?;
    let [first, field, old, next, _] = f.handles;
    let second = created.handles[5];
    let handles = created.handles;
    let mut grants = [
        FieldGrant { owner: first, field, writable: true },
        FieldGrant { owner: second, field, writable: true },
    ];
    let rev = f.store.commits();
    let query = compiler::check_source(&format!(
        r#"{FIND} fn main()->Ref{{refs.find("金额",refs.named("200"))}}"#
    ))?;
    let query = compiler::load_compiled_package(&compiler::compile_package(&query)?)?;
    let (found, commit) = run_typed_references(
        &query, &mut f.store, rev, f.vocabulary, &handles, &grants, 2000, 20, 0,
    )?;
    assert_eq!(found, Val::Ref(second));
    assert!(commit.is_none());
    let before = f.store.export_checkpoint().unwrap();
    let update = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-find.bina"
    ))?;
    // The second lookup observes the staged edit; with two matches the
    // transaction fails and the original stored graph must remain unchanged.
    let err = run_typed_references(
        &update, &mut f.store, rev, f.vocabulary, &handles, &grants, 2000, 30, 1,
    ).unwrap_err();
    assert!(err.contains("ambiguous object query"), "{err}");
    assert_eq!(f.store.export_checkpoint().unwrap(), before);
    // With just the second object granted, the first object's matching value
    // cannot affect the query even though its reference is known to the host.
    let (found, commit) = run_typed_references(
        &update, &mut f.store, rev, f.vocabulary, &handles, &grants[1..], 2000, 30, 1,
    )?;
    assert_eq!(found, Val::Ref(second));
    assert_eq!(commit.unwrap().commit_id, rev + 1);
    drop(f.store);
    let mut store = Store::open(&temp.0).map_err(|e| e.to_string())?;
    assert!(store.graph().exists(root, second));
    assert_eq!(inspect_property(&store, rev + 1, f.vocabulary, second, field, 1000)?.value, old);
    assert_eq!(inspect_property(&store, rev + 1, f.vocabulary, first, field, 1000)?.value, old);
    let query = compiler::check_source(&format!(
        r#"{FIND} fn main()->Ref{{refs.find("amount",refs.named("100"))}}"#
    ))?;
    grants[1].writable = false;
    let (found, commit) = run_typed_references(
        &query, &mut store, rev + 1, f.vocabulary, &handles, &grants[1..], 2000, 20, 0,
    )?;
    assert_eq!(found, Val::Ref(second));
    assert!(commit.is_none());
    assert_ne!(old, next);
    Ok(())
}

#[test]
fn property_query_scope_budget_and_type_checks() -> Result<(), String> {
    let mut f = fixture(None);
    let [owner, field, old, _, _] = f.handles;
    let rev = f.store.commits();
    let grant = [FieldGrant { owner, field, writable: false }];
    let before = f.store.export_checkpoint().unwrap();
    let source = r#"import refs.named(name:Bytes)->Ref; import refs.find(field:Ref,value:Ref)->Ref;
        fn main()->Ref{refs.find(refs.named("amount"),refs.named("100"))}"#;
    let query = compiler::check_source(source)?;
    let (found, commit) = run_typed_references(
        &query, &mut f.store, rev, f.vocabulary, &f.handles, &grant, 2000, 4, 0,
    )?;
    assert_eq!(found, Val::Ref(owner));
    assert!(commit.is_none());
    for (source, expected, grant, budget) in [
        (format!(r#"{FIND} fn main()->Ref{{refs.find("amount",refs.named("200"))}}"#),
            "no matching object", grant.as_slice(), 20),
        (format!(r#"{FIND} fn main()->Ref{{refs.find("amount",refs.named("100"))}}"#),
            "unknown or ungranted semantic name", &[][..], 20),
        (format!(r#"{FIND} fn main()->Ref{{refs.find("amount",refs.named("100"))}}"#),
            "reference query budget", grant.as_slice(), 2),
        (format!(r#"{FIND} fn main()->Ref{{let order:Ref=refs.find("amount",refs.named("100"));
          let changed:Bool=refs.set(order,"amount",refs.named("200"));order}}"#),
            "read-only", grant.as_slice(), 20),
        (format!(r#"{FIND} fn main()->Ref{{refs.find("amount",refs.named("invalid-text"))}}"#),
            "no matching object", grant.as_slice(), 20),
    ] {
        let program = compiler::check_source(&source)?;
        let err = run_typed_references(
            &program, &mut f.store, rev, f.vocabulary, &f.handles, grant, 2000, budget, 1,
        ).unwrap_err();
        assert!(err.contains(expected), "{err}");
        assert_eq!(f.store.export_checkpoint().unwrap(), before);
    }
    assert_eq!(inspect_property(&f.store, rev, f.vocabulary, owner, field, 1000)?.value, old);
    Ok(())
}

#[test]
fn indexed_collection_counts_and_staged_changes_at_scale() -> Result<(), String> {
    use binary_grammar_exp::typed_reference_io::{run_typed_collection_references, CollectionGrant};
    let mut w = World::new();
    let vocabulary = Vocabulary {
        instance_of: w.intern("instance-of"),
        has_field: w.intern("has-field"),
        value_type: w.intern("value-type"),
    };
    let class = w.intern("Device");
    let kind = w.intern("Condition");
    let field = w.intern("condition");
    let good = w.intern("good");
    let bad = w.intern("bad");
    let root = w.intern("equipment");
    for (s,p,o) in [(class,vocabulary.has_field,field),(field,vocabulary.value_type,kind),
        (good,vocabulary.instance_of,kind),(bad,vocabulary.instance_of,kind)] {
        w.assert_fact_raw(FactSpec::new(s,p,o));
    }
    let mut owners = Vec::new();
    for n in 0..=1000 {
        let owner = w.intern(&format!("device-{n:04}"));
        w.assert_fact_raw(FactSpec::new(owner,vocabulary.instance_of,class));
        w.assert_fact_raw(FactSpec::new(owner,field,good));
        owners.push(owner);
    }
    let mut store = Store::in_memory();
    persist::install(&mut store,&w).unwrap();
    let mut builder = store.builder();
    for &owner in &owners[..1000] { builder.connect(root,owner); }
    store.commit(&builder.build()).unwrap();
    let revision=store.commits();
    let scope=CollectionGrant{root,class,writable:true};
    let handles=[field,good,bad,owners[0],owners[1000]];
    let imports="import refs.input(index:Int)->Ref; import refs.count(field:Ref,value:Ref)->Int; import refs.select(field:Ref,value:Ref,ordinal:Int)->Ref; import refs.find(field:Ref,value:Ref)->Ref; import refs.set(owner:Ref,field:Ref,value:Ref)->Bool;";
    let sum=(0..8).map(|_| "refs.count(f,g)").collect::<Vec<_>>().join("+");
    let program=compiler::check_source(&format!("{imports} fn main()->Int{{let f:Ref=refs.input(1);let g:Ref=refs.input(2);{sum}}}"))?;
    let before=store.export_checkpoint().unwrap();
    let started=std::time::Instant::now();
    let (result,commit)=run_typed_collection_references(&program,&mut store,revision,vocabulary,&handles,scope,262144,4096,0)?;
    eprintln!("1000 members, 8 counts: {:?}",started.elapsed());
    assert_eq!(result,Val::Int(8000));
    assert!(commit.is_none());
    assert_eq!(store.export_checkpoint().unwrap(),before);
    let program=compiler::check_source(&format!(r#"{imports} fn main()->Int{{
        let f:Ref=refs.input(1);let g:Ref=refs.input(2);let b:Ref=refs.input(3);
        let first:Ref=refs.select(f,g,0);let prior:Int=refs.count(f,g);
        let changed:Bool=refs.set(first,f,b);
        let remaining:Int=refs.count(f,g);let moved:Ref=refs.find(f,b);
        let next:Ref=refs.select(f,g,0);
        if first==refs.input(4) && moved==first && next!=first && prior==1000 && remaining==999 {{1}}else{{0}}
    }}"#))?;
    let (result,commit)=run_typed_collection_references(&program,&mut store,revision,vocabulary,&handles,scope,262144,4096,1)?;
    assert_eq!(result,Val::Int(1));
    assert_eq!(commit.unwrap().commit_id,revision+1);
    assert_eq!(inspect_property(&store,revision+1,vocabulary,owners[0],field,20000)?.value,bad);
    assert_eq!(inspect_property(&store,revision+1,vocabulary,owners[1000],field,20000)?.value,good);
    Ok(())
}

#[test]
fn indexed_query_observes_new_instance_and_rollback() -> Result<(), String> {
    let mut f = fixture(None);
    let root = durable_root(&mut f.store);
    let [owner, field, _, new, _] = f.handles;
    let grant = [FieldGrant{owner,field,writable:true}];
    let source = r#"import refs.named(name:Bytes)->Ref;
        import refs.count(field:Bytes,value:Ref)->Int;
        import refs.find(field:Bytes,value:Ref)->Ref;
        import refs.create(field:Bytes,value:Ref)->Ref;
        fn main()->Int{
            let value:Ref=refs.named("200");
            let before:Int=refs.count("amount",value);
            let made:Ref=refs.create("amount",value);
            let after:Int=refs.count("amount",value);
            let found:Ref=refs.find("amount",value);
            if before==0 && after==1 && found==made {1}else{0}
        }"#;
    let revision=f.store.commits();
    let program=compiler::check_source(source)?;
    let r=run_typed_creation(&program,&mut f.store,revision,f.vocabulary,&f.handles,&grant,
        Some(CreateGrant{root,class:f.class}),2000,50,1)?;
    assert_eq!(r.value,Val::Int(1));
    let created=r.handles[5];
    assert!(f.store.graph().exists(root,created));
    assert_eq!(inspect_property(&f.store,revision+1,f.vocabulary,created,field,2000)?.value,new);
    let before=f.store.export_checkpoint().unwrap();
    let error_source=source.replace("if before==0 && after==1 && found==made {1}else{0}",
        "byte_at(bytes(0x),0)");
    let fail=compiler::check_source(&error_source)?;
    assert!(run_typed_creation(&fail,&mut f.store,revision+1,f.vocabulary,&f.handles,&grant,
        Some(CreateGrant{root,class:f.class}),2000,50,1).is_err());
    assert_eq!(f.store.export_checkpoint().unwrap(),before);
    Ok(())
}

#[test]
fn collection_scope_derives_objects_and_fields_from_one_class() -> Result<(), String> {
    use binary_grammar_exp::typed_reference_io::{run_typed_collection_references, CollectionGrant};
    let mut f = fixture(None);
    let [first, field, old, _, wrong] = f.handles;
    let root = durable_root(&mut f.store);
    let rev = f.store.commits();
    let create = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-create-named.bina"
    ))?;
    let created = run_typed_scoped_creation(
        &create, &mut f.store, rev, f.vocabulary, &f.handles, &[],
        CreateGrant { class: f.class, root }, 2000, 4, 0,
    )?;
    let second = created.handles[5];
    let rev = f.store.commits();
    let mut grant = CollectionGrant { root, class: f.class, writable: false };
    let query = compiler::check_source(&format!(
        r#"{FIND} fn main()->Ref{{refs.find("amount",refs.named("200"))}}"#
    ))?;
    // No member, field or current value handles are manually supplied.
    let (found, commit) = run_typed_collection_references(
        &query, &mut f.store, rev, f.vocabulary, &[], grant, 4000, 20, 0,
    )?;
    assert_eq!(found, Val::Ref(second));
    assert!(commit.is_none());
    let hidden = compiler::check_source(&format!(
        r#"{FIND} fn main()->Ref{{refs.find("amount",refs.named("100"))}}"#
    ))?;
    let before = f.store.export_checkpoint().unwrap();
    let err = run_typed_collection_references(
        &hidden, &mut f.store, rev, f.vocabulary, &[old], grant, 4000, 20, 0,
    ).unwrap_err();
    assert!(err.contains("no matching object"), "{err}");
    let update = compiler::check_source(include_str!(
        "../../../examples/order-system/reference-find.bina"
    ))?;
    let err = run_typed_collection_references(
        &update, &mut f.store, rev, f.vocabulary, &[old], grant, 4000, 30, 1,
    ).unwrap_err();
    assert!(err.contains("read-only"), "{err}");
    let err = run_typed_collection_references(
        &query, &mut f.store, rev, f.vocabulary, &[], grant, 1, 20, 0,
    ).unwrap_err();
    assert!(err.contains("edge budget"), "{err}");
    assert_eq!(f.store.export_checkpoint().unwrap(), before);
    grant.writable = true;
    let (found, commit) = run_typed_collection_references(
        &update, &mut f.store, rev, f.vocabulary, &[old], grant, 4000, 30, 1,
    )?;
    assert_eq!(found, Val::Ref(second));
    assert_eq!(commit.unwrap().commit_id, rev + 1);
    assert_eq!(inspect_property(&f.store, rev + 1, f.vocabulary, second, field, 1000)?.value, old);
    assert_eq!(inspect_property(&f.store, rev + 1, f.vocabulary, first, field, 1000)?.value, old);
    // A heterogeneous root cannot silently widen the grant.
    let mut b = f.store.builder();
    b.connect(root, wrong);
    f.store.commit(&b.build()).unwrap();
    let rev = f.store.commits();
    let before = f.store.export_checkpoint().unwrap();
    let err = run_typed_collection_references(
        &hidden, &mut f.store, rev, f.vocabulary, &[], grant, 4000, 20, 0,
    ).unwrap_err();
    assert!(err.contains("wrong class"), "{err}");
    assert_eq!(f.store.export_checkpoint().unwrap(), before);
    Ok(())
}

#[test]
fn exact_typed_slot_can_link_new_durable_instance_but_not_temporary() -> Result<(),String>{
    let mut w=World::new();
    let vocabulary=Vocabulary{instance_of:w.intern("instance-of"),has_field:w.intern("has-field"),value_type:w.intern("value-type")};
    let anchor_cls=w.intern("Anchor");let version_cls=w.intern("Version");let payload_cls=w.intern("Payload");
    let anchor=w.intern("anchor");let previous=w.intern("previous");let payload=w.intern("payload-value");
    let current=w.intern("current");let payload_field=w.intern("payload");let root=w.intern("version-root");
    for (s,p,o) in [
        (anchor,vocabulary.instance_of,anchor_cls),(previous,vocabulary.instance_of,version_cls),
        (payload,vocabulary.instance_of,payload_cls),(anchor_cls,vocabulary.has_field,current),
        (current,vocabulary.value_type,version_cls),(version_cls,vocabulary.has_field,payload_field),
        (payload_field,vocabulary.value_type,payload_cls),(anchor,current,previous),(previous,payload_field,payload)
    ]{w.assert_fact_raw(FactSpec::new(s,p,o));}
    let mut store=Store::in_memory();persist::install(&mut store,&w).map_err(|e|e.to_string())?;
    let handles=[anchor,previous,payload,current,payload_field];
    let grant=[FieldGrant{owner:anchor,field:current,writable:true}];
    let create=Some(CreateGrant{class:version_cls,root});
    let p=compiler::check_source("import refs.input(i:Int)->Ref;import refs.create(f:Bytes,v:Ref)->Ref;import refs.set(o:Ref,f:Bytes,v:Ref)->Bool;fn main()->Bool{let v:Ref=refs.create(\"payload\",refs.input(3));refs.set(refs.input(1),\"current\",v)}")?;
    let before=store.export_checkpoint().map_err(|e|e.to_string())?;let rev=store.commits();
    assert!(run_typed_scoped_creation(&p,&mut store,rev,vocabulary,&handles,&grant,create.unwrap(),2000,20,1).is_err());
    assert_eq!(store.export_checkpoint().map_err(|e|e.to_string())?,before);
    let result=run_typed_creation(&p,&mut store,rev,vocabulary,&handles,&grant,create,2000,20,1)?;
    assert_eq!(result.value,Val::Bool(true));let new=*result.handles.last().unwrap();assert_ne!(previous,new);
    assert_eq!(inspect_property(&store,store.commits(),vocabulary,anchor,current,2000)?.value,new);
    assert!(store.graph().exists(root,new));
    Ok(())
}
