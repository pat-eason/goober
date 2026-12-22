//! What the agents are told of a decision, and what they are not told any more.
//!
//! There is one rule for every command, and for a session that is opened again:
//! compare what the agents of the conversation know with how the decision is now.
//! If that is the same, they are told nothing. If not, a message that still waits
//! is taken back, because it is about something that is over, and one message says
//! how it is now. So nobody ever has two answers that both seem to count, however
//! often the user changes their mind before somebody reads it.
//!
//! What agents know is the last message that got its place. One that never heard
//! of an answer is not told that it no longer counts.

use goober_protocol::decisions::{Decision, DecisionSaid, DecisionState};
use goober_protocol::workspace::SessionState;
use goober_store::{Id, StoreError, WriteTx};

use super::DecisionError;
use super::answer::{is_whole, open_place};
use super::rows::find;
use crate::services::chat::told::{Tells, take_back, tell};
use crate::services::chat::{ChatError, Place, can_go_on};
use crate::services::threads::session_state;
use crate::services::workspace::Rows;

/// Whether what `t` of `decision_told` says is how its decision `d` is now, as 1
/// or 0. For an answer it goes by the texts and not by the numbers: an answer can
/// be the same in a later revision, and at another place.
pub(super) const STILL_TRUE: &str = "
    CASE d.state
      WHEN 'open' THEN t.said = 'reopened'
      WHEN 'dropped' THEN t.said = 'dropped'
      ELSE t.said IN ('decided', 'changed') AND EXISTS (
        SELECT 1 FROM decision_version AS then_q
          JOIN decision_option AS then_a ON then_a.decision_id = then_q.decision_id
            AND then_a.revision = then_q.revision AND then_a.position = t.position
          JOIN decision_version AS now_q ON now_q.decision_id = d.id
            AND now_q.revision = d.current_revision
            AND now_q.question_content_id = then_q.question_content_id
          JOIN decision_option AS now_a ON now_a.decision_id = d.id
            AND now_a.revision = d.current_revision AND now_a.position = d.decided_position
            AND now_a.text_content_id = then_a.text_content_id
        WHERE then_q.decision_id = t.decision_id AND then_q.revision = t.revision)
    END";

/// A message about a decision that was stored before.
struct Earlier {
    id: Id,
    place: Place,
    said: DecisionSaid,
    /// It is in the conversation, so whoever takes part there knows it.
    is_heard: bool,
    /// It has no place yet. One that the user has deleted before it got one waits
    /// no longer, and was heard by nobody.
    waits: bool,
    is_true: bool,
    /// Who is to reply to it.
    for_whom: Option<Id>,
}

fn earlier(db: &impl Rows, decision: &Id) -> Result<Vec<Earlier>, StoreError> {
    let rows = db.rows(
        &format!(
            "SELECT t.message_id, m.session_id, m.thread_id, t.said, m.placed_seq IS NOT NULL,
               m.placed_seq IS NULL AND m.purged = 0, {STILL_TRUE},
               (SELECT agent_id FROM message_recipient WHERE message_id = t.message_id
                ORDER BY position LIMIT 1)
             FROM decision_told AS t JOIN decision AS d ON d.id = t.decision_id
               JOIN message AS m ON m.id = t.message_id
             WHERE t.decision_id = ?1 ORDER BY t.created_seq"
        ),
        [decision.as_str()],
        |row| {
            let place = (row.get::<_, String>(1)?, row.get::<_, Option<String>>(2)?);
            let said: String = row.get(3)?;
            let is = (row.get(4)?, row.get(5)?, row.get(6)?);
            let for_whom = row.get::<_, Option<String>>(7)?;
            Ok((row.get::<_, String>(0)?, place, said, is, for_whom))
        },
    )?;
    let rows = rows.into_iter().map(|(id, place, said, is, for_whom)| {
        let (is_heard, waits, is_true) = is;
        Ok(Earlier {
            id: Id::parse(&id)?,
            place: Place::stored(&place.0, place.1.as_deref())?,
            // The schema allows no other.
            said: DecisionSaid::from_name(&said).unwrap_or(DecisionSaid::Reopened),
            is_heard,
            waits,
            is_true,
            for_whom: for_whom.as_deref().map(Id::parse).transpose()?,
        })
    });
    rows.collect()
}

/// What there is to say to somebody who has heard `before`. None when that is
/// nothing.
fn news(now: DecisionState, before: Option<&Earlier>) -> Option<DecisionSaid> {
    use DecisionSaid::{Changed, Decided, Dropped, Reopened};

    match (now, before.map(|it| (it.said, it.is_true))) {
        (DecisionState::Decided, Some((Decided | Changed, false))) => Some(Changed),
        // One that is known is only said again to go on with it.
        (DecisionState::Decided, _) => Some(Decided),
        (DecisionState::Open, Some((Decided | Changed | Dropped, _))) => Some(Reopened),
        (DecisionState::Dropped, Some((Decided | Changed | Reopened, _))) => Some(Dropped),
        (DecisionState::Open | DecisionState::Dropped, _) => None,
    }
}

/// Tell the agents how a decision is now, unless they know. `it` is what the
/// command has made of it, and this is in the same transaction: there is both or
/// neither.
///
/// `go_on_with` is who replies, as the user has chosen it. Whoever was to reply to
/// a message that is taken back replies to the new one, as long as there is an
/// answer to go on with.
pub(super) fn tell_how_it_is(
    tx: &mut WriteTx<'_>,
    it: &Decision,
    go_on_with: Option<&Id>,
) -> Result<(), DecisionError> {
    let id = Id::parse(&it.id)?;
    let all = earlier(tx, &id)?;
    let last = all.iter().rfind(|it| it.is_heard || it.waits);
    if go_on_with.is_none() && last.is_some_and(|it| it.is_true) {
        return Ok(());
    }
    let waiting = || all.iter().filter(|it| it.waits);
    let back: Vec<_> = waiting()
        .map(|it| (it.id.clone(), it.place.clone()))
        .collect();
    take_back(tx, &back)?;

    let heard = all.iter().rfind(|it| it.is_heard);
    let knows = heard.is_some_and(|it| it.is_true);
    let mut for_whom = go_on_with.cloned();
    let Some(place) = open_place(tx, it)? else {
        return Ok(());
    };
    if for_whom.is_none() && it.state == DecisionState::Decided {
        for old in waiting().filter(|old| old.place == place) {
            if let Some(agent) = &old.for_whom
                && can_reply(tx, &place, agent)?
            {
                for_whom = Some(agent.clone());
            }
        }
    }
    if (knows && for_whom.is_none()) || !is_whole(it) || !is_open(tx, &place)? {
        return Ok(());
    }
    let Some(said) = news(it.state, heard) else {
        return Ok(());
    };
    let position = match said {
        DecisionSaid::Decided | DecisionSaid::Changed => it.decided.map(|it| it.position),
        DecisionSaid::Reopened | DecisionSaid::Dropped => None,
    };
    let tells = Tells {
        decision: &id,
        revision: it.revision,
        said,
        position,
    };
    tell(tx, &place, &tells, for_whom.as_ref())?;
    Ok(())
}

fn can_reply(db: &impl Rows, place: &Place, agent: &Id) -> Result<bool, StoreError> {
    match can_go_on(db, place, agent) {
        Ok(()) => Ok(true),
        Err(ChatError::Refused(_)) => Ok(false),
        Err(ChatError::Store(err)) => Err(err),
    }
}

fn is_open(db: &impl Rows, place: &Place) -> Result<bool, DecisionError> {
    Ok(session_state(db, &place.session)? == SessionState::Open)
}

/// Tell the agents of a session what they could not be told when the user did it,
/// each decision once and in the order in which that was: when the session is
/// opened again, or a thread in it that was let go.
pub(in crate::services) fn deliver(
    tx: &mut WriteTx<'_>,
    session: &Id,
) -> Result<(), DecisionError> {
    if session_state(tx, session)? != SessionState::Open {
        return Ok(());
    }
    // A thread can have gone to another session, so it is not enough to look at
    // those that were asked here. If the user has deleted what told of the answer
    // that counts now, nobody is told again, also when nobody had read it.
    let untold = tx.query(
        &format!(
            "SELECT d.id FROM decision AS d
             WHERE d.project_id = (SELECT project_id FROM session WHERE id = ?1)
               AND d.session_id IS NOT NULL
               AND CASE WHEN EXISTS (SELECT 1 FROM decision_told WHERE decision_id = d.id)
                 THEN NOT (SELECT {STILL_TRUE}
                       AND (m.placed_seq IS NOT NULL OR t.created_seq > coalesce(d.decided_seq, 0))
                     FROM decision_told AS t JOIN message AS m ON m.id = t.message_id
                     WHERE t.decision_id = d.id ORDER BY t.created_seq DESC LIMIT 1)
                 ELSE d.state = 'decided' END
             ORDER BY iif(d.state = 'decided', d.decided_seq, d.updated_seq)"
        ),
        [session.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    for id in untold {
        let it = find(tx, &Id::parse(&id)?)?;
        let place = open_place(tx, &it)?;
        if place.is_some_and(|place| place.session == *session) {
            tell_how_it_is(tx, &it, None)?;
        }
    }
    Ok(())
}
