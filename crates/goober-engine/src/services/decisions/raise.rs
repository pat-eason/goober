//! Taking questions in: from the end of a message, and from whoever acts for the
//! user or is connected to Goober. All of them have the same limits.
//!
//! A message is stored first and read afterwards, in a transaction of its own.
//! So whatever goes wrong here, what the agent said is there, and either all of
//! its question is or nothing. An engine that ends between the two has the
//! message and no question.

use goober_protocol::decisions::{DecisionOutcome, DecisionState, DecisionWriterKind};
use goober_protocol::threads::ThreadStatus;
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use goober_tasks::decisions::{self, Block, Found, key};
use goober_tasks::limits;

use super::version::{By, Line, Opinion, Version};
use super::{DECISION, DecisionError};
use crate::database::Database;
use crate::services::chat::reading::{Written, was_read};
#[cfg(feature = "test-providers")]
use crate::services::tasks::Fault;
use crate::services::tasks::project_is_open;
use crate::services::workspace::Rows;

/// Whose words they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Writer {
    /// Who has the app in front of them. See [`Decisions::add`](super::Decisions::add).
    User,
    /// With the message that has them.
    Agent {
        id: Id,
        message: Id,
    },
    Assistant,
    /// With its pairing.
    Outside(Id),
}

impl Writer {
    fn kind(&self) -> &'static str {
        self.by().kind.as_str()
    }

    fn agent(&self) -> Option<&Id> {
        match self {
            Self::Agent { id, .. } => Some(id),
            Self::User | Self::Assistant | Self::Outside(_) => None,
        }
    }

    fn message(&self) -> Option<&Id> {
        match self {
            Self::Agent { message, .. } => Some(message),
            Self::User | Self::Assistant | Self::Outside(_) => None,
        }
    }

    fn pairing(&self) -> Option<&Id> {
        match self {
            Self::Outside(pairing) => Some(pairing),
            Self::User | Self::Agent { .. } | Self::Assistant => None,
        }
    }

    /// As it is stored with each text.
    fn by(&self) -> By {
        By {
            kind: match self {
                Self::User => DecisionWriterKind::User,
                Self::Agent { .. } => DecisionWriterKind::Agent,
                Self::Assistant => DecisionWriterKind::Assistant,
                Self::Outside(_) => DecisionWriterKind::Outside,
            },
            agent: self.agent().cloned(),
            pairing: self.pairing().cloned(),
            message: self.message().cloned(),
        }
    }

    fn actor(&self) -> Actor {
        match self {
            Self::User => Actor::User,
            Self::Agent { .. } => Actor::Agent,
            Self::Assistant => Actor::Assistant,
            Self::Outside(_) => Actor::Mcp,
        }
    }
}

/// Who asks, and where.
pub(super) struct Asks {
    pub project: String,
    /// None for a question that belongs to no conversation. It is in no plan
    /// then.
    pub session: Option<Id>,
    pub thread: Option<Id>,
    pub writer: Writer,
}

/// The part of a reply that can speak to other agents. In a question they are only
/// named, as whose idea an answer is, and that is no reason for a reply that the
/// user pays for. The reply has not been stored yet, so nothing may go wrong here.
pub(in crate::services) fn spoken(reply: &str) -> &str {
    std::panic::catch_unwind(|| decisions::before(reply)).unwrap_or(reply)
}

/// Read the question at the end of a reply, if it has one. Never fails: that is
/// no reason to hold anything up, and the log says with a code that it went
/// wrong.
pub(in crate::services) async fn collect(database: &Database, message: Id) {
    let done = database
        .run(move |store| store.write(move |tx| read(tx, &message)))
        .await;
    if let Err(err) = done {
        tracing::error!(code = err.code(), "a question to the user was not read");
    }
}

fn read(tx: &mut WriteTx<'_>, message: &Id) -> Result<(), DecisionError> {
    // All of it as the database has it now: the message may have been deleted,
    // the thread let go, or the setting turned off a moment ago.
    let found = tx.one(
        "SELECT c.body, s.project_id, m.session_id, m.thread_id, m.agent_id, p.tasks_suggest,
           p.decisions_suggest
         FROM message AS m
           JOIN session AS s ON s.id = m.session_id AND s.kind = 'chat'
           JOIN project AS p ON p.id = s.project_id
           JOIN content AS c ON c.id = m.body_content_id
           LEFT JOIN thread AS t ON t.id = m.thread_id
         WHERE m.id = ?1 AND m.kind = 'chat' AND m.author = 'agent' AND m.state = 'complete'
           AND m.end_code IS NULL AND m.note IS NULL AND coalesce(t.status, '') <> ?2
           AND NOT EXISTS (SELECT 1 FROM decision_block WHERE message_id = m.id)",
        [message.as_str(), ThreadStatus::Discarded.as_str()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, bool>(5)?,
                row.get::<_, bool>(6)?,
            ))
        },
    )?;
    let Some((body, project, session, thread, agent, tasks, decisions)) = found else {
        return Ok(());
    };
    let Some(found) = decisions::read(&body) else {
        return Ok(());
    };
    // A list of tasks that was not read because of the question has to be told
    // of, also where nobody is asked for questions.
    if !(decisions || tasks && found == Found::TwoKinds) || !project_is_open(tx, &project)? {
        return Ok(());
    }
    let asks = Asks {
        project,
        session: Some(Id::parse(&session)?),
        thread: thread.as_deref().map(Id::parse).transpose()?,
        writer: Writer::Agent {
            id: Id::parse(&agent)?,
            message: message.clone(),
        },
    };
    let (outcome, decision) = match found {
        Found::TwoKinds => (DecisionOutcome::TwoKinds, None),
        Found::Unreadable => (DecisionOutcome::Unreadable, None),
        Found::Block(block) => match named(tx, &session, &block)? {
            Some(named) => raise(tx, &asks, block, &named)?,
            None => (DecisionOutcome::Unreadable, None),
        },
    };
    #[cfg(feature = "test-providers")]
    break_down()?;
    tx.append(
        NewEvent::new(Actor::Agent, "decisions.collected", "message", message)
            .data("project_id", &Id::parse(&asks.project)?)
            .data("session_id", asks.session.as_ref())
            .data("thread_id", asks.thread.as_ref())
            .data("decision_id", decision.as_ref())
            .row(RowChange::insert(
                "decision_block",
                [("message_id", message.into())],
                [
                    ("outcome", outcome.as_str().into()),
                    ("decision_id", decision.as_ref().into()),
                    ("created_seq", Value::SEQ),
                ],
            )),
    )?;
    Ok(())
}

/// The agents that a question names, for each of its answers. None when it names
/// somebody who is not an agent of the session: the user, or nobody at all. Then
/// the line is not in the form.
pub(super) fn named(
    db: &impl Rows,
    session: &str,
    block: &Block,
) -> Result<Option<Vec<Option<Id>>>, StoreError> {
    let mut all = Vec::new();
    for answer in &block.answers {
        let Some(by) = &answer.by else {
            all.push(None);
            continue;
        };
        // An archived agent has no handle of its own any more. One that is here
        // now is meant before it.
        let agent = db.one(
            "SELECT a.id FROM session_agent AS h JOIN agent AS a ON a.id = h.agent_id
               LEFT JOIN content AS c ON c.id = a.handle_content_id
             WHERE h.session_id = ?1 AND coalesce(a.handle, c.body) = ?2 COLLATE NOCASE
             ORDER BY a.archived, h.position LIMIT 1",
            [session, by],
            |row| row.get::<_, String>(0),
        )?;
        match agent {
            Some(agent) => all.push(Some(Id::parse(&agent)?)),
            None => return Ok(None),
        }
    }
    Ok(Some(all))
}

/// Store a question, unless the project had it before or there is no room for
/// it. `named` is for each answer whose idea the writer says it is.
pub(super) fn raise(
    tx: &mut WriteTx<'_>,
    asks: &Asks,
    block: Block,
    named: &[Option<Id>],
) -> Result<(DecisionOutcome, Option<Id>), DecisionError> {
    if let Some(known) = known(tx, &asks.project, &block.question, None)? {
        return Ok((DecisionOutcome::Repeated, Some(known)));
    }
    if let Some(full) = full(tx, asks)? {
        return Ok((full, None));
    }
    Ok((
        DecisionOutcome::Raised,
        Some(insert(tx, asks, block, named)?),
    ))
}

/// The decision that asks or ever asked the same, whatever became of it. So
/// nothing comes back that the user has decided or dropped. What was deleted
/// cannot be compared any more. `but` is one that is left out.
pub(super) fn known(
    db: &impl Rows,
    project: &str,
    question: &str,
    but: Option<&Id>,
) -> Result<Option<Id>, StoreError> {
    let asked = db.rows(
        "SELECT d.id, c.body FROM decision AS d
           JOIN decision_version AS v ON v.decision_id = d.id
           JOIN content AS c ON c.id = v.question_content_id
         WHERE d.project_id = ?1 AND d.id IS NOT ?2 ORDER BY d.number, v.revision",
        (project, but.map(Id::as_str)),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let new = key(question);
    let same = asked.into_iter().find(|(_, text)| key(text) == new);
    same.map(|(id, _)| Id::parse(&id)).transpose()
}

/// Which limit has no room for one more.
fn full(db: &impl Rows, asks: &Asks) -> Result<Option<DecisionOutcome>, StoreError> {
    let (agent, pairing) = (asks.writer.agent(), asks.writer.pairing());
    let counts = db.one(
        "SELECT count(*) FILTER (WHERE d.state = ?5),
           count(*) FILTER (WHERE d.state = ?5 AND own),
           count(*) FILTER (WHERE own AND d.created_seq > coalesce((
             SELECT max(m.created_seq) FROM message AS m JOIN session AS s ON s.id = m.session_id
             WHERE s.project_id = ?1 AND s.kind = 'chat' AND m.author = 'user'
               AND m.via IS NULL AND m.kind IN ('chat', 'review')), 0))
         FROM (SELECT *, raised_by = ?2 AND agent_id IS ?3 AND pairing_id IS ?4 AS own
           FROM decision WHERE project_id = ?1) AS d",
        (
            &asks.project,
            asks.writer.kind(),
            agent.map(Id::as_str),
            pairing.map(Id::as_str),
            DecisionState::Open.as_str(),
        ),
        |row| {
            let (open, own): (u32, u32) = (row.get(0)?, row.get(1)?);
            Ok((open, own, row.get::<_, u32>(2)?))
        },
    )?;
    let (open, own, in_a_row) = counts.unwrap_or_default();
    Ok(if open as usize >= limits::OPEN {
        Some(DecisionOutcome::ProjectFull)
    } else if own as usize >= limits::OPEN_PER_AGENT {
        Some(DecisionOutcome::AgentFull)
    } else if in_a_row as usize >= limits::RAISED_IN_A_ROW {
        Some(DecisionOutcome::AgentWaits)
    } else {
        None
    })
}

/// Store a question. The caller has made sure that there is room for it.
pub(super) fn insert(
    tx: &mut WriteTx<'_>,
    asks: &Asks,
    block: Block,
    named: &[Option<Id>],
) -> Result<Id, StoreError> {
    let last = tx.one(
        "SELECT coalesce(max(number), 0) FROM decision WHERE project_id = ?1",
        [&asks.project],
        |row| row.get::<_, i64>(0),
    )?;
    let number = last.unwrap_or(0) + 1;
    let (id, project) = (Id::new(), Id::parse(&asks.project)?);
    let writer = &asks.writer;
    let after_reading = match writer.message() {
        Some(message) => was_read(tx, Written::In(message))?,
        None => false,
    };
    let revision = 1u32;
    let decision = RowChange::insert(
        "decision",
        [("id", (&id).into())],
        [
            ("project_id", (&project).into()),
            ("number", number.into()),
            ("session_id", asks.session.as_ref().into()),
            ("thread_id", asks.thread.as_ref().into()),
            // Also what comes from a thread is for the plan of the session.
            ("plan_session_id", asks.session.as_ref().into()),
            ("state", DecisionState::Open.as_str().into()),
            ("raised_by", writer.kind().into()),
            ("agent_id", writer.agent().into()),
            ("pairing_id", writer.pairing().into()),
            ("source_message_id", writer.message().into()),
            ("after_reading", after_reading.into()),
            ("current_revision", i64::from(revision).into()),
            ("created_seq", Value::SEQ),
            ("updated_seq", Value::SEQ),
        ],
    );
    let question = Line::new(tx, block.question, writer.by());
    let mut answers = Vec::new();
    for (answer, named) in block.answers.into_iter().zip(named) {
        // Who names themselves says nothing by it.
        let named = named
            .as_ref()
            .filter(|named| Some(*named) != writer.agent());
        answers.push(Line {
            named: named.cloned(),
            ..Line::new(tx, answer.text, writer.by())
        });
    }
    let opinion = block.opinion.map(|it| Opinion {
        take: u32::try_from(it.take).unwrap_or(u32::MAX),
        why: Some(tx.text(DECISION, it.why)),
    });
    let version = Version {
        question,
        answers,
        opinion,
    };
    let event = NewEvent::new(writer.actor(), "decision.raised", "decision", &id)
        .data("project_id", &project)
        .data("session_id", asks.session.as_ref())
        .data("thread_id", asks.thread.as_ref())
        .data("message_id", writer.message())
        .row(decision);
    let rows = version.rows(&id, revision).into_iter();
    tx.append(rows.fold(event, NewEvent::row))?;
    Ok(id)
}

#[cfg(feature = "test-providers")]
static FAULT: std::sync::Mutex<Fault> = std::sync::Mutex::new(Fault::None);

/// What a test makes go wrong in the middle of reading a message.
#[cfg(feature = "test-providers")]
pub(in crate::services) fn set_fault(fault: Fault) {
    *FAULT.lock().expect("nothing panics with it") = fault;
}

#[cfg(feature = "test-providers")]
fn break_down() -> Result<(), DecisionError> {
    let fault = *FAULT.lock().expect("nothing panics with it");
    fault.strike()
}
