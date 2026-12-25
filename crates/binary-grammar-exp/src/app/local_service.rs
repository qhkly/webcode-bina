//! First independent data-process adapter: same App and authoritative Store,
//! explicitly granted read operations only, no network exposure or remote writes.
use super::*;
use std::{
    io::Write,
    os::{
        fd::AsRawFd,
        unix::{
            fs::{FileTypeExt, MetadataExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    time::{Duration, Instant},
};
const FRAME: usize = 4096;
const TIMEOUT: Duration = Duration::from_secs(2);
fn uid() -> u32 {
    nix::unistd::geteuid().as_raw()
}
#[cfg(target_os = "macos")]
fn peer(s: &UnixStream) -> nix::Result<u32> {
    nix::unistd::getpeereid(s.as_raw_fd()).map(|(u, _)| u.as_raw())
}
#[cfg(target_os = "linux")]
fn peer(s: &UnixStream) -> nix::Result<u32> {
    nix::sys::socket::getsockopt(s.as_raw_fd(), nix::sys::socket::sockopt::PeerCredentials)
        .map(|c| c.uid())
}
fn frame(mut stream: &UnixStream) -> R<String> {
    let start = Instant::now();
    let mut line = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        let left = TIMEOUT
            .checked_sub(start.elapsed())
            .ok_or("transport read timeout")?;
        if left.is_zero() {
            return Err("transport read timeout".into());
        }
        stream
            .set_read_timeout(Some(left))
            .map_err(|_| "transport timeout configuration")?;
        let n = stream
            .read(&mut buf)
            .map_err(|_| "transport read timeout or closed")?;
        if n == 0 {
            return Err("transport closed before complete frame".into());
        }
        let end = buf[..n].iter().position(|b| *b == b'\n');
        let used = end.map(|i| i + 1).unwrap_or(n);
        if line.len() + used > FRAME {
            return Err("invalid frame or request budget".into());
        }
        line.extend_from_slice(&buf[..used]);
        if end.is_some() {
            return String::from_utf8(line).map_err(|_| "invalid frame encoding".into());
        }
    }
}
fn tune(s: &UnixStream) -> R<()> {
    s.set_read_timeout(Some(TIMEOUT))
        .and_then(|_| s.set_write_timeout(Some(TIMEOUT)))
        .map_err(|_| "transport timeout configuration".into())
}
fn safe_directory(socket: &Path) -> R<()> {
    let parent = socket
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or("socket needs a private parent directory")?;
    let m = fs::symlink_metadata(parent).map_err(|_| "socket parent unavailable")?;
    if !m.is_dir() || m.uid() != uid() || m.mode() & 0o077 != 0 {
        return Err("socket parent must be private and owned by service uid".into());
    }
    Ok(())
}
fn bind(socket: &Path) -> R<UnixListener> {
    safe_directory(socket)?;
    if let Ok(m) = fs::symlink_metadata(socket) {
        if !m.file_type().is_socket() || m.uid() != uid() {
            return Err("refusing existing non-owned socket path".into());
        }
        match UnixStream::connect(socket) {
            Ok(_) => return Err("socket already accepting connections".into()),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                fs::remove_file(socket).map_err(|_| "stale socket removal failed")?
            }
            Err(_) => return Err("cannot establish stale socket".into()),
        }
    }
    let l = UnixListener::bind(socket).map_err(|e| format!("socket bind: {e}"))?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))
        .map_err(|_| "socket permissions failed")?;
    Ok(l)
}
struct SocketGuard<'a>(&'a Path);
impl Drop for SocketGuard<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0);
    }
}
fn readonly(op: &Operation) -> bool {
    op.create.is_none() && op.writes == 0 && op.scopes.iter().all(|(_, w)| !*w)
}
fn audit(identity: Option<u32>, operation: &str, outcome: &str) {
    eprintln!(
        "BINA_DATA_ACCESS unix_uid={} operation={} outcome={}",
        identity
            .map(|v| v.to_string())
            .unwrap_or_else(|| "unknown".into()),
        operation,
        outcome
    );
}
/// Local Unix uid is the principal. An explicit operator-selected allowlist
/// narrows existing per-operation typed collection grants, not expands them.
/// One bounded request per connection, sequentially serialized on the Store.
pub fn serve(declaration: &Path, dir: &Path, socket: &Path, operations: &[String]) -> R<()> {
    let app = App::parse(&read_bounded(declaration, MAX_DECLARATION)?)?;
    if operations.is_empty() || operations.len() > 64 {
        return Err("read operation allowlist required (1..64)".into());
    }
    let mut allowed = BTreeSet::new();
    for name in operations {
        if name == "status"
            || name == "init"
            || name == "quit"
            || !app.operations.get(name).is_some_and(readonly)
            || !allowed.insert(name.as_str())
        {
            return Err("allowlist must contain unique read-only operations".into());
        }
    }
    let root = declaration
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut store = Store::open(dir).map_err(|e| e.to_string())?;
    App::id(&store, &app.fingerprint).map_err(|_| "store is not bound to this app declaration")?;
    let listener = bind(socket)?;
    let _guard = SocketGuard(socket);
    eprintln!(
        "BINA_DATA_READY unix_uid={} read_operations={}",
        uid(),
        allowed.len()
    );
    for stream in listener.incoming() {
        let mut s = stream.map_err(|_| "socket accept failed")?;
        let identity = peer(&s).ok();
        if tune(&s).is_err() {
            continue;
        }
        let (op, result) = if identity != Some(uid()) {
            ("denied", Err("unauthorized peer".into()))
        } else {
            match frame(&s) {
                Err(e) => ("invalid", Err(e)),
                Ok(line) => {
                    let words: Vec<_> = line.split_whitespace().map(str::to_owned).collect();
                    match words.split_first() {
                        Some((op, args)) if op == "status" && args.is_empty() => (
                            "status",
                            Ok(format!(
                                "{{\"status\":\"ready\",\"revision\":{}}}",
                                store.commits()
                            )),
                        ),
                        Some((op, args)) if allowed.contains(op.as_str()) => {
                            let before = store.commits();
                            let result = app
                                .execute(&mut store, root, op, args)
                                .map_err(|_| "query rejected".into());
                            if before != store.commits() {
                                return Err("read-only invariant violated".into());
                            }
                            (*allowed.get(op.as_str()).unwrap(), result)
                        }
                        _ => ("denied", Err("operation not authorized".into())),
                    }
                }
            }
        };
        audit(identity, op, if result.is_ok() { "ok" } else { "rejected" });
        let reply = match result {
            Ok(v) => format!("OK {v}\n"),
            Err(e) => format!("ERR {e}\n"),
        };
        if reply.len() <= FRAME {
            let _ = s.write_all(reply.as_bytes());
        } else {
            let _ = s.write_all(b"ERR response budget\n");
        }
    }
    Ok(())
}
/// Bounded transport. No retries, raw pointers, remote write, or implicit local fallback.
pub fn query(socket: &Path, words: &[String]) -> R<String> {
    safe_directory(socket)?;
    if words.is_empty()
        || words
            .iter()
            .any(|w| w.is_empty() || w.contains(char::is_whitespace))
    {
        return Err("invalid request words".into());
    }
    let line = format!("{}\n", words.join(" "));
    if line.len() > FRAME {
        return Err("request budget".into());
    }
    let mut s = UnixStream::connect(socket).map_err(|_| "data service unavailable")?;
    tune(&s)?;
    if peer(&s).ok() != Some(uid()) {
        return Err("unauthorized service peer".into());
    }
    s.write_all(line.as_bytes())
        .map_err(|_| "transport request failed")?;
    let result = frame(&s)?;
    if let Some(v) = result.strip_prefix("OK ") {
        Ok(v.trim_end().to_owned())
    } else if let Some(e) = result.strip_prefix("ERR ") {
        Err(e.trim_end().to_owned())
    } else {
        Err("invalid service response".into())
    }
}
