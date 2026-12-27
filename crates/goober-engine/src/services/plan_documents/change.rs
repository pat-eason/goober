//! The one way to change a document.
//!
//! [`change`] takes who asks, and everything that makes a new version of a
//! document goes through it: what the user types, a new title, and what everybody
//! else wants to change. It says which lines are touched and whether whoever asks
//! may touch them. Nothing else in the engine writes a version, but for [`create`]
//! here, where nothing is there yet that could be written over.
//!
//! What the user wrote or took is theirs. When somebody else touches a line of
//! it, the whole change waits for the user, with every edit in it.

use goober_protocol::plan_documents::{
    PlanDocument, PlanDocumentLimits as Limits, PlanDocumentMarks, PlanDocumentState,
};
use goober_store::{Actor, ContentId, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use super::edits::{Applied, Edits, Shown};
use super::lines::Lines;
use super::proposals::{Waiting, ended, is_stale, propose};
use super::rows::{Stored, find, no_version, stored};
use super::who::{By, Who};
use super::words::check_length;
use super::{BODY, DocumentError, NOT_FOUND, TITLE, fault, no_document};
use crate::services::tasks::{check_project_open, open_plan};
use crate::services::workspace::Rows;

/// What somebody wants to be different.
pub(super) enum Change {
    /// All of the text, as an editor has it that began with version `base`.
    Text { base: u32, text: String },
    /// Only some passages of version `base`.
    Edits { base: u32, edits: Edits },
    /// What somebody else has proposed.
    Take(Waiting),
    /// Text and title of version `version` again. `base` is the newest that
    /// whoever asks has seen.
    Restore { base: u32, version: u32 },
    /// Only the title.
    Title(String),
}

/// What became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Done {
    /// There is a new version.
    Changed,
    /// Nothing would be different, so there is none.
    Same,
    /// It touches what is the user's, so it waits for them.
    Waits {
        proposal: Id,
        /// Another one of the same writer waited, and is over now.
        instead: bool,
    },
    /// What was to be taken doesn't fit the text any more. It is over now.
    Stale,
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
    was: Was,
}

/// What a version was before it became one.
enum Was {
    /// It was written now.
    New,
    /// A proposal that the user takes.
    Proposal(Id),
    /// An older version that the user goes back to.
    Version(u32),
}

/// An event about one document. Says which project it is in, so that whoever
/// shows that one knows what to read again.
pub(super) fn event(
    actor: Actor,
    kind: &'static str,
    project: &str,
    document: &Id,
) -> Result<NewEvent, StoreError> {
    let event = NewEvent::new(actor, kind, "plan_document", document);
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

pub(super) fn check_is_user(who: &Who) -> Result<(), DocumentError> {
    match who.is_user() {
        true => Ok(()),
        false => Err(DocumentError::refused(
            "only_the_user",
            "only the user can do that",
        )),
    }
}

/// That a project has room for one more document in use. What others than the user
/// make also counts when it is in the archive, and there is room for less of it.
/// So the user can always begin one: nobody else can fill the project, and what
/// they made can be put away.
pub(super) fn check_room(
    db: &impl Rows,
    who: &Who,
    project: &str,
    begins: bool,
) -> Result<(), DocumentError> {
    let (active, by_others) = db
        .one(
            "SELECT count(*) FILTER (WHERE d.state = 'active'),
               count(*) FILTER (WHERE first.written_by <> 'user')
             FROM plan_document AS d JOIN plan_document_version AS first
               ON first.document_id = d.id AND first.version = 1
             WHERE d.project_id = ?1 AND d.state <> 'purged'",
            [project],
            |row| {
                Ok((
                    row.get::<_, u32>(0)? as usize,
                    row.get::<_, u32>(1)? as usize,
                ))
            },
        )?
        .unwrap_or_default();
    if active >= Limits::DOCUMENTS {
        return Err(DocumentError::refused(
            "too_many_documents",
            format!(
                "a project has room for {} documents; put one into the archive first",
                Limits::DOCUMENTS
            ),
        ));
    }
    if begins && !who.is_user() && by_others >= Limits::BY_OTHERS {
        return Err(DocumentError::refused(
            "too_many_by_others",
            format!(
                "a project has room for {} documents that the user didn't begin, and the archive \
                 counts too; change one that is there",
                Limits::BY_OTHERS
            ),
        ));
    }
    Ok(())
}

/// Change a document for `who`.
pub(super) fn change(
    tx: &mut WriteTx<'_>,
    who: &Who,
    id: &Id,
    change: Change,
) -> Result<Done, DocumentError> {
    let now = find(tx, id)?;
    who.check_may_change(tx, &now.project_id, now.plan_session_id.as_deref())?;
    check_open(tx, &now)?;
    let is = stored(tx, id, now.version)?.ok_or_else(no_document)?;
    let number = now.version + 1;
    let same_title = Its::Same(is.title.clone());
    let mut by = who.by();
    let (kind, next) = match change {
        Change::Text { base, text } => {
            check_is_user(who)?;
            check_base(base, &now)?;
            if text == is.text {
                return Ok(Done::Same);
            }
            check_length(&text)?;
            let next = Next {
                title: same_title,
                lines: is.lines.after_save(&is.text, &text, number),
                body: Its::New(text),
                was: Was::New,
            };
            ("document.saved", next)
        }
        Change::Edits { base, edits } => {
            check_base(base, &now)?;
            let shown = match who.is_user() {
                true => Shown::to_the_user(&is.text),
                false => Shown::to_others(&is.text),
            };
            let applied = edits.apply(&is.text, &is.lines, &shown, number)?;
            if applied.text == is.text {
                return Ok(Done::Same);
            }
            check_length(&applied.text)?;
            if !who.is_user() {
                let is_the_users = |line: &usize| is.is_the_users(*line);
                if who.only_proposes() || applied.touched.iter().any(is_the_users) {
                    let (proposal, instead) = propose(tx, &by, &now.project_id, id, base, &edits)?;
                    return Ok(Done::Waits { proposal, instead });
                }
                check_nothing_lost(&is, &applied)?;
            }
            let next = Next {
                title: same_title,
                body: Its::New(applied.text),
                lines: applied.lines,
                was: Was::New,
            };
            ("document.edited", next)
        }
        Change::Take(proposal) => {
            check_is_user(who)?;
            let applied = match proposal.apply(&is, number) {
                Ok(applied) if applied.text != is.text => applied,
                Err(DocumentError::Store(err)) => return Err(err.into()),
                Ok(_) | Err(DocumentError::Refused(_)) => {
                    is_stale(tx, &now.project_id, &proposal)?;
                    return Ok(Done::Stale);
                }
            };
            check_length(&applied.text)?;
            by = proposal.by;
            let next = Next {
                title: same_title,
                body: Its::New(applied.text),
                lines: applied.lines,
                was: Was::Proposal(proposal.id),
            };
            ("document.taken", next)
        }
        Change::Restore { base, version } => {
            check_is_user(who)?;
            check_base(base, &now)?;
            let old = stored(tx, id, version)?.ok_or_else(no_version)?;
            if (&old.text, &old.title_text) == (&is.text, &is.title_text) {
                return Ok(Done::Same);
            }
            by.marks = standing(tx, id, version)?;
            // Each line has the writer that it had there. Whoever wrote it did so
            // then, and what was the user's is theirs again.
            let next = Next {
                title: Its::Same(old.title),
                body: Its::Same(old.body),
                lines: old.lines,
                was: Was::Version(version),
            };
            ("document.restored", next)
        }
        Change::Title(title) => {
            check_is_user(who)?;
            if title == is.title_text {
                return Ok(Done::Same);
            }
            let next = Next {
                title: Its::New(title),
                body: Its::Same(is.body),
                lines: is.lines,
                was: Was::New,
            };
            ("document.renamed", next)
        }
    };
    let event = event(who.by().actor(), kind, &now.project_id, id)?;
    let event = write(tx, event, &by, id, number, next);
    let set = [
        ("current_version", i64::from(number).into()),
        ("updated_seq", Value::SEQ),
    ];
    let row = RowChange::update("plan_document", [("id", id.into())], set);
    tx.append(event.row(row))?;
    Ok(Done::Changed)
}

/// The marks that stand for an older version: those of all versions up to it after
/// the last of these that the user said they have read.
///
/// How far they have read by now doesn't answer that, because they can have read a
/// newer version that this text wasn't in. What they said each time is in the
/// events.
fn standing(
    db: &impl Rows,
    document: &Id,
    version: u32,
) -> Result<PlanDocumentMarks, DocumentError> {
    let marks = db.one(
        "SELECT coalesce(max(mark_read_files), 0), coalesce(max(mark_read_web), 0),
           coalesce(max(mark_outside), 0)
         FROM plan_document_version WHERE document_id = ?1 AND version <= ?2 AND version > (
           SELECT coalesce(max(json_extract(payload, '$.data.version')), 0) FROM events
           WHERE entity_type = 'plan_document' AND entity_id = ?1 AND kind = 'document.seen'
             AND json_extract(payload, '$.data.read')
             AND json_extract(payload, '$.data.version') <= ?2)",
        (document.as_str(), version),
        |row| {
            Ok(PlanDocumentMarks {
                read_files: row.get(0)?,
                read_web: row.get(1)?,
                outside: row.get(2)?,
            })
        },
    )?;
    Ok(marks.unwrap_or_default())
}

/// That everything the user wrote or took is still there, word for word and in
/// the same order. An edit that would change it waits, so this can only fail when
/// something else here is wrong. Then nothing is written.
fn check_nothing_lost(is: &Stored, applied: &Applied) -> Result<(), DocumentError> {
    let before = is.the_users(&is.text, &is.lines);
    match before == is.the_users(&applied.text, &applied.lines) {
        true => Ok(()),
        false => Err(fault("an edit would have changed what is the user's")),
    }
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
    check_room(tx, who, &project, true)?;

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
    let event = event(by.actor(), "document.created", &project, &id)?
        .data("session_id", &session)
        .row(row);
    let next = Next {
        lines: Lines::all_of(&text, 1),
        title: Its::New(title),
        body: Its::New(text),
        was: Was::New,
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
    let (proposal, restored) = match &next.was {
        Was::New => (None, None),
        Was::Proposal(proposal) => (Some(proposal), None),
        Was::Version(version) => (None, Some(i64::from(*version))),
    };
    let mut event = event;
    if let Some(proposal) = proposal {
        event = event
            .data("proposal_id", proposal)
            .row(ended(proposal, "taken", Some(number)));
    }
    if let Some(version) = restored {
        event = event.data("restored_from", version);
    }
    let says = [
        ("document_id", document.into()),
        ("version", i64::from(number).into()),
        ("title_content_id", (&title).into()),
        ("body_content_id", (&body).into()),
        ("restored_from", restored.into()),
        ("proposal_id", proposal.into()),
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

#[cfg(test)]
#[path = "change_tests.rs"]
mod tests;
