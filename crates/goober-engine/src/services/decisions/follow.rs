//! What happens to decisions when the conversation they came from is let go or
//! deleted. All of it is done in the transaction of the command that does that.
//!
//! An open question goes with its conversation, because nobody has said anything
//! to it yet. What the user decided is the user's, so it stays. It repeats what
//! was deleted, and so does what the agents and builds were told of it. The
//! answer names each of these, as it does for everything else that was made from
//! a conversation.

use std::collections::BTreeSet;

use goober_protocol::chat::TextCopy;
use goober_protocol::decisions::DecisionState;
use goober_store::{Actor, ContentId, Id, StoreError, Value, WriteTx};
use serde_json::json;

use super::DecisionError;
use super::answer::{change, event, moved};
use crate::services::chat::purge_told;
use crate::services::review::briefs;
use crate::services::workspace::Rows;

/// Where decisions came from.
pub(in crate::services) enum Origin<'a> {
    Message(&'a Id),
    Session(&'a Id),
    /// Everything that a project ever had.
    Project(&'a Id),
}

impl Origin<'_> {
    /// The decisions `d` that say something of message, session or project
    /// `?1`, as a condition.
    ///
    /// Of a message it is what it asked. What it only told is found with
    /// [`TOLD_BY`]. A session has what was asked in it, unless every word of that
    /// is the user's own.
    fn filter(&self) -> &'static str {
        match self {
            Self::Message(_) => {
                "d.id IN (SELECT decision_id FROM decision_version WHERE source_message_id = ?1
                    UNION SELECT decision_id FROM decision_option WHERE source_message_id = ?1)"
            }
            Self::Session(_) => {
                "d.session_id = ?1 AND EXISTS (SELECT 1 FROM decision_version
                    WHERE decision_id = d.id AND written_by <> 'user')
                 OR d.id IN (SELECT o.decision_id FROM message AS m
                    JOIN decision_option AS o ON o.source_message_id = m.id
                    WHERE m.session_id = ?1)
                 OR d.id IN (SELECT v.decision_id FROM message AS m
                    JOIN decision_version AS v ON v.source_message_id = m.id
                    WHERE m.session_id = ?1)"
            }
            Self::Project(_) => "d.project_id = ?1",
        }
    }

    fn id(&self) -> &str {
        match self {
            Self::Message(id) | Self::Session(id) | Self::Project(id) => id.as_str(),
        }
    }
}

/// The decisions `d` that the message `?1` told the agents of, as a condition.
/// Nothing came from there: the message repeats what the decision says.
const TOLD_BY: &str = "d.id IN (SELECT decision_id FROM decision_told WHERE message_id = ?1)";

/// A decision that something is deleted of.
struct One {
    id: Id,
    is_open: bool,
    /// It goes in any case. What the user decided stays unless the copies go too,
    /// and so does what the deleted message only told of.
    goes: bool,
}

/// Decisions that something is deleted of.
pub(in crate::services) struct Concerned(Vec<One>);

impl Concerned {
    pub(in crate::services) fn all(&self) -> Vec<Id> {
        self.0.iter().map(|it| it.id.clone()).collect()
    }

    /// Those that go, and how many of them wait for the user.
    pub(in crate::services) fn going(&self, with_copies: bool) -> (Vec<Id>, u32) {
        let going = || self.0.iter().filter(|it| it.goes || with_copies);
        let open = going().filter(|it| it.is_open).count();
        let ids = going().map(|it| it.id.clone()).collect();
        (ids, u32::try_from(open).unwrap_or(u32::MAX))
    }
}

/// Also those that say nothing any more: what was made from them may.
pub(in crate::services) fn concerned(
    db: &impl Rows,
    of: &Origin<'_>,
) -> Result<Concerned, StoreError> {
    let from_there = of.filter();
    let told = match of {
        Origin::Message(_) => TOLD_BY,
        Origin::Session(_) | Origin::Project(_) => "0",
    };
    let sql = format!(
        "SELECT d.id, d.state, {from_there} FROM decision AS d
         WHERE ({from_there}) OR {told} ORDER BY d.number"
    );
    let rows = db.rows(&sql, [of.id()], |row| {
        let state: String = row.get(1)?;
        Ok((row.get::<_, String>(0)?, state, row.get::<_, bool>(2)?))
    })?;
    let rows = rows.into_iter().map(|(id, state, came_from_there)| {
        let state = DecisionState::from_name(&state);
        Ok(One {
            id: Id::parse(&id)?,
            is_open: state == Some(DecisionState::Open),
            goes: came_from_there && state != Some(DecisionState::Decided),
        })
    });
    Ok(Concerned(rows.collect::<Result<_, StoreError>>()?))
}

fn list(decisions: &[Id]) -> String {
    json!(decisions.iter().map(Id::as_str).collect::<Vec<_>>()).to_string()
}

/// The messages about these decisions that still say something. `but` is a
/// session whose messages are left out.
pub(in crate::services) fn told_of(
    db: &impl Rows,
    decisions: &[Id],
    but: Option<&Id>,
) -> Result<Vec<Id>, StoreError> {
    let ids = db.rows(
        "SELECT m.id FROM decision_told AS t JOIN message AS m ON m.id = t.message_id
           JOIN content AS c ON c.id = m.body_content_id
         WHERE t.decision_id IN (SELECT value FROM json_each(?1)) AND m.session_id IS NOT ?2
         ORDER BY m.created_seq",
        (list(decisions), but.map(Id::as_str)),
        |row| row.get::<_, String>(0),
    )?;
    ids.iter().map(|id| Id::parse(id)).collect()
}

/// Add to `texts` everything that these decisions say and ever said, to be
/// deleted, and with it what the agents were told of them. They have no answer to
/// give and none to get any more.
pub(in crate::services) fn forget(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    decisions: &[Id],
    texts: &mut BTreeSet<ContentId>,
) -> Result<(), DecisionError> {
    purge_told(tx, actor, &told_of(tx, decisions, None)?, texts)?;
    for decision in decisions {
        let own = tx.rows(
            "SELECT c.id FROM decision_version AS v JOIN content AS c
               ON c.id IN (v.question_content_id, v.why_content_id)
             WHERE v.decision_id = ?1
             UNION
             SELECT c.id FROM decision_option AS o JOIN content AS c ON c.id = o.text_content_id
             WHERE o.decision_id = ?1",
            [decision.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        if own.is_empty() {
            continue;
        }
        for text in own {
            texts.insert(ContentId::parse(&text)?);
        }
        let project = tx.one(
            "SELECT project_id FROM decision WHERE id = ?1",
            [decision.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        let Some(project) = project else {
            continue;
        };
        let set = [
            ("state", DecisionState::Dropped.as_str().into()),
            // It does not come back with its thread.
            ("set_aside_seq", Value::NULL),
        ];
        let event = event(actor, "decision.purged", &project, decision)?;
        tx.append(event.row(change(decision, set)))?;
    }
    Ok(())
}

/// What still repeats something of these decisions: those that are still there, and
/// the messages that told the agents. `but` is a session that is being deleted: what
/// is in it goes with it. For the instructions of runs see [`briefs`].
pub(in crate::services) fn copies(
    db: &impl Rows,
    of: &Concerned,
    but: Option<&Id>,
) -> Result<Vec<TextCopy>, StoreError> {
    let copy = |row: &goober_store::Row<'_>| {
        Ok(TextCopy {
            kind: row.get(0)?,
            id: row.get(1)?,
            session_id: row.get(2)?,
        })
    };
    let mut copies = db.rows(
        "SELECT iif(d.state = 'decided', 'decided', 'undecided'), d.id, d.session_id
         FROM decision AS d
         WHERE d.id IN (SELECT value FROM json_each(?1))
           AND (EXISTS (SELECT 1 FROM decision_version AS v JOIN content AS c
               ON c.id IN (v.question_content_id, v.why_content_id) WHERE v.decision_id = d.id)
             OR EXISTS (SELECT 1 FROM decision_option AS o JOIN content AS c
               ON c.id = o.text_content_id WHERE o.decision_id = d.id))
         ORDER BY d.created_seq",
        [list(&of.all())],
        copy,
    )?;
    copies.extend(db.rows(
        "SELECT m.kind, m.id, m.session_id FROM decision_told AS t
           JOIN message AS m ON m.id = t.message_id
           JOIN content AS c ON c.id = m.body_content_id
         WHERE t.decision_id IN (SELECT value FROM json_each(?1)) AND m.session_id IS NOT ?2
         ORDER BY m.created_seq",
        (list(&of.all()), but.map(Id::as_str)),
        copy,
    )?);
    Ok(copies)
}

/// The instructions of the runs that were given one of these decisions, or that wait
/// for one, each with the send that it is in.
pub(in crate::services) fn briefs(
    db: &impl Rows,
    of: &Concerned,
) -> Result<Vec<(TextCopy, Option<String>)>, StoreError> {
    db.rows(
        concat!(
            "SELECT DISTINCT b.run_id, b.session_id, b.send_id FROM decision_asked AS g
               JOIN ",
            briefs!(),
            " AS b ON b.run_id = g.coding_run_id AND b.send_id IS g.send_id
               JOIN content AS c ON c.id = b.brief_content_id
             WHERE g.decision_id IN (SELECT value FROM json_each(?1)) ORDER BY b.created_seq"
        ),
        [list(&of.all())],
        |row| {
            let copy = TextCopy {
                kind: "brief".to_owned(),
                id: row.get(0)?,
                session_id: row.get(1)?,
            };
            Ok((copy, row.get(2)?))
        },
    )
}

/// What was said in a session is deleted, and its plan is over: whatever is still
/// in it is in no plan then. Returns how many stay in that way.
pub(in crate::services) fn plan_is_gone(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    session: &Id,
) -> Result<u32, StoreError> {
    let mut stay = 0;
    let decisions = tx.rows(
        "SELECT project_id, id, state <> 'dropped' FROM decision
         WHERE plan_session_id = ?1 ORDER BY number",
        [session.as_str()],
        |row| {
            let (project, id): (String, String) = (row.get(0)?, row.get(1)?);
            Ok((project, id, row.get::<_, bool>(2)?))
        },
    )?;
    for (project, decision, stays) in decisions {
        let decision = Id::parse(&decision)?;
        stay += u32::from(stays);
        tx.append(moved(
            actor,
            &project,
            &decision,
            Some(session.as_str()),
            None,
        )?)?;
    }
    Ok(stay)
}

/// A thread was let go: its open questions are dropped, and what was decided in
/// it is kept from builds, until the user has the thread back or wants it. Also
/// what is in another plan by now, because what it says is still what was let
/// go.
pub(in crate::services) fn thread_let_go(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    thread: &Id,
) -> Result<(), StoreError> {
    let of = "d.state IN ('open', 'decided') AND d.set_aside_seq IS NULL";
    for (project, decision, state) in of_thread(tx, thread, of)? {
        let mut set = vec![("set_aside_seq", Value::SEQ)];
        let kind = match state {
            DecisionState::Open => {
                set.push(("state", DecisionState::Dropped.as_str().into()));
                "decision.dropped"
            }
            _ => "decision.set_aside",
        };
        let event = event(actor, kind, &project, &decision)?.data("thread_id", thread);
        tx.append(event.row(change(&decision, set)))?;
    }
    Ok(())
}

/// The thread is open again, and so is every question that went with it.
pub(in crate::services) fn thread_back(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    thread: &Id,
) -> Result<(), StoreError> {
    for (project, decision, state) in of_thread(tx, thread, "d.set_aside_seq IS NOT NULL")? {
        let mut set = vec![("set_aside_seq", Value::NULL)];
        if state == DecisionState::Dropped {
            set.push(("state", DecisionState::Open.as_str().into()));
        }
        let event = event(actor, "decision.restored", &project, &decision)?;
        let event = event.data("thread_id", thread);
        tx.append(event.row(change(&decision, set)))?;
    }
    Ok(())
}

/// The decisions that were asked in a thread, or in one that had come back to
/// it: the project, the decision and its state.
fn of_thread(
    db: &impl Rows,
    thread: &Id,
    and: &str,
) -> Result<Vec<(String, Id, DecisionState)>, StoreError> {
    let sql = format!(
        "WITH RECURSIVE came (id) AS (
           SELECT ?1
           UNION
           SELECT m.source_thread_id FROM came JOIN thread AS t ON t.id = came.id
             JOIN message AS m ON m.session_id = t.session_id AND m.thread_id = t.id
           WHERE m.source_thread_id IS NOT NULL
         )
         SELECT d.project_id, d.id, d.state FROM decision AS d
         WHERE d.thread_id IN (SELECT id FROM came) AND {and} ORDER BY d.number"
    );
    let rows = db.rows(&sql, [thread.as_str()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let rows = rows.into_iter().map(|(project, id, state)| {
        // The schema allows no other, and nothing is done to a later one.
        let state = DecisionState::from_name(&state).unwrap_or(DecisionState::Decided);
        Ok((project, Id::parse(&id)?, state))
    });
    rows.collect()
}
