//! Documents's document service. One [`Handle`] per open file: its [`Session`] lives on a thread of
//! its own, takes jobs in order, and publishes a read-only [`Snapshot`] after each change. The
//! window draws snapshots and never waits for the session.

pub mod content;
pub mod convert;
pub mod forms;
mod marks;
pub mod protect;
pub mod pages;
pub mod printing;
pub mod recovery;
mod session;
mod worker;
pub mod xfdf;

pub use reader_core as core;
pub use reader_export as export;
pub use reader_ops as ops;
pub use session::{Changed, OpenError, SaveKind, Session, Snapshot};
pub use worker::Handle;
