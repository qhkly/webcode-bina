use std::{
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

// SystemTime resolution is platform-dependent: parallel test threads can
// observe the same timestamp. Reserve an exclusive directory for each fixture.
static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) fn create(prefix: &str) -> PathBuf {
    create_at(prefix, SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos())
}

fn create_at(prefix: &str, stamp: u128) -> PathBuf {
    for _ in 0..64 {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "{prefix}-{}-{stamp}-{serial}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("cannot reserve test directory {path:?}: {error}"),
        }
    }
    panic!("cannot reserve test directory for {prefix}: existing paths");
}

#[test]
fn concurrent_fixtures_with_identical_timestamps_own_distinct_directories() {
    use std::{collections::HashSet, sync::{Arc, Barrier}, thread};

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let barrier = Arc::new(Barrier::new(8));
    let threads: Vec<_> = (0..8).map(|worker| {
        let barrier = barrier.clone();
        thread::spawn(move || {
            barrier.wait();
            (0..16).map(|index| {
                let path = create_at("bina-unique-fixture", stamp);
                let marker = format!("{worker}-{index}");
                fs::write(path.join("owner"), &marker).unwrap();
                (path, marker)
            }).collect::<Vec<_>>()
        })
    }).collect();
    let fixtures: Vec<_> = threads.into_iter().flat_map(|t| t.join().unwrap()).collect();
    assert_eq!(fixtures.iter().map(|(p, _)| p).collect::<HashSet<_>>().len(), 128);
    for (path, marker) in &fixtures {
        assert_eq!(fs::read_to_string(path.join("owner")).unwrap(), *marker);
    }
    for (path, _) in fixtures {
        fs::remove_dir_all(path).unwrap();
    }
}
