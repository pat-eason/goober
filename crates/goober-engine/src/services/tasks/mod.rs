//! The tasks that a project keeps while people and agents plan. Every session has a
//! plan of its own, and a task is in one of them or in none.
//!
//! `docs/TASKS.md` says what a task is. What matters here:
//!
//! - **In whose plan a task is** and where it came up are two things. The first is
//!   `plan_session_id`: the user can change it, and what is built goes by it. The
//!   second is `session_id` and never changes. Nothing takes one for the other.
//! - **A suggestion is text.** Agents write it at the end of a message, or when
//!   the user lets one compare the list with a conversation. It is stored beside
//!   the list and does nothing. Only [`Tasks::accept`] makes a task of it, one at
//!   a time.
//! - **Only the user changes the list.** Every command that does takes the
//!   [`AppOrigin`] of the app's own connection, which nothing else in the engine
//!   can make. So neither the assistant nor an outside tool can be given one by
//!   mistake, and reading is all that is left for them.
//! - **Nobody else knows what is done.** [`Tasks::mark_done`] is the only place
//!   that sets it.
//! - What a task says is content. Events, logs and errors have ids and numbers.
//! - No agent is shown the list, except for the one that is asked to compare it.
//!   So a change of the list changes nothing of what a provider has cached.
//!
//! The parts: `edit` has the commands of the user, `suggest` takes suggestions in,
//! `check` asks an agent for some, `setting` turns the collecting on and off,
//! `rows` reads all of it back, `follow` says what happens to tasks when the
//! conversation they came from is let go or deleted, and `confirm` is the way from
//! the list to a build.

use goober_protocol::message::ErrorBody;
use goober_protocol::tasks::{
    AcceptSuggestion, AddTask, CheckTasks, CountTasks, EditTask, ListPastTasks, ListTaskBlocks,
    ListTaskVersions, ListTasks, MoveTask, PreviewTaskCheck, ReorderTask, SetTaskDeps,
    SetTasksSuggest, TaskAt,
};
use goober_protocol::tasks_confirm::{ConfirmTasks, LeaveOutTask, ReviewTasks};
use goober_protocol::workspace::ById;
use goober_store::{ContentKind, Reader, WriteTx};

use crate::bound::Previews;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

use super::chat::Chat;
use super::workspace::WorkspaceError;

mod check;
mod confirm;
mod edit;
mod follow;
mod rows;
mod setting;
mod suggest;

pub(super) use confirm::start_of;
pub use confirm::{Asks, Given, Handoff, KickoffBrief, Kickoffs, Tools, open_tasks};
pub(super) use follow::{
    Origin, TASK_BRIEFS, TASK_COPIES, counts_of, forget, never_accepted, plan_is_gone, thread_back,
    thread_let_go,
};
pub(super) use rows::{check_project_open, check_scope, open_plan, outside, project_is_open};
pub(super) use setting::{is_on, reading_anew};
pub(super) use suggest::collect;
#[cfg(feature = "test-providers")]
pub(super) use suggest::{Fault, set_fault};

/// Why a command was not carried out.
pub type TaskError = WorkspaceError;

/// The title, the details or the check of a task.
const TASK: ContentKind = ContentKind("task");

/// The commands and queries of this service. Copies are the same service.
///
/// Who acts for the user can read the list and cannot change it:
///
/// ```compile_fail
/// use goober_engine::tasks::Tasks;
/// use goober_protocol::tasks::AcceptSuggestion;
/// use goober_store::Actor;
///
/// async fn accept(tasks: &Tasks, params: AcceptSuggestion) {
///     let _ = tasks.accept(&Actor::Assistant, params).await;
/// }
/// ```
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::tasks::Tasks;
/// use goober_protocol::tasks::{AcceptSuggestion, ListTasks};
///
/// async fn accept(tasks: &Tasks, origin: &AppOrigin, params: AcceptSuggestion, which: ListTasks) {
///     let _ = tasks.accept(origin, params).await;
///     let _ = tasks.list(which).await;
/// }
/// ```
///
/// Nor can it put a task into the plan of another session:
///
/// ```compile_fail
/// use goober_engine::tasks::Tasks;
/// use goober_protocol::tasks::MoveTask;
/// use goober_store::Actor;
///
/// async fn move_it(tasks: &Tasks, params: MoveTask) {
///     let _ = tasks.move_to(&Actor::Assistant, params).await;
/// }
/// ```
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::tasks::Tasks;
/// use goober_protocol::tasks::MoveTask;
///
/// async fn move_it(tasks: &Tasks, origin: &AppOrigin, params: MoveTask) {
///     let _ = tasks.move_to(origin, params).await;
/// }
/// ```
///
/// Nor can it confirm what is asked for, or start anything with it:
///
/// ```compile_fail
/// use goober_engine::tasks::Tasks;
/// use goober_protocol::tasks_confirm::ConfirmTasks;
/// use goober_store::Actor;
///
/// async fn confirm(tasks: &Tasks, params: ConfirmTasks) {
///     let _ = tasks.confirm(Actor::Assistant, params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::tasks::Tasks;
/// use goober_store::Actor;
///
/// fn start(tasks: &Tasks) {
///     let _ = tasks.kickoffs(&Actor::Assistant);
/// }
/// ```
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::tasks::Tasks;
/// use goober_protocol::tasks_confirm::ConfirmTasks;
///
/// async fn confirm(tasks: &Tasks, origin: AppOrigin, params: ConfirmTasks) {
///     let _ = tasks.kickoffs(&origin);
///     let _ = tasks.confirm(origin, params).await;
/// }
/// ```
#[derive(Clone)]
pub struct Tasks {
    database: Database,
    chat: Chat,
    previews: Previews,
    tools: Tools,
}

impl Tasks {
    pub(crate) fn new(database: Database, chat: Chat, previews: Previews) -> Self {
        Self {
            database,
            chat,
            previews,
            tools: Tools::default(),
        }
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Reader<'_>) -> Result<T, TaskError> + Send + 'static,
    ) -> Result<T, TaskError> {
        self.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, TaskError> + Send + 'static,
    ) -> Result<T, TaskError> {
        let done = self.database.run(move |store| store.write(job)).await?;
        Ok(done.value)
    }
}

/// Everything the app can ask this service for.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, tasks: &Tasks) {
    #[cfg(feature = "test-providers")]
    let_time_pass(registry, tasks);
    let mut on = Methods { registry, tasks: tasks.clone() };

    on.add("tasks.list", |it, _, p: ListTasks| async move { it.list(p).await });
    on.add("tasks.past", |it, _, p: ListPastTasks| async move { it.past(p).await });
    on.add("tasks.get", |it, _, p: ById| async move { it.task(p.id).await });
    on.add("tasks.versions", |it, _, p: ListTaskVersions| async move { it.versions(p).await });
    on.add("tasks.blocks", |it, _, p: ListTaskBlocks| async move { it.blocks(p).await });
    on.add("tasks.counts", |it, _, p: CountTasks| async move { it.counts(p).await });

    on.add("tasks.add", |it, app, p: AddTask| async move { it.add(&app, p).await });
    on.add("tasks.edit", |it, app, p: EditTask| async move { it.edit(&app, p).await });
    on.add("tasks.accept", |it, app, p: AcceptSuggestion| async move { it.accept(&app, p).await });
    on.add("tasks.drop", |it, app, p: TaskAt| async move { it.drop_task(&app, p).await });
    on.add("tasks.restore", |it, app, p: ById| async move { it.restore(&app, p.id).await });
    on.add("tasks.reorder", |it, app, p: ReorderTask| async move { it.reorder(&app, p).await });
    on.add("tasks.move", |it, app, p: MoveTask| async move { it.move_to(&app, p).await });
    on.add("tasks.set_deps", |it, app, p: SetTaskDeps| async move { it.set_deps(&app, p).await });
    on.add("tasks.mark_done", |it, app, p: TaskAt| async move { it.mark_done(&app, p).await });

    on.add("tasks.check.preview", |it, _, p: PreviewTaskCheck| async move { it.check_preview(p).await });
    on.add("tasks.check", |it, app, p: CheckTasks| async move { it.check(&app, p).await });

    on.add("tasks.review", |it, app, p: ReviewTasks| async move { it.review(app, p).await });
    on.add("tasks.leave_out", |it, app, p: LeaveOutTask| async move { it.leave_out(app, p).await });
    on.add("tasks.confirm", |it, app, p: ConfirmTasks| async move { it.confirm(app, p).await });
    on.add("tasks.of_run", |it, _, p: ById| async move { it.of_run(p.id).await });

    on.add("project.set_tasks_suggest", |it, app, p: SetTasksSuggest| async move { it.set_suggest(&app, p).await });
    on.add("project.tasks_suggest_price", |it, _, p: ById| async move { it.suggest_price(p.id).await });
}

/// So that a test does not have to wait until something is over.
#[cfg(feature = "test-providers")]
fn let_time_pass(registry: &mut Registry, tasks: &Tasks) {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Minutes {
        minutes: u32,
    }
    let previews = tasks.previews.clone();
    registry.method("fake.let_pass", move |_: AppOrigin, params: Minutes| {
        previews.let_pass(std::time::Duration::from_secs(60) * params.minutes);
        async { Ok::<_, ErrorBody>(goober_protocol::message::Empty {}) }
    });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    tasks: Tasks,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Tasks, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, TaskError>> + Send + 'static,
    {
        let tasks = self.tasks.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(tasks.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

fn no_task() -> TaskError {
    TaskError::refused("task_not_found", "there is no such task")
}
