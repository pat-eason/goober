//! Telling the agents of a conversation what the user has decided, and what of it
//! no longer counts. Which of these they are told, and when, is the business of
//! [`decisions`](crate::services::decisions).
//!
//! The message is Goober's and has no text of its own. It says which decision it
//! is about, in which version and with which answer, and what the agents read is
//! made from that by a template each time. So nobody has a copy of what an agent
//! wrote, and what is deleted from a decision is gone here too.
//!
//! It mentions nobody and starts nothing. Only when the user has chosen an agent
//! to go on, that one is written down as whom it is for, as with any message,
//! and has its turn like for any message. Without one it needs no turn: it takes
//! its place as soon as nobody is writing there.
//!
//! What has its place stays. What still waits can be taken back: nobody has read
//! it.

use std::collections::{BTreeSet, HashMap};

use goober_chat::context::Body;
use goober_chat::decision::{self, Decision, Said, Writer};
use goober_protocol::decisions::{
    DecisionNotice, DecisionSaid, DecisionWriter, DecisionWriterKind,
};
use goober_protocol::workspace::StoredText;
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx,
};
use serde_json::json;

use super::history::Place;
use super::names::Names;
use super::purge::message_purged;
use crate::services::decisions::{shown, writer};
use crate::services::workspace::{Rows, some_text};

/// The kind of such a message.
pub(super) const KIND: &str = "decision";

/// What the agents are told.
pub(in crate::services) struct Tells<'a> {
    pub decision: &'a Id,
    pub revision: u32,
    pub said: DecisionSaid,
    /// The answer that the user chose, when one counts.
    pub position: Option<u32>,
}

/// Store the message for it. `go_on_with` is who replies to it, and None for
/// nobody. Somebody is replying there only if [`Chat::start`](super::Chat::start)
/// is called after that.
pub(in crate::services) fn tell(
    tx: &mut WriteTx<'_>,
    place: &Place,
    tells: &Tells<'_>,
    go_on_with: Option<&Id>,
) -> Result<Id, StoreError> {
    let id = Id::new();
    let body = tx.text(ContentKind::MESSAGE, "");
    let mut event = NewEvent::new(Actor::System, "message.queued", "message", &id)
        .data("session_id", &place.session)
        .data("thread_id", place.thread.as_ref())
        .data("decision_id", tells.decision)
        .row(RowChange::insert(
            "message",
            [("id", (&id).into())],
            [
                ("session_id", (&place.session).into()),
                ("thread_id", place.thread.as_ref().into()),
                ("kind", KIND.into()),
                ("author", "system".into()),
                ("body_content_id", (&body).into()),
                ("state", "queued".into()),
                ("created_seq", Value::SEQ),
            ],
        ))
        .row(RowChange::insert(
            "decision_told",
            [("message_id", (&id).into())],
            [
                ("decision_id", tells.decision.into()),
                ("revision", i64::from(tells.revision).into()),
                ("said", tells.said.as_str().into()),
                ("position", tells.position.map(i64::from).into()),
                ("template", i64::from(decision::VERSION).into()),
                ("created_seq", Value::SEQ),
            ],
        ));
    if let Some(agent) = go_on_with {
        event = event.row(RowChange::insert(
            "message_recipient",
            [("message_id", (&id).into()), ("agent_id", agent.into())],
            [("position", 0i64.into())],
        ));
    }
    tx.append(event)?;
    place_all(tx, place)?;
    Ok(id)
}

/// Take messages back that wait for their place, each with the conversation that
/// it is for. What they tell is not true any more, and nobody has read it. They
/// are gone altogether then, like every message that is deleted before its turn,
/// and nothing says any more that they told somebody.
pub(in crate::services) fn take_back(
    tx: &mut WriteTx<'_>,
    messages: &[(Id, Place)],
) -> Result<(), StoreError> {
    let mut texts = Vec::new();
    for (message, place) in messages {
        let sql = "SELECT body_content_id FROM message WHERE id = ?1 AND placed_seq IS NULL";
        let body = tx.one(sql, [message.as_str()], |row| row.get::<_, String>(0))?;
        // One with a place is part of the conversation, and stays.
        let Some(body) = body else { continue };
        texts.push(ContentId::parse(&body)?);
        let told = RowChange::delete("decision_told", [("message_id", message.into())]);
        tx.append(message_purged(Actor::System, message, place).row(told))?;
    }
    if !texts.is_empty() {
        tx.purge(Actor::System, &texts)?;
    }
    Ok(())
}

/// Messages of a conversation that wait and need no turn, when nobody is writing
/// there. The last condition is for more.
const WAITING: &str = "
    SELECT m.id FROM message AS m JOIN content AS c ON c.id = m.body_content_id
    WHERE m.session_id = ?1 AND m.thread_id IS ?2 AND m.state = 'queued' AND m.placed_seq IS NULL
      AND m.kind = 'decision'
      AND NOT EXISTS (SELECT 1 FROM message_recipient WHERE message_id = m.id)
      AND NOT EXISTS (SELECT 1 FROM burst AS b WHERE b.session_id = m.session_id
        AND b.thread_id IS m.thread_id AND b.state IN ('running', 'waiting'))";

/// Give them their places. Nothing when somebody is writing: they have theirs
/// after that, in [`place_next`].
pub(in crate::services) fn place_all(
    tx: &mut WriteTx<'_>,
    place: &Place,
) -> Result<(), StoreError> {
    placed(tx, place, "")
}

/// The same for those that nothing waits in front of, so that everything has its
/// place in the order in which it was written.
pub(super) fn place_next(tx: &mut WriteTx<'_>, place: &Place) -> Result<(), StoreError> {
    let first = "
      AND NOT EXISTS (SELECT 1 FROM message AS o JOIN content AS t ON t.id = o.body_content_id
        WHERE o.session_id = m.session_id AND o.thread_id IS m.thread_id AND o.state = 'queued'
          AND o.placed_seq IS NULL AND o.created_seq < m.created_seq
          AND (o.kind <> 'decision'
            OR EXISTS (SELECT 1 FROM message_recipient WHERE message_id = o.id)))";
    placed(tx, place, first)
}

fn placed(tx: &mut WriteTx<'_>, place: &Place, and: &str) -> Result<(), StoreError> {
    let thread = place.thread.as_ref().map(Id::as_str);
    let waiting = tx.query(
        &format!("{WAITING} {and} ORDER BY m.created_seq"),
        (place.session.as_str(), thread),
        |row| row.get::<_, String>(0),
    )?;
    for id in waiting {
        let id = Id::parse(&id)?;
        let set = [("state", "complete".into()), ("placed_seq", Value::SEQ)];
        tx.append(
            NewEvent::new(Actor::System, "message.placed", "message", &id)
                .data("session_id", &place.session)
                .data("thread_id", place.thread.as_ref())
                .row(RowChange::update("message", [("id", (&id).into())], set)),
        )?;
    }
    Ok(())
}

/// The same everywhere, for an engine that starts. Nobody is writing then.
pub(super) fn place_everywhere(tx: &mut WriteTx<'_>) -> Result<(), StoreError> {
    let places = tx.query(
        "SELECT DISTINCT session_id, thread_id FROM message
         WHERE state = 'queued' AND kind = 'decision'",
        [],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    for (session, thread) in places {
        place_all(tx, &Place::stored(&session, thread.as_deref())?)?;
    }
    Ok(())
}

/// What a message tells, for the agents and for the app.
pub(super) struct Told {
    pub decision: Decision,
    pub notice: DecisionNotice,
}

/// What these messages tell, by their ids. One that is missing in the answer is
/// no such message, or was deleted.
///
/// The names are those that everybody had when the message was written. Whoever
/// asked may not take part in the session that it is in.
pub(super) fn read(db: &impl Rows, ids: &[String]) -> Result<HashMap<String, Told>, StoreError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = db.rows(
        "SELECT t.message_id, m.created_seq, t.template, d.id, d.number,
           v.question_content_id, q.body, v.written_by, v.agent_id, v.pairing_id,
           o.text_content_id, a.body, o.written_by, o.agent_id, o.pairing_id, t.said,
           (SELECT agent_id FROM message_recipient WHERE message_id = t.message_id
              ORDER BY position LIMIT 1)
         FROM json_each(?1) AS j JOIN decision_told AS t ON t.message_id = j.value
           JOIN message AS m ON m.id = t.message_id
           JOIN content AS own ON own.id = m.body_content_id
           JOIN decision AS d ON d.id = t.decision_id
           JOIN decision_version AS v ON v.decision_id = t.decision_id AND v.revision = t.revision
           LEFT JOIN decision_option AS o ON o.decision_id = t.decision_id
             AND o.revision = t.revision AND o.position = t.position
           LEFT JOIN content AS q ON q.id = v.question_content_id
           LEFT JOIN content AS a ON a.id = o.text_content_id",
        [json!(ids).to_string()],
        |row| {
            let at = (row.get::<_, i64>(1)?, row.get::<_, u32>(2)?);
            let said: String = row.get(15)?;
            let has_answer = row.get::<_, Option<String>>(10)?.is_some();
            let notice = DecisionNotice {
                decision_id: row.get(3)?,
                number: row.get(4)?,
                // The schema allows no other. This one makes nothing count.
                said: DecisionSaid::from_name(&said).unwrap_or(DecisionSaid::Reopened),
                question: some_text(row, 5, 6)?,
                asked_by: writer(row, 7)?,
                answer: has_answer.then(|| some_text(row, 10, 11)).transpose()?,
                answer_by: has_answer.then(|| writer(row, 12)).transpose()?,
                goes_on_with: row.get(16)?,
            };
            Ok((row.get::<_, String>(0)?, at, notice))
        },
    )?;
    let writers = rows
        .iter()
        .flat_map(|(_, _, it)| [Some(&it.asked_by), it.answer_by.as_ref()]);
    let writers = writers.flatten().filter_map(|it| it.agent_id.as_deref());
    let agents = writers.collect::<BTreeSet<_>>().into_iter().map(Id::parse);
    let names = Names::read(db, &agents.collect::<Result<Vec<_>, _>>()?)?;
    let told = rows.into_iter().map(|(id, (seq, version), notice)| {
        let answer = notice.answer_by.as_ref().zip(notice.answer.as_ref());
        let answer = answer.map(|(by, text)| quoted(&names, seq, by, text));
        let decision = Decision {
            version,
            number: notice.number,
            question: quoted(&names, seq, &notice.asked_by, &notice.question)?,
            said: match (notice.said, answer.transpose()?) {
                (DecisionSaid::Decided, Some((by, text))) => Said::Decided(by, text),
                (DecisionSaid::Changed, Some((by, text))) => Said::Changed(by, text),
                (DecisionSaid::Dropped, _) => Said::Dropped,
                // The schema has an answer for each of the others.
                _ => Said::Reopened,
            },
        };
        let notice = DecisionNotice {
            question: shown(notice.question),
            answer: notice.answer.map(shown),
            ..notice
        };
        Ok((id, Told { decision, notice }))
    });
    told.collect()
}

fn quoted(
    names: &Names,
    seq: i64,
    by: &DecisionWriter,
    text: &StoredText,
) -> Result<(Writer, Body), StoreError> {
    let writer = match (by.kind, &by.agent_id) {
        (DecisionWriterKind::User, _) => Writer::User,
        (DecisionWriterKind::Agent, Some(agent)) => {
            Writer::Agent(names.agent(&Id::parse(agent)?, seq))
        }
        (DecisionWriterKind::Assistant, _) => Writer::Assistant,
        // The schema allows no agent without an id. Whoever it was, it was not
        // the user.
        (DecisionWriterKind::Outside | DecisionWriterKind::Agent, _) => Writer::Outside,
    };
    let body = match text {
        StoredText::Text(text) => Body::Text(text.clone()),
        StoredText::Purged => Body::Purged,
    };
    Ok((writer, body))
}
