//! What the coding tools of a session or a project said that they work on, when the
//! user deletes what was said there.
//!
//! It is in the rows of coding runs. The code that a purge is made of knows of those
//! only as rows, as it has to work without coding tools.

use goober_store::{Actor, ContentId, Id, NewEvent, RowChange, StoreError, WriteTx};

use super::Rows;

/// The program of a run is there. A test of the runs' own code looks after this.
pub(in crate::services) const GOES_ON: &str = "r.state NOT IN ('parked', 'ended', 'lost')";

/// Take it away. Returns those texts, for the purge that this is a part of. There is
/// an event for each run, so that whoever shows it asks again.
pub(in crate::services) fn forget(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    place: &Id,
) -> Result<Vec<ContentId>, StoreError> {
    let said = tx.query(
        "SELECT r.id, r.title_content_id FROM coding_run AS r
           JOIN content AS c ON c.id = r.title_content_id
         WHERE r.session_id = ?1 OR r.project_id = ?1",
        [place.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let mut texts = Vec::with_capacity(said.len());
    for (run, title) in said {
        let run = Id::parse(&run)?;
        let row = RowChange::update(
            "coding_run",
            [("id", (&run).into())],
            [("title_content_id", None::<&ContentId>.into())],
        );
        tx.append(NewEvent::new(actor, "coding_run.purged", "coding_run", &run).row(row))?;
        texts.push(ContentId::parse(&title)?);
    }
    Ok(texts)
}

/// Whether a tool runs in this session or this project. What it says can be on its
/// way to the database. So a purge has to leave an event behind, also when there is
/// no text to delete yet: what was said before that event is not stored any more.
pub(in crate::services) fn can_come(db: &impl Rows, place: &Id) -> Result<bool, StoreError> {
    let sql = format!(
        "SELECT 1 FROM coding_run AS r
         WHERE (r.session_id = ?1 OR r.project_id = ?1) AND {GOES_ON} LIMIT 1"
    );
    Ok(db.one(&sql, [place.as_str()], |_| Ok(()))?.is_some())
}
