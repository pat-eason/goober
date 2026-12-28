//! Deleting documents for good.
//!
//! All of a document goes at once: the text and the title of every version, and
//! the edits of everything that ever waited in it. A single version can't go,
//! because the ones after it repeat most of it. What stays is that there was a
//! document, with its numbers and who wrote which of them. Nobody gets to see
//! that, and it never comes back.
//!
//! The search index and the files of the database follow from the texts, and the
//! store takes care of them.

use std::collections::BTreeSet;

use goober_protocol::workspace::{TextPurge, Versioned};
use goober_store::{Actor, ContentId, Id, RowChange, StoreError, Value, WriteTx};

use super::change::{check_is_user, event};
use super::proposals::ended;
use super::rows::parse;
use super::who::Who;
use super::{DocumentError, PlanDocuments, no_document};
use crate::connection::AppOrigin;
use crate::services::workspace::{Rows, purge_outcome, versioned};

/// Every document that a project ever had.
pub(in crate::services) fn of_project(db: &impl Rows, project: &Id) -> Result<Vec<Id>, StoreError> {
    let ids = db.rows(
        "SELECT id FROM plan_document WHERE project_id = ?1 ORDER BY created_seq",
        [project.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    ids.iter().map(|id| Id::parse(id)).collect()
}

/// Add to `texts` everything that these documents say and ever said, to be
/// deleted. Nothing waits in them any more.
pub(in crate::services) fn forget(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    documents: &[Id],
    texts: &mut BTreeSet<ContentId>,
) -> Result<(), StoreError> {
    for document in documents {
        let own = tx.rows(
            "SELECT c.id FROM content AS c WHERE c.id IN (
               SELECT title_content_id FROM plan_document_version WHERE document_id = ?1
               UNION SELECT body_content_id FROM plan_document_version WHERE document_id = ?1
               UNION SELECT edits_content_id FROM plan_document_proposal WHERE document_id = ?1)",
            [document.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        let now = tx.one(
            "SELECT project_id FROM plan_document WHERE id = ?1 AND state <> 'purged'",
            [document.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        let Some(project) = now else {
            // It went before.
            continue;
        };
        for text in own {
            texts.insert(ContentId::parse(&text)?);
        }
        let waiting = tx.rows(
            "SELECT id FROM plan_document_proposal WHERE document_id = ?1 AND state = 'waiting'",
            [document.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        let set = [("state", "purged".into()), ("updated_seq", Value::SEQ)];
        let mut event = event(actor, "document.purged", &project, document)?.row(
            RowChange::update("plan_document", [("id", document.into())], set),
        );
        for proposal in waiting {
            event = event.row(ended(&Id::parse(&proposal)?, "left", None));
        }
        tx.append(event)?;
    }
    Ok(())
}

/// An agent that replies in the session of a plan is shown the titles in it, and
/// can have opened any of them. All of that goes out again with its next request,
/// so it has to be done first.
fn check_quiet(tx: &WriteTx<'_>, id: &Id) -> Result<(), DocumentError> {
    let writing = tx.one(
        "SELECT 1 FROM plan_document AS d JOIN burst AS b ON b.session_id = d.plan_session_id
         WHERE d.id = ?1 AND b.state IN ('running', 'waiting') LIMIT 1",
        [id.as_str()],
        |_| Ok(()),
    )?;
    match writing {
        Some(()) => Err(DocumentError::refused(
            "session_busy",
            "something is being written that this text is part of; wait or stop it first",
        )),
        None => Ok(()),
    }
}

/// Wherever it is: also in the archive, and in a project that is closed.
pub(super) fn purge(tx: &mut WriteTx<'_>, who: &Who, id: &Id) -> Result<(), DocumentError> {
    check_is_user(who)?;
    let sql = "SELECT 1 FROM plan_document WHERE id = ?1";
    let known = tx.one(sql, [id.as_str()], |_| Ok(()))?;
    known.ok_or_else(no_document)?;
    check_quiet(tx, id)?;
    let actor = who.by().actor();
    let mut texts = BTreeSet::new();
    forget(tx, actor, std::slice::from_ref(id), &mut texts)?;
    tx.purge(actor, &texts)?;
    Ok(())
}

impl PlanDocuments {
    /// Delete a document with everything that it ever said. Doing it again is
    /// fine, and tells whether an earlier purge has finished by now.
    pub async fn purge(
        &self,
        origin: &AppOrigin,
        id: String,
    ) -> Result<Versioned<TextPurge>, DocumentError> {
        let who = Who::user(origin);
        let id = parse(&id)?;
        let done = self.database.run(move |store| {
            store.write(move |tx| {
                purge(tx, &who, &id)?;
                versioned(tx, ())
            })
        });
        let done = done.await?;
        Ok(Versioned {
            seq: done.value.seq,
            value: purge_outcome(done.purge),
        })
    }
}
