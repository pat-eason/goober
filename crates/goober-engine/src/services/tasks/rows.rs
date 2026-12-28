//! Reading tasks.

use std::collections::HashMap;

use goober_protocol::tasks::{
    CountTasks, ListPastTasks, ListTaskBlocks, ListTaskVersions, ListTasks, OutsideScope,
    PastState, PlanScope, SuggestedTask, Suggestion, SuggestionCounts, SuggestionKind,
    SuggestionTarget, Task, TaskBlock, TaskCounts, TaskElsewhere, TaskList, TaskSource, TaskState,
    TaskVersion, TaskWriter,
};
use goober_protocol::threads::ThreadStatus;
use goober_protocol::workspace::{Page, SessionState, StoredText, Versioned};
use goober_store::{Id, Row, StoreError};
use goober_text::{alike, visible};

use super::follow::{Origin, counts_of};
use super::{TaskError, Tasks, no_task};
use crate::services::threads::session_state;
use crate::services::workspace::{Rows, Window, some_text, text, versioned};

/// The columns of a version `v` and of where it came from, for [`says`].
const SAYS: &str = "
    v.revision, v.title_content_id, title.body, v.details_content_id, details.body,
    v.acceptance_content_id, acceptance.body, v.source_kind, v.agent_id, v.session_id,
    v.thread_id, v.source_message_id, coalesce(message.purged, 0)";

const SAYS_FROM: &str = "
    LEFT JOIN content AS title ON title.id = v.title_content_id
    LEFT JOIN content AS details ON details.id = v.details_content_id
    LEFT JOIN content AS acceptance ON acceptance.id = v.acceptance_content_id
    LEFT JOIN message ON message.id = v.source_message_id";

/// What a version says, and who wrote it.
struct Says {
    revision: u32,
    title: StoredText,
    details: Option<StoredText>,
    done_when: Option<StoredText>,
    has_hidden: bool,
    source: TaskSource,
}

fn says(row: &Row<'_>) -> rusqlite::Result<Says> {
    let mut hidden = false;
    // A title has one line. The others can have several.
    let mut shown = |text: StoredText, keep: &str| match text {
        StoredText::Text(text) => {
            hidden |= goober_text::hidden(&text).any(|(_, it)| !keep.contains(it));
            StoredText::Text(visible(&text, keep).into_owned())
        }
        StoredText::Purged => StoredText::Purged,
    };
    let writer: String = row.get(7)?;
    let title = shown(some_text(row, 1, 2)?, "");
    let details = text(row, 3, 4)?.map(|it| shown(it, "\n\t"));
    let done_when = text(row, 5, 6)?.map(|it| shown(it, "\n\t"));
    Ok(Says {
        revision: row.get(0)?,
        title,
        details,
        done_when,
        has_hidden: hidden,
        source: TaskSource {
            // The schema allows no other.
            kind: TaskWriter::from_name(&writer).unwrap_or(TaskWriter::User),
            agent_id: row.get(8)?,
            session_id: row.get(9)?,
            thread_id: row.get(10)?,
            message_id: row.get(11)?,
            message_purged: row.get(12)?,
        },
    })
}

/// How many columns [`SAYS`] has.
const AFTER: usize = 13;

fn task_sql(rest: &str) -> String {
    format!(
        "SELECT {SAYS}, t.id, t.project_id, t.number, t.state, t.session_id, t.thread_id,
           thread.status, t.set_aside_seq IS NOT NULL, t.suggestion_kind, t.replaces_task_id,
           target.number, t.replaces_revision, t.named_number,
           (SELECT json_group_array(d.depends_on_task_id ORDER BY other.position)
            FROM task_dep AS d JOIN task AS other ON other.id = d.depends_on_task_id
            WHERE d.task_id = t.id),
           made.ts, done.ts, t.updated_seq, t.plan_session_id,
           target.plan_session_id IS NOT t.plan_session_id,
           EXISTS (SELECT 1 FROM task AS named WHERE named.project_id = t.project_id
             AND named.number = t.named_number
             AND named.plan_session_id IS NOT t.plan_session_id),
           (SELECT json_group_array(json_array(other.id, other.number, other.state,
              other.plan_session_id) ORDER BY other.position)
            FROM task_dep AS d JOIN task AS other ON other.id = d.depends_on_task_id
            WHERE d.task_id = t.id AND other.plan_session_id IS NOT t.plan_session_id),
           t.after_reading
         FROM task AS t
           JOIN task_version AS v ON v.task_id = t.id AND v.revision = t.current_revision
           {SAYS_FROM}
           LEFT JOIN thread ON thread.id = t.thread_id
           LEFT JOIN task AS target ON target.id = t.replaces_task_id
           JOIN events AS made ON made.seq = t.created_seq
           LEFT JOIN events AS done ON done.seq = t.done_seq
         {rest}"
    )
}

/// With the number of the event that changed it last.
fn task(row: &Row<'_>) -> rusqlite::Result<(i64, Task)> {
    let says = says(row)?;
    let at = |column: usize| AFTER + column;
    let state: String = row.get(at(3))?;
    let thread: Option<String> = row.get(at(6))?;
    let kind: Option<String> = row.get(at(8))?;
    let target = match (row.get(at(9))?, row.get(at(10))?, row.get(at(11))?) {
        (Some(task_id), Some(number), Some(revision)) => Some(SuggestionTarget {
            task_id,
            number,
            revision,
            elsewhere: row.get(at(18))?,
        }),
        _ => None,
    };
    let (named_number, named_elsewhere) = (row.get(at(12))?, row.get(at(19))?);
    let after: String = row.get(at(13))?;
    let elsewhere: String = row.get(at(20))?;
    let elsewhere: Vec<(String, u32, TaskState, Option<String>)> =
        serde_json::from_str(&elsewhere).unwrap_or_default();
    let elsewhere = elsewhere.into_iter();
    let task = Task {
        id: row.get(at(0))?,
        project_id: row.get(at(1))?,
        number: row.get(at(2))?,
        // The schema allows no other, and a later one is not on the list.
        state: TaskState::from_name(&state).unwrap_or(TaskState::Dropped),
        revision: says.revision,
        title: says.title,
        details: says.details,
        done_when: says.done_when,
        has_hidden: says.has_hidden,
        source: says.source,
        plan_session_id: row.get(at(17))?,
        session_id: row.get(at(4))?,
        thread_id: row.get(at(5))?,
        thread_status: thread.as_deref().and_then(ThreadStatus::from_name),
        set_aside: row.get(at(7))?,
        suggestion: kind
            .as_deref()
            .and_then(SuggestionKind::from_name)
            .map(|kind| Suggestion {
                kind,
                target,
                named_number,
                named_elsewhere,
            }),
        after: serde_json::from_str(&after).unwrap_or_default(),
        after_elsewhere: elsewhere
            .map(|(task_id, number, state, plan_session_id)| TaskElsewhere {
                task_id,
                number,
                state,
                plan_session_id,
            })
            .collect(),
        same_title: Vec::new(),
        similar_title: Vec::new(),
        created_at: row.get(at(14))?,
        done_at: row.get(at(15))?,
        after_reading: row.get(at(21))?,
    };
    Ok((row.get(at(16))?, task))
}

/// What the titles of everything that is not over look like, to point out those
/// that can be mistaken for each other.
struct Titles {
    all: Vec<Title>,
}

struct Title {
    id: String,
    number: u32,
    plain: String,
    looks: String,
}

impl Titles {
    fn read(db: &impl Rows, project: &str) -> Result<Self, StoreError> {
        let all = db.rows(
            "SELECT t.id, t.number, c.body FROM task AS t
               JOIN task_version AS v ON v.task_id = t.id AND v.revision = t.current_revision
               JOIN content AS c ON c.id = v.title_content_id
             WHERE t.project_id = ?1 AND t.state IN ('suggested', 'open', 'asked')
               AND t.suggestion_kind IS NOT 'drop'
             ORDER BY t.number",
            [project],
            |row| {
                let title: String = row.get(2)?;
                Ok(Title {
                    id: row.get(0)?,
                    number: row.get(1)?,
                    plain: alike::plain(&title),
                    looks: alike::looks(&title),
                })
            },
        )?;
        Ok(Self { all })
    }

    fn compare(&self, task: &mut Task) {
        let Some(own) = self.all.iter().find(|it| it.id == task.id) else {
            return;
        };
        let target = task.suggestion.as_ref().and_then(|it| it.target.as_ref());
        let target = target.map(|target| &target.task_id);
        let others = self.all.iter();
        // To keep the title of what it replaces is nothing to warn about.
        for other in others.filter(|it| it.id != task.id && Some(&it.id) != target) {
            if other.plain == own.plain {
                task.same_title.push(other.number);
            } else if other.looks == own.looks {
                task.similar_title.push(other.number);
            }
        }
    }
}

pub(super) fn find(db: &impl Rows, id: &Id) -> Result<Task, TaskError> {
    let found = db.one(&task_sql("WHERE t.id = ?1"), [id.as_str()], task)?;
    let (_, mut task) = found.ok_or_else(no_task)?;
    Titles::read(db, &task.project_id)?.compare(&mut task);
    Ok(task)
}

/// The tasks `t` in a scope, as a condition that is true or false and uses `?1`,
/// and what that is. A task without a plan is in none, wherever it came up.
fn within(scope: &PlanScope) -> (&'static str, Option<&str>) {
    match scope {
        PlanScope::Session(id) => ("t.plan_session_id IS ?1", Some(id)),
        PlanScope::None => ("t.plan_session_id IS ?1", None),
        PlanScope::All => ("?1 IS NULL", None),
    }
}

/// See [`Tasks::list`].
pub(super) fn list(
    db: &impl Rows,
    project: &str,
    scope: &PlanScope,
) -> Result<TaskList, TaskError> {
    let (within, plan) = within(scope);
    let sql = task_sql(&format!(
        "WHERE {within} AND t.project_id = ?2 AND t.state IN ('suggested', 'open', 'asked')
         ORDER BY t.position"
    ));
    // Of all plans: a title that misleads does so wherever it is.
    let titles = Titles::read(db, project)?;
    let mut all = db.rows(&sql, (plan, project), |row| Ok(task(row)?.1))?;
    for task in &mut all {
        titles.compare(task);
    }
    let (suggestions, tasks) = all
        .into_iter()
        .partition(|task| task.state == TaskState::Suggested);
    let over = db.rows(
        &format!(
            "SELECT t.state, count(*) FROM task AS t WHERE {within} AND t.project_id = ?2
               AND t.state IN ('done', 'dropped') GROUP BY t.state"
        ),
        (plan, project),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
    )?;
    let over: HashMap<String, u32> = over.into_iter().collect();
    let count = |state: &str| over.get(state).copied().unwrap_or(0);
    Ok(TaskList {
        tasks,
        suggestions,
        done: count("done"),
        dropped: count("dropped"),
        outside_scope: outside(db, project, scope)?,
    })
}

/// The open tasks of a project that are not in the scope.
pub(in crate::services) fn outside(
    db: &impl Rows,
    project: &str,
    scope: &PlanScope,
) -> Result<OutsideScope, StoreError> {
    let (within, plan) = within(scope);
    let sql = format!(
        "SELECT count(t.plan_session_id), count(*) - count(t.plan_session_id) FROM task AS t
         WHERE NOT ({within}) AND t.project_id = ?2 AND t.state = 'open'
           AND t.set_aside_seq IS NULL"
    );
    let found = db.one(&sql, (plan, project), |row| {
        Ok(OutsideScope {
            other_sessions: row.get(0)?,
            no_session: row.get(1)?,
        })
    })?;
    Ok(found.unwrap_or_default())
}

/// A session of this project, and whether it is open.
pub(super) fn session_of(
    db: &impl Rows,
    project: &str,
    session: &str,
) -> Result<(Id, bool), TaskError> {
    let id = Id::parse(session).map_err(|_| no_session())?;
    let state = db.one(
        "SELECT state FROM session WHERE id = ?1 AND project_id = ?2 AND kind = 'chat'",
        [session, project],
        |row| row.get::<_, String>(0),
    )?;
    let state = state.ok_or_else(no_session)?;
    Ok((id, state == SessionState::Open.as_str()))
}

/// A session of this project whose plan can get tasks and can be built. That of a
/// session that is closed can only be read, and tasks can be taken out of it.
pub(in crate::services) fn open_plan(
    db: &impl Rows,
    project: &str,
    session: &str,
) -> Result<Id, TaskError> {
    match session_of(db, project, session)? {
        (id, true) => Ok(id),
        (_, false) => Err(TaskError::refused(
            "session_not_open",
            "the session is closed, so nothing can go into its plan and nothing in it can be \
             handed off; open the session again first",
        )),
    }
}

/// That there is what somebody wants to look into.
pub(in crate::services) fn check_scope(
    db: &impl Rows,
    project: &str,
    scope: &PlanScope,
) -> Result<(), TaskError> {
    project_is_open(db, project)?;
    match scope {
        PlanScope::Session(id) => session_of(db, project, id).map(drop),
        PlanScope::None | PlanScope::All => Ok(()),
    }
}

pub(super) fn parse(id: &str) -> Result<Id, TaskError> {
    Id::parse(id).map_err(|_| no_task())
}

/// Whether there is such a project, and whether it is open.
pub(in crate::services) fn project_is_open(db: &impl Rows, id: &str) -> Result<bool, TaskError> {
    let state = db.one("SELECT state FROM project WHERE id = ?1", [id], |row| {
        row.get::<_, String>(0)
    })?;
    let no_project = || TaskError::refused("project_not_found", "there is no such project");
    Ok(state.ok_or_else(no_project)? == "open")
}

pub(in crate::services) fn check_project_open(db: &impl Rows, id: &str) -> Result<(), TaskError> {
    match project_is_open(db, id)? {
        true => Ok(()),
        false => Err(TaskError::refused(
            "project_closed",
            "this project is closed",
        )),
    }
}

impl Tasks {
    /// Everything in a plan, or in all of a project, that is not over. Never more
    /// than fits in one answer, because both kinds are limited.
    pub async fn list(&self, params: ListTasks) -> Result<Versioned<TaskList>, TaskError> {
        self.read(move |r| {
            check_scope(r, &params.project_id, &params.scope)?;
            versioned(r, list(r, &params.project_id, &params.scope)?)
        })
        .await
    }

    /// What is done or dropped, the latest first.
    pub async fn past(&self, params: ListPastTasks) -> Result<Page<Task>, TaskError> {
        let window = Window::new(params.after, params.limit);
        let state = match params.state {
            PastState::Done => TaskState::Done,
            PastState::Dropped => TaskState::Dropped,
        };
        self.read(move |r| {
            check_scope(r, &params.project_id, &params.scope)?;
            let (within, plan) = within(&params.scope);
            // No event changes two tasks in that way, so there are no two with
            // the same number here. A move changes no `updated_seq`: what is done
            // was not done later because of it.
            let sql = task_sql(&format!(
                "WHERE {within} AND t.project_id = ?2 AND t.state = ?3 AND t.updated_seq < ?4
                 ORDER BY t.updated_seq DESC LIMIT ?5"
            ));
            let (project, state) = (&params.project_id, state.as_str());
            let of = (plan, project, state, window.before(), window.rows());
            let found = r.rows(&sql, of, task)?;
            window.page(r, found)
        })
        .await
    }

    pub async fn task(&self, id: String) -> Result<Versioned<Task>, TaskError> {
        let id = parse(&id)?;
        self.read(move |r| versioned(r, find(r, &id)?)).await
    }

    /// Everything that a task ever said, the latest first.
    pub async fn versions(&self, params: ListTaskVersions) -> Result<Page<TaskVersion>, TaskError> {
        let window = Window::new(params.after, params.limit);
        let id = parse(&params.task_id)?;
        self.read(move |r| {
            find(r, &id)?;
            let sql = format!(
                "SELECT {SAYS}, made.ts FROM task_version AS v {SAYS_FROM}
                   JOIN events AS made ON made.seq = v.created_seq
                 WHERE v.task_id = ?1 AND v.revision < ?2 ORDER BY v.revision DESC LIMIT ?3"
            );
            let of = (id.as_str(), window.before(), window.rows());
            let found = r.rows(&sql, of, |row| {
                let says = says(row)?;
                let version = TaskVersion {
                    revision: says.revision,
                    title: says.title,
                    details: says.details,
                    done_when: says.done_when,
                    has_hidden: says.has_hidden,
                    source: says.source,
                    created_at: row.get(AFTER)?,
                };
                Ok((i64::from(version.revision), version))
            })?;
            window.page(r, found)
        })
        .await
    }

    /// The messages of a session that had a list at their end.
    pub async fn blocks(&self, params: ListTaskBlocks) -> Result<Page<TaskBlock>, TaskError> {
        let window = Window::new(params.after, params.limit);
        let session = Id::parse(&params.session_id).map_err(|_| no_session())?;
        self.read(move |r| {
            session_state(r, &session)?;
            let found = r.rows(
                "SELECT b.created_seq, b.message_id, m.thread_id, b.suggested, b.repeated,
                   b.skipped, b.over,
                   (SELECT json_group_array(json_array(t.id, t.number, t.state) ORDER BY t.number)
                    FROM task AS t JOIN task_version AS v ON v.task_id = t.id AND v.revision = 1
                    WHERE v.source_message_id = b.message_id)
                 FROM task_block AS b JOIN message AS m ON m.id = b.message_id
                 WHERE m.session_id = ?1 AND b.created_seq > ?2
                 ORDER BY b.created_seq LIMIT ?3",
                (session.as_str(), window.after(), window.rows()),
                |row| {
                    let made: String = row.get(7)?;
                    let made: Vec<(String, u32, TaskState)> =
                        serde_json::from_str(&made).unwrap_or_default();
                    let tasks = made.into_iter();
                    let block = TaskBlock {
                        message_id: row.get(1)?,
                        thread_id: row.get(2)?,
                        tasks: tasks
                            .map(|(id, number, state)| SuggestedTask { id, number, state })
                            .collect(),
                        counts: SuggestionCounts {
                            suggested: row.get(3)?,
                            repeated: row.get(4)?,
                            skipped: row.get(5)?,
                            over: row.get(6)?,
                        },
                    };
                    Ok((row.get(0)?, block))
                },
            )?;
            window.page(r, found)
        })
        .await
    }

    /// What would go with a message, a session or a thread, and what would stay.
    pub async fn counts(&self, params: CountTasks) -> Result<Versioned<TaskCounts>, TaskError> {
        let of = match params {
            CountTasks::Message { id } => Id::parse(&id).map(Origin::Message),
            CountTasks::Session { id } => Id::parse(&id).map(Origin::Session),
            CountTasks::Thread { id } => Id::parse(&id).map(Origin::Thread),
        };
        self.read(move |r| {
            // Nothing was made from what is not there.
            let counts = match &of {
                Ok(of) => counts_of(r, of)?,
                Err(_) => TaskCounts::default(),
            };
            versioned(r, counts)
        })
        .await
    }
}

fn no_session() -> TaskError {
    TaskError::refused("session_not_found", "there is no such session")
}
