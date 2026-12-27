//! How far the user has come in a document.
//!
//! Seen is what was on the screen, and read is what they said that they have
//! read. Both name a version, and only up to that one is anything seen or read:
//! what came while they were reading is still new. Neither ever goes back.

use goober_protocol::plan_documents::{PlanDocument, SeenPlanDocument};
use goober_protocol::workspace::Versioned;
use goober_store::{Id, RowChange, WriteTx};

use super::change::event;
use super::rows::{find, no_version, parse};
use super::who::Who;
use super::{DocumentError, PlanDocuments};
use crate::connection::AppOrigin;

pub(super) fn seen(
    tx: &mut WriteTx<'_>,
    who: &Who,
    id: &Id,
    version: u32,
    read_it: bool,
) -> Result<(), DocumentError> {
    let now = find(tx, id)?;
    if version == 0 || version > now.version {
        return Err(no_version());
    }
    let before = (now.seen, now.read);
    let seen = now.seen.max(Some(version));
    let read = match read_it {
        true => now.read.max(Some(version)),
        false => now.read,
    };
    if (seen, read) == before {
        return Ok(());
    }
    let set = [
        ("seen_version", seen.map(i64::from).into()),
        ("read_version", read.map(i64::from).into()),
    ];
    let row = RowChange::upsert("plan_document_seen", [("document_id", id.into())], set);
    let event = event(who.by().actor(), "document.seen", &now.project_id, id)?
        .data("version", i64::from(version))
        .data("read", read_it);
    tx.append(event.row(row))?;
    Ok(())
}

impl PlanDocuments {
    /// A version was on the screen, and the user may have said that they have read
    /// it. That can be so wherever the document is.
    pub async fn seen(
        &self,
        origin: &AppOrigin,
        params: SeenPlanDocument,
    ) -> Result<Versioned<PlanDocument>, DocumentError> {
        let who = Who::user(origin);
        let id = parse(&params.id)?;
        self.command(move |tx| seen(tx, &who, &id, params.version, params.read_it).map(|()| id))
            .await
    }
}
