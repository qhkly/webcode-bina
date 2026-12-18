//! # binary-storage
//!
//! Durability for `(N, B)`: change sets, a checksummed write-ahead log,
//! atomic snapshots, crash recovery, backup and restore.
//!
//! This crate knows about nodes, links and human labels. It does not know
//! what a statement, a fact, a time or a rule is — those are patterns,
//! recognised one layer up.

#![forbid(unsafe_code)]

pub mod changeset;
pub mod codec;
pub mod store;
mod final_state;

pub use changeset::{ChangeSet, ChangeSetBuilder, Op};
pub use codec::crc32;
pub use store::{CommitInfo, KernelInfo, Store, StoreError, StoreResult, StoreStats};

mod lifetime;
