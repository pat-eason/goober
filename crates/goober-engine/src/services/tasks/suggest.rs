//! Taking suggestions in: from the end of a message, and from an agent that has
//! compared the list with a conversation. Both have the same limits.
//!
//! A message is stored first and read afterwards, in a transaction of its own.
//! So whatever goes wrong here, what the agent said is there, and either all of
//! its suggestions are or none. An engine that ends between the two has the
//! message and no suggestions.

use std::collections::{HashMap, HashSet};

use goober_protocol::tasks::{SuggestionCounts, SuggestionKind, TaskState, TaskWriter};
use goober_protocol::threads::ThreadStatus;
use goober_store::{Actor, Id, NewEvent, RowChange, Value, WriteTx};
use goober_tasks::check::Change;
use goober_tasks::{Text, block, key, limits};

use super::edit::{Version, event, next_place};
use super::rows::project_is_open;
use super::{TASK, TaskError};
use crate::database::Database;
use crate::services::chat::Place;
use crate::services::chat::reading::{Written, was_read};
use crate::services::workspace::Rows;

/// Who suggests something, and where.
pub(super) struct Suggests {
    pub project: String,
    pub session: Id,
    pub thread: Option<Id>,
    pub agent: Id,
    /// None for an agent that has compared the list.
    pub message: Option<Id>,
}

/// Read the list at the end of a reply, if it has one. Never fails: that is no
/// reason to hold anything up, and the log says with a code that it went wrong.
pub(in crate::services) async fn collect(database: &Database, message: Id) {
    let done = database
        .run(move |store| store.write(move |tx| read(tx, &message)))
        .await;
    if let Err(err) = done {
        tracing::error!(code = err.code(), "suggestions of tasks were not read");
    }
}

fn read(tx: &mut WriteTx<'_>, message: &Id) -> Result<(), TaskError> {
    // All of it as the database has it now: the message may have been deleted,
    // the thread let go, or the setting turned off a moment ago.
    let found = tx.one(
        "SELECT c.body, s.project_id, m.session_id, m.thread_id, m.agent_id
         FROM message AS m
           JOIN session AS s ON s.id = m.session_id AND s.kind = 'chat'
           JOIN project AS p ON p.id = s.project_id AND p.tasks_suggest = 1
           JOIN content AS c ON c.id = m.body_content_id
           LEFT JOIN thread AS t ON t.id = m.thread_id
         WHERE m.id = ?1 AND m.kind = 'chat' AND m.author = 'agent' AND m.state = 'complete'
           AND m.end_code IS NULL AND m.note IS NULL AND coalesce(t.status, '') <> ?2
           AND NOT EXISTS (SELECT 1 FROM task_block WHERE message_id = m.id)",
        [message.as_str(), ThreadStatus::Discarded.as_str()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
            ))
        },
    )?;
    let Some((body, project, session, thread, agent)) = found else {
        return Ok(());
    };
    let Some(list) = block::read(&body) else {
        return Ok(());
    };
    if !project_is_open(tx, &project)? {
        return Ok(());
    }
    let from = Suggests {
        project,
        session: Id::parse(&session)?,
        thread: thread.as_deref().map(Id::parse).transpose()?,
        agent: Id::parse(&agent)?,
        message: Some(message.clone()),
    };
    let changes = list.tasks.into_iter().map(Change::Add).collect();
    let counts = store(tx, &from, changes, &HashMap::new())?;
    let counts = SuggestionCounts {
        skipped: count(list.skipped),
        over: counts.over + count(list.over),
        ..counts
    };
    #[cfg(feature = "test-providers")]
    break_down()?;
    tx.append(
        NewEvent::new(Actor::Agent, "tasks.collected", "message", message)
            .data("project_id", &Id::parse(&from.project)?)
            .data("session_id", &from.session)
            .data("thread_id", from.thread.as_ref())
            .row(RowChange::insert(
                "task_block",
                [("message_id", message.into())],
                [
                    ("suggested", i64::from(counts.suggested).into()),
                    ("repeated", i64::from(counts.repeated).into()),
                    ("skipped", i64::from(counts.skipped).into()),
                    ("over", i64::from(counts.over).into()),
                    ("created_seq", Value::SEQ),
                ],
            )),
    )?;
    Ok(())
}

pub(super) fn count(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

/// Store suggestions, as far as there is room and the project has not had the
/// same before. `shown` has the version of each task, by its number, that the
/// agent was shown.
pub(super) fn store(
    tx: &mut WriteTx<'_>,
    from: &Suggests,
    changes: Vec<Change>,
    shown: &HashMap<u32, u32>,
) -> Result<SuggestionCounts, TaskError> {
    let mut counts = SuggestionCounts::default();
    if changes.is_empty() {
        return Ok(counts);
    }
    let mut known = known(tx, &from.project)?;
    let waiting = tx.one(
        "SELECT count(*), count(*) FILTER (WHERE agent_id = ?2) FROM task
         WHERE project_id = ?1 AND state = 'suggested'",
        [from.project.as_str(), from.agent.as_str()],
        |row| Ok((row.get::<_, u32>(0)?, row.get::<_, u32>(1)?)),
    )?;
    let (waiting, own) = waiting.unwrap_or_default();
    let (waiting, own) = (waiting as usize, own as usize);
    let room = limits::WAITING.saturating_sub(waiting);
    let room = room.min(limits::WAITING_PER_AGENT.saturating_sub(own));
    for change in changes {
        let new = aim(tx, from, change, shown)?;
        let Some(new) = new else {
            counts.skipped += 1;
            continue;
        };
        if known.contains(&new.same_as()) {
            counts.repeated += 1;
        } else if counts.suggested as usize >= room {
            counts.over += 1;
        } else {
            known.insert(new.same_as());
            suggest(tx, from, new)?;
            counts.suggested += 1;
        }
    }
    Ok(counts)
}

/// A suggestion that can be stored.
struct New {
    kind: SuggestionKind,
    text: Text,
    /// The task that it is about, and the version that the agent was shown.
    target: Option<(String, u32)>,
    named_number: Option<u32>,
}

impl New {
    /// What makes another one the same. To drop a task twice is that whatever
    /// the reason is, as long as the task has not changed.
    fn same_as(&self) -> String {
        match (&self.kind, &self.target) {
            (SuggestionKind::Drop, Some((task, revision))) => gone(task, *revision),
            _ => self.text.key(),
        }
    }
}

fn gone(task: &str, revision: u32) -> String {
    format!("\n{task} {revision}")
}

/// Find the task that a change is about. One that is not open, or not in the plan
/// of this session any more, cannot be changed from here. So a new text for it is
/// a new task, which says so. None when nothing is left to suggest.
fn aim(
    db: &impl Rows,
    from: &Suggests,
    change: Change,
    shown: &HashMap<u32, u32>,
) -> Result<Option<New>, TaskError> {
    let (kind, number, text) = match change {
        Change::Add(text) => {
            return Ok(Some(New {
                kind: SuggestionKind::Add,
                text,
                target: None,
                named_number: None,
            }));
        }
        Change::Replace { number, text } => (SuggestionKind::Replace, number, text),
        Change::Drop { number, why } => {
            let text = Text {
                title: why,
                details: None,
                done_when: None,
            };
            (SuggestionKind::Drop, number, text)
        }
    };
    let open = db.one(
        "SELECT id FROM task WHERE project_id = ?1 AND number = ?2 AND state = 'open'
           AND plan_session_id = ?3",
        (&from.project, number, from.session.as_str()),
        |row| row.get::<_, String>(0),
    )?;
    let target = open.zip(shown.get(&number).copied());
    Ok(match (&target, kind) {
        (None, SuggestionKind::Drop) => None,
        (None, _) => Some(New {
            kind: SuggestionKind::Add,
            text,
            target: None,
            named_number: Some(number),
        }),
        (Some(_), kind) => Some(New {
            kind,
            text,
            target,
            named_number: None,
        }),
    })
}

/// What the project has or ever had, as [`New::same_as`] says it: so nothing
/// comes back that the user has skipped, changed or done.
fn known(db: &impl Rows, project: &str) -> Result<HashSet<String>, TaskError> {
    let said = db.rows(
        "SELECT title.body, details.body, acceptance.body
         FROM task AS t JOIN task_version AS v ON v.task_id = t.id
           JOIN content AS title ON title.id = v.title_content_id
           LEFT JOIN content AS details ON details.id = v.details_content_id
           LEFT JOIN content AS acceptance ON acceptance.id = v.acceptance_content_id
         WHERE t.project_id = ?1 AND t.suggestion_kind IS NOT 'drop'",
        [project],
        |row| {
            let text = |column| row.get::<_, Option<String>>(column);
            let title: String = row.get(0)?;
            Ok(key(&title, text(1)?.as_deref(), text(2)?.as_deref()))
        },
    )?;
    let dropped = db.rows(
        "SELECT replaces_task_id, replaces_revision FROM task
         WHERE project_id = ?1 AND suggestion_kind = 'drop'",
        [project],
        |row| Ok(gone(&row.get::<_, String>(0)?, row.get(1)?)),
    )?;
    Ok(said.into_iter().chain(dropped).collect())
}

fn suggest(tx: &mut WriteTx<'_>, from: &Suggests, new: New) -> Result<(), TaskError> {
    let (number, position) = next_place(tx, &from.project)?;
    let id = Id::new();
    let writer = match from.message {
        Some(_) => TaskWriter::Message,
        None => TaskWriter::Draft,
    };
    let version = Version {
        task: &id,
        revision: 1,
        title: tx.text(TASK, new.text.title),
        details: new.text.details.map(|it| tx.text(TASK, it)),
        done_when: new.text.done_when.map(|it| tx.text(TASK, it)),
        writer,
        agent: Some(&from.agent),
        message: from.message.as_ref(),
        session: Some(&from.session),
        thread: from.thread.as_ref(),
    };
    let version = version.row();
    let target = new.target.as_ref();
    let target_id = target.map(|(id, _)| Id::parse(id)).transpose()?;
    let revision = target.map(|(_, revision)| i64::from(*revision));
    let project = Id::parse(&from.project)?;
    // Whoever compares the list has read all of the conversation for it.
    let all = Place {
        session: from.session.clone(),
        thread: from.thread.clone(),
    };
    let after_reading = was_read(
        tx,
        match &from.message {
            Some(message) => Written::In(message),
            None => Written::From(&all),
        },
    )?;
    let row = RowChange::insert(
        "task",
        [("id", (&id).into())],
        [
            ("project_id", (&project).into()),
            ("number", number.into()),
            ("session_id", (&from.session).into()),
            ("thread_id", from.thread.as_ref().into()),
            // Also what comes from a thread is for the plan of the session.
            ("plan_session_id", (&from.session).into()),
            ("state", TaskState::Suggested.as_str().into()),
            (
                "added_by",
                match from.message {
                    Some(_) => "agent".into(),
                    None => "draft".into(),
                },
            ),
            ("agent_id", (&from.agent).into()),
            ("position", position.into()),
            ("current_revision", 1i64.into()),
            ("suggestion_kind", new.kind.as_str().into()),
            ("replaces_task_id", target_id.as_ref().into()),
            ("replaces_revision", revision.into()),
            ("named_number", new.named_number.map(i64::from).into()),
            ("after_reading", after_reading.into()),
            ("created_seq", Value::SEQ),
            ("updated_seq", Value::SEQ),
        ],
    );
    let event = event(Actor::Agent, "task.suggested", &from.project, &id)?
        .data("session_id", &from.session)
        .data("thread_id", from.thread.as_ref())
        .data("message_id", from.message.as_ref());
    tx.append(event.row(row).row(version))?;
    Ok(())
}

/// What a test makes go wrong in the middle of reading a message.
#[cfg(feature = "test-providers")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::services) enum Fault {
    None,
    Fail,
    Panic,
}

#[cfg(feature = "test-providers")]
static FAULT: std::sync::Mutex<Fault> = std::sync::Mutex::new(Fault::None);

#[cfg(feature = "test-providers")]
pub(in crate::services) fn set_fault(fault: Fault) {
    *FAULT.lock().expect("nothing panics with it") = fault;
}

#[cfg(feature = "test-providers")]
fn break_down() -> Result<(), TaskError> {
    let fault = *FAULT.lock().expect("nothing panics with it");
    fault.strike()
}

#[cfg(feature = "test-providers")]
impl Fault {
    pub(in crate::services) fn strike(self) -> Result<(), TaskError> {
        match self {
            Self::None => Ok(()),
            Self::Fail => Err(goober_store::StoreError::ReadExpired.into()),
            Self::Panic => panic!("as a test wants it"),
        }
    }
}
