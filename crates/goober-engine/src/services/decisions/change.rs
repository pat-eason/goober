//! What the user does with a decision after they have seen it, beside choosing an
//! answer. Each command goes by all that was on the screen: the revision, what
//! had become of the question, and which answer was the user's.
//!
//! Each tells the agents in the transaction in which it changes something, and
//! only those that were told of an answer before. See [`tell`](super::tell).

use goober_protocol::decisions::{Decision, DecisionState};
use goober_protocol::decisions_change::{ChangeDecision, ShownDecision};
use goober_protocol::inbox::InboxKind;
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, Id, InboxKey, NewEvent, Value, WriteTx};

use super::answer::{change, event, goes_on, is_whole, who, wrong_state};
use super::own::{Choice, check_room};
use super::rows::{find, parse};
use super::tell::tell_how_it_is;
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
        &(now.revision, now.state, position(&now)),
    )?;
    Ok((id, now))
}

fn position(it: &Decision) -> Option<u32> {
    it.decided.map(|it| it.position)
}

/// Store it, tell the agents how it is then, and answer with that. `go_on_with`
/// is who replies.
fn done(
    tx: &mut WriteTx<'_>,
    id: &Id,
    event: NewEvent,
    go_on_with: Option<&Id>,
) -> Result<Versioned<Decision>, DecisionError> {
    tx.append(event)?;
    tell_how_it_is(tx, &find(tx, id)?, go_on_with)?;
    versioned(tx, find(tx, id)?)
}

impl Decisions {
    /// Another answer counts from now on. It stays decided, so it keeps
    /// everything else: its plan, and that it is set aside with its thread.
    ///
    /// If an agent is to go on, it is told the answer that counts then, also when
    /// that is the one that it knows. So the user can have it go on later too.
    pub async fn change(
        &self,
        _origin: &AppOrigin,
        params: ChangeDecision,
    ) -> Result<Versioned<Decision>, DecisionError> {
        let choice = Choice::new(params.position, params.own_text.as_deref())?;
        let agent = who(params.go_on_with.as_deref())?;
        let job = self.write(move |tx| {
            let id = parse(&params.decision_id)?;
            let now = find(tx, &id)?;
            check_project_open(tx, &now.project_id)?;
            let decided = DecisionState::Decided;
            same(
                Kind::Decision,
                &(params.revision, decided, Some(params.from), true),
                &(now.revision, now.state, position(&now), is_whole(&now)),
            )?;
            let chosen = choice.settle(tx, &id, &now)?;
            let place = goes_on(tx, &now, agent.as_ref())?;
            // The answer that counts already.
            if (chosen.revision, Some(chosen.position)) == (now.revision, position(&now)) {
                if place.is_some() {
                    tell_how_it_is(tx, &now, agent.as_ref())?;
                }
                return Ok((versioned(tx, find(tx, &id)?)?, place));
            }
            let row = change(
                &id,
                [
                    ("current_revision", i64::from(chosen.revision).into()),
                    ("decided_position", i64::from(chosen.position).into()),
                    ("decided_seq", Value::SEQ),
                ],
            );
            let event = event(Actor::User, "decision.changed", &now.project_id, &id)?
                .data("revision", i64::from(chosen.revision))
                .data("position", i64::from(chosen.position));
            // The version first: the decision points at it.
            let event = chosen.version.into_iter().fold(event, NewEvent::row);
            Ok((done(tx, &id, event.row(row), agent.as_ref())?, place))
        });
        let (done, place) = job.await?;
        self.start(place);
        Ok(done)
    }

    /// Ask the user again. No answer counts then until they give one.
    ///
    /// This is also how a question comes back that was dropped, by the user or
    /// with a thread that was let go. That thread stays as it is.
    pub async fn reopen(
        &self,
        _origin: &AppOrigin,
        shown: ShownDecision,
    ) -> Result<Versioned<Decision>, DecisionError> {
        self.write(move |tx| {
            let (id, now) = seen(tx, &shown)?;
            // With a text that was deleted there is nothing left to answer.
            if now.state == DecisionState::Open || !is_whole(&now) {
                return Err(wrong_state());
            }
            check_room(tx, &now.project_id)?;
            // It asks now, whatever was put off before it was answered.
            tx.stop_putting_off(&InboxKey {
                kind: InboxKind::DecisionOpen.as_str(),
                about: Some(id.clone()),
            })?;
            let row = change(
                &id,
                [
                    ("state", DecisionState::Open.as_str().into()),
                    ("decided_position", Value::NULL),
                    ("decided_seq", Value::NULL),
                    ("set_aside_seq", Value::NULL),
                ],
            );
            let event = event(Actor::User, "decision.reopened", &now.project_id, &id)?;
            done(tx, &id, event.row(row), None)
        })
        .await
    }

    /// The question needs no answer any more, whether it has one or not. An agent
    /// can't ask it again. What the answer was stays to be read.
    pub async fn drop(
        &self,
        _origin: &AppOrigin,
        shown: ShownDecision,
    ) -> Result<Versioned<Decision>, DecisionError> {
        self.write(move |tx| {
            let (id, now) = seen(tx, &shown)?;
            if now.state == DecisionState::Dropped {
                return Err(wrong_state());
            }
            let row = change(
                &id,
                [
                    ("state", DecisionState::Dropped.as_str().into()),
                    // The user dropped it, so it does not come back with a thread.
                    ("set_aside_seq", Value::NULL),
                ],
            );
            let event = event(Actor::User, "decision.dropped", &now.project_id, &id)?;
            done(tx, &id, event.row(row), None)
        })
        .await
    }
}
