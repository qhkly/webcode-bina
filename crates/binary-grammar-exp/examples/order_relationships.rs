//! Demonstrate a typed relationship across two explicit collection grants.
//! All data is sample data; settling a status is not payment.
use binary_core::NodeId;
use binary_grammar_exp::{
    compiler::{self, Val},
    grammar::{FactSpec, World},
    persist,
    typed_reference_io::{run_typed_collections_references, CollectionGrant, Vocabulary},
};
use binary_storage::Store;

type R<T> = Result<T, String>;
const SETTLE: &str = include_str!("../../../examples/order-system/reference-vip-settle.bina");

fn init(store: &mut Store) -> R<()> {
    if store.commits() != 0 {
        return Err("store already initialized".into());
    }
    let mut w = World::new();
    let [instance, has_field, value_type, order, customer, tier_type, status_type, customer_field, tier, status, vip, regular, pending, paid, alice, bob, hidden, first, second, third, outside, orders, customers, hidden_root] =
        [
            "instance-of",
            "has-field",
            "value-type",
            "Order",
            "Customer",
            "Tier",
            "OrderStatus",
            "customer",
            "tier",
            "status",
            "vip",
            "regular",
            "pending",
            "paid",
            "Alice",
            "Bob",
            "HiddenCustomer",
            "first",
            "second",
            "third",
            "outside",
            "orders",
            "customers",
            "hidden-customers",
        ]
        .map(|name| w.intern(name));
    for (s, p, o) in [
        (order, has_field, customer_field),
        (order, has_field, status),
        (customer_field, value_type, customer),
        (status, value_type, status_type),
        (customer, has_field, tier),
        (tier, value_type, tier_type),
        (vip, instance, tier_type),
        (regular, instance, tier_type),
        (pending, instance, status_type),
        (paid, instance, status_type),
        (alice, instance, customer),
        (alice, tier, vip),
        (bob, instance, customer),
        (bob, tier, regular),
        (hidden, instance, customer),
        (hidden, tier, vip),
        (first, instance, order),
        (first, customer_field, alice),
        (first, status, pending),
        (second, instance, order),
        (second, customer_field, alice),
        (second, status, pending),
        (third, instance, order),
        (third, customer_field, bob),
        (third, status, pending),
        (outside, instance, order),
        (outside, customer_field, hidden),
        (outside, status, pending),
    ] {
        w.assert_fact_raw(FactSpec::new(s, p, o));
    }
    persist::install(store, &w).map_err(|e| e.to_string())?;
    let mut b = store.builder();
    for (root, member) in [
        (orders, first),
        (orders, second),
        (orders, third),
        (orders, outside),
        (customers, alice),
        (customers, bob),
        (hidden_root, hidden),
    ] {
        b.connect(root, member);
    }
    store.commit(&b.build()).map_err(|e| e.to_string())?;
    Ok(())
}

fn scope(store: &Store) -> R<(Vocabulary, [CollectionGrant; 2], [NodeId; 2])> {
    let id = |name| {
        store
            .symbols()
            .resolve(name)
            .ok_or_else(|| format!("missing {name}"))
    };
    Ok((
        Vocabulary {
            instance_of: id("instance-of")?,
            has_field: id("has-field")?,
            value_type: id("value-type")?,
        },
        [
            CollectionGrant {
                root: id("orders")?,
                class: id("Order")?,
                writable: true,
            },
            CollectionGrant {
                root: id("customers")?,
                class: id("Customer")?,
                writable: false,
            },
        ],
        [id("vip")?, id("paid")?],
    ))
}

fn run_query(store: &mut Store, source: &str, writes: usize) -> R<Val> {
    let (vocabulary, scopes, extra) = scope(store)?;
    let revision = store.commits();
    let (value, _) = run_typed_collections_references(
        &compiler::check_source(source)?,
        store,
        revision,
        vocabulary,
        &extra,
        &scopes,
        16384,
        4096,
        writes,
    )?;
    Ok(value)
}

fn command(store: &mut Store, action: &str) -> R<Val> {
    match action {
        "init" => {
            init(store)?;
            Ok(Val::Bool(true))
        }
        "settle-vip" => run_query(store, SETTLE, 64),
        "pending" => run_query(
            store,
            r#"
            import refs.named(name:Bytes)->Ref;
            import refs.count(field:Bytes,value:Ref)->Int;
            fn main()->Int { refs.count("status",refs.named("pending")) }
        "#,
            0,
        ),
        _ => Err("expected init, settle-vip or pending".into()),
    }
}
fn run() -> R<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [dir, action] = args.as_slice() else {
        return Err(
            "usage: order_relationships <store-directory> <init|settle-vip|pending>".into(),
        );
    };
    let mut store = Store::open(std::path::Path::new(dir)).map_err(|e| e.to_string())?;
    match command(&mut store, action)? {
        Val::Int(n) => println!("{n}"),
        Val::Bool(true) => println!("initialized"),
        _ => return Err("unexpected result".into()),
    }
    Ok(())
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binary_grammar_exp::typed_reference_io::inspect_property;

    #[test]
    fn relationship_query_is_scoped_atomic_and_durable() -> R<()> {
        let dir = std::env::temp_dir().join(format!(
            "bina-relationship-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let mut store = Store::open(&dir).map_err(|e| e.to_string())?;
        assert_eq!(command(&mut store, "init")?, Val::Bool(true));
        assert_eq!(command(&mut store, "pending")?, Val::Int(4));
        let (vocabulary, scopes, extra) = scope(&store)?;
        let rev = store.commits();
        let before = store.export_checkpoint().unwrap();
        // Same transaction, two related orders, one write budget: rollback both.
        assert!(run_query(&mut store, SETTLE, 1)
            .unwrap_err()
            .contains("budget"));
        assert_eq!(store.export_checkpoint().unwrap(), before);
        // A visible relationship target is not authority over its fields.
        let hidden = r#"
            import refs.named(name:Bytes)->Ref;
            import refs.get(owner:Ref,field:Bytes)->Ref;
            fn main()->Ref { refs.get(refs.get(refs.named("outside"),"customer"),"tier") }
        "#;
        assert!(run_query(&mut store, hidden, 0).is_err());
        // Read-only customer metadata cannot be changed even though orders can.
        let update_customer = r#"
            import refs.named(name:Bytes)->Ref;
            import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
            fn main()->Bool { refs.set(refs.named("Bob"),"tier",refs.named("vip")) }
        "#;
        assert!(run_query(&mut store, update_customer, 1)
            .unwrap_err()
            .contains("read-only"));
        // Duplicate and overlapping scopes fail closed.
        let program = compiler::check_source(SETTLE)?;
        let err = run_typed_collections_references(
            &program,
            &mut store,
            rev,
            vocabulary,
            &extra,
            &[scopes[0], scopes[0]],
            16384,
            4096,
            64,
        )
        .unwrap_err();
        assert!(err.contains("duplicate"), "{err}");
        assert_eq!(store.export_checkpoint().unwrap(), before);
        // Without the customer collection a reference may be observable, but
        // its fields are not, so the join-like traversal cannot run.
        assert!(run_typed_collections_references(
            &program,
            &mut store,
            rev,
            vocabulary,
            &extra,
            &scopes[..1],
            16384,
            4096,
            64
        )
        .is_err());
        assert_eq!(store.export_checkpoint().unwrap(), before);
        assert_eq!(command(&mut store, "settle-vip")?, Val::Int(2));
        assert_eq!(store.commits(), rev + 1);
        drop(store);
        let mut store = Store::open(&dir).map_err(|e| e.to_string())?;
        assert_eq!(command(&mut store, "pending")?, Val::Int(2));
        let id = |name| store.symbols().resolve(name).unwrap();
        for (name, status, customer) in [
            ("first", "paid", "Alice"),
            ("second", "paid", "Alice"),
            ("third", "pending", "Bob"),
            ("outside", "pending", "HiddenCustomer"),
        ] {
            assert_eq!(
                inspect_property(&store, rev + 1, vocabulary, id(name), id("status"), 4096)?.value,
                id(status)
            );
            assert_eq!(
                inspect_property(&store, rev + 1, vocabulary, id(name), id("customer"), 4096)?
                    .value,
                id(customer)
            );
        }
        let hidden_root = id("hidden-customers");
        let alice = id("Alice");
        assert_eq!(command(&mut store, "settle-vip")?, Val::Int(2));
        assert_eq!(store.commits(), rev + 1);
        let mut builder = store.builder();
        builder.connect(hidden_root, alice);
        store.commit(&builder.build()).unwrap();
        let overlap = CollectionGrant {
            root: hidden_root,
            class: scopes[1].class,
            writable: true,
        };
        let overlap_rev = store.commits();
        let checkpoint = store.export_checkpoint().unwrap();
        let err = run_typed_collections_references(
            &program,
            &mut store,
            overlap_rev,
            vocabulary,
            &extra,
            &[scopes[1], overlap],
            16384,
            4096,
            64,
        )
        .unwrap_err();
        assert!(err.contains("overlapping collection membership"), "{err}");
        assert_eq!(store.export_checkpoint().unwrap(), checkpoint);
        let err = run_typed_collections_references(
            &program,
            &mut store,
            overlap_rev,
            vocabulary,
            &extra,
            &scopes,
            1,
            4096,
            64,
        )
        .unwrap_err();
        assert!(err.contains("edge budget"), "{err}");
        assert_eq!(store.export_checkpoint().unwrap(), checkpoint);
        Ok(())
    }
}
