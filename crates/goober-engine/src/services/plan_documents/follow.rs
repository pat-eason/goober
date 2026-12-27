//! What becomes of documents when somebody deletes what was said.
//!
//! An agent writes a document while it answers, so the document can repeat what
//! was said there. It is the work of more than one reply, and often of the user
//! too, so it never goes with a message. Whoever deletes one is told of it and can
//! delete the document by itself.

use goober_store::{Actor, Id, WriteTx};

use super::DocumentError;
use super::place::moved;
use crate::services::workspace::Rows;

/// After `reach` of the chat, the documents that can repeat what is gone: with a
/// version or a proposal that was written in a message that says it. A burst that
/// had no message yet stands for the one that this agent wrote in it.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "for the purge of messages and sessions")
)]
pub(in crate::services) const DOCUMENT_COPIES: &str = "
    , said AS (
      SELECT id, burst_id, agent_id FROM message
      WHERE id = ?1 OR session_id = ?1 OR id IN (SELECT id FROM reach WHERE what = 'text')
    ),
    wrote AS (
      SELECT document_id, source_message_id, burst_id, agent_id FROM plan_document_version
      UNION ALL
      SELECT document_id, source_message_id, burst_id, agent_id FROM plan_document_proposal
    ),
    found AS (
      SELECT w.document_id AS id FROM said JOIN wrote AS w ON w.source_message_id = said.id
      UNION
      SELECT w.document_id FROM said JOIN wrote AS w
        ON w.burst_id = said.burst_id AND w.agent_id IS said.agent_id
      UNION
      SELECT w.document_id FROM burst AS b JOIN wrote AS w ON w.burst_id = b.id
        WHERE b.session_id = ?1
    )
    SELECT 'document', d.id, d.plan_session_id FROM found
      JOIN plan_document AS d ON d.id = found.id
    WHERE d.state <> 'purged' ORDER BY d.created_seq";

/// What was said in a session is deleted, and its plan is over. The documents
/// that are in it are in no plan then, so nothing is lost. Returns how many.
#[cfg_attr(not(test), expect(dead_code, reason = "for the purge of a session"))]
pub(in crate::services) fn plan_is_gone(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    session: &Id,
) -> Result<u32, DocumentError> {
    let documents = tx.rows(
        "SELECT project_id, id FROM plan_document
         WHERE plan_session_id = ?1 AND state <> 'purged' ORDER BY created_seq",
        [session.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (project, document) in &documents {
        let document = Id::parse(document)?;
        let from = Some(session.as_str());
        tx.append(moved(actor, project, &document, from, None)?)?;
    }
    Ok(u32::try_from(documents.len()).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use goober_protocol::plan_documents::{
        AppendToPlanDocument, EditPlanDocument, GetPlanDocument, PlanDocumentEdit,
        ReplaceInPlanDocument,
    };

    use super::super::change::Change;
    use super::super::purge::forget;
    use super::super::testing::Desk;
    use super::super::{Outcome, WroteIn};
    use super::*;

    /// The documents that a purge of this message or session would list.
    async fn listed(desk: &Desk, of: &Id) -> Vec<(String, String, Option<String>)> {
        // The chat's own query says where a text went. Here it went nowhere.
        let sql = format!("WITH reach (what, id) AS (SELECT 'text', ?1){DOCUMENT_COPIES}");
        let of = of.to_string();
        let found = desk.write(move |tx| {
            Ok(tx.rows(&sql, [of], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?)
        });
        found.await.expect("reads")
    }

    async fn edit(desk: &Desk, id: &Id, wrote_in: &WroteIn, edit: PlanDocumentEdit) -> Outcome {
        let params = EditPlanDocument {
            id: id.to_string(),
            base_version: desk.version(id).await,
            edits: vec![edit],
        };
        let who = desk.agent_in(wrote_in.clone());
        let done = desk.documents.edit_for(who, params).await;
        done.expect("is a change").outcome
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn purge_of_a_message_lists_its_document() {
        let desk = Desk::new().await;
        let [(_, second), (_, third)] = [desk.reply().await, desk.reply().await];
        let in_second = WroteIn::Message(second.clone());
        let in_third = WroteIn::Message(third.clone());
        let one = desk.begin("From the first message.\n").await;
        let two = desk.begin_as(desk.agent_in(in_second), "From another.\n");
        let two = two.await;
        let plan = Some(desk.session.to_string());
        let row = |id: &Id| ("document".to_owned(), id.to_string(), plan.clone());
        assert_eq!(listed(&desk, &desk.message).await, [row(&one)]);
        assert_eq!(listed(&desk, &second).await, [row(&two)]);
        assert_eq!(listed(&desk, &third).await, []);
        let both = [row(&one), row(&two)];
        assert_eq!(listed(&desk, &desk.session).await, both);

        // A change of it counts, and so does one that waits, and that has ended.
        let more = AppendToPlanDocument {
            append: "x".to_owned(),
        };
        let done = edit(&desk, &two, &in_third, PlanDocumentEdit::Append(more)).await;
        assert_eq!(done, Outcome::Applied);
        assert_eq!(listed(&desk, &third).await, [row(&two)]);
        let save = Change::Text {
            base: 1,
            text: "By the user.\n".to_owned(),
        };
        desk.as_user(&one, save).await.expect("saves");
        let other = ReplaceInPlanDocument {
            old: "By".to_owned(),
            new: "Not by".to_owned(),
        };
        let done = edit(&desk, &one, &in_third, PlanDocumentEdit::Replace(other)).await;
        let Outcome::Waits { proposal_id, .. } = done else {
            panic!("it is the user's line");
        };
        assert_eq!(listed(&desk, &third).await, both);
        desk.leave(&proposal_id).await.expect("leaves it");
        assert_eq!(listed(&desk, &third).await, both);

        // One that is deleted repeats nothing any more.
        let gone = two.clone();
        let purge = desk.write(move |tx| {
            let mut texts = BTreeSet::new();
            forget(tx, Actor::User, &[gone], &mut texts)?;
            tx.purge(Actor::User, &texts)?;
            Ok(())
        });
        purge.await.expect("purges");
        assert_eq!(listed(&desk, &third).await, [row(&one)]);
    }

    /// Before an agent has a message to write in, there is only its burst.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_burst_stands_for_what_was_said_in_it() {
        let desk = Desk::new().await;
        let (burst, message) = desk.reply().await;
        let who = desk.agent_in(WroteIn::Burst(burst));
        let id = desk.begin_as(who, "Early.\n").await;
        let plan = Some(desk.session.to_string());
        let row = [("document".to_owned(), id.to_string(), plan)];
        assert_eq!(listed(&desk, &message).await, row);
        assert_eq!(listed(&desk, &desk.message).await, []);
        assert_eq!(listed(&desk, &desk.session).await, row);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_plan_of_a_session_that_is_purged_is_empty() {
        let desk = Desk::new().await;
        let ids = [desk.begin("a\n").await, desk.begin("b\n").await];
        let gone = || {
            let session = desk.session.clone();
            desk.write(move |tx| plan_is_gone(tx, Actor::User, &session))
        };
        assert_eq!(gone().await.expect("moves them"), 2);
        for id in &ids {
            let of = GetPlanDocument {
                id: id.to_string(),
                version: None,
            };
            let is = desk.documents.get(of).await.expect("is there").value;
            let is = is.document;
            assert_eq!((is.plan_session_id, is.version), (None, 1));
        }
        assert_eq!(gone().await.expect("nothing to do"), 0);
    }
}
