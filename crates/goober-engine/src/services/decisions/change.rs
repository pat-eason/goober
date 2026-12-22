//! What the user does with a decision after they have seen it, beside choosing an
//! answer. Each command goes by all that was on the screen: the revision, what
//! had become of the question, and which answer was the user's.

use goober_protocol::decisions::{Decision, DecisionState};
use goober_protocol::decisions_change::ShownDecision;
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, Id, Value, WriteTx};

use super::answer::{change, event, wrong_state};
use super::rows::{find, parse};
use super::{DecisionError, Decisions};
use crate::bound::{Kind, same};
use crate::connection::AppOrigin;
use crate::services::tasks::check_project_open;
use crate::services::workspace::versioned;

/// The decision, if it is what the user was shown.
fn seen(tx: &WriteTx<'_>, shown: &ShownDecision) -> Result<(Id, Decision), DecisionError> {
    let id = parse(&shown.decision_id)?;
    let now = find(tx, &id)?;
    check_project_open(tx, &now.project_id)?;
    same(
        Kind::Decision,
        &(shown.revision, shown.state, shown.position),
        &(
            now.revision,
            now.state,
            now.decided.as_ref().map(|it| it.position),
        ),
    )?;
    Ok((id, now))
}

impl Decisions {
    /// The question needs no answer any more. Nobody is told, because nobody was
    /// told of an answer. An agent can't ask it again.
    pub async fn drop(
        &self,
        _origin: &AppOrigin,
        shown: ShownDecision,
    ) -> Result<Versioned<Decision>, DecisionError> {
        self.write(move |tx| {
            let (id, now) = seen(tx, &shown)?;
            if now.state != DecisionState::Open {
                return Err(wrong_state());
            }
            let set = [
                ("state", DecisionState::Dropped.as_str().into()),
                // The user dropped it, so it does not come back with a thread.
                ("set_aside_seq", Value::NULL),
            ];
            let event = event(Actor::User, "decision.dropped", &now.project_id, &id)?;
            tx.append(event.row(change(&id, set)))?;
            versioned(tx, find(tx, &id)?)
        })
        .await
    }
}
