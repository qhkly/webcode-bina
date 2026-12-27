use std::{
    fs::{self, DirBuilder},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

// SystemTime resolution is platform-dependent: parallel test threads can
// observe the same timestamp. Reserve an exclusive directory for each fixture.
static NEXT: AtomicU64 = AtomicU64::new(0);

// Included in separate test crates; some fixtures propagate I/O errors.
#[allow(dead_code)]
pub(super) fn create(prefix: &str) -> PathBuf {
    try_create(prefix).unwrap_or_else(|error| panic!("cannot reserve test directory for {prefix}: {error}"))
}

pub(super) fn try_create(prefix: &str) -> io::Result<PathBuf> {
    try_create_in(prefix, &std::env::temp_dir(), &DirBuilder::new())
}

pub(super) fn try_create_in(prefix: &str, parent: &Path, builder: &DirBuilder) -> io::Result<PathBuf> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
    create_at(prefix, stamp, parent, builder)
}

fn create_at(prefix: &str, stamp: u128, parent: &Path, builder: &DirBuilder) -> io::Result<PathBuf> {
    for _ in 0..64 {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(
            "{prefix}-{}-{stamp}-{serial}",
            std::process::id()
        ));
        match builder.create(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(ErrorKind::AlreadyExists, "cannot reserve exclusive test directory"))
}

// The regression is called by the two original fixture suites; including
// this allocator elsewhere does not multiply a concurrency stress test.
#[allow(dead_code)]
pub(super) fn concurrent_fixtures_with_identical_timestamps_own_distinct_directories() {
    use std::{collections::HashSet, sync::{Arc, Barrier}, thread};

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let barrier = Arc::new(Barrier::new(8));
    let threads: Vec<_> = (0..8).map(|worker| {
        let barrier = barrier.clone();
        thread::spawn(move || {
            barrier.wait();
            (0..16).map(|index| {
                let path = create_at("bina-unique-fixture", stamp, &std::env::temp_dir(), &DirBuilder::new()).unwrap();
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
