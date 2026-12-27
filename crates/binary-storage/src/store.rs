//! Durable home of `(N, B)`.
//!
//! ```text
//! ChangeSet -> validate -> WAL (fsync) -> apply in memory -> commit id
//! ```
//!
//! Memory is a long-term asset: durability beats throughput here. Every WAL
//! record and every state file carries a CRC-32, state files are replaced
//! atomically via rename, and a torn tail in the WAL is truncated rather
//! than trusted.
//!
//! On-disk layout (spec §36):
//!
//! ```text
//! memory/
//!   kernel.bin      kernel version + highest reserved id
//!   nodes.bin       N, plus the next-id counter
//!   edges.bin       B, as a sorted edge list
//!   symbols.bin     the human label index (droppable)
//!   wal/current.log changes since the last snapshot
//!   snapshots/<n>/  archived copies of the four state files
//!   traces/         append-only run records (owned by binary-trace)
//! ```

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use binary_core::{Graph, NodeId};
use binary_symbol::SymbolTable;

use crate::changeset::{ChangeSet, ChangeSetBuilder, Op};
use crate::codec::{crc32, put_str, put_u32, put_u64, read_checked, write_checked_atomic, Reader};

const NODES_MAGIC: &[u8; 8] = b"WCMNODE1";
const EDGES_MAGIC: &[u8; 8] = b"WCMEDGE1";
const SYMS_MAGIC: &[u8; 8] = b"WCMSYMB1";
const KERNEL_MAGIC: &[u8; 8] = b"WCMKERN1";
const REVISION_MAGIC: &[u8; 8] = b"WCMREV01";
const WAL_MAGIC: &[u8; 8] = b"WCMWAL01";

/// How many point-in-time copies to keep under `snapshots/`.
const ARCHIVE_RETENTION: usize = 5;

#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    /// The change would have made the world inconsistent; nothing was written.
    Invalid(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "storage io: {e}"),
            StoreError::Invalid(m) => write!(f, "invalid changeset: {m}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}

pub type StoreResult<T> = Result<T, StoreError>;

/// Recorded when the kernel bootstraps, so a future version can migrate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KernelInfo {
    pub version: u32,
    pub reserved_max: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub commit_id: u64,
    pub ops: usize,
    pub created_nodes: Vec<NodeId>,
    pub created_links: Vec<(NodeId, NodeId)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoreStats {
    pub nodes: usize,
    pub links: u64,
    pub symbols: usize,
    pub commits: u64,
    pub wal_records: u64,
    pub wal_bytes: u64,
    pub disk_bytes: u64,
    pub next_id: u64,
}

// Host-managed delta capture is opt-in; native WAL behavior is unchanged.
const DELTA_MAGIC: &[u8; 8] = b"WCMDELT1";
const MAX_DELTA_BYTES: usize = 1024 * 1024;

#[derive(Debug)]
struct DeltaCapture {
    base_revision: u64,
    base_next_id: u64,
    kernel: KernelInfo,
    records: Vec<u8>,
}

#[derive(Debug)]
pub struct Store {
    delta_capture: Option<DeltaCapture>,
    graph: Graph,
    symbols: SymbolTable,
    dir: Option<PathBuf>,
    wal: Option<File>,
    /// Cross-process single-writer gate (`writer.lock`, flock'd while the
    /// store is open). `None` for in-memory stores.
    writer_lock: Option<WriterGate>,
    kernel: KernelInfo,
    commits: u64,
    wal_records: u64,
    wal_bytes: u64,
    /// When false, `commit` does not fsync. Only for benchmarks.
    pub durable: bool,
}

/// A writer gate belongs to the logical Store, not to any unrelated
/// process that temporarily inherits its file description before exec.
#[derive(Debug)]
struct WriterGate(File);

impl Drop for WriterGate {
    fn drop(&mut self) {
        // Normal ownership release must unlock even if a concurrent Unix
        // fork temporarily inherited this open file description before
        // CLOEXEC takes effect. On failure, File drop retains the old
        // conservative close-based fallback. Never remove the lockfile.
        let _ = self.0.unlock();
    }
}

/// Take the cross-process single-writer gate for `dir`.
///
/// `std::fs::File::try_lock` semantics (the reason for this choice over
/// lockfile-with-pid or `O_EXCL` create): the lock is an OS-level advisory
/// lock on the open *file description* (a `flock` on Unix, `LockFileEx` on
/// Windows). Normal Store drop explicitly releases the lock, after the WAL
/// field is dropped. Process death closes that process's descriptors; the
/// OS releases the lock when the last reference closes, including any
/// temporarily inherited Unix description. It does not depend on removing
/// a lockfile, unlike an `O_EXCL`-based lock. This does not authorize a child
/// to use an inherited Store. `try_lock` makes a second opener fail
/// fast with a clear message instead of queueing behind a long-lived
/// holder. Known bounds: on NFS locks are advisory-only and may not be
/// enforced by the server — the supported deployment is local disk. It
/// guards writers, not readers-without-`Store`; anything bypassing
/// `Store::open` bypasses the gate.
fn acquire_writer_lock(dir: &Path) -> io::Result<WriterGate> {
    let path = dir.join("writer.lock");
    let file = OpenOptions::new().create(true).read(true).write(true).open(&path)?;
    // `try_lock` fails with `WouldBlock` when another description holds it.
    if file.try_lock().is_err() {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "store is already open by another process (writer.lock held)",
        ));
    }
    Ok(WriterGate(file))
}

impl Store {
    /// A store with no disk behind it (tests, benchmarks, `--ephemeral`).
    pub fn in_memory() -> Store {
        Store {
            delta_capture: None,
            graph: Graph::new(),
            symbols: SymbolTable::new(),
            dir: None,
            wal: None,
            writer_lock: None,
            kernel: KernelInfo::default(),
            commits: 0,
            wal_records: 0,
            wal_bytes: 0,
            durable: true,
        }
    }

    /// Begin capturing the exact ChangeSets committed to an isolated in-memory
    /// engine. The host must persist the resulting delta before acknowledging.
    pub fn begin_delta_capture(&mut self) -> StoreResult<()> {
        if self.dir.is_some() || self.delta_capture.is_some() {
            return Err(StoreError::Invalid("delta capture requires an isolated idle memory store".into()));
        }
        self.delta_capture = Some(DeltaCapture {
            base_revision: self.commits,
            base_next_id: self.graph.next_id(),
            kernel: self.kernel,
            records: Vec::new(),
        });
        Ok(())
    }

    /// Empty capture returns no delta. A failed host write requires discarding
    /// the isolated engine; this is not a rollback mechanism.
    pub fn finish_delta_capture(&mut self) -> StoreResult<Vec<u8>> {
        let capture = self.delta_capture.take()
            .ok_or_else(|| StoreError::Invalid("no active delta capture".into()))?;
        if capture.kernel != self.kernel {
            return Err(StoreError::Invalid("kernel changed during delta capture".into()));
        }
        if capture.records.is_empty() { return Ok(Vec::new()); }
        let mut bytes = DELTA_MAGIC.to_vec();
        put_u32(&mut bytes, capture.kernel.version);
        put_u64(&mut bytes, capture.kernel.reserved_max);
        put_u64(&mut bytes, capture.base_revision);
        put_u64(&mut bytes, self.commits);
        put_u64(&mut bytes, capture.base_next_id);
        put_u64(&mut bytes, self.graph.next_id());
        bytes.extend_from_slice(&capture.records);
        let checksum = crc32(&bytes);
        put_u32(&mut bytes, checksum);
        Ok(bytes)
    }

    /// Recover atomically into a fresh store. Invalid segments and revision
    /// gaps are errors. The trusted host must bind segments to the exact
    /// checkpoint via hashes and verify the expected final revision.
    pub fn from_checkpoint_and_deltas(checkpoint: &[u8], deltas: &[&[u8]]) -> StoreResult<Store> {
        let mut store = Self::from_checkpoint(checkpoint)?;
        for delta in deltas { store.replay_delta(delta)?; }
        Ok(store)
    }

    fn replay_delta(&mut self, bytes: &[u8]) -> StoreResult<()> {
        let invalid = |s: &str| StoreError::Invalid(s.into());
        if bytes.len() < 56 || bytes.len() > MAX_DELTA_BYTES {
            return Err(invalid("invalid delta size"));
        }
        let (payload, checksum) = bytes.split_at(bytes.len()-4);
        if crc32(payload) != u32::from_le_bytes(checksum.try_into().unwrap()) {
            return Err(invalid("delta checksum mismatch"));
        }
        let mut r = Reader::new(payload);
        r.magic(DELTA_MAGIC)?;
        let kernel = KernelInfo { version: r.u32()?, reserved_max: r.u64()? };
        let base = r.u64()?;
        let end = r.u64()?;
        let base_next = r.u64()?;
        let end_next = r.u64()?;
        if kernel != self.kernel || base != self.commits || base_next != self.graph.next_id()
            || end <= base || end-base > (r.remaining()/12) as u64 {
            return Err(invalid("delta revision, kernel or allocator mismatch"));
        }
        for _ in base..end {
            let len = r.u32()? as usize;
            let checksum = r.u32()?;
            let payload = r.take(len)?;
            if crc32(payload) != checksum { return Err(invalid("delta record checksum mismatch")); }
            let count = Reader::new(payload).u32()? as usize;
            // The shortest possible operation is an unbind of an empty label.
            if count == 0 || count > payload.len().saturating_sub(4)/5 {
                return Err(invalid("invalid delta operation count"));
            }
            let changes = ChangeSet::decode(payload)?;
            if changes.encode() != payload { return Err(invalid("noncanonical delta record")); }
            self.commit(&changes)?;
        }
        if r.remaining() != 0 || self.commits != end || self.graph.next_id() != end_next {
            return Err(invalid("delta final state mismatch"));
        }
        Ok(())
    }

    /// Portable graph checkpoint for a host-managed durable backend. No filesystem
    /// or platform SDK. The host must persist these bytes atomically before ACK.
    /// Shares the native ChangeSet codec and validation; does not include traces.
    pub fn export_checkpoint(&self) -> StoreResult<Vec<u8>> {
        let mut changes = ChangeSet::new();
        let mut nodes: Vec<_> = self.graph.nodes().collect();
        nodes.sort_unstable();
        for id in nodes {
            changes.push(Op::CreateNode(id));
        }
        for (a, b) in self.graph.links() {
            changes.push(Op::Connect(a, b));
        }
        for (label, id) in self.symbols.entries() {
            if label.len() > u32::MAX as usize {
                return Err(StoreError::Invalid("checkpoint label too long".into()));
            }
            changes.push(Op::BindSymbol(label, id));
        }
        if changes.len() > u32::MAX as usize {
            return Err(StoreError::Invalid("checkpoint too many operations".into()));
        }
        let mut bytes = b"WCMPORT1".to_vec();
        put_u32(&mut bytes, self.kernel.version);
        put_u64(&mut bytes, self.kernel.reserved_max);
        put_u64(&mut bytes, self.commits);
        put_u64(&mut bytes, self.graph.next_id());
        bytes.extend_from_slice(&changes.encode());
        let checksum = crc32(&bytes);
        put_u32(&mut bytes, checksum);
        Ok(bytes)
    }

    /// Restore a portable checkpoint into an isolated, in-memory store.
    /// Persistence, authentication, and concurrency remain the host's responsibility.
    pub fn from_checkpoint(bytes: &[u8]) -> StoreResult<Store> {
        let invalid = |message: &str| StoreError::Invalid(message.into());
        if bytes.len() < 44 {
            return Err(invalid("truncated checkpoint"));
        }
        let (payload, checksum) = bytes.split_at(bytes.len() - 4);
        if crc32(payload) != Reader::new(checksum).u32()? {
            return Err(invalid("checkpoint checksum mismatch"));
        }
        let mut r = Reader::new(payload);
        r.magic(b"WCMPORT1")?;
        let kernel = KernelInfo { version: r.u32()?, reserved_max: r.u64()? };
        let commits = r.u64()?;
        let next_id = r.u64()?;
        let body = &payload[r.pos..];
        let count = Reader::new(body).u32()? as usize;
        // Guard against a corrupt operation count causing a giant allocation.
        if count > body.len().saturating_sub(4) / 9 {
            return Err(invalid("checkpoint invalid operation count"));
        }
        let changes = ChangeSet::decode(body)?;
        if changes.ops.iter().any(|op| !matches!(op,
            Op::CreateNode(n) if n.0 < next_id
        ) && !matches!(op, Op::Connect(_, _) | Op::BindSymbol(_, _))) {
            return Err(invalid("checkpoint invalid operation"));
        }
        let mut store = Store::in_memory();
        store.validate(&changes)?;
        store.apply(&changes).map_err(StoreError::Invalid)?;
        if next_id < store.graph.next_id() {
            return Err(invalid("checkpoint invalid next id"));
        }
        store.graph.set_next_id(next_id);
        store.kernel = kernel;
        store.commits = commits;
        // Reject trailing bytes, duplicates and noncanonical encodings.
        if store.export_checkpoint()? != bytes {
            return Err(invalid("checkpoint not canonical"));
        }
        Ok(store)
    }

    /// Open (or create) a memory directory and recover it to its last
    /// committed state.
    pub fn open(dir: impl AsRef<Path>) -> StoreResult<Store> {        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(dir.join("wal"))?;
        fs::create_dir_all(dir.join("traces"))?;
        fs::create_dir_all(dir.join("snapshots"))?;

        let mut store = Store {
            delta_capture: None,
            graph: Graph::new(),
            symbols: SymbolTable::new(),
            dir: Some(dir.clone()),
            wal: None,
            writer_lock: None,
            kernel: KernelInfo::default(),
            commits: 0,
            wal_records: 0,
            wal_bytes: 0,
            durable: true,
        };

        // One writer at a time, across processes. Taken before any state is
        // read: two recoveries racing over one WAL would replay against
        // divergent id counters and, on the first collision, drop every
        // commit that followed (see replay_wal's torn-tail truncation).
        store.writer_lock = Some(acquire_writer_lock(&dir)?);

        store.load_kernel()?;
        store.load_nodes()?;
        store.load_edges()?;
        store.load_symbols()?;
        store.load_revision()?;
        store.replay_wal()?;

        let wal_path = dir.join("wal").join("current.log");
        let mut wal = OpenOptions::new().create(true).read(true).append(true).open(&wal_path)?;
        if wal.metadata()?.len() == 0 {
            wal.write_all(WAL_MAGIC)?;
            wal.sync_data()?;
        }
        store.wal_bytes = wal.metadata()?.len();
        store.wal = Some(wal);
        Ok(store)
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Prepare only an in-memory graph access path. No WAL or revision change.
    pub fn prepare_incoming_tag(&mut self, tag:NodeId, max_links:usize)->bool{
        self.graph.prepare_incoming_tag(tag,max_links)
    }

    pub fn symbols(&self) -> &SymbolTable {
        &self.symbols
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn kernel_info(&self) -> KernelInfo {
        self.kernel
    }

    pub fn commits(&self) -> u64 {
        self.commits
    }

    /// Start a change batch with ids reserved from this store.
    pub fn builder(&self) -> ChangeSetBuilder {
        ChangeSetBuilder::new(self.graph.next_id())
    }

    pub fn stats(&self) -> StoreStats {
        StoreStats {
            nodes: self.graph.node_count(),
            links: self.graph.link_count(),
            symbols: self.symbols.len(),
            commits: self.commits,
            wal_records: self.wal_records,
            wal_bytes: self.wal_bytes,
            disk_bytes: self.disk_bytes(),
            next_id: self.graph.next_id(),
        }
    }

    fn disk_bytes(&self) -> u64 {
        let Some(dir) = &self.dir else { return 0 };
        fn walk(p: &Path) -> u64 {
            let Ok(entries) = fs::read_dir(p) else { return 0 };
            entries
                .flatten()
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => walk(&e.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        }
        walk(dir)
    }

    // ------------------------------------------------------------- commit

    /// Validate, log, then apply. Either the whole change lands or none of it.
    pub fn commit(&mut self, changes: &ChangeSet) -> StoreResult<CommitInfo> {
        self.commit_inner(changes,None)
    }

    /// Commit an independently encoded canonical changeset. Decode and
    /// compare the complete operation sequence before any durable write.
    /// The supplied encoding is used unchanged in the WAL and delta capture.
    pub fn commit_encoded(&mut self,changes:&ChangeSet,payload:&[u8])->StoreResult<CommitInfo>{
        if ChangeSet::decode(payload)? != *changes {
            return Err(StoreError::Invalid("encoded operations do not match authorized changeset".into()));
        }
        self.commit_inner(changes,Some(payload))
    }

    fn commit_inner(&mut self,changes:&ChangeSet,encoded:Option<&[u8]>)->StoreResult<CommitInfo>{
        if changes.is_empty() {
            return Ok(CommitInfo {
                commit_id: self.commits,
                ops: 0,
                created_nodes: vec![],
                created_links: vec![],
            });
        }
        self.validate(changes)?;
        let generated;
        let payload=if let Some(bytes)=encoded{bytes}else{generated=changes.encode();&generated};
        if payload.len()>u32::MAX as usize {
            return Err(StoreError::Invalid("changeset payload too large".into()));
        }
        if let Some(capture) = &self.delta_capture {
            if capture.records.len().saturating_add(payload.len()).saturating_add(64) > MAX_DELTA_BYTES {
                return Err(StoreError::Invalid("portable delta exceeds capture limit".into()));
            }
        }
        if let Some(wal) = self.wal.as_mut() {
            let mut record = Vec::with_capacity(payload.len() + 8);
            put_u32(&mut record, payload.len() as u32);
            put_u32(&mut record, crc32(payload));
            record.extend_from_slice(payload);
            wal.write_all(&record)?;
            if self.durable {
                wal.sync_data()?;
            }
            self.wal_bytes += record.len() as u64;
        }
        self.wal_records += 1;
        self.apply(changes).map_err(StoreError::Invalid)?;
        self.commits += 1;
        if let Some(capture) = &mut self.delta_capture {
            put_u32(&mut capture.records, payload.len() as u32);
            put_u32(&mut capture.records, crc32(payload));
            capture.records.extend_from_slice(payload);
        }
        Ok(CommitInfo {
            commit_id: self.commits,
            ops: changes.len(),
            created_nodes: changes.created_nodes(),
            created_links: changes.created_links(),
        })
    }

    /// Dry-run a change against the current world. Nothing is written.
    pub fn validate(&self, changes: &ChangeSet) -> StoreResult<()> {
        let mut created: HashSet<u64> = HashSet::new();
        let mut removed: HashSet<u64> = HashSet::new();
        let alive = |n: NodeId, created: &HashSet<u64>, removed: &HashSet<u64>| -> bool {
            if removed.contains(&n.0) {
                return false;
            }
            created.contains(&n.0) || self.graph.node_exists(n)
        };
        for (i, op) in changes.ops.iter().enumerate() {
            match op {
                Op::CreateNode(n) => {
                    if n.0 == 0 {
                        return Err(StoreError::Invalid("op 0: node id #0 is reserved".into()));
                    }
                    if alive(*n, &created, &removed) {
                        return Err(StoreError::Invalid(format!("op {i}: node {n} already exists")));
                    }
                    if self.graph.node_exists(*n) || created.contains(&n.0) {
                        return Err(StoreError::Invalid(format!("op {i}: duplicate create of {n}")));
                    }
                    created.insert(n.0);
                    removed.remove(&n.0);
                }
                Op::RemoveNode(n) => {
                    if !alive(*n, &created, &removed) {
                        return Err(StoreError::Invalid(format!("op {i}: no such node {n}")));
                    }
                    removed.insert(n.0);
                    created.remove(&n.0);
                }
                Op::Connect(a, b) | Op::Disconnect(a, b) => {
                    for n in [a, b] {
                        if !alive(*n, &created, &removed) {
                            return Err(StoreError::Invalid(format!(
                                "op {i}: {} references missing node {n}",
                                op.kind()
                            )));
                        }
                    }
                }
                Op::BindSymbol(label, n) => {
                    if label.trim().is_empty() {
                        return Err(StoreError::Invalid(format!("op {i}: empty symbol label")));
                    }
                    if !alive(*n, &created, &removed) {
                        return Err(StoreError::Invalid(format!(
                            "op {i}: symbol {label:?} points at missing node {n}"
                        )));
                    }
                }
                Op::UnbindSymbol(_) => {}
            }
        }
        Ok(())
    }

    /// Apply an already-validated change to the in-memory world.
    fn apply(&mut self, changes: &ChangeSet) -> Result<(), String> {
        for op in &changes.ops {
            match op {
                Op::CreateNode(n) => {
                    self.graph.create_node_with_id(*n).map_err(|e| e.to_string())?;
                }
                Op::RemoveNode(n) => {
                    self.graph.remove_node(*n).map_err(|e| e.to_string())?;
                    self.symbols.forget_node(*n);
                }
                Op::Connect(a, b) => {
                    self.graph.connect(*a, *b).map_err(|e| e.to_string())?;
                }
                Op::Disconnect(a, b) => {
                    self.graph.disconnect(*a, *b).map_err(|e| e.to_string())?;
                }
                Op::BindSymbol(label, n) => self.symbols.bind(label, *n),
                Op::UnbindSymbol(label) => self.symbols.unbind(label),
            }
        }
        Ok(())
    }

    pub fn set_kernel_info(&mut self, info: KernelInfo) -> StoreResult<()> {
        self.kernel = info;
        if let Some(dir) = &self.dir {
            let mut buf = Vec::new();
            buf.extend_from_slice(KERNEL_MAGIC);
            put_u32(&mut buf, info.version);
            put_u64(&mut buf, info.reserved_max);
            write_checked_atomic(&dir.join("kernel.bin"), &buf)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ recovery

    /// Commits folded into the state files by earlier snapshots. Without
    /// this the commit counter — which clients read as the graph revision —
    /// would restart from the length of the WAL after every snapshot and run
    /// backwards across a restart. A memory written before this file existed
    /// simply starts counting from its WAL.
    fn load_revision(&mut self) -> StoreResult<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let path = dir.join("revision.bin");
        if !path.exists() {
            return Ok(());
        }
        let payload = read_checked(&path)?;
        let mut r = Reader::new(&payload);
        r.magic(REVISION_MAGIC)?;
        self.commits = r.u64()?;
        Ok(())
    }

    fn load_kernel(&mut self) -> StoreResult<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let path = dir.join("kernel.bin");
        if !path.exists() {
            return Ok(());
        }
        let payload = read_checked(&path)?;
        let mut r = Reader::new(&payload);
        r.magic(KERNEL_MAGIC)?;
        self.kernel = KernelInfo { version: r.u32()?, reserved_max: r.u64()? };
        Ok(())
    }

    fn load_nodes(&mut self) -> StoreResult<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let path = dir.join("nodes.bin");
        if !path.exists() {
            return Ok(());
        }
        let payload = read_checked(&path)?;
        let mut r = Reader::new(&payload);
        r.magic(NODES_MAGIC)?;
        let next_id = r.u64()?;
        let count = r.u64()?;
        for _ in 0..count {
            let id = NodeId(r.u64()?);
            self.graph.create_node_with_id(id).map_err(|e| {
                StoreError::Invalid(format!("nodes.bin: {e}"))
            })?;
        }
        self.graph.set_next_id(next_id);
        Ok(())
    }

    fn load_edges(&mut self) -> StoreResult<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let path = dir.join("edges.bin");
        if !path.exists() {
            return Ok(());
        }
        let payload = read_checked(&path)?;
        let mut r = Reader::new(&payload);
        r.magic(EDGES_MAGIC)?;
        let count = r.u64()?;
        for _ in 0..count {
            let a = NodeId(r.u64()?);
            let b = NodeId(r.u64()?);
            self.graph.connect(a, b).map_err(|e| StoreError::Invalid(format!("edges.bin: {e}")))?;
        }
        Ok(())
    }

    fn load_symbols(&mut self) -> StoreResult<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let path = dir.join("symbols.bin");
        if !path.exists() {
            return Ok(());
        }
        let payload = read_checked(&path)?;
        let mut r = Reader::new(&payload);
        r.magic(SYMS_MAGIC)?;
        let count = r.u64()?;
        for _ in 0..count {
            let label = r.string()?;
            let node = NodeId(r.u64()?);
            self.symbols.bind(&label, node);
        }
        Ok(())
    }

    /// Replay committed WAL records. A torn tail (short read or bad CRC) is
    /// treated as "never committed" and truncated away.
    fn replay_wal(&mut self) -> StoreResult<()> {
        let Some(dir) = self.dir.clone() else { return Ok(()) };
        let path = dir.join("wal").join("current.log");
        if !path.exists() {
            return Ok(());
        }
        let mut raw = Vec::new();
        File::open(&path)?.read_to_end(&mut raw)?;
        if raw.len() < 8 {
            return Ok(());
        }
        let mut r = Reader::new(&raw);
        r.magic(WAL_MAGIC)?;
        let mut good_end = r.pos;
        loop {
            if r.remaining() < 8 {
                break;
            }
            let len = match r.u32() {
                Ok(v) => v as usize,
                Err(_) => break,
            };
            let crc = match r.u32() {
                Ok(v) => v,
                Err(_) => break,
            };
            if r.remaining() < len {
                break;
            }
            let payload = r.take(len)?;
            if crc32(payload) != crc {
                break;
            }
            let Ok(changes) = ChangeSet::decode(payload) else { break };
            // Validate the entire record before mutating any in-memory state.
            // A valid checksum does not imply a valid transaction.
            if changes.is_empty() || self.validate(&changes).is_err() {
                break;
            }
            self.apply(&changes).map_err(StoreError::Invalid)?;
            self.commits += 1;
            self.wal_records += 1;
            good_end = r.pos;
        }
        if good_end < raw.len() {
            // Drop the torn tail so the next append starts from a clean edge.
            let f = OpenOptions::new().write(true).open(&path)?;
            f.set_len(good_end as u64)?;
            f.sync_data()?;
        }
        Ok(())
    }

    // ----------------------------------------------------------- snapshot

    /// Write the current world to the state files and reset the WAL.
    ///
    /// This is the routine "fold the log into the state" operation, and it
    /// happens automatically as the log grows. It is safe on its own: each
    /// file is written to a temporary path, fsynced, then renamed over the
    /// old one, so a crash leaves either the previous state or the new one.
    ///
    /// It deliberately does *not* archive a copy — see [`Store::archive`].
    /// Archiving on every fold would write several copies of the whole world
    /// during a bulk import.
    pub fn snapshot(&mut self) -> StoreResult<Option<PathBuf>> {
        let Some(dir) = self.dir.clone() else { return Ok(None) };

        let mut nodes = Vec::new();
        nodes.extend_from_slice(NODES_MAGIC);
        put_u64(&mut nodes, self.graph.next_id());
        let mut ids: Vec<u64> = self.graph.nodes().map(|n| n.0).collect();
        ids.sort_unstable();
        put_u64(&mut nodes, ids.len() as u64);
        for id in &ids {
            put_u64(&mut nodes, *id);
        }

        let mut edges = Vec::new();
        edges.extend_from_slice(EDGES_MAGIC);
        put_u64(&mut edges, self.graph.link_count());
        for (a, b) in self.graph.links() {
            put_u64(&mut edges, a.0);
            put_u64(&mut edges, b.0);
        }

        let mut syms = Vec::new();
        syms.extend_from_slice(SYMS_MAGIC);
        let entries = self.symbols.entries();
        put_u64(&mut syms, entries.len() as u64);
        for (label, node) in &entries {
            put_str(&mut syms, label);
            put_u64(&mut syms, node.0);
        }

        write_checked_atomic(&dir.join("nodes.bin"), &nodes)?;
        write_checked_atomic(&dir.join("edges.bin"), &edges)?;
        write_checked_atomic(&dir.join("symbols.bin"), &syms)?;
        // Written before the WAL is cleared: a crash in between replays the
        // log on top and over-counts, which keeps the revision monotonic.
        let mut revision = Vec::new();
        revision.extend_from_slice(REVISION_MAGIC);
        put_u64(&mut revision, self.commits);
        write_checked_atomic(&dir.join("revision.bin"), &revision)?;

        // The WAL only ever holds changes made *after* the last snapshot.
        let wal_path = dir.join("wal").join("current.log");
        let mut wal = OpenOptions::new().create(true).write(true).truncate(true).open(&wal_path)?;
        wal.write_all(WAL_MAGIC)?;
        wal.sync_data()?;
        self.wal = Some(OpenOptions::new().read(true).append(true).open(&wal_path)?);
        self.wal_bytes = WAL_MAGIC.len() as u64;
        self.wal_records = 0;
        Ok(Some(dir))
    }

    /// Keep a dated copy of the current state under `snapshots/`.
    ///
    /// Point-in-time recovery is a deliberate act, not a side effect of
    /// writing, so this is called by `backup()` and by the `snapshot`
    /// command — never by the automatic log fold. The newest
    /// [`ARCHIVE_RETENTION`] copies are kept.
    pub fn archive(&mut self) -> StoreResult<Option<PathBuf>> {
        self.snapshot()?;
        let Some(dir) = self.dir.clone() else { return Ok(None) };
        let archive = dir.join("snapshots").join(format!("{:012}", self.commits));
        fs::create_dir_all(&archive)?;
        for name in ["nodes.bin", "edges.bin", "symbols.bin", "kernel.bin"] {
            let src = dir.join(name);
            if src.exists() {
                fs::copy(&src, archive.join(name))?;
            }
        }

        let mut existing: Vec<PathBuf> = fs::read_dir(dir.join("snapshots"))?
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.path())
            .collect();
        existing.sort();
        while existing.len() > ARCHIVE_RETENTION {
            let oldest = existing.remove(0);
            fs::remove_dir_all(oldest)?;
        }
        Ok(Some(archive))
    }

    /// Copy the whole memory directory somewhere safe.
    pub fn backup(&mut self, dest: impl AsRef<Path>) -> StoreResult<PathBuf> {
        self.archive()?;
        let Some(dir) = self.dir.clone() else {
            return Err(StoreError::Invalid("in-memory store has nothing to back up".into()));
        };
        let dest = dest.as_ref().to_path_buf();
        copy_dir(&dir, &dest)?;
        Ok(dest)
    }

    /// Restore a memory directory from a backup or snapshot directory.
    pub fn restore(backup: impl AsRef<Path>, dest: impl AsRef<Path>) -> StoreResult<Store> {
        let dest = dest.as_ref().to_path_buf();
        if dest.exists() {
            fs::remove_dir_all(&dest)?;
        }
        copy_dir(backup.as_ref(), &dest)?;
        // A snapshot archive has no wal/ of its own; recovery creates one.
        Store::open(dest)
    }
}

fn copy_dir(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}
