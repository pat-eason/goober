//! What the user does to the list.
//!
//! Each command is told which version of the text the user has seen, and does
//! nothing when there is another one by now. No event changes the state of two
//! tasks, so a list of what changed last has an order.

use goober_protocol::tasks::{
    AcceptSuggestion, AddTask, EditTask, MoveTask, ReorderTask, SetTaskDeps, SuggestionKind,
    SuggestionTarget, Task, TaskAt, TaskState, TaskWriter,
};
use goober_protocol::workspace::{StoredText, Versioned};
use goober_store::{Actor, ContentId, Id, NewEvent, RowChange, Value, WriteTx};
use goober_tasks::limits;

use super::rows::{check_project_open, find, open_plan, parse};
use super::{TASK, TaskError, Tasks, no_task};
use crate::connection::AppOrigin;
use crate::services::workspace::words::long;
use crate::services::workspace::{Rows, short, versioned};

/// Only the user can be behind a command here.
const USER: Actor = Actor::User;

/// A text that the user wrote, checked.
struct Written {
    title: String,
    details: Option<String>,
    done_when: Option<String>,
}

impl Written {
    fn check(title: &str, details: String, done_when: String) -> Result<Self, TaskError> {
        let title = short("title", title, limits::TITLE)?
            .ok_or_else(|| TaskError::refused("name_empty", "title: there has to be one"))?;
        let some = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
        Ok(Self {
            title,
            details: some(long("details", details, limits::DETAILS)?),
            done_when: some(long("done_when", done_when, limits::DONE_WHEN)?),
        })
    }

    /// Whether it is what the user was shown.
    fn is_in(&self, task: &Task) -> bool {
        let same = |now: Option<&StoredText>, new: Option<&str>| match (now, new) {
            (None, None) => true,
            (Some(StoredText::Text(now)), Some(new)) => now == new,
            _ => false,
        };
        same(Some(&task.title), Some(&self.title))
            && same(task.details.as_ref(), self.details.as_deref())
            && same(task.done_when.as_ref(), self.done_when.as_deref())
    }
}

/// A version of a task to store.
pub(super) struct Version<'a> {
    pub task: &'a Id,
    pub revision: u32,
    pub title: ContentId,
    pub details: Option<ContentId>,
    pub done_when: Option<ContentId>,
    pub writer: TaskWriter,
    /// None for the user.
    pub agent: Option<&'a Id>,
    pub message: Option<&'a Id>,
    pub session: Option<&'a Id>,
    pub thread: Option<&'a Id>,
}

impl Version<'_> {
    pub(super) fn row(&self) -> RowChange {
        RowChange::insert(
            "task_version",
            [("id", (&Id::new()).into())],
            [
                ("task_id", self.task.into()),
                ("revision", i64::from(self.revision).into()),
                ("title_content_id", (&self.title).into()),
                ("details_content_id", self.details.as_ref().into()),
                ("acceptance_content_id", self.done_when.as_ref().into()),
                ("source_kind", self.writer.as_str().into()),
                ("agent_id", self.agent.into()),
                ("source_message_id", self.message.into()),
                ("session_id", self.session.into()),
                ("thread_id", self.thread.into()),
                ("created_seq", Value::SEQ),
            ],
        )
    }
}

/// What the user wrote, as a version.
fn by_user<'a>(tx: &mut WriteTx<'_>, task: &'a Id, revision: u32, text: Written) -> Version<'a> {
    Version {
        task,
        revision,
        title: tx.text(TASK, text.title),
        details: text.details.map(|it| tx.text(TASK, it)),
        done_when: text.done_when.map(|it| tx.text(TASK, it)),
        writer: TaskWriter::User,
        agent: None,
        message: None,
        session: None,
        thread: None,
    }
}

/// The number and the place in the list that the next task gets.
pub(super) fn next_place(db: &impl Rows, project: &str) -> Result<(i64, i64), TaskError> {
    let last = db.one(
        "SELECT coalesce(max(number), 0), coalesce(max(position), 0) FROM task
         WHERE project_id = ?1",
        [project],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    )?;
    let (number, position) = last.unwrap_or_default();
    Ok((number + 1, position + 1))
}

/// An event about one task. Says which project it is in, so that whoever shows
/// that one knows what to read again.
pub(super) fn event(
    actor: Actor,
    kind: &'static str,
    project: &str,
    task: &Id,
) -> Result<NewEvent, TaskError> {
    Ok(NewEvent::new(actor, kind, "task", task).data("project_id", &Id::parse(project)?))
}

/// Set columns of a task, and say that it has changed.
pub(super) fn change(task: &Id, set: impl IntoIterator<Item = (&'static str, Value)>) -> RowChange {
    let set = set.into_iter().chain([("updated_seq", Value::SEQ)]);
    RowChange::update("task", [("id", task.into())], set)
}

/// The task is in another plan, or in none. Its `updated_seq` stays what it is,
/// because nothing else about it has changed.
pub(super) fn moved(
    actor: Actor,
    project: &str,
    task: &Id,
    from: Option<String>,
    to: Option<Id>,
) -> Result<NewEvent, TaskError> {
    let from = from.as_deref().map(Id::parse).transpose()?;
    let row = [("plan_session_id", to.as_ref().into())];
    let row = RowChange::update("task", [("id", task.into())], row);
    Ok(event(actor, "task.moved", project, task)?
        .data("from_session", from.as_ref())
        .data("to_session", to.as_ref())
        .row(row))
}

/// What a task is after it was taken off the list, with nothing that only a task
/// on it has.
fn off_the_list(task: &Id) -> [RowChange; 3] {
    [
        change(
            task,
            [
                ("state", TaskState::Dropped.as_str().into()),
                ("set_aside_seq", Value::NULL),
                ("done_seq", Value::NULL),
            ],
        ),
        RowChange::delete("task_dep", [("task_id", task.into())]),
        RowChange::delete("task_dep", [("depends_on_task_id", task.into())]),
    ]
}

fn check_room(db: &impl Rows, project: &str) -> Result<(), TaskError> {
    let live = db.one(
        "SELECT count(*) FROM task WHERE project_id = ?1 AND state IN ('open', 'asked')",
        [project],
        |row| row.get::<_, u32>(0),
    )?;
    if live.unwrap_or(0) as usize >= limits::LIVE {
        return Err(TaskError::refused(
            "task_limit",
            format!("a project can have {} tasks to do at once", limits::LIVE),
        ));
    }
    Ok(())
}

/// The task as the user has seen it, in a project that is open.
fn seen(db: &impl Rows, id: &str, revision: u32) -> Result<(Id, Task), TaskError> {
    let id = parse(id)?;
    let task = find(db, &id)?;
    check_project_open(db, &task.project_id)?;
    if task.revision != revision {
        return Err(TaskError::refused(
            "task_changed",
            "the task has another text by now; look at it again",
        ));
    }
    Ok((id, task))
}

fn wrong_state() -> TaskError {
    TaskError::refused(
        "task_wrong_state",
        "this cannot be done to the task as it is now",
    )
}

fn stale() -> TaskError {
    TaskError::refused(
        "suggestion_stale",
        "the suggestion, or the task that it is about, is not what was shown; look at it again",
    )
}

impl Tasks {
    /// Run a command of the user's and answer with the task. The origin is not
    /// needed for anything, but nobody else has one.
    async fn command(
        &self,
        _origin: &AppOrigin,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<Id, TaskError> + Send + 'static,
    ) -> Result<Versioned<Task>, TaskError> {
        self.write(move |tx| {
            let id = job(tx)?;
            let task = find(tx, &id)?;
            versioned(tx, task)
        })
        .await
    }

    pub async fn add(
        &self,
        origin: &AppOrigin,
        params: AddTask,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let text = Written::check(&params.title, params.details, params.done_when)?;
            let project = &params.project_id;
            check_project_open(tx, project)?;
            check_made(tx, project)?;
            let plan = params.session_id.as_deref();
            let plan = plan.map(|id| open_plan(tx, project, id)).transpose()?;
            check_room(tx, project)?;
            let (number, position) = next_place(tx, project)?;
            let id = Id::new();
            let first = by_user(tx, &id, 1, text).row();
            let row = RowChange::insert(
                "task",
                [("id", (&id).into())],
                [
                    ("project_id", (&Id::parse(project)?).into()),
                    ("number", number.into()),
                    // It did not come up there, so it has no session of its own.
                    ("plan_session_id", plan.as_ref().into()),
                    ("state", TaskState::Open.as_str().into()),
                    ("added_by", "user".into()),
                    ("position", position.into()),
                    ("current_revision", 1i64.into()),
                    ("accepted_seq", Value::SEQ),
                    ("created_seq", Value::SEQ),
                    ("updated_seq", Value::SEQ),
                ],
            );
            let added = event(USER, "task.added", project, &id)?;
            let added = added.data("plan_session_id", plan.as_ref());
            tx.append(added.row(row).row(first))?;
            Ok(id)
        })
        .await
    }

    /// Give a task or a suggestion another text. What was asked for or done was
    /// so with the old one, so the task is open again. That is also the way back
    /// from a mark that was a mistake: the same text is fine.
    pub async fn edit(
        &self,
        origin: &AppOrigin,
        params: EditTask,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let text = Written::check(&params.title, params.details, params.done_when)?;
            let (id, now) = seen(tx, &params.task_id, params.revision)?;
            let kind = now.suggestion.as_ref().map(|it| it.kind);
            let may = match now.state {
                // Why a task should go is nothing to work on.
                TaskState::Suggested => kind != Some(SuggestionKind::Drop),
                TaskState::Open | TaskState::Asked | TaskState::Done => true,
                TaskState::Dropped => false,
            };
            if !may {
                return Err(wrong_state());
            }
            let mut set = Vec::new();
            if matches!(now.state, TaskState::Asked | TaskState::Done) {
                if now.state == TaskState::Done {
                    check_room(tx, &now.project_id)?;
                }
                set.extend([
                    ("state", TaskState::Open.as_str().into()),
                    ("done_seq", Value::NULL),
                ]);
            }
            let version = (!text.is_in(&now)).then(|| {
                let revision = now.revision + 1;
                set.push(("current_revision", i64::from(revision).into()));
                by_user(tx, &id, revision, text).row()
            });
            if set.is_empty() {
                return Ok(id);
            }
            let event = event(USER, "task.edited", &now.project_id, &id)?
                .data("new_text", version.is_some());
            // The version first: the task points at it.
            let event = version.into_iter().fold(event, NewEvent::row);
            tx.append(event.row(change(&id, set)))?;
            Ok(id)
        })
        .await
    }

    /// Make a task of a suggestion, or do what it suggests to another task. One
    /// at a time, and only what the user has seen. Answers with the task that
    /// there is now: the one that was replaced keeps its number and its place.
    pub async fn accept(
        &self,
        origin: &AppOrigin,
        params: AcceptSuggestion,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let id = parse(&params.task_id)?;
            let now = find(tx, &id)?;
            check_project_open(tx, &now.project_id)?;
            if now.state != TaskState::Suggested || now.revision != params.revision {
                return Err(stale());
            }
            let suggestion = now.suggestion.as_ref().ok_or_else(stale)?;
            match (suggestion.kind, &suggestion.target) {
                (SuggestionKind::Add, _) => {
                    check_room(tx, &now.project_id)?;
                    let (_, position) = next_place(tx, &now.project_id)?;
                    let set = [
                        ("state", TaskState::Open.as_str().into()),
                        ("accepted_seq", Value::SEQ),
                        ("position", position.into()),
                    ];
                    let accepted = event(USER, "task.accepted", &now.project_id, &id)?;
                    tx.append(accepted.row(change(&id, set)))?;
                    Ok(id)
                }
                (kind, Some(target)) => {
                    // What was compared with one plan changes nothing in another.
                    if target.elsewhere {
                        return Err(stale());
                    }
                    let target = check_target(tx, target, params.replaces_revision)?;
                    take_effect(tx, &id, &now, kind, target)
                }
                // The schema allows no such suggestion.
                (_, None) => Err(stale()),
            }
        })
        .await
    }

    /// Take a task off the list, or skip a suggestion. Nothing comes after it or
    /// before it any more.
    pub async fn drop_task(
        &self,
        origin: &AppOrigin,
        params: TaskAt,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let (id, now) = seen(tx, &params.task_id, params.revision)?;
            let skipped = match now.state {
                TaskState::Suggested => true,
                TaskState::Open | TaskState::Asked => false,
                TaskState::Done | TaskState::Dropped => return Err(wrong_state()),
            };
            let event = event(USER, "task.dropped", &now.project_id, &id)?.data("skipped", skipped);
            tx.append(off_the_list(&id).into_iter().fold(event, NewEvent::row))?;
            Ok(id)
        })
        .await
    }

    /// Put a task back on the list that was set aside with its thread.
    pub async fn restore(
        &self,
        origin: &AppOrigin,
        id: String,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let id = parse(&id)?;
            let now = find(tx, &id)?;
            check_project_open(tx, &now.project_id)?;
            if now.set_aside {
                let restored = event(USER, "task.restored", &now.project_id, &id)?;
                tx.append(restored.row(change(&id, [("set_aside_seq", Value::NULL)])))?;
            }
            Ok(id)
        })
        .await
    }

    /// The user says that it is done. Nothing else ever does.
    pub async fn mark_done(
        &self,
        origin: &AppOrigin,
        params: TaskAt,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let (id, now) = seen(tx, &params.task_id, params.revision)?;
            match now.state {
                TaskState::Done => return Ok(id),
                TaskState::Open | TaskState::Asked => {}
                TaskState::Suggested | TaskState::Dropped => return Err(wrong_state()),
            }
            let set = [
                ("state", TaskState::Done.as_str().into()),
                ("done_seq", Value::SEQ),
                ("set_aside_seq", Value::NULL),
            ];
            let done = event(USER, "task.marked_done", &now.project_id, &id)?;
            tx.append(done.row(change(&id, set)))?;
            Ok(id)
        })
        .await
    }

    /// Put a task into the plan of another session, or take it out of all of them.
    /// Only that changes: not what the task says, nor what it is, nor its number
    /// and its place, nor where it came from.
    ///
    /// It is told which plan the user has seen the task in, so that two windows, or
    /// a late Undo, do not take it out of a plan that nobody here has seen it in.
    /// An Undo is the same call the other way round.
    pub async fn move_to(
        &self,
        origin: &AppOrigin,
        params: MoveTask,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let (id, now) = seen(tx, &params.task_id, params.revision)?;
            match now.state {
                TaskState::Open | TaskState::Asked | TaskState::Done => {}
                TaskState::Suggested | TaskState::Dropped => return Err(wrong_state()),
            }
            if now.plan_session_id != params.from_session {
                return Err(TaskError::refused(
                    "task_moved",
                    "the task is in another plan by now; look at it again",
                ));
            }
            if params.to_session == now.plan_session_id {
                return Ok(id);
            }
            let to = params.to_session.as_deref();
            let to = to
                .map(|to| open_plan(tx, &now.project_id, to))
                .transpose()?;
            let moved = moved(USER, &now.project_id, &id, params.from_session, to)?;
            tx.append(moved)?;
            Ok(id)
        })
        .await
    }

    /// Move a task in the list. Not to the other side of one that it comes
    /// after, or that comes after it.
    pub async fn reorder(
        &self,
        origin: &AppOrigin,
        params: ReorderTask,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let id = parse(&params.task_id)?;
            let now = find(tx, &id)?;
            check_project_open(tx, &now.project_id)?;
            let places = places(tx, &now.project_id)?;
            let mut order: Vec<&Place> = places.iter().collect();
            let from = order.iter().position(|it| it.id == id.as_str());
            let own = order.remove(from.ok_or_else(wrong_state)?);
            let to = match &params.before_task_id {
                None => order.len(),
                Some(before) if *before == own.id => return Ok(id),
                Some(before) => order
                    .iter()
                    .position(|it| it.id == *before)
                    .ok_or_else(no_task)?,
            };
            order.insert(to, own);
            check_order(tx, &order, &id)?;

            let mut event = event(USER, "task.reordered", &now.project_id, &id)?;
            let mut moved = false;
            // The places that there are, given out again.
            for (task, place) in order.iter().zip(&places) {
                if task.position != place.position {
                    let set = [("position", place.position.into())];
                    let task = Id::parse(&task.id)?;
                    event = event.row(RowChange::update("task", [("id", (&task).into())], set));
                    moved = true;
                }
            }
            if moved {
                tx.append(event)?;
            }
            Ok(id)
        })
        .await
    }

    /// Say which tasks this one comes after. They have to stand before it.
    pub async fn set_deps(
        &self,
        origin: &AppOrigin,
        params: SetTaskDeps,
    ) -> Result<Versioned<Task>, TaskError> {
        self.command(origin, move |tx| {
            let id = parse(&params.task_id)?;
            let now = find(tx, &id)?;
            check_project_open(tx, &now.project_id)?;
            let places = places(tx, &now.project_id)?;
            let place = |id: &str| places.iter().find(|it| it.id == id);
            let own = place(id.as_str()).ok_or_else(wrong_state)?;
            let mut wanted: Vec<&Place> = Vec::new();
            for other in &params.after {
                let other = place(other).ok_or_else(no_task)?;
                if other.position >= own.position {
                    return Err(breaks_order(other.number));
                }
                if !wanted.iter().any(|it| it.id == other.id) {
                    wanted.push(other);
                }
            }
            let mut event = event(USER, "task.deps_set", &now.project_id, &id)?;
            let dep = |other: &str| {
                let other = Id::parse(other)?;
                Ok::<_, TaskError>([
                    ("task_id", (&id).into()),
                    ("depends_on_task_id", (&other).into()),
                ])
            };
            let mut changed = false;
            for gone in &now.after {
                if !wanted.iter().any(|it| it.id == *gone) {
                    event = event.row(RowChange::delete("task_dep", dep(gone)?));
                    changed = true;
                }
            }
            for new in &wanted {
                if !now.after.contains(&new.id) {
                    event = event.row(RowChange::insert("task_dep", dep(&new.id)?, []));
                    changed = true;
                }
            }
            if changed {
                tx.append(event.row(change(&id, [])))?;
            }
            Ok(id)
        })
        .await
    }
}

/// While a worktree is being made for a project, the project can still go away.
fn check_made(db: &impl Rows, project: &str) -> Result<(), TaskError> {
    let making = db.one(
        "SELECT 1 FROM workspace WHERE project_id = ?1 AND state = 'creating'",
        [project],
        |_| Ok(()),
    )?;
    match making {
        None => Ok(()),
        Some(()) => Err(TaskError::refused(
            "workspace_not_ready",
            "the project is still being made",
        )),
    }
}

/// The task that a suggestion is about, if it is open and as the user has seen
/// it.
fn check_target(
    db: &impl Rows,
    target: &SuggestionTarget,
    seen: Option<u32>,
) -> Result<(Id, Task), TaskError> {
    let id = parse(&target.task_id)?;
    let now = find(db, &id)?;
    if now.state != TaskState::Open || Some(now.revision) != seen {
        return Err(stale());
    }
    Ok((id, now))
}

/// Do to a task what the user has accepted. Returns the task. The suggestion is
/// over, and its text belongs to the task now.
fn take_effect(
    tx: &mut WriteTx<'_>,
    id: &Id,
    now: &Task,
    kind: SuggestionKind,
    (target, old): (Id, Task),
) -> Result<Id, TaskError> {
    let over = [
        ("state", TaskState::Dropped.as_str().into()),
        ("accepted_seq", Value::SEQ),
    ];
    let accepted = event(USER, "task.accepted", &now.project_id, id)?
        .data("target_id", &target)
        .row(change(id, over));
    tx.append(accepted)?;
    if kind == SuggestionKind::Drop {
        let event =
            event(USER, "task.dropped", &old.project_id, &target)?.data("suggestion_id", id);
        let rows = off_the_list(&target).into_iter();
        tx.append(rows.fold(event, NewEvent::row))?;
        return Ok(target);
    }
    let text = tx.one(
        "SELECT title_content_id, details_content_id, acceptance_content_id, source_kind, agent_id,
           session_id, thread_id
         FROM task_version WHERE task_id = ?1 AND revision = ?2",
        (id.as_str(), now.revision),
        |row| {
            let mut ids = Vec::new();
            for column in [1, 2, 4, 5, 6] {
                ids.push(row.get::<_, Option<String>>(column)?);
            }
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(3)?, ids))
        },
    )?;
    let (title, writer, ids) = text.ok_or_else(stale)?;
    let content = |id: &Option<String>| id.as_deref().map(ContentId::parse).transpose();
    let other = |id: &Option<String>| id.as_deref().map(Id::parse).transpose();
    let (agent, session, thread) = (other(&ids[2])?, other(&ids[3])?, other(&ids[4])?);
    let revision = old.revision + 1;
    let version = Version {
        task: &target,
        revision,
        title: ContentId::parse(&title)?,
        details: content(&ids[0])?,
        done_when: content(&ids[1])?,
        // The user's own words when they changed the suggestion first.
        writer: TaskWriter::from_name(&writer).unwrap_or(TaskWriter::User),
        agent: agent.as_ref(),
        message: None,
        session: session.as_ref(),
        thread: thread.as_ref(),
    };
    let replaced = event(USER, "task.replaced", &old.project_id, &target)?
        .data("suggestion_id", id)
        .row(version.row())
        .row(change(
            &target,
            [
                ("current_revision", i64::from(revision).into()),
                // It is where the words come from, and once there it stays.
                (
                    "after_reading",
                    (old.after_reading || now.after_reading).into(),
                ),
            ],
        ));
    tx.append(replaced)?;
    Ok(target)
}

/// A task that has a place in the list.
struct Place {
    id: String,
    number: u32,
    position: i64,
}

/// The whole list, with what is done: it can be open again.
fn places(db: &impl Rows, project: &str) -> Result<Vec<Place>, TaskError> {
    Ok(db.rows(
        "SELECT id, number, position FROM task
         WHERE project_id = ?1 AND state IN ('open', 'asked', 'done') ORDER BY position",
        [project],
        |row| {
            Ok(Place {
                id: row.get(0)?,
                number: row.get(1)?,
                position: row.get(2)?,
            })
        },
    )?)
}

/// Whether the task `moved` still stands after everything that it comes after,
/// and before everything that comes after it.
fn check_order(db: &impl Rows, order: &[&Place], moved: &Id) -> Result<(), TaskError> {
    let deps = db.rows(
        "SELECT task_id, depends_on_task_id FROM task_dep
         WHERE task_id = ?1 OR depends_on_task_id = ?1",
        [moved.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let at = |id: &str| order.iter().position(|it| it.id == id);
    for (task, before) in deps {
        if at(&before) > at(&task) {
            let other = if before == moved.as_str() {
                &task
            } else {
                &before
            };
            let other = order.iter().find(|it| it.id == *other);
            return Err(breaks_order(other.map_or(0, |it| it.number)));
        }
    }
    Ok(())
}

/// Numbers are no text, so the message can name the task.
fn breaks_order(number: u32) -> TaskError {
    TaskError::refused(
        "order_breaks_dependency",
        format!("task #{number} would be on the wrong side: one of the two comes after the other"),
    )
}
