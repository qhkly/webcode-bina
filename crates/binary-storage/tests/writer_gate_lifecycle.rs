use binary_storage::{Store, StoreError};
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        loop {
            let path = std::env::temp_dir().join(format!(
                "bina-writer-gate-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create private Store fixture: {e}"),
            }
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn writer_busy(result: binary_storage::StoreResult<Store>) -> bool {
    matches!(result, Err(StoreError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock)
}
fn committed_shape(store: &Store) -> (u64, usize, u64) {
    (
        store.commits(),
        store.graph().node_count(),
        store.graph().link_count(),
    )
}

#[test]
fn exclusive_writer_lifetime_and_recovery() {
    let dir = Temp::new();
    let mut first = Store::open(&dir.0).unwrap();
    let mut changes = first.builder();
    let a = changes.create_node();
    let b = changes.create_node();
    changes.connect(a, b);
    first.commit(&changes.build()).unwrap();
    let shape = committed_shape(&first);
    assert!(writer_busy(Store::open(&dir.0)));
    drop(first);
    let second = Store::open(&dir.0).unwrap();
    assert_eq!(committed_shape(&second), shape);
    assert!(writer_busy(Store::open(&dir.0)));
    drop(second);
    assert_eq!(committed_shape(&Store::open(&dir.0).unwrap()), shape);
}

#[cfg(unix)]
#[test]
fn logical_drop_releases_writer_gate_while_unrelated_child_is_pre_exec() {
    use std::{
        io::{Read, Write},
        os::unix::{io::AsRawFd, net::UnixStream, process::CommandExt},
        process::Command,
        time::Duration,
    };

    // These two POSIX syscalls are async-signal-safe between fork and exec.
    // Never allocate, lock a Rust mutex or call Store in the child.
    unsafe extern "C" {
        fn read(fd: i32, buf: *mut u8, count: usize) -> isize;
        fn write(fd: i32, buf: *const u8, count: usize) -> isize;
    }

    let dir = Temp::new();
    let mut first = Store::open(&dir.0).unwrap();
    let mut changes = first.builder();
    changes.create_node();
    first.commit(&changes.build()).unwrap();
    let shape = committed_shape(&first);
    assert!(writer_busy(Store::open(&dir.0)));

    let (mut parent, child) = UnixStream::pair().unwrap();
    // Deadlines are fail-safe cleanup only; order is determined by the socket
    // handshake, not by sleeps or scheduling assumptions.
    parent
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    child
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    let fd = child.as_raw_fd();
    let worker = std::thread::spawn(move || {
        let mut command = Command::new("/usr/bin/true");
        // SAFETY: the descriptor stays open in both processes until exec,
        // and only async-signal-safe POSIX read/write run in this closure.
        unsafe {
            command.pre_exec(move || {
                if write(fd, [1u8].as_ptr(), 1) != 1 {
                    return Err(io::Error::last_os_error());
                }
                let mut release = [0u8];
                if read(fd, release.as_mut_ptr(), 1) != 1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let status = command.status();
        drop(child);
        status
    });
    let mut ready = [0u8];
    let handshake = parent.read_exact(&mut ready);
    if handshake.is_err() {
        // Always let the child leave pre_exec before reporting failure.
        let _ = parent.write_all(&[1]);
        let _ = worker.join();
        panic!("child pre_exec handshake: {handshake:?}");
    }

    // Child has inherited the open file description but is not a Store owner.
    // The live Store must reject a competing owner even at this point.
    let rejected_live = writer_busy(Store::open(&dir.0));
    drop(first);
    // This is the required logical ownership handoff, while the child is
    // still paused before exec and its inherited descriptor is open.
    let next = Store::open(&dir.0);
    let rejected_next = next.as_ref().is_ok() && writer_busy(Store::open(&dir.0));

    // Complete the independent child lifecycle before any assertion can panic.
    let released = parent.write_all(&[1]);
    let status = worker.join().unwrap().unwrap();
    released.unwrap();
    assert!(status.success());
    assert!(rejected_live, "live Store must exclude another writer");
    let next = next.expect("logical Store drop must release its writer gate before child exec");
    assert!(rejected_next, "new live Store must exclude another writer");
    assert_eq!(committed_shape(&next), shape);
    assert!(
        writer_busy(Store::open(&dir.0)),
        "child exec/exit must not release the new owner's writer gate"
    );
    drop(next);
    assert_eq!(committed_shape(&Store::open(&dir.0).unwrap()), shape);
}
