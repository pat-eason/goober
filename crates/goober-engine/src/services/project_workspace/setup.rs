//! Making a new worktree ready: copying the files that the user listed, and
//! then running the command that the user typed.
//!
//! The command goes to the user's own shell as it is, `$SHELL -l -i -c
//! <command>`, in the worktree. Which shell that is and what it starts with is
//! what [`Login`] says, as for terminals. But it is not started with
//! [`Login::run`], which takes a program and lets the shell read nothing that
//! anybody typed: here the shell is meant to read it. It is the one text that
//! the engine runs through a shell. It can come from `repository.set_setup`
//! only, which needs an `AppOrigin`. Whoever tries a setup again has a command in
//! front of them, and says which one: if the repository has another one by now,
//! nothing runs.
//!
//! Whatever goes wrong, the worktree and its branch stay. The workspace is then
//! `setup_failed`, the event says why with a code, and the user can try again.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use goober_protocol::project_workspace::{GetSetupLog, RetrySetup, SetupLog};
use goober_protocol::workspace::{Setup, WorkspaceState};
use goober_store::{Actor, Id, NewEvent, WriteTx};
use goober_worktree::{End, copy_files, find_record, open_stored};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout};

use crate::bound::{Kind, same};
use crate::login::{Login, has_terminal};
use crate::services::project_workspace_runner::{Output, Run, StopWith};
use crate::services::settings;
use crate::services::workspace::WorkspaceError;

use super::repositories::{self, Known};
use super::state::{self, SETUP_FAILED, Why};
use super::{COPY, ProjectWorkspaces, blocking, lock, log, refused};

/// The setting for how long a setup command may run, in minutes.
const SETUP_MINUTES: &str = "workspaces.setup_minutes";

/// How long the engine waits for all of it when it ends. Longer than a program
/// is given to end by itself.
const GOODBYE: Duration = Duration::from_secs(15);

// What is going on ------------------------------------------------------------

/// Who stopped a setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    User,
    /// The engine is ending.
    Engine,
}

impl Stop {
    fn code(self) -> &'static str {
        match self {
            Self::User => "setup_cancelled",
            Self::Engine => "engine_stopped",
        }
    }
}

/// The workspaces that something is being done in. There is one thing at a time
/// in each, and nothing new once the engine is ending.
pub(super) struct Busy {
    all: Arc<Mutex<All>>,
    stopping: watch::Sender<bool>,
}

#[derive(Default)]
struct All {
    /// Changes together with the sender in [`Busy`].
    stopping: bool,
    entries: HashMap<Id, Entry>,
}

struct Entry {
    /// None while the worktree is being made, which is not stopped half way.
    stop: Option<watch::Sender<Option<Stop>>>,
    /// Closed once it is over.
    over: watch::Receiver<()>,
}

/// The right to do something in a workspace. It ends when this is dropped.
pub(in crate::services) struct Slot {
    all: Arc<Mutex<All>>,
    workspace: Id,
    _over: watch::Sender<()>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        lock(&self.all).entries.remove(&self.workspace);
    }
}

impl Slot {
    pub(super) fn workspace(&self) -> &Id {
        &self.workspace
    }

    /// From here on it can be stopped. Returns where to look for that, which can
    /// already say so.
    fn can_stop(&self) -> watch::Receiver<Option<Stop>> {
        let mut all = lock(&self.all);
        let (send, receive) = watch::channel(all.stopping.then_some(Stop::Engine));
        if let Some(entry) = all.entries.get_mut(&self.workspace) {
            entry.stop = Some(send);
        }
        receive
    }
}

impl Busy {
    pub(super) fn new() -> Self {
        Self {
            all: Arc::default(),
            stopping: watch::Sender::new(false),
        }
    }

    /// Turns true when the engine ends.
    pub(super) fn stopping(&self) -> watch::Receiver<bool> {
        self.stopping.subscribe()
    }

    /// None when something is being done there already.
    pub(super) fn take(&self, workspace: &Id) -> Result<Option<Slot>, WorkspaceError> {
        let mut all = lock(&self.all);
        if all.stopping {
            return Err(refused(
                "engine_stopping",
                "the engine is ending; try again when it runs",
            ));
        }
        if all.entries.contains_key(workspace) {
            return Ok(None);
        }
        let (over, wait) = watch::channel(());
        all.entries.insert(
            workspace.clone(),
            Entry {
                stop: None,
                over: wait,
            },
        );
        Ok(Some(Slot {
            all: Arc::clone(&self.all),
            workspace: workspace.clone(),
            _over: over,
        }))
    }

    /// Stop what is being done there and wait for its end. False when it is
    /// something that is not stopped.
    async fn stop(&self, workspace: &Id, why: Stop) -> bool {
        let mut over = {
            let all = lock(&self.all);
            let Some(entry) = all.entries.get(workspace) else {
                return true;
            };
            let Some(stop) = &entry.stop else {
                return false;
            };
            tell(stop, why);
            entry.over.clone()
        };
        wait(&mut over).await;
        true
    }

    /// Stop everything, let nothing new begin, and wait for the end of all of
    /// it. A worktree that is being made is given up by git, or done.
    async fn close(&self) {
        let over: Vec<_> = {
            let mut all = lock(&self.all);
            all.stopping = true;
            self.stopping.send_replace(true);
            let entries = all.entries.values();
            entries
                .map(|entry| {
                    if let Some(stop) = &entry.stop {
                        tell(stop, Stop::Engine);
                    }
                    entry.over.clone()
                })
                .collect()
        };
        for mut over in over {
            wait(&mut over).await;
        }
    }
}

/// The first reason counts.
fn tell(stop: &watch::Sender<Option<Stop>>, why: Stop) {
    stop.send_if_modified(|now| now.is_none() && now.replace(why).is_none());
}

/// An error says that it is over. Nothing is ever sent.
async fn wait(over: &mut watch::Receiver<()>) {
    while over.changed().await.is_ok() {}
}

/// Wait until somebody wants it to stop.
async fn stopped(mut stop: watch::Receiver<Option<Stop>>) -> Stop {
    loop {
        if let Some(why) = *stop.borrow_and_update() {
            return why;
        }
        if stop.changed().await.is_err() {
            // Nobody is left who could.
            std::future::pending::<()>().await;
        }
    }
}

// The setup -------------------------------------------------------------------

/// What to do in a workspace.
#[derive(Clone)]
struct Task {
    workspace: Id,
    path: PathBuf,
    repository: Known,
    command: Option<String>,
}

/// Looks again at what the user was shown, in the transaction that lets a setup
/// begin. If it fails, nothing begins.
pub(in crate::services) type Check =
    Box<dyn FnOnce(&WriteTx<'_>) -> Result<(), WorkspaceError> + Send>;

impl ProjectWorkspaces {
    /// Begin the first setup of a workspace whose folder is there. The user has
    /// asked for it together with the workspace, and saw no command then.
    pub(in crate::services) async fn begin_setup(
        &self,
        slot: Slot,
        actor: Actor,
        path: PathBuf,
        repository: Known,
        setup: Setup,
        from: &'static [WorkspaceState],
    ) -> Result<bool, WorkspaceError> {
        let check: Check = Box::new(|_| Ok(()));
        let task = (slot, path, repository, setup);
        self.begin_checked(actor, task, from, check).await
    }

    /// Returns once it is stored that the setup begins; the rest goes on by
    /// itself. False when the workspace is in none of the states `from` any
    /// more.
    async fn begin_checked(
        &self,
        actor: Actor,
        (slot, path, repository, setup): (Slot, PathBuf, Known, Setup),
        from: &'static [WorkspaceState],
        check: Check,
    ) -> Result<bool, WorkspaceError> {
        let workspace = slot.workspace.clone();
        let command = repository.setup.clone().filter(|_| setup == Setup::Run);
        let nothing = command.is_none() && repository.copy_files.is_empty();
        if nothing {
            // What an earlier attempt printed says nothing about this one.
            let (data_dir, id) = (self.inner.data_dir.clone(), workspace.clone());
            let _ = blocking(move || Ok(log::delete(&data_dir, &id))).await;
        }
        // Before anybody can read that it runs, and want to stop it.
        let stop = slot.can_stop();
        // The worktree was made while the engine was ending. Its setup is for
        // the next one, when the user says so.
        let too_late = *stop.borrow();
        let id = workspace.clone();
        let begun = self.write(move |tx| {
            check(tx)?;
            let event = |kind| state::event(actor, kind, &id);
            let (to, event) = match too_late {
                _ if nothing => (WorkspaceState::Ready, event("workspace.ready")),
                None => {
                    let event = event("workspace.setup_started");
                    (WorkspaceState::SetupRunning, event)
                }
                Some(why) => (WorkspaceState::SetupFailed, failed(&id, why.code().into())),
            };
            state::step(tx, &id, from, to, event)
        });
        if !begun.await?.value {
            return Ok(false);
        }
        if !nothing && too_late.is_none() {
            let task = Task {
                workspace,
                path,
                repository,
                command,
            };
            let service = self.clone();
            tokio::spawn(async move {
                // In a task of its own, so that a panic in it is an end too.
                let attempt = tokio::spawn(service.clone().attempt(task, stop));
                let ended = attempt.await;
                let ended = ended.unwrap_or(Err("setup_interrupted".into()));
                service.end_setup(&slot.workspace, ended).await;
            });
        }
        Ok(true)
    }

    async fn end_setup(&self, workspace: &Id, ended: Result<usize, Why>) {
        let id = workspace.clone();
        let done = self.write(move |tx| {
            let (to, event) = match ended {
                Ok(copied) => {
                    let copied = i64::try_from(copied).unwrap_or(i64::MAX);
                    let event = state::event(Actor::System, "workspace.ready", &id);
                    (WorkspaceState::Ready, event.data("copied", copied))
                }
                Err(why) => (WorkspaceState::SetupFailed, failed(&id, why)),
            };
            state::step(tx, &id, &[WorkspaceState::SetupRunning], to, event)
        });
        match (done.await, ended) {
            (Err(err), _) => tracing::error!(%err, "could not store how a setup ended"),
            (Ok(_), Err(why)) => tracing::info!(%workspace, why = why.code, "a setup failed"),
            (Ok(_), Ok(copied)) => tracing::info!(%workspace, copied, "a setup is done"),
        }
    }

    /// Returns how many files were copied.
    async fn attempt(self, task: Task, stop: watch::Receiver<Option<Stop>>) -> Result<usize, Why> {
        // Also without a command, so that nobody reads the log of an earlier
        // attempt.
        let (data_dir, id) = (self.inner.data_dir.clone(), task.workspace.clone());
        let begun = blocking(move || {
            log::begin(&data_dir, &id).map_err(|_| refused("setup_log_not_written", ""))
        });
        let log = begun.await.map_err(|_| "setup_log_not_written")?;

        // Not broken off in the middle: whoever stops this is told that it is
        // over, and then no file may turn up any more.
        let copied = self.copy(&task).await?;
        let wanted = *stop.borrow();
        if let Some(why) = wanted {
            return Err(why.code().into());
        }
        if let Some(command) = task.command {
            self.run_command(command, &task.path, log, stop).await?;
        }
        Ok(copied)
    }

    async fn copy(&self, task: &Task) -> Result<usize, Why> {
        let files = &task.repository.copy_files;
        if files.is_empty() {
            return Ok(0);
        }
        let why = |err: WorkspaceError| Why::from(known_code(err.code()));
        let found = self.at_hand(&task.repository).await.map_err(why)?;
        let (common_dir, path) = (found.common_dir.clone(), task.path.clone());
        let record = blocking(move || Ok(find_record(&common_dir, &path)?));
        let record = record.await.map_err(why)?.ok_or("workspace_incomplete")?;
        let place = (task.path.as_path(), record.git_dir.as_path());
        let spare = format!(".goober-copy-{}", Id::new());
        copy_files(&self.git(), &found, place, files, COPY, spare)
            .await
            .map_err(|bad| Why {
                code: bad.why.code,
                exit_code: None,
                file: bad.index.map(|index| index + 1),
            })
    }

    async fn run_command(
        &self,
        command: String,
        path: &Path,
        log: File,
        stop: watch::Receiver<Option<Stop>>,
    ) -> Result<(), Why> {
        let time = self.setup_time().await;
        let place = path.to_owned();
        // It runs in the folder that is opened here, whatever the path leads to
        // afterwards.
        let opened = blocking(move || Ok((open_stored(&place), Login::current(), has_terminal())));
        let (folder, login, has_terminal) = opened.await.map_err(|_| "setup_not_started")?;
        let folder = folder.ok_or("workspace_missing")?;
        let env = login.environment().and_then(|env| env.set("TERM", "dumb"));
        let mut program = login.shell(env.map_err(|_| "setup_not_started")?);
        if !has_terminal {
            program = program.args(["-i"]);
        }
        let why = stop.clone();
        let run = Run {
            label: "setup",
            program: program.args(["-c", &command]).open_dir(folder),
            input: Vec::new(),
            output: Output::Log {
                file: log,
                most: log::MOST,
            },
            time,
            stop_with: StopWith::HangUp,
            stop: Box::pin(async move {
                stopped(stop).await;
            }),
        };
        match run.to_its_end().await.map_err(|_| "setup_not_started")?.end {
            End::Exited(Some(0)) => Ok(()),
            End::Exited(code) => Err(Why {
                code: "setup_command_failed",
                exit_code: code,
                file: None,
            }),
            End::Stopped => Err(why.borrow().unwrap_or(Stop::User).code().into()),
            End::TimedOut | End::TooMuchOutput => Err("setup_timed_out".into()),
        }
    }

    async fn setup_time(&self) -> Duration {
        let minutes = self.read(|r| Ok(settings::current(r, SETUP_MINUTES)?));
        let minutes = minutes.await.ok().and_then(|it| it.as_u64());
        let minutes = minutes.and_then(|it| u32::try_from(it).ok());
        // The list of settings has the default. This is for a database that
        // could not be read.
        self.limits().setup_minute * minutes.unwrap_or(30)
    }

    /// Stop the setup of a workspace and wait for its end. Nothing happens when
    /// there is none.
    pub async fn cancel_setup(&self, id: String) -> Result<(), WorkspaceError> {
        let found = self.read(move |r| state::find(r, &id)).await?;
        if self.inner.busy.stop(&found.id, Stop::User).await {
            return Ok(());
        }
        Err(still_creating())
    }

    /// Try again after a setup that failed, with the files that the repository
    /// has now. The command is the one that the user was shown, or none.
    pub async fn retry_setup(
        &self,
        actor: Actor,
        params: RetrySetup,
    ) -> Result<(), WorkspaceError> {
        self.retry_shown(actor, params, Box::new(|_| Ok(()))).await
    }

    /// The same for somebody who has shown more than the command. `also` looks
    /// at that.
    pub(in crate::services) async fn retry_shown(
        &self,
        actor: Actor,
        params: RetrySetup,
        also: Check,
    ) -> Result<(), WorkspaceError> {
        let RetrySetup {
            id,
            setup,
            setup_command_id: shown,
        } = params;
        let (slot, found, repository) = self.slot_to_retry(id).await?;
        if !found.is_open {
            return Err(refused("project_closed", "this project is closed"));
        }
        let path = self.ready_for_setup(&found, &repository).await?;
        if repository.wire.removed {
            return Err(refused(
                "setup_not_defined",
                "the repository was removed from Goober, and its setup with it",
            ));
        }
        let is_shown = move |now: &Known| match setup {
            Setup::Run => same(Kind::Item, &shown, &now.setup_id),
            // Nothing that was shown runs.
            Setup::Skip => Ok(()),
        };
        is_shown(&repository)?;
        let id = repository.id.clone();
        let check: Check = Box::new(move |tx| {
            is_shown(&repositories::find(tx, id.as_str())?)?;
            also(tx)
        });
        let from = &[WorkspaceState::SetupFailed];
        let task = (slot, path, repository, setup);
        if self.begin_checked(actor, task, from, check).await? {
            return Ok(());
        }
        Err(not_failed())
    }

    /// The right to set up a workspace that Goober made, and what is known about
    /// both. How a setup ended is stored a moment before its slot is free, so
    /// whoever has read that waits for it.
    async fn slot_to_retry(
        &self,
        id: String,
    ) -> Result<(Slot, state::Found, Known), WorkspaceError> {
        let limit = Instant::now() + self.limits().folder;
        loop {
            let id = id.clone();
            let find = self.read(move |r| {
                let found = state::find(r, &id)?;
                let repository = match &found.repository {
                    Some(id) => Some(repositories::find(r, id.as_str())?),
                    None => None,
                };
                Ok((found, repository))
            });
            let (found, repository) = find.await?;
            let Some(repository) = repository.filter(|_| found.is_worktree) else {
                return Err(refused(
                    "workspace_is_folder",
                    "only a workspace that Goober made has a setup",
                ));
            };
            if let Some(slot) = self.slot(&found.id)? {
                return Ok((slot, found, repository));
            }
            let is_over = found.is(WorkspaceState::SetupFailed) || found.is(WorkspaceState::Ready);
            if !is_over || Instant::now() > limit {
                return Err(refused(
                    "setup_running",
                    "the setup of this workspace is running",
                ));
            }
            sleep(Duration::from_millis(5)).await;
        }
    }

    /// Whether the folder is there, and all of it.
    async fn ready_for_setup(
        &self,
        found: &state::Found,
        repository: &Known,
    ) -> Result<PathBuf, WorkspaceError> {
        let gone = || {
            if repository.wire.removed {
                return refused(
                    "repository_removed",
                    "the files of this workspace are gone, and its repository was removed from \
                     Goober; add the repository again and create a new project",
                );
            }
            refused(
                "workspace_missing",
                "the folder of this workspace is not where it was",
            )
        };
        let path = found.path.clone().ok_or_else(gone)?;
        let there = path.clone();
        let there = blocking(move || Ok(open_stored(Path::new(&there)).is_some())).await;
        if !there? {
            return Err(gone());
        }
        if !found.is(WorkspaceState::SetupFailed) {
            return Err(not_failed());
        }
        let path = PathBuf::from(path);
        if let Some(common_dir) = repository.common_dir.clone() {
            let place = path.clone();
            let record = blocking(move || Ok(find_record(&common_dir, &place)?));
            if record.await?.is_none_or(|record| record.unfinished) {
                return Err(refused(
                    "workspace_incomplete",
                    "git did not finish this workspace, so some of its files can be missing; \
                     remove the workspace, and recover it then",
                ));
            }
        }
        Ok(path)
    }

    pub async fn setup_log(&self, params: GetSetupLog) -> Result<SetupLog, WorkspaceError> {
        let GetSetupLog { id, from } = params;
        let (found, failure, unmade) = self
            .read(move |r| {
                let found = state::find(r, &id)?;
                let failure = state::last_failure(r, &found.id)?;
                let unmade = state::unmade(r, &found.id)?;
                Ok((found, failure, unmade.is_some()))
            })
            .await?;
        // An earlier attempt says nothing about this one.
        let has_failed = found.is(WorkspaceState::SetupFailed) || found.is(WorkspaceState::Missing);
        let (data_dir, id) = (self.inner.data_dir.clone(), found.id);
        let part = blocking(move || {
            log::read(&data_dir, &id, from.unwrap_or(0))
                .map_err(|_| refused("setup_log_not_read", "the log of this setup cannot be read"))
        });
        let part = part.await?;
        Ok(SetupLog {
            state: found.state,
            failure: failure.filter(|_| has_failed),
            unmade: unmade && has_failed,
            text: part.text,
            next: part.next,
            size: part.size,
        })
    }

    /// Let go of a workspace whose project is to be purged: stop its setup, and
    /// delete what that printed.
    pub(super) async fn let_go_of(&self, workspace: Id) -> Result<(), WorkspaceError> {
        if !self.inner.busy.stop(&workspace, Stop::User).await {
            return Err(still_creating());
        }
        self.delete_log(&workspace).await
    }

    /// Delete what the setup of a workspace printed.
    pub(in crate::services) async fn delete_log(
        &self,
        workspace: &Id,
    ) -> Result<(), WorkspaceError> {
        let (data_dir, workspace) = (self.inner.data_dir.clone(), workspace.clone());
        blocking(move || {
            log::delete(&data_dir, &workspace).map_err(|_| {
                refused(
                    "setup_log_not_deleted",
                    "the log of the setup could not be deleted, so nothing was; try again",
                )
            })
        })
        .await
    }

    /// Stop every setup and whatever git is busy with. Nothing can be started
    /// after this.
    pub(crate) async fn shut_down(&self) {
        if timeout(GOODBYE, self.inner.busy.close()).await.is_err() {
            tracing::warn!("stopped before every workspace was done");
        }
    }
}

fn still_creating() -> WorkspaceError {
    refused(
        "workspace_busy",
        "the workspace is being made, removed or recovered; try again in a moment",
    )
}

fn not_failed() -> WorkspaceError {
    refused(
        "setup_not_failed",
        "only a setup that failed can be tried again",
    )
}

pub(super) fn failed(workspace: &Id, why: Why) -> NewEvent {
    why.add_to(state::event(Actor::System, SETUP_FAILED, workspace))
}

/// An event can only have words that are written in the source.
fn known_code(code: &str) -> &'static str {
    const CODES: [&str; 10] = [
        "git_missing",
        "git_not_started",
        "git_timed_out",
        "git_too_old",
        "not_a_work_tree",
        "repository_changed",
        "repository_has_config_hooks",
        "repository_missing",
        "repository_too_large",
        "repository_unreadable",
    ];
    let known = CODES.into_iter().find(|it| *it == code);
    known.unwrap_or("copy_failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn nothing_begins_while_the_engine_ends() {
        let busy = Busy::new();
        let (setup, tree, later) = (Id::new(), Id::new(), Id::new());
        let take = |id: &Id| busy.take(id).map(|slot| slot.is_some());
        let setup_slot = busy.take(&setup).expect("is open").expect("is free");
        assert!(!take(&setup).expect("is open"), "one thing at a time");
        let setup_stop = setup_slot.can_stop();
        let tree_slot = busy.take(&tree).expect("is open").expect("is free");
        assert!(!busy.stop(&tree, Stop::User).await, "not while git is busy");

        let ending = busy.stopping();
        let work = async {
            let mut watching = ending.clone();
            let _ = watching.wait_for(|stopping| *stopping).await;
            assert_eq!(stopped(setup_stop).await, Stop::Engine);
            let refused = busy.take(&later).map(drop).expect_err("is closed");
            assert_eq!(refused.code(), "engine_stopping");
            drop(setup_slot);
            // Git was done just then. What comes next is told at once.
            assert_eq!(stopped(tree_slot.can_stop()).await, Stop::Engine);
            drop(tree_slot);
        };
        // Waits for both of them.
        tokio::join!(busy.close(), work);
        assert!(*ending.borrow());
        assert!(busy.stop(&setup, Stop::User).await, "it is over");
    }
}
