//! Single-file final-state persistence for an in-memory program network.
//! The caller owns edit isolation and must serialize saves to the same path.
//! No edit log is written; the checkpoint carries the live graph, symbols,
//! vocabulary, revision, and next node identity. Uncommitted edits are lost
//! on restart. Use the transactional store for acknowledged business writes.

#[cfg(unix)]
use std::fs::File;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Store, StoreError, StoreResult};

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

impl Store {
    /// Open a checksummed final-state file into an editable in-memory store.
    pub fn open_final_state(path: impl AsRef<Path>) -> StoreResult<Self> {
        Self::from_checkpoint(&fs::read(path)?)
    }

    /// Save only if the exact previously loaded checkpoint is still current.
    /// None means create a new file, never overwrite an existing one.
    /// All cooperating writers must use this API on the same trusted local
    /// path; the persistent sidecar lock must not be removed. This is not
    /// an authorization boundary and does not cover external file writers.
    pub fn save_final_state_if_unchanged(
        &self,
        path: impl AsRef<Path>,
        expected: Option<&[u8]>,
    ) -> StoreResult<()> {
        let path = path.as_ref();
        let name = path
            .file_name()
            .ok_or_else(|| StoreError::Invalid("missing checkpoint filename".into()))?;
        let mut lock_name = name.to_os_string();
        lock_name.push(".writer.lock");
        let lock_path = path.with_file_name(lock_name);
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        lock.try_lock()
            .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "checkpoint writer busy"))?;
        let current = match fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if current.as_deref() != expected {
            return Err(StoreError::Invalid("checkpoint version conflict".into()));
        }
        if let Some(bytes) = &current {
            Self::from_checkpoint(bytes)?;
        }
        self.save_final_state(path)
    }

    /// Save only the current network. No intermediate operations are retained.
    /// Replace the file only after the complete new checkpoint is synced.
    /// A directory-sync failure after replacement is an uncertain durability
    /// outcome; callers must reopen and reconcile before acknowledging.
    /// This is a single-writer API, not cross-process locking or a CAS.
    pub fn save_final_state(&self, path: impl AsRef<Path>) -> StoreResult<()> {
        let path = path.as_ref();
        let name = path
            .file_name()
            .ok_or_else(|| StoreError::Invalid("missing checkpoint filename".into()))?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let bytes = self.export_checkpoint()?;
        let (temp, mut file) = loop {
            let mut candidate = name.to_os_string();
            candidate.push(format!(
                ".bina-save-{}-{}",
                std::process::id(),
                TEMP_ID.fetch_add(1, Ordering::Relaxed)
            ));
            let temp = parent.join(candidate);
            match OpenOptions::new().write(true).create_new(true).open(&temp) {
                Ok(file) => break (temp, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let result = (|| -> io::Result<()> {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)?;
            #[cfg(unix)]
            File::open(parent)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result.map_err(Into::into)
    }
}
