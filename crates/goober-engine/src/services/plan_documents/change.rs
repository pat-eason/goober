//! The one way to change a document.
//!
//! [`change`] takes who asks, and everything that makes a new version of a
//! document goes through it: what the user types, a new title, and later what
//! everybody else wants to change. It says which lines are touched and whether
//! whoever asks may touch them. Nothing else in the engine writes a version, but
//! for [`create`] here, where nothing is there yet that could be written over.

use goober_protocol::plan_documents::{PlanDocument, PlanDocumentState};
use goober_store::{ContentId, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use super::lines::Lines;
use super::rows::{Stored, find, stored};
use super::who::{By, Who};
use super::words::check_length;
use super::{BODY, DocumentError, NOT_FOUND, TITLE, no_document};
use crate::services::tasks::{check_project_open, open_plan};
use crate::services::workspace::Rows;

/// What somebody wants to be different.
pub(super) enum Change {
    /// All of the text, as an editor has it that began with version `base`.
    Text { base: u32, text: String },
    /// Only the title.
    Title(String),
}

/// A text that a version has: the one that is there, or a new one.
enum Its {
    Same(ContentId),
    New(String),
}

/// A version that is to be written.
struct Next {
    title: Its,
    body: Its,
    lines: Lines,
}

/// An event about one document. Says which project it is in, so that whoever
/// shows that one knows what to read again.
pub(super) fn event(
    by: &By,
    kind: &'static str,
    project: &str,
    document: &Id,
) -> Result<NewEvent, StoreError> {
    let event = NewEvent::new(by.actor(), kind, "plan_document", document);
    Ok(event.data("project_id", &Id::parse(project)?))
}

/// That the project and the session of a document are open.
pub(super) fn check_place_open(db: &impl Rows, now: &PlanDocument) -> Result<(), DocumentError> {
    check_project_open(db, &now.project_id)?;
    if let Some(plan) = &now.plan_session_id {
        open_plan(db, &now.project_id, plan)?;
    }
    Ok(())
}

/// That a document can get another version.
fn check_open(db: &impl Rows, now: &PlanDocument) -> Result<(), DocumentError> {
    check_place_open(db, now)?;
    match now.state {
        PlanDocumentState::Active => Ok(()),
        PlanDocumentState::Archived => Err(DocumentError::refused(
            "document_archived",
            "the document is archived; take it out of the archive first",
        )),
    }
}

/// That whoever changes a text has read the newest one.
fn check_base(base: u32, now: &PlanDocument) -> Result<(), DocumentError> {
    match base == now.version {
        true => Ok(()),
        false => Err(DocumentError::refused(
            "document_changed",
            format!(
                "nothing was changed: the newest version of this document is {}, so read it again",
                now.version
            ),
        )),
    }
}

fn check_is_user(who: &Who) -> Result<(), DocumentError> {
    match who.is_user() {
        true => Ok(()),
        false => Err(DocumentError::refused(
            "only_the_user",
            "only the user can do that",
        )),
    }
}

/// Change a document for `who`. It stays as it is when nothing would be
/// different.
pub(super) fn change(
    tx: &mut WriteTx<'_>,
    who: &Who,
    id: &Id,
    change: Change,
) -> Result<(), DocumentError> {
    let now = find(tx, id)?;
    who.check_may_change(tx, &now.project_id, now.plan_session_id.as_deref())?;
    check_open(tx, &now)?;
    let is = stored(tx, id, now.version)?.ok_or_else(no_document)?;
    let number = now.version + 1;
    let (kind, next) = match change {
        Change::Text { base, text } => {
            check_is_user(who)?;
            check_base(base, &now)?;
            if text == is.text {
                return Ok(());
            }
            check_length(&text)?;
            let lines = is.lines.after_save(&is.text, &text, number);
            let next = Next {
                title: Its::Same(is.title),
                body: Its::New(text),
                lines,
            };
            ("document.saved", next)
        }
        Change::Title(title) => {
            check_is_user(who)?;
            let Stored {
                title_text,
                body,
                lines,
                ..
            } = is;
            if title == title_text {
                return Ok(());
            }
            let next = Next {
                title: Its::New(title),
                body: Its::Same(body),
                lines,
            };
            ("document.renamed", next)
        }
    };
    let by = who.by();
    let event = event(&by, kind, &now.project_id, id)?;
    let event = write(tx, event, &by, id, number, next);
    let set = [
        ("current_version", i64::from(number).into()),
        ("updated_seq", Value::SEQ),
    ];
    let row = RowChange::update("plan_document", [("id", id.into())], set);
    tx.append(event.row(row))?;
    Ok(())
}

/// Begin a document in the plan of an open session.
pub(super) fn create(
    tx: &mut WriteTx<'_>,
    who: &Who,
    session: &str,
    title: String,
    text: String,
) -> Result<Id, DocumentError> {
    let project = tx.one(
        "SELECT project_id FROM session WHERE id = ?1 AND kind = 'chat'",
        [session],
        |row| row.get::<_, String>(0),
    )?;
    let no_session = || DocumentError::refused("session_not_found", "there is no such session");
    let project = project.ok_or_else(no_session)?;
    let may = who.check_may_change(tx, &project, Some(session));
    may.map_err(|err| match err.code() == NOT_FOUND {
        true => no_session(),
        false => err,
    })?;
    check_project_open(tx, &project)?;
    let session = open_plan(tx, &project, session)?;
    check_length(&text)?;

    let id = Id::new();
    let by = who.by();
    let row = RowChange::insert(
        "plan_document",
        [("id", (&id).into())],
        [
            ("project_id", (&Id::parse(&project)?).into()),
            ("plan_session_id", (&session).into()),
            ("state", PlanDocumentState::Active.as_str().into()),
            ("current_version", 1i64.into()),
            ("created_seq", Value::SEQ),
            ("updated_seq", Value::SEQ),
        ],
    );
    let event = event(&by, "document.created", &project, &id)?
        .data("session_id", &session)
        .row(row);
    let next = Next {
        lines: Lines::all_of(&text, 1),
        title: Its::New(title),
        body: Its::New(text),
    };
    let event = write(tx, event, &by, &id, 1, next);
    tx.append(event)?;
    Ok(id)
}

/// Add a version to an event, with who wrote which of its lines.
fn write(
    tx: &mut WriteTx<'_>,
    event: NewEvent,
    by: &By,
    document: &Id,
    number: u32,
    next: Next,
) -> NewEvent {
    let mut id_of = |it, kind| match it {
        Its::Same(id) => id,
        Its::New(text) => tx.text(kind, text),
    };
    let (title, body) = (id_of(next.title, TITLE), id_of(next.body, BODY));
    let says = [
        ("document_id", document.into()),
        ("version", i64::from(number).into()),
        ("title_content_id", (&title).into()),
        ("body_content_id", (&body).into()),
    ];
    let version = RowChange::insert(
        "plan_document_version",
        [("id", (&Id::new()).into())],
        says.into_iter().chain(by.columns()),
    );
    let event = event.data("version", i64::from(number)).row(version);
    next.lines.runs().into_iter().fold(event, |event, run| {
        let key = [
            ("document_id", document.into()),
            ("version", i64::from(number).into()),
            ("from_line", i64::from(run.from_line).into()),
        ];
        let set = [
            ("lines", i64::from(run.lines).into()),
            ("written_in", i64::from(run.written_in).into()),
        ];
        event.row(RowChange::insert("plan_document_run", key, set))
    })
}
