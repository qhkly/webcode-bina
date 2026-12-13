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
