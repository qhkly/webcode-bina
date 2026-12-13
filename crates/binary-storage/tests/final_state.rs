use binary_core::NodeId;
use binary_storage::{ChangeSet, Op, Store};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static ID: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "bina-final-state-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn change(store: &mut Store, ops: Vec<Op>) {
    let mut c = ChangeSet::new();
    for op in ops {
        c.push(op);
    }
    store.commit(&c).unwrap();
}
#[test]
fn round_trip_and_bounded_size_after_edits() {
    let dir = Temp::new();
    let path = dir.0.join("program.bina");
    let mut store = Store::in_memory();
    let (a, b) = (NodeId(1), NodeId(2));
    change(
        &mut store,
        vec![
            Op::CreateNode(a),
            Op::CreateNode(b),
            Op::Connect(a, b),
            Op::BindSymbol("root".into(), a),
        ],
    );
    store.save_final_state(&path).unwrap();
    let initial = fs::metadata(&path).unwrap().len();
    for _ in 0..1000 {
        change(&mut store, vec![Op::Disconnect(a, b)]);
        change(&mut store, vec![Op::Connect(a, b)]);
    }
    store.save_final_state(&path).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), initial);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    let restored = Store::open_final_state(&path).unwrap();
    assert_eq!(
        restored.export_checkpoint().unwrap(),
        store.export_checkpoint().unwrap()
    );
    assert!(restored.graph().exists(a, b));
}
#[test]
fn deletion_is_persisted_and_corruption_rejected() {
    let dir = Temp::new();
    let path = dir.0.join("program.bina");
    let mut store = Store::in_memory();
    let (a, b) = (NodeId(1), NodeId(2));
    change(
        &mut store,
        vec![
            Op::CreateNode(a),
            Op::CreateNode(b),
            Op::Connect(a, b),
            Op::BindSymbol("deleted".into(), b),
        ],
    );
    store.save_final_state(&path).unwrap();
    change(&mut store, vec![Op::RemoveNode(b)]);
    store.save_final_state(&path).unwrap();
    let restored = Store::open_final_state(&path).unwrap();
    assert!(!restored.graph().node_exists(b));
    assert!(!restored.graph().exists(a, b));
    assert_eq!(
        restored.export_checkpoint().unwrap(),
        store.export_checkpoint().unwrap()
    );
    let mut bytes = fs::read(&path).unwrap();
    bytes[12] ^= 1;
    fs::write(&path, bytes).unwrap();
    assert!(Store::open_final_state(&path).is_err());
}
#[test]
fn unsaved_edits_and_failed_save_do_not_replace_previous_state() {
    let dir = Temp::new();
    let path = dir.0.join("program.bina");
    let mut store = Store::in_memory();
    change(&mut store, vec![Op::CreateNode(NodeId(1))]);
    store.save_final_state(&path).unwrap();
    let before = fs::read(&path).unwrap();
    change(&mut store, vec![Op::CreateNode(NodeId(2))]);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(!Store::open_final_state(&path)
        .unwrap()
        .graph()
        .node_exists(NodeId(2)));
    let blocked = dir.0.join("blocked");
    fs::create_dir(&blocked).unwrap();
    assert!(store.save_final_state(&blocked).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}
