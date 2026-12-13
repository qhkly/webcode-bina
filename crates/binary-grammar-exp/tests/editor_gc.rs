use binary_core::NodeId;
use binary_grammar_exp::{compiler, editor, grammar::Resolution, persist, semantics};
use binary_storage::Store;

fn program(text: &str) -> Store {
    let world = compiler::parse_graph(&compiler::source_to_graph(text).unwrap()).unwrap();
    let mut store = Store::in_memory();
    persist::install(&mut store, &world).unwrap();
    store
}

fn value_facts(store: &Store, number: &str) -> (NodeId, Vec<NodeId>) {
    let world = persist::load(store).unwrap();
    let Resolution::Unique(id) = world.resolve(number) else {
        panic!("missing literal");
    };
    let Resolution::Unique(role) = world.resolve("value") else {
        panic!("missing value");
    };
    let facts = world
        .all_statements()
        .into_iter()
        .filter(|s| {
            semantics::is_current(&world, *s)
                && world
                    .cached_fact(*s)
                    .is_ok_and(|f| f.object == id && f.predicate == role)
        })
        .collect();
    (id, facts)
}

fn run(store: &Store) -> String {
    compiler::check_world(&persist::load(store).unwrap())
        .unwrap()
        .run()
        .unwrap()
        .to_string()
}

#[test]
fn distinct_literal_replacements_do_not_accumulate_nodes_or_edges() {
    let mut store = program("fn main() -> Int { 100 }");
    let (mut previous, facts) = value_facts(&store, "100");
    let statement = facts[0];
    let count = store.graph().node_count();
    let edges = store.graph().link_count();
    let initial_len = store.export_checkpoint().unwrap().len();
    for value in 101..=150 {
        let next = editor::replace_integer(
            &store.export_checkpoint().unwrap(),
            statement,
            previous,
            value,
        )
        .unwrap();
        assert_eq!(next.graph().node_count(), count);
        assert_eq!(next.graph().link_count(), edges);
        assert!(!next.graph().node_exists(previous));
        assert!(next.symbols().labels_of(previous).is_empty());
        assert_eq!(run(&next), value.to_string());
        let (id, facts) = value_facts(&next, &value.to_string());
        assert_eq!(facts, vec![statement]);
        assert!(id.0 > previous.0);
        assert!(next.export_checkpoint().unwrap().len() <= initial_len + 8);
        previous = id;
        store = next;
    }
    // Reopening a saved checkpoint must not reset the ID allocator.
    let restored = Store::from_checkpoint(&store.export_checkpoint().unwrap()).unwrap();
    assert!(restored.graph().next_id() > previous.0);
    let next = editor::replace_integer(
        &restored.export_checkpoint().unwrap(),
        statement,
        previous,
        100,
    )
    .unwrap();
    assert!(value_facts(&next, "100").0 .0 > previous.0);
    assert_eq!(next.graph().node_count(), count);
    assert_eq!(run(&next), "100");
}

#[test]
fn shared_literal_survives_until_last_reference_is_replaced() {
    let store = program("fn main() -> Int { 42 + 42 }");
    let (shared, facts) = value_facts(&store, "42");
    assert_eq!(facts.len(), 2);
    let first =
        editor::replace_integer(&store.export_checkpoint().unwrap(), facts[0], shared, 43).unwrap();
    assert!(first.graph().node_exists(shared));
    assert_eq!(run(&first), "85");
    assert_eq!(value_facts(&first, "42"), (shared, vec![facts[1]]));
    let second =
        editor::replace_integer(&first.export_checkpoint().unwrap(), facts[1], shared, 43).unwrap();
    assert!(!second.graph().node_exists(shared));
    assert_eq!(run(&second), "86");
    assert_eq!(second.graph().node_count(), store.graph().node_count());
}
