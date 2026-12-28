//! Event log and projections.
//!
//! One SQLite database holds everything Goober keeps. An append-only log of
//! events is the source of truth. The text that people and agents write is
//! kept apart from it, so that it can be deleted for good. The tables the app
//! reads are projections of the two, and can be rebuilt.
//!
//! ```no_run
//! use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value};
//!
//! # fn main() -> Result<(), StoreError> {
//! let store = Store::open("/tmp/goober.example".as_ref())?;
//! let session = Id::new();
//! let project = Id::new();
//! let title = store.write(move |tx| {
//!     let title = tx.text(ContentKind::TITLE, "Plan the garden");
//!     tx.append(
//!         NewEvent::new(Actor::User, "session.created", "session", &session).row(
//!             RowChange::insert(
//!                 "session",
//!                 [("id", (&session).into())],
//!                 [
//!                     ("project_id", (&project).into()),
//!                     ("kind", "chat".into()),
//!                     ("title_content_id", (&title).into()),
//!                     ("created_seq", Value::SEQ),
//!                     ("updated_seq", Value::SEQ),
//!                 ],
//!             ),
//!         ),
//!     )?;
//!     Ok::<_, StoreError>(title)
//! })?;
//! let text = store.read(|r| r.content(&title.value))?;
//! let outcome = store.purge(Actor::User, &[title.value])?;
//! # Ok(())
//! # }
//! ```
//!
//! # Writing
//!
//! A command is a closure that runs on the store's writer thread, in one
//! transaction. It puts text aside with [`WriteTx::text`], appends events with
//! [`WriteTx::append`], and reads with [`WriteTx::query`]. An event describes
//! the rows it changes; nothing else can change a projection, which is what
//! makes a rebuild exact. There is no way to put a run-time string into an
//! event except for the two checked ones on [`Value`].
//!
//! # Purging
//!
//! See [`PurgeOutcome`], and the `purge` module's own text for the steps.
//! What a purge cannot reach is listed in `docs/SECURITY.md`.

#[cfg(test)]
extern crate self as goober_store;

mod connection;
mod error;
mod event;
mod files;
/// The invented history of the tests in `tests/`, which name this crate as an
/// outside user would.
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod history;
mod inbox;
mod migrate;
mod projection;
mod purge;
mod readers;
mod recover;
mod store;
mod unsent;
mod viewed;
mod words;
mod work_layout;
mod write;

#[cfg(test)]
use history::testing;

pub use error::StoreError;
pub use event::{
    Actor, ContentId, ContentKind, EntityId, EventRecord, Id, NewEvent, RowChange, Value,
};
pub use inbox::{InboxKey, InboxVersion, PutOff};
pub use projection::Change;
pub use purge::{PurgeBlock, PurgeOutcome};
pub use readers::Reader;
pub use recover::Recovered;
/// For the parameters and rows of a query.
pub use rusqlite::{Row, params, types::ToSql};
pub use store::{Committed, Opened, Store, StoreOptions};
pub use unsent::Unsent;
pub use viewed::Viewed;
pub use work_layout::{LayoutPlace, LayoutProgram};
pub use write::{SearchDoc, Sink, WriteTx};
