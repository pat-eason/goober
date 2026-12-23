//! Changes that wait for the user.
//!
//! A proposal is no version. It has the edits as they were written, and nothing
//! in the document is different until the user takes it. Then the edits are done
//! to the text as it is by that time, so nothing that was written in between is
//! lost. Of each writer one waits in a document: the next one takes its place.

use goober_protocol::decisions::DecisionWriterKind as Kind;
use goober_protocol::plan_documents::{
    PlanDocument, PlanDocumentEdit, PlanDocumentLines, PlanDocumentMarks as Marks,
    PlanDocumentProposal, PlanDocumentProposalId, PlanDocumentProposedEdit,
};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, Id, NewEvent, Row, RowChange, StoreError, Value, WriteTx};

use super::change::{Change, Done, change, check_is_user, event};
use super::edits::{Applied, Edits, Shown};
use super::rows::{Stored, find};
use super::who::{By, Who, WroteIn};
use super::words::check_length;
use super::{DocumentError, EDITS, PlanDocuments, fault};
use crate::connection::AppOrigin;
use crate::services::workspace::{Rows, versioned};

/// A proposal that waits.
pub(super) struct Waiting {
    pub id: Id,
    pub document: Id,
    pub by: By,
    pub edits: Edits,
    base_version: u32,
    created_at: i64,
}

const WAITING: &str = "SELECT p.id, p.document_id, p.written_by, p.agent_id, p.pairing_id,
       p.source_message_id, p.burst_id, p.mark_read_files, p.mark_read_web, p.mark_outside,
       p.base_version, made.ts, c.body
     FROM plan_document_proposal AS p JOIN content AS c ON c.id = p.edits_content_id
       JOIN events AS made ON made.seq = p.created_seq
     WHERE p.state = 'waiting'";

/// Everything of it as it is stored.
type Columns = (
    [String; 3],
    [Option<String>; 4],
    [bool; 3],
    (u32, i64, String),
);

fn columns(row: &Row<'_>) -> rusqlite::Result<Columns> {
    Ok((
        [row.get(0)?, row.get(1)?, row.get(2)?],
        [row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?],
        [row.get(7)?, row.get(8)?, row.get(9)?],
        (row.get(10)?, row.get(11)?, row.get(12)?),
    ))
}

fn waiting(columns: Columns) -> Result<Waiting, DocumentError> {
    let ([id, document, kind], [agent, pairing, message, burst], marks, rest) = columns;
    let parse = |id: Option<String>| id.as_deref().map(Id::parse).transpose();
    let [read_files, read_web, outside] = marks;
    let (base_version, created_at, edits) = rest;
    let (message, burst) = (parse(message)?, parse(burst)?);
    Ok(Waiting {
        id: Id::parse(&id)?,
        document: Id::parse(&document)?,
        by: By {
            kind: Kind::from_name(&kind).ok_or_else(|| fault("nobody wrote a proposal"))?,
            agent: parse(agent)?,
            pairing: parse(pairing)?,
            wrote_in: message.map(WroteIn::Message).or(burst.map(WroteIn::Burst)),
            marks: Marks {
                read_files,
                read_web,
                outside,
            },
        },
        edits: Edits::from_stored(&edits)?,
        base_version,
        created_at,
    })
}

/// The proposal with this id, as long as it waits in a document that is there.
pub(super) fn find_waiting(db: &impl Rows, id: &str) -> Result<Waiting, DocumentError> {
    let state = db.one(
        "SELECT p.state FROM plan_document_proposal AS p JOIN plan_document AS d
           ON d.id = p.document_id WHERE p.id = ?1 AND d.state <> 'purged'",
        [id],
        |row| row.get::<_, String>(0),
    )?;
    let gone = || DocumentError::refused("proposal_not_found", "there is no such change");
    if state.ok_or_else(gone)? != "waiting" {
        return Err(DocumentError::refused(
            "proposal_over",
            "this change does not wait any more",
        ));
    }
    let sql = format!("{WAITING} AND p.id = ?1");
    waiting(db.one(&sql, [id], columns)?.ok_or_else(gone)?)
}

impl Waiting {
    /// What the newest text becomes with it. The error says why it doesn't fit.
    pub(super) fn apply(&self, is: &Stored, version: u32) -> Result<Applied, DocumentError> {
        let shown = Shown::to_others(&is.text);
        self.edits.apply(&is.text, &is.lines, &shown, version)
    }

    fn shown(&self, is: &Stored) -> PlanDocumentProposal {
        let applied = self.apply(is, u32::MAX).ok();
        let applied = applied.filter(|it| it.text != is.text && check_length(&it.text).is_ok());
        let fits = applied.is_some();
        let places = applied.map_or_else(|| vec![None; self.edits.all().len()], |it| it.places);
        let edits = self.edits.all().iter().zip(places).map(|(edit, place)| {
            let (old, new) = match edit {
                PlanDocumentEdit::Replace(it) => (Some(it.old.clone()), it.new.clone()),
                PlanDocumentEdit::Append(it) => (None, it.append.clone()),
            };
            // There are never as many lines as fit into it.
            let number = |it: usize| u32::try_from(it).unwrap_or(u32::MAX);
            let lines = place.map(|(first, last)| PlanDocumentLines {
                from_line: number(first + 1),
                lines: number(last - first + 1),
            });
            PlanDocumentProposedEdit { old, new, lines }
        });
        PlanDocumentProposal {
            id: self.id.to_string(),
            base_version: self.base_version,
            written_by: self.by.writer(),
            marks: self.by.marks,
            message_id: match &self.by.wrote_in {
                Some(WroteIn::Message(message)) => Some(message.to_string()),
                Some(WroteIn::Burst(_)) | None => None,
            },
            edits: edits.collect(),
            fits,
            created_at: self.created_at,
        }
    }
}

/// What waits in a document whose newest version is this one, the oldest first.
pub(super) fn all_waiting(
    db: &impl Rows,
    document: &Id,
    is: &Stored,
) -> Result<Vec<PlanDocumentProposal>, DocumentError> {
    let sql = format!("{WAITING} AND p.document_id = ?1 ORDER BY p.created_seq");
    let found = db.rows(&sql, [document.as_str()], columns)?.into_iter();
    found.map(|it| Ok(waiting(it)?.shown(is))).collect()
}

/// Let these edits wait. Says which proposal it is, and whether another one of
/// this writer had to make room.
pub(super) fn propose(
    tx: &mut WriteTx<'_>,
    by: &By,
    project: &str,
    document: &Id,
    base: u32,
    edits: &Edits,
) -> Result<(Id, bool), DocumentError> {
    let (agent, pairing) = (by.agent.as_ref(), by.pairing.as_ref());
    let before = tx.one(
        "SELECT id FROM plan_document_proposal WHERE document_id = ?1 AND state = 'waiting'
           AND written_by = ?2 AND agent_id IS ?3 AND pairing_id IS ?4",
        (
            document.as_str(),
            by.kind.as_str(),
            agent.map(Id::as_str),
            pairing.map(Id::as_str),
        ),
        |row| row.get::<_, String>(0),
    )?;
    let before = before.as_deref().map(Id::parse).transpose()?;
    let id = Id::new();
    let event = event(by.actor(), "document.proposed", project, document)?;
    let mut event = event.data("proposal_id", &id);
    if let Some(before) = &before {
        event = event
            .data("instead_of", before)
            .row(ended(before, "left", None));
    }
    let edits = tx.text(EDITS, edits.to_stored()?);
    let says = [
        ("document_id", document.into()),
        ("base_version", i64::from(base).into()),
        ("edits_content_id", (&edits).into()),
        ("state", "waiting".into()),
    ];
    let row = RowChange::insert(
        "plan_document_proposal",
        [("id", (&id).into())],
        says.into_iter().chain(by.columns()),
    );
    tx.append(event.row(row))?;
    Ok((id, before.is_some()))
}

/// The row of a proposal that is over. `taken_as` is the version it became.
pub(super) fn ended(id: &Id, state: &'static str, taken_as: Option<u32>) -> RowChange {
    let taken_as = taken_as.map(i64::from);
    let set = [
        ("state", state.into()),
        ("taken_as", taken_as.into()),
        ("ended_seq", Value::SEQ),
    ];
    RowChange::update("plan_document_proposal", [("id", id.into())], set)
}

/// The event of a proposal that is over without a version.
fn over(
    project: &str,
    proposal: &Waiting,
    state: &'static str,
    kind: &'static str,
) -> Result<NewEvent, StoreError> {
    let event = event(Actor::User, kind, project, &proposal.document)?;
    let event = event.data("proposal_id", &proposal.id);
    Ok(event.row(ended(&proposal.id, state, None)))
}

/// The user wants it, and it fits the text no more.
pub(super) fn is_stale(
    tx: &mut WriteTx<'_>,
    project: &str,
    proposal: &Waiting,
) -> Result<(), StoreError> {
    tx.append(over(project, proposal, "stale", "document.stale")?)?;
    Ok(())
}

/// The user takes it. Says which document it is in, and what became of it.
pub(super) fn take(tx: &mut WriteTx<'_>, who: &Who, id: &str) -> Result<(Id, Done), DocumentError> {
    let proposal = find_waiting(tx, id)?;
    let document = proposal.document.clone();
    let done = change(tx, who, &document, Change::Take(proposal))?;
    Ok((document, done))
}

/// The user doesn't want it. They can say so wherever the document is.
pub(super) fn leave(tx: &mut WriteTx<'_>, who: &Who, id: &str) -> Result<Id, DocumentError> {
    check_is_user(who)?;
    let proposal = find_waiting(tx, id)?;
    let now = find(tx, &proposal.document)?;
    tx.append(over(&now.project_id, &proposal, "left", "document.left")?)?;
    Ok(proposal.document)
}

impl PlanDocuments {
    /// Let a change that waits become a version. Its lines keep the name of
    /// whoever wrote them, and are the user's from then on.
    pub async fn take(
        &self,
        origin: &AppOrigin,
        params: PlanDocumentProposalId,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::user(origin);
        let job = move |tx: &mut WriteTx<'_>| {
            let (id, done) = take(tx, &who, &params.proposal_id)?;
            Ok((versioned(tx, find(tx, &id)?)?, done))
        };
        // It is over even when there is an error to tell, so that is told here.
        match self.write(job).await? {
            (_, Done::Stale) => Err(DocumentError::refused(
                "proposal_stale",
                "the text has changed since, so this change doesn't fit any more",
            )),
            (document, Done::Changed | Done::Same | Done::Waits { .. }) => Ok(document),
        }
    }

    /// Let nothing become of a change that waits.
    pub async fn leave(
        &self,
        origin: &AppOrigin,
        params: PlanDocumentProposalId,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::user(origin);
        self.command(move |tx| leave(tx, &who, &params.proposal_id))
            .await
    }
}
