//! A document as the brief of a build.
//!
//! The whole text of its newest version goes to the coding tool, and nothing else of
//! it: no older version, and no change that still waits for the user. Nothing here
//! chooses a document. Whoever asks has the id from the user.

use goober_protocol::plan_documents::{PlanDocumentChanges, PlanDocumentState};
use goober_protocol::workspace::StoredText;
use goober_store::{ContentId, Id, StoreError};

use super::DocumentError;
use super::compare::changes_since;
use super::rows::{find, no_version, parse, stored};
use crate::services::workspace::{Rows, some_text};

/// A document as a build can be given it now.
pub(in crate::services) struct ForBuild {
    pub version: u32,
    pub title: ContentId,
    pub title_text: String,
    pub body: ContentId,
    pub text: String,
    /// The document, and what is new in it since the user has read or handed off a
    /// version of it, whichever is newer.
    pub changes: PlanDocumentChanges,
}

/// The newest version of a document in the plan of this session.
pub(in crate::services) fn for_build(
    db: &impl Rows,
    session: &Id,
    id: &str,
) -> Result<ForBuild, DocumentError> {
    let id = parse(id)?;
    let document = find(db, &id)?;
    if document.plan_session_id.as_deref() != Some(session.as_str()) {
        return Err(DocumentError::refused(
            "document_moved",
            "the document is not in the plan of this session",
        ));
    }
    if document.state == PlanDocumentState::Archived {
        return Err(DocumentError::refused(
            "document_archived",
            "the document is archived; take it out of the archive first",
        ));
    }
    let newest = stored(db, &id, document.version)?.ok_or_else(no_version)?;
    if newest.text.trim().is_empty() {
        return Err(DocumentError::refused(
            "document_empty",
            "the document has no text yet, so there is nothing in it to build",
        ));
    }
    // What the user has read or handed off never gets less, so the newest counts.
    let since = document.read.max(handed_off(db, &id)?);
    let version = document.version;
    let changes = changes_since(db, document, &newest, since, true)?;
    Ok(ForBuild {
        version,
        title: newest.title,
        title_text: newest.title_text,
        body: newest.body,
        text: newest.text,
        changes,
    })
}

/// The newest version that a coding tool was started with.
fn handed_off(db: &impl Rows, id: &Id) -> Result<Option<u32>, StoreError> {
    let newest = db.one(
        "SELECT max(document_version) FROM task_kickoff
         WHERE document_id = ?1 AND started_seq IS NOT NULL",
        [id.as_str()],
        |row| row.get::<_, Option<u32>>(0),
    )?;
    Ok(newest.flatten())
}

/// The title and the text of a version that a build was given.
pub(in crate::services) fn given(
    db: &impl Rows,
    id: &str,
    version: u32,
) -> Result<(StoredText, StoredText), DocumentError> {
    let found = db.one(
        "SELECT v.title_content_id, t.body, v.body_content_id, b.body
         FROM plan_document_version AS v
           LEFT JOIN content AS t ON t.id = v.title_content_id
           LEFT JOIN content AS b ON b.id = v.body_content_id
         WHERE v.document_id = ?1 AND v.version = ?2",
        (id, version),
        |row| Ok((some_text(row, 0, 1)?, some_text(row, 2, 3)?)),
    )?;
    found.ok_or_else(no_version)
}
