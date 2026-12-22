//! Where a document is, which says nothing about its text. Each of these has a way
//! back.

use goober_protocol::plan_documents::{PlanDocument, PlanDocumentState as State};
use goober_protocol::workspace::Versioned;
use goober_store::{Id, RowChange, Value, WriteTx};

use super::change::{check_place_open, check_room, event};
use super::rows::{find, parse};
use super::who::{Caller, Who};
use super::{DocumentError, PlanDocuments};
use crate::connection::AppOrigin;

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
    tx.append(event(&who.by(), kind, &now.project_id, id)?.row(row))?;
    Ok(())
}

impl PlanDocuments {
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
