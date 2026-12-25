//! Fictional mall: reserve one real stock-unit identity and create the order in
//! one graph transaction. No payments, SQL, separate ORM, or dynamic schema.
use binary_core::NodeId;
use binary_grammar_exp::{
    compiler::{self, Val},
    grammar::{FactSpec, World},
    persist,
    typed_reference_io::{
        run_typed_collection_creation, run_typed_collections_references, CollectionGrant,
        CreateGrant, Vocabulary,
    },
};
use binary_storage::Store;

type R<T> = Result<T, String>;
const RESERVE: &str = include_str!("../../../examples/order-system/reference-mall-reserve.bina");
const STOCK: &str = r#"
import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
import refs.select(field:Ref,value:Ref,ordinal:Int)->Ref;
fn count(field:Ref,product:Ref,available:Ref,i:Int,n:Int)->Int {
    if i==n { 0 } else {
        let rest:Int=count(field,product,available,i+1,n);
        let unit:Ref=refs.select(field,product,i);
        if refs.get(unit,"stock-status")==available { rest+1 } else { rest }
    }
}
fn main()->Int {
    let field:Ref=refs.named("stock-product");
    let product:Ref=refs.input(1);
    count(field,product,refs.named("available"),0,refs.count(field,product))
}
"#;
const ORDERS: &str = r#"
import refs.named(name:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
fn main()->Int { refs.count(refs.named("order-status"),refs.named("open")) }
"#;

fn initialize(store: &mut Store) -> R<()> {
    if store.commits() != 0 {
        return Err("store already initialized".into());
    }
    let mut w = World::new();
    let [instance, has_field, value_type, product, unit, order, request_type, stock_state, order_state, stock_product, stock_status, order_product, order_unit, request, order_status, available, reserved, open, tea, cup, t1, t2, c1, r1, r2, r3, r4, stock_root, orders_root] =
        [
            "instance-of",
            "has-field",
            "value-type",
            "Product",
            "StockUnit",
            "Order",
            "Request",
            "StockState",
            "OrderState",
            "stock-product",
            "stock-status",
            "order-product",
            "unit",
            "request",
            "order-status",
            "available",
            "reserved",
            "open",
            "tea",
            "cup",
            "tea-one",
            "tea-two",
            "cup-one",
            "req-a",
            "req-b",
            "req-c",
            "req-d",
            "stock",
            "orders",
        ]
        .map(|n| w.intern(n));
    for (s, p, o) in [
        (unit, has_field, stock_product),
        (stock_product, value_type, product),
        (unit, has_field, stock_status),
        (stock_status, value_type, stock_state),
        (order, has_field, order_product),
        (order_product, value_type, product),
        (order, has_field, order_unit),
        (order_unit, value_type, unit),
        (order, has_field, request),
        (request, value_type, request_type),
        (order, has_field, order_status),
        (order_status, value_type, order_state),
        (available, instance, stock_state),
        (reserved, instance, stock_state),
        (open, instance, order_state),
        (tea, instance, product),
        (cup, instance, product),
        (r1, instance, request_type),
        (r2, instance, request_type),
        (r3, instance, request_type),
        (r4, instance, request_type),
        (t1, instance, unit),
        (t1, stock_product, tea),
        (t1, stock_status, available),
        (t2, instance, unit),
        (t2, stock_product, tea),
        (t2, stock_status, available),
        (c1, instance, unit),
        (c1, stock_product, cup),
        (c1, stock_status, available),
    ] {
        w.assert_fact_raw(FactSpec::new(s, p, o));
    }
    persist::install(store, &w).map_err(|e| e.to_string())?;
    let mut b = store.builder();
    for member in [t1, t2, c1] {
        b.connect(stock_root, member);
    }
    // The empty order root is also durable; the constructor will attach orders.
    assert_ne!(stock_root, orders_root);
    store.commit(&b.build()).map_err(|e| e.to_string())?;
    Ok(())
}
fn id(store: &Store, name: &str) -> R<NodeId> {
    store
        .symbols()
        .resolve(name)
        .ok_or_else(|| format!("unknown {name}"))
}

fn scopes(store: &Store, writable: bool) -> R<(Vocabulary, [CollectionGrant; 2], CreateGrant)> {
    let vocab = Vocabulary {
        instance_of: id(store, "instance-of")?,
        has_field: id(store, "has-field")?,
        value_type: id(store, "value-type")?,
    };
    let create = CreateGrant {
        root: id(store, "orders")?,
        class: id(store, "Order")?,
    };
    Ok((
        vocab,
        [
            CollectionGrant {
                root: id(store, "stock")?,
                class: id(store, "StockUnit")?,
                writable,
            },
            CollectionGrant {
                root: create.root,
                class: create.class,
                writable: false,
            },
        ],
        create,
    ))
}
fn product(store: &Store, name: &str) -> R<NodeId> {
    if !matches!(name, "tea" | "cup") {
        return Err("unknown fixture product".into());
    }
    id(store, name)
}
fn request(store: &Store, name: &str) -> R<NodeId> {
    if !matches!(name, "req-a" | "req-b" | "req-c" | "req-d") {
        return Err("unknown fixture request".into());
    }
    id(store, name)
}
fn reserve(
    store: &mut Store,
    product_name: &str,
    request_name: &str,
    source: &str,
    writable: bool,
    writes: usize,
) -> R<Val> {
    let (vocab, scopes, create) = scopes(store, writable)?;
    // Only current input identities and additional allowed assignment values;
    // all member/field/current-value handles come from the collection scopes.
    let extra = [
        product(store, product_name)?,
        request(store, request_name)?,
        id(store, "available")?,
        id(store, "reserved")?,
        id(store, "open")?,
    ];
    let revision = store.commits();
    let result = run_typed_collection_creation(
        &compiler::check_source(source)?,
        store,
        revision,
        vocab,
        &extra,
        &scopes,
        create,
        16384,
        4096,
        writes,
    )?;
    Ok(result.value)
}
fn count(store: &mut Store, product_name: Option<&str>) -> R<Val> {
    let (vocab, scopes, _) = scopes(store, false)?;
    let (source, extra) = match product_name {
        Some(name) => (STOCK, vec![product(store, name)?, id(store, "available")?]),
        None => (ORDERS, vec![id(store, "open")?]),
    };
    let revision = store.commits();
    let (value, _) = run_typed_collections_references(
        &compiler::check_source(source)?,
        store,
        revision,
        vocab,
        &extra,
        &scopes,
        16384,
        4096,
        0,
    )?;
    Ok(value)
}
fn execute(store: &mut Store, args: &[String]) -> R<String> {
    let value=match args {
        [cmd] if cmd=="init"=>{initialize(store)?;return Ok(r#"{"result":"initialized"}"#.into())},
        [cmd,product,request] if cmd=="reserve"=>reserve(store,product,request,RESERVE,true,1)?,
        [cmd,product] if cmd=="stock"=>{
            let Val::Int(n)=count(store,Some(product))? else {return Err("invalid count".into())};
            return Ok(format!(r#"{{"stock":{n}}}"#));
        },
        [cmd] if cmd=="orders"=>{
            let Val::Int(n)=count(store,None)? else {return Err("invalid count".into())};
            return Ok(format!(r#"{{"orders":{n}}}"#));
        },
        _=>return Err("expected init | stock <tea|cup> | orders | reserve <tea|cup> <req-a|req-b|req-c|req-d>".into()),
    };
    let result = match value {
        Val::Int(0) => "sold-out",
        Val::Int(1) => "created",
        Val::Int(2) => "already-created",
        Val::Int(3) => "request-conflict",
        _ => return Err("unexpected reserve result".into()),
    };
    Ok(format!(r#"{{"result":"{result}"}}"#))
}
fn run() -> R<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let Some((dir, actions)) = args.split_first() else {
        return Err("usage: native_mall <store-directory> <action> [args]".into());
    };
    let mut store = Store::open(std::path::Path::new(dir)).map_err(|e| e.to_string())?;
    println!("{}", execute(&mut store, actions)?);
    Ok(())
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("native_mall: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binary_grammar_exp::typed_reference_io::inspect_property;
    #[test]
    fn reserve_is_atomic_idempotent_scoped_and_durable() -> R<()> {
        let path = std::env::temp_dir().join(format!(
            "bina-native-mall-{}-{}",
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
        initialize(&mut store)?;
        let before = store.export_checkpoint().unwrap();
        let revision = store.commits();
        assert_eq!(count(&mut store, Some("tea"))?, Val::Int(2));
        assert_eq!(count(&mut store, Some("cup"))?, Val::Int(1));
        assert_eq!(count(&mut store, None)?, Val::Int(0));
        // Force a failure after both a stock write and an order allocation.
        let late = RESERVE.replace(
            "                1\n",
            "                let missing:Ref=refs.select(field,product,n);\n                1\n",
        );
        assert_ne!(late, RESERVE);
        assert!(reserve(&mut store, "tea", "req-a", &late, true, 1)
            .unwrap_err()
            .contains("ordinal"));
        assert_eq!(store.export_checkpoint().unwrap(), before);
        // Constructor receives a value of the wrong nominal type after the stock is staged.
        let bad_create = RESERVE.replace("\"request\",request", "\"request\",product");
        assert!(reserve(&mut store, "tea", "req-a", &bad_create, true, 1)
            .unwrap_err()
            .contains("type"));
        assert_eq!(store.export_checkpoint().unwrap(), before);
        assert!(reserve(&mut store, "tea", "req-a", RESERVE, false, 1)
            .unwrap_err()
            .contains("read-only"));
        assert!(reserve(&mut store, "tea", "req-a", RESERVE, true, 0)
            .unwrap_err()
            .contains("write budget"));
        assert_eq!(store.export_checkpoint().unwrap(), before);
        // A constructor grant cannot point outside the supplied scope.
        let (vocab, grants, create) = scopes(&store, true)?;
        let extra = [
            product(&store, "tea")?,
            request(&store, "req-a")?,
            id(&store, "available")?,
            id(&store, "reserved")?,
            id(&store, "open")?,
        ];
        assert!(run_typed_collection_creation(
            &compiler::check_source(RESERVE)?,
            &mut store,
            revision,
            vocab,
            &extra,
            &grants[..1],
            create,
            16384,
            4096,
            1
        )
        .unwrap_err()
        .contains("outside"));
        assert_eq!(
            reserve(&mut store, "tea", "req-a", RESERVE, true, 1)?,
            Val::Int(1)
        );
        assert_eq!(store.commits(), revision + 1);
        assert_eq!(count(&mut store, Some("tea"))?, Val::Int(1));
        assert_eq!(count(&mut store, None)?, Val::Int(1));
        let first = store.graph().outgoing(create.root)[0];
        let first_unit = inspect_property(
            &store,
            revision + 1,
            vocab,
            first,
            id(&store, "unit")?,
            4096,
        )?
        .value;
        drop(store);
        let mut store = Store::open(&path).map_err(|e| e.to_string())?;
        let checkpoint = store.export_checkpoint().unwrap();
        // A creation grant does not make existing order members writable.
        let forbidden = RESERVE.replace(
            "        if refs.get(previous,\"order-product\")==product",
            "        let forbidden:Bool=refs.set(previous,\"order-status\",refs.named(\"open\"));\n        if refs.get(previous,\"order-product\")==product",
        );
        assert_ne!(forbidden, RESERVE);
        assert!(reserve(&mut store, "tea", "req-a", &forbidden, true, 1)
            .unwrap_err()
            .contains("read-only"));
        assert_eq!(store.export_checkpoint().unwrap(), checkpoint);
        assert_eq!(
            reserve(&mut store, "tea", "req-a", RESERVE, true, 1)?,
            Val::Int(2)
        );
        assert_eq!(
            reserve(&mut store, "cup", "req-a", RESERVE, true, 1)?,
            Val::Int(3)
        );
        assert_eq!(store.export_checkpoint().unwrap(), checkpoint);
        assert_eq!(
            reserve(&mut store, "tea", "req-b", RESERVE, true, 1)?,
            Val::Int(1)
        );
        assert_eq!(store.commits(), revision + 2);
        let sold = store.export_checkpoint().unwrap();
        assert_eq!(
            reserve(&mut store, "tea", "req-c", RESERVE, true, 1)?,
            Val::Int(0)
        );
        assert_eq!(store.export_checkpoint().unwrap(), sold);
        // Sold-out request was not consumed. It can reserve a different product.
        assert_eq!(
            reserve(&mut store, "cup", "req-c", RESERVE, true, 1)?,
            Val::Int(1)
        );
        assert_eq!(store.commits(), revision + 3);
        drop(store);
        let mut store = Store::open(&path).map_err(|e| e.to_string())?;
        assert_eq!(count(&mut store, Some("tea"))?, Val::Int(0));
        assert_eq!(count(&mut store, Some("cup"))?, Val::Int(0));
        assert_eq!(count(&mut store, None)?, Val::Int(3));
        let rev = store.commits();
        let mut units = std::collections::BTreeSet::new();
        for owner in store.graph().outgoing(create.root) {
            let unit =
                inspect_property(&store, rev, vocab, owner, id(&store, "unit")?, 4096)?.value;
            assert!(units.insert(unit));
            let product = inspect_property(
                &store,
                rev,
                vocab,
                owner,
                id(&store, "order-product")?,
                4096,
            )?
            .value;
            assert_eq!(
                inspect_property(&store, rev, vocab, unit, id(&store, "stock-product")?, 4096)?
                    .value,
                product
            );
            assert_eq!(
                inspect_property(&store, rev, vocab, unit, id(&store, "stock-status")?, 4096)?
                    .value,
                id(&store, "reserved")?
            );
            if owner == first {
                assert_eq!(unit, first_unit);
            }
        }
        assert_eq!(units.len(), 3);
        assert!(store.graph().exists(create.root, first));
        Ok(())
    }
}
