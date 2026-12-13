//! # binary-pattern
//!
//! Interpretation, not storage.
//!
//! `binary-core` holds `(N, B)` and nothing else. This crate answers the
//! question "does this neighbourhood of links look like something?" —
//! a statement, a time, a source, a rule — and hands back a **runtime view**
//! of it.
//!
//! Nothing here is a schema. Delete every view type in this crate and the
//! world is unchanged; only the ability to read it is lost.

#![forbid(unsafe_code)]

pub mod kernel;
pub mod statement;
pub mod time;
pub mod visit;

pub use kernel::*;
pub use statement::*;
pub use time::*;
pub use visit::VisitLog;
