//! Where a document is, which says nothing about its text. Each of these has a way
//! back.

use goober_protocol::plan_documents::{MovePlanDocument, PlanDocument, PlanDocumentState as State};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use super::change::{check_place_open, check_room, event};
use super::rows::{find, parse};
use super::who::{Caller, Who};
use super::{DocumentError, PlanDocuments};
use crate::connection::AppOrigin;
use crate::services::tasks::{check_project_open, open_plan};

/// Put a document away, or take it out again.
fn put(tx: &mut WriteTx<'_>, who: &Who, id: &Id, to: State) -> Result<(), DocumentError> {
    let now = find(tx, id)?;
    who.check_may_place(tx, &now)?;
    if now.state == to {
        return Ok(());
    }
    check_place_open(tx, &now)?;
    let kind = match to {
        State::Active => {
            check_room(tx, who, &now.project_id, false)?;
            "document.unarchived"
        }
        State::Archived => "document.archived",
    };
    let set = [("state", to.as_str().into()), ("updated_seq", Value::SEQ)];
    let row = RowChange::update("plan_document", [("id", id.into())], set);
    tx.append(event(who.by().actor(), kind, &now.project_id, id)?.row(row))?;
    Ok(())
}

/// Put a document into the plan of another session, or into none. Its text, its
/// versions, and who wrote what stay as they are, and so does everything that
/// waits in it. Whoever asks says where they have seen it, so that a late Undo
/// doesn't take it out of a plan that they haven't seen it in.
fn put_into(
    tx: &mut WriteTx<'_>,
    who: &Who,
    id: &Id,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<(), DocumentError> {
    let now = find(tx, id)?;
    who.check_may_place(tx, &now)?;
    // The plan that it is in can be that of a closed session: this is the way out.
    check_project_open(tx, &now.project_id)?;
    if now.plan_session_id.as_deref() != from {
        return Err(DocumentError::refused(
            "document_moved",
            "the document is in another plan by now; look at it again",
        ));
    }
    if to == from {
        return Ok(());
    }
    let to = to
        .map(|to| open_plan(tx, &now.project_id, to))
        .transpose()?;
    let actor = who.by().actor();
    tx.append(moved(actor, &now.project_id, id, from, to.as_ref())?)?;
    Ok(())
}

/// The document is in another plan, or in none. Its `updated_seq` stays what it
/// is, because nothing else about it has changed.
pub(super) fn moved(
    actor: Actor,
    project: &str,
    document: &Id,
    from: Option<&str>,
    to: Option<&Id>,
) -> Result<NewEvent, StoreError> {
    let from = from.map(Id::parse).transpose()?;
    let row = [("plan_session_id", to.into())];
    let row = RowChange::update("plan_document", [("id", document.into())], row);
    Ok(event(actor, "document.moved", project, document)?
        .data("from_session", from.as_ref())
        .data("to_session", to)
        .row(row))
}

impl PlanDocuments {
    /// Put a document into the plan of another session, or take it out of all of
    /// them. An Undo is the same call the other way round.
    pub async fn move_to(
        &self,
        origin: &AppOrigin,
        params: MovePlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        self.move_as(Who::user(origin), params).await
    }

    /// The same for somebody else than the user. An agent can't.
    pub async fn move_for(
        &self,
        who: Caller,
        params: MovePlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        self.move_as(who.into(), params).await
    }

    async fn move_as(
        &self,
        who: Who,
        params: MovePlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let id = parse(&params.id)?;
        self.command(move |tx| {
            let (from, to) = (params.from_session.as_deref(), params.to_session.as_deref());
            put_into(tx, &who, &id, from, to).map(|()| id)
        })
        .await
    }

    /// Out of the way. Everything in it stays.
    pub async fn archive(
        &self,
        origin: &AppOrigin,
        id: String,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        self.put_as(Who::user(origin), id, State::Archived).await
    }

    pub async fn unarchive(
        &self,
        origin: &AppOrigin,
        id: String,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        self.put_as(Who::user(origin), id, State::Active).await
    }

    /// The same for somebody else than the user. An agent can't.
    pub async fn archive_for(
        &self,
        who: Caller,
        id: String,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        self.put_as(who.into(), id, State::Archived).await
    }

    pub async fn unarchive_for(
        &self,
        who: Caller,
        id: String,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        self.put_as(who.into(), id, State::Active).await
    }

    async fn put_as(
        &self,
        who: Who,
        id: String,
        to: State,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let id = parse(&id)?;
        self.command(move |tx| put(tx, &who, &id, to).map(|()| id))
            .await
    }
}
