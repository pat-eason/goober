//! Finding things by the words in them.
//!
//! The index is in the store's own database. It knows which words are in which
//! document, and the store keeps beside it what it was given, to be able to take
//! the same words out again. What can be found is listed in
//! [`catalog`], and so is everything that cannot, with the reason.
//!
//! - [`IndexSink`] follows every command, inside its transaction. So the index
//!   is never behind, and a command that fails leaves no trace in it.
//! - [`Rebuild`] makes the index again from the projections, a little at a time.
//! - [`FilePlan`] takes the paths of a workspace's files, which are not in any
//!   projection.
//! - [`search`] looks something up. All text in its answer is read from the
//!   store at the same moment, so it never has words that a purge has deleted.
//!
//! # What the words are
//!
//! The index was made with SQLite's tokenizer `unicode61`. A word is a run of
//! letters and digits; case and accents make no difference. Everything else
//! separates words, emoji and symbols included, and so cannot be found. A name
//! with a dash or a dot in it is several words, and is found as these words in
//! this order.
//!
//! The scripts that put no spaces between words would give one long word for
//! each stretch of text, and only its beginning could be found. So the letters
//! of Chinese, Japanese, Thai, Lao, Khmer and Burmese are indexed one by one,
//! and what is searched for is found as these letters in this order. Korean has
//! spaces and is treated like any other script.

mod catalog;
mod docs;
mod files;
mod hits;
mod lens;
mod marks;
mod query;
mod rebuild;
mod sink;
mod spread;

pub use catalog::{MESSAGE_CHARS, MESSAGE_KINDS, SESSION_KINDS, TEXTS, Use};
pub use files::{FilePlan, FileStep, MAX_FILES};
pub use query::{Found, Query, Scope, SearchError, search};
pub use rebuild::{Reason, Rebuild, needed};
pub use sink::IndexSink;

use goober_store::{Reader, Row, StoreError, WriteTx};
use rusqlite::Params;

/// Something that rows can be read from: the state at one moment, or what a
/// command has made of it so far.
trait Rows {
    fn rows<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>, StoreError>;

    /// The first row, if there is one.
    fn one<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Option<T>, StoreError> {
        Ok(self.rows(sql, params, map)?.into_iter().next())
    }
}

impl Rows for Reader<'_> {
    fn rows<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>, StoreError> {
        self.query(sql, params, map)
    }
}

impl Rows for WriteTx<'_> {
    fn rows<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>, StoreError> {
        self.query(sql, params, map)
    }
}
