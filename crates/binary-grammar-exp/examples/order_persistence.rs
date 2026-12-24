//! Small, disk-backed example of native Bina object persistence.
//! The host grants an order collection; the Bina programs own transitions.
//! This is a local simulation: "paid" never transfers real money.
use binary_core::NodeId;
use binary_grammar_exp::{
    compiler::{self, Val},
    grammar::{FactSpec, World},
    persist,
    typed_reference_io::{
        run_typed_collection_references, run_typed_scoped_creation, CollectionGrant, CreateGrant,
        Vocabulary,
    },
};
use binary_storage::Store;
use std::path::Path;

type R<T> = Result<T, String>;

const CREATE: &str = include_str!("../../../examples/order-system/reference-order-create.bina");
const COUNT: &str = include_str!("../../../examples/order-system/reference-order-count.bina");
const SETTLE: &str = include_str!("../../../examples/order-system/reference-order-settle.bina");

fn initialize(store: &mut Store) -> R<()> {
    if store.commits() != 0 {
        return Err("store is not empty; refusing to initialize again".into());
    }
    let mut w = World::new();
    let instance = w.intern("instance-of");
    let has_field = w.intern("has-field");
    let value_type = w.intern("value-type");
    let class = w.intern("Order");
    let field = w.intern("status");
    let status = w.intern("OrderStatus");
    let pending = w.intern("pending");
    let paid = w.intern("paid");
    w.intern("orders");
    for (s, p, o) in [
        (class, has_field, field),
        (field, value_type, status),
        (pending, instance, status),
        (paid, instance, status),
    ] {
        w.assert_fact_raw(FactSpec::new(s, p, o));
    }
    persist::install(store, &w).map_err(|e| e.to_string())
}

fn command(store: &mut Store, action: &str) -> R<Val> {
    if action == "init" {
        initialize(store)?;
        return Ok(Val::Bool(true));
    }
    let resolve = |label| -> R<NodeId> {
        store
            .symbols()
            .resolve(label)
            .ok_or_else(|| format!("missing {label}; initialize first"))
    };
    let vocabulary = Vocabulary {
        instance_of: resolve("instance-of")?,
        has_field: resolve("has-field")?,
        value_type: resolve("value-type")?,
    };
    let class = resolve("Order")?;
    let root = resolve("orders")?;
    let pending = resolve("pending")?;
    let paid = resolve("paid")?;
    let revision = store.commits();
    if action == "create" {
        let field = resolve("status")?;
        let result = run_typed_scoped_creation(
            &compiler::check_source(CREATE)?,
            store,
            revision,
            vocabulary,
            &[field, pending],
            &[],
            CreateGrant { class, root },
            4096,
            32,
            0,
        )?;
        return Ok(result.value);
    }
    let (source, writable, writes) = match action {
        "status" => (COUNT, false, 0),
        "settle" => (SETTLE, true, 64),
        _ => return Err("expected init, create, status or settle".into()),
    };
    let (value, _) = run_typed_collection_references(
        &compiler::check_source(source)?,
        store,
        revision,
        vocabulary,
        &[pending, paid],
        CollectionGrant {
            root,
            class,
            writable,
        },
        16384,
        4096,
        writes,
    )?;
    Ok(value)
}

fn run() -> R<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [dir, action] = args.as_slice() else {
        return Err(
            "usage: order_persistence <store-directory> <init|create|status|settle>".into(),
        );
    };
    let mut store = Store::open(Path::new(dir)).map_err(|e| e.to_string())?;
    let value = command(&mut store, action)?;
    // Never print a raw persistent reference as the public result.
    match value {
        Val::Ref(_) => println!("order created"),
        Val::Int(n) => println!("{n}"),
        Val::Bool(true) => println!("initialized"),
        _ => return Err("unexpected example result".into()),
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
    fn order_transaction_survives_reopen_and_rolls_back_on_budget() -> R<()> {
        let path = std::env::temp_dir().join(format!(
            "bina-order-orm-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).map_err(|e| e.to_string())?;
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let mut store = Store::open(&path).map_err(|e| e.to_string())?;
        assert_eq!(command(&mut store, "init")?, Val::Bool(true));
        assert_eq!(command(&mut store, "status")?, Val::Int(0));
        let Val::Ref(first) = command(&mut store, "create")? else {
            panic!("missing first reference")
        };
        let Val::Ref(second) = command(&mut store, "create")? else {
            panic!("missing second reference")
        };
        assert_ne!(first, second);
        drop(store);
        let mut store = Store::open(&path).map_err(|e| e.to_string())?;
        assert_eq!(command(&mut store, "status")?, Val::Int(2));
        let resolve = |label| store.symbols().resolve(label).unwrap();
        let vocabulary = Vocabulary {
            instance_of: resolve("instance-of"),
            has_field: resolve("has-field"),
            value_type: resolve("value-type"),
        };
        let root = resolve("orders");
        let class = resolve("Order");
        let field = resolve("status");
        let pending = resolve("pending");
        let paid = resolve("paid");
        let revision = store.commits();
        let checkpoint = store.export_checkpoint().unwrap();
        let scope = CollectionGrant {
            root,
            class,
            writable: true,
        };
        // Exhaust the write budget after one staged update: neither publishes.
        let err = run_typed_collection_references(
            &compiler::check_source(SETTLE)?,
            &mut store,
            revision,
            vocabulary,
            &[pending, paid],
            scope,
            16384,
            4096,
            1,
        )
        .unwrap_err();
        assert!(err.contains("budget"), "{err}");
        assert_eq!(store.export_checkpoint().unwrap(), checkpoint);
        // Failed positional queries cannot expose a reference outside the scope.
        for ordinal in ["-1", "2"] {
            let query = compiler::check_source(&format!(
                "import refs.named(name:Bytes)->Ref; import refs.select(field:Bytes,value:Ref,ordinal:Int)->Ref; fn main()->Ref{{refs.select(\"status\",refs.named(\"pending\"),{ordinal})}}"
            ))?;
            assert!(run_typed_collection_references(
                &query,
                &mut store,
                revision,
                vocabulary,
                &[pending, paid],
                scope,
                16384,
                64,
                0
            )
            .is_err());
        }
        assert_eq!(command(&mut store, "settle")?, Val::Int(2));
        assert_eq!(store.commits(), revision + 1);
        drop(store);
        let mut store = Store::open(&path).map_err(|e| e.to_string())?;
        assert_eq!(command(&mut store, "status")?, Val::Int(0));
        for owner in [first, second] {
            assert!(store.graph().exists(root, owner));
            assert_eq!(
                inspect_property(&store, revision + 1, vocabulary, owner, field, 4096)?.value,
                paid
            );
        }
        assert_eq!(command(&mut store, "settle")?, Val::Int(0));
        assert_eq!(store.commits(), revision + 1);
        assert!(command(&mut store, "init").is_err());
        Ok(())
    }
}
