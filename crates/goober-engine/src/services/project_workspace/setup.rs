//! Making a new worktree ready: copying the files that the user listed, and
//! then running the command that the user typed.
//!
//! The command goes to the user's own shell as it is, `$SHELL -l -i -c
//! <command>`, in the worktree. It is the one text that the engine runs through
//! a shell. It can come from `repository.set_setup` only, which needs an
//! `AppOrigin`.
//!
//! Whatever goes wrong, the worktree and its branch stay. The workspace is then
//! `setup_failed`, the event says why with a code, and the user can try again.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use goober_protocol::project_workspace::{GetSetupLog, RetrySetup, SetupLog};
use goober_protocol::workspace::{Setup, WorkspaceState};
use goober_store::{Actor, Id, NewEvent};
use goober_worktree::{End, Job, Output, StopWith, copy_files, find_record};
use nix::unistd::{Uid, User};
use tokio::sync::watch;

use crate::services::workspace::folders::Folder;
use crate::services::workspace::{Rows, WorkspaceError};

use super::repositories::{self, Known};
use super::state::{self, SETUP_FAILED, Why};
use super::{COPY, ProjectWorkspaces, blocking, lock, log, refused};

/// The setting for how long a setup command may run, in minutes.
const SETUP_MINUTES: &str = "workspaces.setup_minutes";

/// What a shell needs to be the one that the user knows. The user's own start-up
/// files set the rest.
const INHERITED: [&str; 11] = [
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LOGNAME",
    "PATH",
    "SHELL",
    // For installing from a private repository.
    "SSH_AUTH_SOCK",
    "TMPDIR",
    "USER",
    "XDG_CONFIG_HOME",
];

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
/// in each.
#[derive(Default)]
pub(super) struct Busy(Arc<Mutex<HashMap<Id, Entry>>>);

struct Entry {
    /// None while the worktree is being made, which is not stopped half way.
    stop: Option<watch::Sender<Option<Stop>>>,
    /// Closed once it is over.
    over: watch::Receiver<()>,
}

/// The right to do something in a workspace. It ends when this is dropped.
pub(super) struct Slot {
    all: Arc<Mutex<HashMap<Id, Entry>>>,
    workspace: Id,
    _over: watch::Sender<()>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        lock(&self.all).remove(&self.workspace);
    }
}

impl Slot {
    pub(super) fn workspace(&self) -> &Id {
        &self.workspace
    }

    /// From here on it can be stopped. Returns where to look for that.
    fn can_stop(&self) -> watch::Receiver<Option<Stop>> {
        let (send, receive) = watch::channel(None);
        if let Some(entry) = lock(&self.all).get_mut(&self.workspace) {
            entry.stop = Some(send);
        }
        receive
    }
}

impl Busy {
    /// None when something is being done there already.
    pub(super) fn take(&self, workspace: &Id) -> Option<Slot> {
        let mut all = lock(&self.0);
        if all.contains_key(workspace) {
            return None;
        }
        let (over, wait) = watch::channel(());
        all.insert(
            workspace.clone(),
            Entry {
                stop: None,
                over: wait,
            },
        );
        Some(Slot {
            all: Arc::clone(&self.0),
            workspace: workspace.clone(),
            _over: over,
        })
    }

    /// Stop what is being done there and wait for its end. False when it is
    /// something that is not stopped.
    async fn stop(&self, workspace: &Id, why: Stop) -> bool {
        let mut over = {
            let all = lock(&self.0);
            let Some(entry) = all.get(workspace) else {
                return true;
            };
            let Some(stop) = &entry.stop else {
                return false;
            };
            // The first reason counts.
            stop.send_if_modified(|now| now.is_none() && now.replace(why).is_none());
            entry.over.clone()
        };
        // An error says that it is over. Nothing is ever sent.
        while over.changed().await.is_ok() {}
        true
    }

    fn all(&self) -> Vec<Id> {
        lock(&self.0).keys().cloned().collect()
    }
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

impl ProjectWorkspaces {
    /// Begin the setup of a workspace whose folder is there. Returns once that
    /// is stored; the rest goes on by itself. False when the workspace is in
    /// none of the states `from` any more.
    pub(super) async fn begin_setup(
        &self,
        slot: Slot,
        actor: Actor,
        path: PathBuf,
        repository: Known,
        setup: Setup,
        from: &'static [WorkspaceState],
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
        let id = workspace.clone();
        let begun = self.write(move |tx| {
            let (to, kind) = if nothing {
                (WorkspaceState::Ready, "workspace.ready")
            } else {
                (WorkspaceState::SetupRunning, "workspace.setup_started")
            };
            state::step(tx, &id, from, to, state::event(actor, kind, &id))
        });
        if !begun.await?.value {
            return Ok(false);
        }
        if !nothing {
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
        let shell = blocking(move || {
            // The last look before something runs there.
            Folder::open_stored(&place.to_string_lossy())?;
            Ok((login_shell(), has_terminal()))
        });
        let (shell, has_terminal) = shell.await.map_err(|_| "workspace_missing")?;
        let mut args: Vec<OsString> = vec!["-l".into()];
        if !has_terminal {
            args.push("-i".into());
        }
        args.extend(["-c".into(), command.into()]);
        let why = stop.clone();
        let job = Job {
            label: "setup",
            program: shell,
            args,
            inherit: &INHERITED,
            set: vec![("TERM", "dumb".into())],
            dir: path.to_owned(),
            input: Vec::new(),
            output: Output::Log {
                file: log,
                most: log::MOST,
            },
            time,
            stop_with: StopWith::HangUp,
            cancel: Some(Box::pin(async move {
                stopped(stop).await;
            })),
        };
        let done = self.git().runner().run(job).await;
        match done.map_err(|_| "setup_not_started")?.end {
            End::Exited(Some(0)) => Ok(()),
            End::Exited(code) => Err(Why {
                code: "setup_command_failed",
                exit_code: code,
                file: None,
            }),
            End::Cancelled => Err(why.borrow().unwrap_or(Stop::User).code().into()),
            End::TimedOut | End::TooMuchOutput => Err("setup_timed_out".into()),
        }
    }

    async fn setup_time(&self) -> Duration {
        let minutes = self.read(|r| {
            let sql = "SELECT value FROM setting WHERE key = ?1 AND typeof(value) = 'integer'";
            Ok(r.one(sql, [SETUP_MINUTES], |row| row.get::<_, i64>(0))?)
        });
        let minutes = minutes.await.ok().flatten();
        match minutes.and_then(|it| u64::try_from(it).ok()) {
            Some(minutes @ 1..=1440) => Duration::from_secs(minutes * 60),
            _ => self.limits().setup,
        }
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

    /// Try again after a setup that failed, with the command and the files that
    /// the repository has now.
    pub async fn retry_setup(
        &self,
        actor: Actor,
        params: RetrySetup,
    ) -> Result<(), WorkspaceError> {
        let RetrySetup { id, setup } = params;
        let (found, repository) = self
            .read(move |r| {
                let found = state::find(r, &id)?;
                let repository = match &found.repository {
                    Some(id) => Some(repositories::find(r, id.as_str())?),
                    None => None,
                };
                Ok((found, repository))
            })
            .await?;
        let Some(repository) = repository.filter(|_| found.is_worktree) else {
            return Err(refused(
                "workspace_is_folder",
                "only a workspace that Goober made has a setup",
            ));
        };
        let running = || refused("setup_running", "the setup of this workspace is running");
        let slot = self.inner.busy.take(&found.id).ok_or_else(running)?;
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
        let from = &[WorkspaceState::SetupFailed];
        let begun = self.begin_setup(slot, actor, path, repository, setup, from);
        if begun.await? {
            return Ok(());
        }
        Err(not_failed())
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
        let there = blocking(move || Folder::open_stored(&there).map(drop)).await;
        there.map_err(|_| gone())?;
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
                     close the project, move the folder to the Trash, and create a new one",
                ));
            }
        }
        Ok(path)
    }

    pub async fn setup_log(&self, params: GetSetupLog) -> Result<SetupLog, WorkspaceError> {
        let GetSetupLog { id, from } = params;
        let (found, failure) = self
            .read(move |r| {
                let found = state::find(r, &id)?;
                let failure = state::last_failure(r, &found.id)?;
                Ok((found, failure))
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
        let data_dir = self.inner.data_dir.clone();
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

    /// Stop every setup. For the engine to call when it ends.
    pub(crate) async fn shut_down(&self) {
        for workspace in self.inner.busy.all() {
            self.inner.busy.stop(&workspace, Stop::Engine).await;
        }
    }
}

fn still_creating() -> WorkspaceError {
    refused(
        "workspace_busy",
        "the workspace is still being made; try again in a moment",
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

/// The shell that the user has chosen.
fn login_shell() -> PathBuf {
    let chosen = std::env::var_os("SHELL").map(PathBuf::from);
    let account = || User::from_uid(Uid::current()).ok().flatten();
    chosen
        .filter(|shell| shell.is_absolute() && shell.is_file())
        .or_else(|| account().map(|user| user.shell))
        .unwrap_or_else(|| "/bin/zsh".into())
}

/// Whether the engine was started in a terminal and is still attached to it,
/// which happens only during development. An interactive shell would want that
/// terminal for itself, and wait for it for ever.
fn has_terminal() -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    File::options()
        .read(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
        .open("/dev/tty")
        .is_ok()
}
