use binary_core::NodeId;
use binary_grammar_exp::{
    compiler::{self, Val},
    grammar::{FactSpec, World},
    persist,
    typed_reference_io::{
        inspect_property, run_typed_references, FieldGrant, PropertyView, Vocabulary,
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
    let mut store = Store::in_memory();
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
