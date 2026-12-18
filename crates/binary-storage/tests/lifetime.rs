use binary_core::NodeId;
use binary_storage::Store;

#[test]
fn collect_unreachable_cycles_preserve_incoming_and_live_roots() {
    let mut store = Store::in_memory();
    let mut b = store.builder();
    let [outside, a, c, d, e, named, live, dependent, unrelated] =
        std::array::from_fn(|_| b.create_node());
    b.connect(outside, a).connect(a, c).connect(c, a);
    b.connect(d, e).connect(e, d);
    b.connect(live, dependent).connect(named, live);
    b.bind_symbol("keep", named);
    store.commit(&b.build()).unwrap();
    let rev = store.commits();
    let candidates = [a, c, d, e, named, live, dependent];
    let before = store.export_checkpoint().unwrap();
    assert!(store.preview_reclaim(rev, &candidates, &[], 1).is_err());
    assert_eq!(store.export_checkpoint().unwrap(), before);
    assert_eq!(
        store.preview_reclaim(rev, &candidates, &[d], 100).unwrap(),
        vec![]
    );
    assert_eq!(
        store.preview_reclaim(rev, &candidates, &[], 100).unwrap(),
        vec![d, e]
    );
    let committed = store.reclaim(rev, &candidates, &[], 100).unwrap().unwrap();
    assert_eq!(committed.ops, 2);
    for node in [outside, a, c, named, live, dependent, unrelated] {
        assert!(store.graph().node_exists(node));
    }
    assert!(!store.graph().node_exists(d));
    assert!(!store.graph().node_exists(e));
    assert_eq!(store.symbols().resolve("keep"), Some(named));
    let checkpoint = store.export_checkpoint().unwrap();
    let mut reopened = Store::from_checkpoint(&checkpoint).unwrap();
    let mut b = reopened.builder();
    let next = b.create_node();
    assert!(next.0 > unrelated.0);
    reopened.commit(&b.build()).unwrap();
    assert!(!reopened.graph().node_exists(d));
    assert!(reopened.graph().exists(a, c));
}
#[test]
fn stale_preview_and_invalid_domain_cannot_delete_newly_referenced_nodes() {
    let mut store = Store::in_memory();
    let mut b = store.builder();
    let root = b.create_node();
    let child = b.create_node();
    store.commit(&b.build()).unwrap();
    let rev = store.commits();
    assert_eq!(
        store.preview_reclaim(rev, &[child], &[], 100).unwrap(),
        vec![child]
    );
    let mut b = store.builder();
    b.connect(root, child);
    store.commit(&b.build()).unwrap();
    let before = store.export_checkpoint().unwrap();
    assert!(store.reclaim(rev, &[child], &[], 100).is_err());
    let rev = store.commits();
    assert!(store.reclaim(rev, &[child, child], &[], 100).is_err());
    assert!(store.reclaim(rev, &[NodeId(999)], &[], 100).is_err());
    assert!(store.reclaim(rev, &[child], &[NodeId(999)], 100).is_err());
    assert!(store.reclaim(rev, &[child], &[], 100).unwrap().is_none());
    assert_eq!(store.export_checkpoint().unwrap(), before);
}
