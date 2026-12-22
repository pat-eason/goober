//! What the user does with a decision.
//!
//! Each command takes the origin of the app's own connection and looks at the
//! decision in the transaction in which it changes something. An answer goes by
//! everything that was on the screen: the revision, which never says anything
//! else than it did, and that all of its texts are still there.

use std::collections::HashSet;

use goober_protocol::decisions::{AnswerDecision, Decision, DecisionState, MoveDecision};
use goober_protocol::threads::ThreadStatus;
use goober_protocol::workspace::{SessionState, StoredText, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use super::own::Choice;
use super::rows::{find, parse};
use super::{DecisionError, Decisions};
use crate::bound::{Kind, same};
use crate::connection::AppOrigin;
use crate::services::chat::told::{Tells, tell};
use crate::services::chat::{Place, can_go_on};
use crate::services::tasks::{check_project_open, open_plan};
use crate::services::threads::session_state;
use crate::services::workspace::{Rows, versioned};

const USER: Actor = Actor::User;

/// An event about one decision. Says which project it is in, so that whoever
/// shows that one knows what to read again.
pub(super) fn event(
    actor: Actor,
    kind: &'static str,
    project: &str,
    decision: &Id,
) -> Result<NewEvent, StoreError> {
    let event = NewEvent::new(actor, kind, "decision", decision);
    Ok(event.data("project_id", &Id::parse(project)?))
}

/// Set columns of a decision, and say that it has changed.
pub(super) fn change(
    decision: &Id,
    set: impl IntoIterator<Item = (&'static str, Value)>,
) -> RowChange {
    let set = set.into_iter().chain([("updated_seq", Value::SEQ)]);
    RowChange::update("decision", [("id", decision.into())], set)
}

pub(super) fn wrong_state() -> DecisionError {
    DecisionError::refused(
        "decision_wrong_state",
        "that cannot be done with this decision now",
    )
}

/// Whether everything that a decision says can still be read.
pub(in crate::services) fn is_whole(it: &Decision) -> bool {
    let there = |text: &StoredText| matches!(text, StoredText::Text(_));
    let why = it.opinion.as_ref().and_then(|it| it.why.as_ref());
    there(&it.question) && it.answers.iter().all(|it| there(&it.text)) && why.is_none_or(there)
}

impl Decisions {
    /// Decide. The only place where that happens, for the page, the
    /// conversation and the inbox. An answer that the user wrote themselves is
    /// stored and chosen in one step, so there is never one that nobody chose.
    ///
    /// The agents of the conversation that asked are told, once, and nobody is
    /// asked to reply, unless the user has chosen who goes on.
    pub async fn answer(
        &self,
        _origin: &AppOrigin,
        params: AnswerDecision,
    ) -> Result<Versioned<Decision>, DecisionError> {
        let go_on_with = params.go_on_with.as_deref();
        let go_on_with = go_on_with.map(Id::parse).transpose();
        let go_on_with = go_on_with.map_err(|_| nobody_there())?;
        let choice = Choice::new(params.position, params.own_text.as_deref())?;
        let (done, place) = self
            .write(move |tx| {
                let id = parse(&params.decision_id)?;
                let now = find(tx, &id)?;
                check_project_open(tx, &now.project_id)?;
                let shown = (params.revision, DecisionState::Open, true);
                same(
                    Kind::Decision,
                    &shown,
                    &(now.revision, now.state, is_whole(&now)),
                )?;
                let chosen = choice.settle(tx, &id, &now)?;
                let row = change(
                    &id,
                    [
                        ("state", DecisionState::Decided.as_str().into()),
                        ("current_revision", i64::from(chosen.revision).into()),
                        ("decided_position", i64::from(chosen.position).into()),
                        ("decided_seq", Value::SEQ),
                    ],
                );
                let event = event(USER, "decision.decided", &now.project_id, &id)?
                    .data("revision", i64::from(chosen.revision))
                    .data("position", i64::from(chosen.position));
                // The version first: the decision points at it.
                let event = chosen.version.into_iter().fold(event, NewEvent::row);
                tx.append(event.row(row))?;

                let place = open_place(tx, &now)?;
                if let Some(agent) = &go_on_with {
                    let place = place.as_ref().ok_or_else(nobody_there)?;
                    can_go_on(tx, place, agent)?;
                }
                if let Some(place) = &place
                    && session_is_open(tx, place)?
                {
                    let tells = Tells {
                        decision: &id,
                        revision: chosen.revision,
                        position: chosen.position,
                    };
                    tell(tx, place, &tells, go_on_with.as_ref())?;
                }
                let done = versioned(tx, find(tx, &id)?)?;
                Ok((done, place.filter(|_| go_on_with.is_some())))
            })
            .await?;
        // Only then is there anything to reply to. What waits there for a reply
        // that the user has not asked for now stays where it is otherwise.
        if let Some(place) = place {
            self.chat.start(place);
        }
        Ok(done)
    }

    /// Put a decision into the plan of another session, or into none. Changes
    /// nothing of what it says, of where it was asked and of what builds were
    /// given.
    pub async fn move_to(
        &self,
        _origin: &AppOrigin,
        params: MoveDecision,
    ) -> Result<Versioned<Decision>, DecisionError> {
        self.write(move |tx| {
            let id = parse(&params.decision_id)?;
            let now = find(tx, &id)?;
            check_project_open(tx, &now.project_id)?;
            same(Kind::Decision, &params.revision, &now.revision)?;
            if now.state == DecisionState::Dropped {
                return Err(wrong_state());
            }
            if now.plan_session_id != params.from_session {
                return Err(DecisionError::refused(
                    "decision_moved",
                    "the decision is in another plan by now; look at it again",
                ));
            }
            if params.to_session != now.plan_session_id {
                let to = params.to_session.as_deref();
                let to = to
                    .map(|to| open_plan(tx, &now.project_id, to))
                    .transpose()?;
                let from = now.plan_session_id.as_deref();
                tx.append(moved(USER, &now.project_id, &id, from, to)?)?;
            }
            versioned(tx, find(tx, &id)?)
        })
        .await
    }

    /// Let builds have a decision again that was set aside with its thread. The
    /// thread stays let go.
    pub async fn restore(
        &self,
        _origin: &AppOrigin,
        id: String,
    ) -> Result<Versioned<Decision>, DecisionError> {
        self.write(move |tx| {
            let id = parse(&id)?;
            let now = find(tx, &id)?;
            check_project_open(tx, &now.project_id)?;
            match (now.state, now.set_aside) {
                (DecisionState::Decided, true) => {
                    let row = change(&id, [("set_aside_seq", Value::NULL)]);
                    let event = event(USER, "decision.restored", &now.project_id, &id)?;
                    tx.append(event.row(row))?;
                }
                (DecisionState::Decided, false) => {}
                _ => return Err(wrong_state()),
            }
            versioned(tx, find(tx, &id)?)
        })
        .await
    }
}

/// The decision is in another plan, or in none. Its `updated_seq` stays what it
/// is, because nothing that it says has changed.
pub(super) fn moved(
    actor: Actor,
    project: &str,
    decision: &Id,
    from: Option<&str>,
    to: Option<Id>,
) -> Result<NewEvent, StoreError> {
    let from = from.map(Id::parse).transpose()?;
    let row = RowChange::update(
        "decision",
        [("id", decision.into())],
        [("plan_session_id", to.as_ref().into())],
    );
    Ok(event(actor, "decision.moved", project, decision)?
        .data("from_session_id", from.as_ref())
        .data("to_session_id", to.as_ref())
        .row(row))
}

fn nobody_there() -> DecisionError {
    DecisionError::refused(
        "nobody_to_answer",
        "this agent cannot reply where the question was asked",
    )
}

/// Where the conversation goes on in which something was asked: the same line,
/// or the one that its thread came back to. None once the thread was let go.
pub(in crate::services) fn goes_on_in(
    db: &impl Rows,
    session: &str,
    thread: Option<&str>,
) -> Result<Option<Place>, StoreError> {
    let mut place = Place::stored(session, thread)?;
    let mut seen = HashSet::new();
    while let Some(thread) = &place.thread {
        let status = db.one(
            "SELECT status FROM thread WHERE id = ?1",
            [thread.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        match status.as_deref().and_then(ThreadStatus::from_name) {
            Some(ThreadStatus::Open | ThreadStatus::Parked) => return Ok(Some(place)),
            Some(ThreadStatus::Merged | ThreadStatus::HandedOff) => {}
            Some(ThreadStatus::Discarded) | None => return Ok(None),
        }
        let went = db.one(
            "SELECT session_id, thread_id FROM message
             WHERE source_thread_id = ?1 ORDER BY created_seq LIMIT 1",
            [thread.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )?;
        let went = went.map(|(session, thread)| Place::stored(&session, thread.as_deref()));
        let first_time = seen.insert(thread.clone());
        match went.transpose()? {
            Some(next) if first_time => place = next,
            _ => return Ok(None),
        }
    }
    Ok(Some(place))
}

/// The same for a decision. None also when it was not asked in a conversation.
fn open_place(db: &impl Rows, it: &Decision) -> Result<Option<Place>, StoreError> {
    match &it.session_id {
        Some(session) => goes_on_in(db, session, it.thread_id.as_deref()),
        None => Ok(None),
    }
}

fn session_is_open(db: &impl Rows, place: &Place) -> Result<bool, DecisionError> {
    Ok(session_state(db, &place.session)? == SessionState::Open)
}

/// Tell the agents of a session what was decided while they could not be told,
/// each once and in the order in which the user decided: when the session is
/// opened again, or a thread in it that was let go.
pub(in crate::services) fn deliver(
    tx: &mut WriteTx<'_>,
    session: &Id,
) -> Result<(), DecisionError> {
    if session_state(tx, session)? != SessionState::Open {
        return Ok(());
    }
    // A thread can have gone to another session, so it is not enough to look at
    // those that were asked here.
    let untold = tx.query(
        "SELECT d.id FROM decision AS d
         WHERE d.project_id = (SELECT project_id FROM session WHERE id = ?1)
           AND d.state = 'decided' AND d.session_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM decision_told AS t
             WHERE t.decision_id = d.id AND t.created_seq > d.decided_seq)
         ORDER BY d.decided_seq",
        [session.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    for id in untold {
        let id = Id::parse(&id)?;
        let it = find(tx, &id)?;
        let (Some(place), Some(decided), true) = (open_place(tx, &it)?, it.decided, is_whole(&it))
        else {
            continue;
        };
        if place.session == *session {
            let tells = Tells {
                decision: &id,
                revision: it.revision,
                position: decided.position,
            };
            tell(tx, &place, &tells, None)?;
        }
    }
    Ok(())
}
