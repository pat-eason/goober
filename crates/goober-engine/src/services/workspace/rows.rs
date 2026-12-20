//! Reading, the same way inside a command and outside of one.

use goober_protocol::workspace::{Limits, Page, StoredText, Versioned};
use goober_store::{ContentId, Id, Reader, Row, StoreError, WriteTx};
use rusqlite::Params;

use super::WorkspaceError;

/// Something that rows can be read from: the state at one moment, or what a
/// command has made of it so far.
pub trait Rows {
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

/// The number of the newest event that `db` can see.
fn newest(db: &impl Rows) -> Result<u64, StoreError> {
    let seq = db.one("SELECT coalesce(max(seq), 0) FROM events", [], |row| {
        row.get::<_, i64>(0)
    })?;
    Ok(seq.unwrap_or(0).unsigned_abs())
}

/// Put the event that `value` goes up to beside it. Both have to come from the
/// same `db`: an event between two reads would be missed or told twice.
pub(in crate::services) fn versioned<T>(
    db: &impl Rows,
    value: T,
) -> Result<Versioned<T>, WorkspaceError> {
    Ok(Versioned {
        seq: newest(db)?,
        value,
    })
}

/// An id that a client sent. None when it is not one.
pub(in crate::services) fn id(text: &str) -> Option<Id> {
    Id::parse(text).ok()
}

/// Text from two columns: the id of the content row, and the body that was
/// found for it.
pub(in crate::services) fn text(
    row: &Row<'_>,
    id: usize,
    body: usize,
) -> rusqlite::Result<Option<StoredText>> {
    let id: Option<String> = row.get(id)?;
    let body: Option<String> = row.get(body)?;
    Ok(id.map(|_| body.map_or(StoredText::Purged, StoredText::Text)))
}

/// Like [`text`], for a column that is never NULL.
pub(in crate::services) fn some_text(
    row: &Row<'_>,
    id: usize,
    body: usize,
) -> rusqlite::Result<StoredText> {
    Ok(text(row, id, body)?.unwrap_or(StoredText::Purged))
}

/// A list of ids that the query made into a JSON array.
pub(super) fn ids(row: &Row<'_>, column: usize) -> rusqlite::Result<Vec<String>> {
    let list: String = row.get(column)?;
    Ok(serde_json::from_str(&list).unwrap_or_default())
}

/// Whether setting this text would change nothing.
pub(in crate::services) fn same(now: Option<&StoredText>, new: Option<&str>) -> bool {
    match (now, new) {
        (None, None) => true,
        (Some(StoredText::Text(now)), Some(new)) => now == new,
        _ => false,
    }
}

/// The content id in one column of a query's first row.
pub(in crate::services) fn content_id(
    db: &impl Rows,
    sql: &str,
    params: impl Params,
) -> Result<Option<ContentId>, StoreError> {
    let id = db.one(sql, params, |row| row.get::<_, Option<String>>(0))?;
    id.flatten().map(|id| ContentId::parse(&id)).transpose()
}

/// Which part of a list to read.
pub(in crate::services) struct Window {
    after: Option<i64>,
    limit: usize,
}

impl Window {
    pub(in crate::services) fn new(after: Option<u64>, limit: Option<u32>) -> Self {
        let limit = limit.unwrap_or(Limits::PAGE).clamp(1, Limits::PAGE);
        Self {
            after: after.map(|after| i64::try_from(after).unwrap_or(i64::MAX)),
            limit: limit as usize,
        }
    }

    /// Rows come in the order of the events that made them, starting after
    /// this one.
    pub(in crate::services) fn after(&self) -> i64 {
        self.after.unwrap_or(0)
    }

    /// The same the other way round, starting before this one.
    pub(in crate::services) fn before(&self) -> i64 {
        self.after.unwrap_or(i64::MAX)
    }

    /// How many rows to ask for: one more than go into the page, to know
    /// whether there is another.
    pub(in crate::services) fn rows(&self) -> i64 {
        self.limit as i64 + 1
    }

    /// `items` come with the number of the event that made each.
    pub(in crate::services) fn page<T>(
        &self,
        db: &impl Rows,
        mut items: Vec<(i64, T)>,
    ) -> Result<Page<T>, WorkspaceError> {
        let more = items.len() > self.limit;
        items.truncate(self.limit);
        let last = items.last().map(|(seq, _)| seq.unsigned_abs());
        Ok(Page {
            seq: newest(db)?,
            next: last.filter(|_| more),
            items: items.into_iter().map(|(_, item)| item).collect(),
        })
    }
}
