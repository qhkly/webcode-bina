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

#[test]
fn guarded_save_rejects_stale_edits_and_duplicate_creation() {
    let dir = Temp::new();
    let path = dir.0.join("program.bina");
    let mut initial = Store::in_memory();
    change(&mut initial, vec![Op::CreateNode(NodeId(1))]);
    initial.save_final_state_if_unchanged(&path, None).unwrap();
    assert!(initial.save_final_state_if_unchanged(&path, None).is_err());
    let token = fs::read(&path).unwrap();
    let mut left = Store::from_checkpoint(&token).unwrap();
    let mut right = Store::from_checkpoint(&token).unwrap();
    change(&mut left, vec![Op::CreateNode(NodeId(2))]);
    change(&mut right, vec![Op::CreateNode(NodeId(3))]);
    left.save_final_state_if_unchanged(&path, Some(&token))
        .unwrap();
    assert!(right
        .save_final_state_if_unchanged(&path, Some(&token))
        .is_err());
    let result = Store::open_final_state(&path).unwrap();
    assert!(result.graph().node_exists(NodeId(2)));
    assert!(!result.graph().node_exists(NodeId(3)));
}

#[test]
fn guarded_save_respects_writer_lock() {
    let dir = Temp::new();
    let path = dir.0.join("program.bina");
    let store = Store::in_memory();
    let lock = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(dir.0.join("program.bina.writer.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert!(store.save_final_state_if_unchanged(&path, None).is_err());
    assert!(!path.exists());
    drop(lock);
    store.save_final_state_if_unchanged(&path, None).unwrap();
}

#[test]
fn encoded_commit_checks_exact_operations_before_wal_write() {
    use binary_core::NodeId;
    use binary_storage::{ChangeSet, Op, Store};
    let dir = std::env::temp_dir().join(format!("bina-encoded-wal-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let cleanup = Cleanup(dir);
    let mut store = Store::open(&cleanup.0).unwrap();
    let mut builder = store.builder();
    let a = builder.create_node();
    let b = builder.create_node();
    builder.connect(a, b);
    let changes = builder.build();
    let expected = changes.encode();
    let wal = cleanup.0.join("wal/current.log");
    let before = std::fs::read(&wal).unwrap();
    let state = store.export_checkpoint().unwrap();
    let mut trailing = expected.clone();
    trailing.push(0);
    let mut wrong = ChangeSet::new();
    wrong.push(Op::CreateNode(NodeId(a.0)));
    for payload in [
        trailing,
        wrong.encode(),
        vec![255; 4],
        expected[..expected.len() - 1].to_vec(),
    ] {
        assert!(store.commit_encoded(&changes, &payload).is_err());
        assert_eq!(std::fs::read(&wal).unwrap(), before);
        assert_eq!(store.export_checkpoint().unwrap(), state);
    }
    store.commit_encoded(&changes, &expected).unwrap();
    let written = std::fs::read(&wal).unwrap();
    assert_eq!(&written[before.len() + 8..], expected.as_slice());
    let after = store.export_checkpoint().unwrap();
    drop(store);
    let reopened = Store::open(&cleanup.0).unwrap();
    assert_eq!(reopened.export_checkpoint().unwrap(), after);
}
