//! Coding runs: a coding tool of the user's, at work in a project.
//!
//! Goober starts the tool that the user has installed, in a real terminal and
//! with the user's own sign-in, and then leaves it alone. What it adds are
//! hooks, given to that one program: in a settings file of Goober's, or in an
//! argument, as its adapter says. They say what state the run is in.
//!
//! - `rows` is what is in the database.
//! - `run` looks after a run while its program runs, and is the only thing that
//!   changes its state then.
//! - `hooks` is the socket that reports come in on.
//! - `tool` chooses the tool of a run, finds it and asks for its version.
//! - `files` has the settings files.
//! - `going_on` is for a service that gives a run a text.
//! - `unseen` finds the runs that nobody has looked at since they were done.
//! - `project` says where a project has settings of a tool's own.
//!
//! What the tools are like is in the crate `goober-agents`, and nothing here
//! names one: a run's adapter is found by the `tool` that it stores.
//!
//! **What is never done.** Nothing of the tool is read or written: not its
//! settings, its credentials, its history or its transcripts. Nothing is typed
//! into its terminal. No text gets to it but as one argument, after a fixed
//! first line. And nothing starts, parks or resumes a run without an
//! [`AppOrigin`].
//!
//! **What is never told.** What a run asks is kept in memory and sent to the app
//! while it is open. It is in no event, log, database or file. A brief and the
//! folder are content.
//!
//! **One run at a time** works in a workspace. Whether there is one is looked up
//! in the transaction that enters the next.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub use goober_agents::status::Waits;
use goober_agents::status::{Busy, State};
use goober_agents::{Launch, Session, is_session_id, prompt};
use goober_protocol::agents::{
    CheckCodingTool, CodingQuestion, CodingRun, CodingStep, ListCodingRuns, ProjectToolSettings,
    ResumeCodingRun, SetCodingToolPath, ShowCodingToolHooks, StartCodingRun,
};
use goober_protocol::message::{Empty, ErrorBody, ErrorCode};
use goober_protocol::workspace::{ById, Page, StoredText, Versioned};
use goober_store::{Id, Store};
use tokio::sync::oneshot;

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

use super::terminal::{Owner, Place, Start, Terminals};
use super::workspace::folders::{FileId, Folder};
use super::workspace::{Rows, WorkspaceError};

mod errand;
mod files;
mod going_on;
mod hooks;
mod project;
mod rows;
mod run;
mod tool;
mod unseen;

pub use errand::{Entered, Errand, Looking};
pub(super) use going_on::{Delivery, ResumeRun, Stands, Takes, Until, Why, elsewhere};
use rows::NewRun;
pub(super) use rows::{GOES_ON, TURNS, began, not_ready};
use run::{Live, Message};
pub use tool::Found;
pub(super) use unseen::{Left, unseen};

/// Longer than the terminals give a program to end.
const SHUT_DOWN: Duration = Duration::from_secs(9);

/// How long things may take. Shorter only in tests.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub waits: Waits,
    /// How often a program is looked at.
    pub tick: Duration,
    /// For the tool to say its version.
    pub version: Duration,
    /// For a hook to say what it has to say. It ends sooner itself.
    pub read: Duration,
    /// Between two times that what a tool says it works on is stored.
    pub title: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            waits: Waits::default(),
            tick: Duration::from_secs(1),
            version: tool::VERSION_WAIT,
            read: Duration::from_secs(1),
            title: Duration::from_secs(60),
        }
    }
}

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Agents {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    terminals: Terminals,
    subscriptions: Subscriptions,
    /// Where the settings of runs are.
    files: PathBuf,
    /// What may be changed for a test: the program that hooks run, and times.
    tools: Mutex<(PathBuf, Limits)>,
    runs: Mutex<Runs>,
    /// See [`Agents::set_recovery`].
    recovery: Mutex<Option<Arc<dyn Errand>>>,
}

#[derive(Default)]
struct Runs {
    /// By the id of the run.
    live: HashMap<String, Arc<Live>>,
    /// Those that something is being done with.
    busy: HashSet<String>,
}

/// What to start.
pub struct StartRun {
    pub project: String,
    /// The session that it comes from.
    pub session: Option<String>,
    /// What it should do, as the user wrote it. It is stored. It is also the text
    /// for the tool (see [`goober_agents::prompt`]), unless there is an errand.
    pub brief: Option<String>,
    /// What it is started for. Gives the text for the tool.
    pub errand: Option<Box<dyn Errand>>,
    /// The name of the coding tool, such as `codex`. None for the project's own, or
    /// the one in the settings.
    pub tool: Option<String>,
    /// A folder inside of the project's workspace or of one of its build
    /// worktrees. None for the workspace.
    pub folder: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

/// A question of a run. It is in memory only, and nobody may store it.
pub(super) struct Asks {
    pub(super) terminal: Id,
    /// Grows with each question in this terminal, also when it says the same.
    pub(super) number: u64,
    pub(super) question: CodingQuestion,
    pub(super) last_step: Option<CodingStep>,
}

/// What a run would be started with.
pub(super) struct Before {
    pub(super) tool: Found,
    /// Whether the tool will tell Goober what it does, as far as anybody knows.
    pub(super) reports: bool,
}

/// The name of the coding tool that a run of this project would have. See
/// [`StartRun::tool`].
pub(super) fn tool_of(
    db: &impl Rows,
    project: &str,
    asked: Option<&str>,
) -> Result<&'static str, WorkspaceError> {
    Ok(tool::chosen(db, project, asked)?.name())
}

/// Whether a coding tool takes `@` in the middle of a text for something to read.
/// None when Goober does not know the tool.
pub(super) fn mentions_are_read(tool: &str) -> Option<bool> {
    let adapter = goober_agents::registry::named(tool)?;
    Some(adapter.guard().anywhere.contains(&'@'))
}

/// The right to do something with a run. It ends when this is dropped.
struct Turn {
    inner: Arc<Inner>,
    run: String,
}

impl Drop for Turn {
    fn drop(&mut self) {
        lock(&self.inner.runs).busy.remove(&self.run);
    }
}

/// What a program is started with, the first time and later.
struct Program {
    run: Id,
    folder: String,
    /// The one that somebody has looked at before this. None for whatever is there.
    folder_id: Option<FileId>,
    project: String,
    /// The conversation: the one that it goes on with, or the id that Goober
    /// gives a new one when the tool takes one.
    session: Option<String>,
    resumes: bool,
    argument: Option<prompt::Argument>,
    tool: tool::Found,
    cols: u16,
    rows: u16,
}

impl Agents {
    pub(crate) fn new(
        database: Database,
        terminals: Terminals,
        subscriptions: Subscriptions,
        data_dir: &Path,
    ) -> Self {
        // It is shipped beside the engine.
        let hook = std::env::current_exe().unwrap_or_default();
        let hook = hook.with_file_name("goober-hook");
        Self {
            inner: Arc::new(Inner {
                database,
                terminals,
                subscriptions,
                files: data_dir.join(files::DIR),
                tools: Mutex::new((hook, Limits::default())),
                runs: Mutex::default(),
                recovery: Mutex::default(),
            }),
        }
    }

    /// For tests, which cannot wait as long as a user.
    pub fn set_limits(&self, limits: Limits) {
        lock(&self.inner.tools).1 = limits;
    }

    /// For tests, which have to know whether a hook got through: how many reports
    /// of a run have counted, and how many connections of its hooks are still
    /// being looked at. The terminal says of which program, because a run can go
    /// on with another one. None when its program does not run.
    pub fn reports(&self, run: &str) -> Option<(String, u64, usize)> {
        let live = self.live(run)?;
        let (taken, open) = live.reports();
        Some((live.terminal.to_string(), taken, open))
    }

    /// Why each run is in its state, by its id. None where the state says it
    /// all. Only those whose program runs or is just starting are in it.
    pub(super) fn reasons(&self) -> HashMap<String, Option<String>> {
        let live: Vec<_> = lock(&self.inner.runs).live.values().cloned().collect();
        let reason = |it: &Arc<Live>| (it.run.to_string(), it.shown().reason);
        live.iter().map(reason).collect()
    }

    /// For tests, whose engine is not beside the program that hooks run.
    pub fn set_hook_program(&self, path: PathBuf) {
        lock(&self.inner.tools).0 = path;
    }

    fn limits(&self) -> Limits {
        lock(&self.inner.tools).1
    }

    /// For the engine to call once, before anything can start.
    pub(crate) async fn recover(&self) {
        files::clear(&self.inner.files);
        self.take_back_unstarted().await;
    }

    /// Wait until the end of each run is in the database. The terminals end the
    /// programs.
    pub(crate) async fn shut_down(&self) {
        let all: Vec<_> = lock(&self.inner.runs).live.values().cloned().collect();
        let over = async {
            for live in all {
                live.is_over().await;
            }
        };
        // What is not there by then is found to be lost at the next start.
        if tokio::time::timeout(SHUT_DOWN, over).await.is_err() {
            tracing::warn!("stopped before the end of all coding runs was stored");
        }
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&goober_store::Reader<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<T, WorkspaceError> {
        self.inner.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut goober_store::WriteTx<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<T, WorkspaceError> {
        let job = move |store: &Store| store.write(job);
        Ok(self.inner.database.run(job).await?.value)
    }

    // Looking -----------------------------------------------------------------

    pub async fn get(&self, id: String) -> Result<Versioned<CodingRun>, WorkspaceError> {
        let mut found = self.read(move |r| rows::get(r, &id)).await?;
        self.add_live(&mut found.value);
        Ok(found)
    }

    pub async fn list(&self, params: ListCodingRuns) -> Result<Page<CodingRun>, WorkspaceError> {
        let mut page = self.read(move |r| rows::list(r, &params)).await?;
        page.items.iter_mut().for_each(|it| self.add_live(it));
        Ok(page)
    }

    fn add_live(&self, run: &mut CodingRun) {
        // Its program has ended, and that may not be everywhere yet.
        if !rows::OVER.contains(&run.state.as_str()) {
            run.live = self.live(&run.id).map(|live| live.shown());
        }
    }

    fn live(&self, run: &str) -> Option<Arc<Live>> {
        lock(&self.inner.runs).live.get(run).cloned()
    }

    /// The run in a terminal.
    fn run_in(&self, terminal: &Id) -> Option<Arc<Live>> {
        let runs = lock(&self.inner.runs);
        let mut live = runs.live.values();
        live.find(|live| live.terminal == *terminal).cloned()
    }

    /// The user has looked at a run that is done, that has failed, or that has
    /// ended.
    pub async fn seen(&self, _origin: &AppOrigin, id: String) -> Result<Empty, WorkspaceError> {
        let run = id.clone();
        self.write(move |tx| unseen::seen(tx, &run)).await?;
        if let Some(live) = self.live(&id) {
            let _ = live.say(Message::Seen).await;
        }
        Ok(Empty {})
    }

    /// What a run asks at this moment, and the terminal that it does so in. None
    /// when it asks nothing.
    pub(super) fn asks(&self, run: &str) -> Option<Asks> {
        let live = self.live(run)?;
        let (number, shown) = live.asks()?;
        Some(Asks {
            terminal: live.terminal.clone(),
            number,
            question: shown.question?,
            last_step: shown.last_step,
        })
    }

    // Before a start ----------------------------------------------------------

    /// What a run would be started with now, for whoever shows it to the user
    /// first. Everything that would refuse a start here refuses this too, except
    /// that another run is at work there.
    pub(super) async fn before(
        &self,
        project: String,
        tool: Option<String>,
        folder: String,
    ) -> Result<Before, WorkspaceError> {
        let folder = real_folder(folder).await?;
        let adapter = self.read(move |r| {
            rows::place(r, &project, Some(&folder))?;
            tool::chosen(r, &project, tool.as_deref())
        });
        let tool = self.find_tool(adapter.await?).await?;
        Ok(Before {
            reports: self.reports_of(&tool).await?,
            tool,
        })
    }

    /// The run that is at work in this folder of a workspace or build worktree.
    pub(super) async fn at_work(
        &self,
        project: String,
        root: String,
    ) -> Result<Option<CodingRun>, WorkspaceError> {
        let found = self.read(move |r| {
            let run = rows::at_work(r, &project, &root, None)?;
            run.map(|run| rows::get(r, &run)).transpose()
        });
        let mut run = found.await?.map(|it| it.value);
        run.iter_mut().for_each(|it| self.add_live(it));
        Ok(run)
    }

    /// The runs of this tool that are open in this folder, the one that was used last
    /// first.
    pub(super) async fn open_in(
        &self,
        project: &str,
        folder: &str,
        tool: &str,
    ) -> Result<Vec<String>, WorkspaceError> {
        let [project, folder, tool] = [project, folder, tool].map(str::to_owned);
        self.read(move |r| Ok(rows::open_in(r, &project, &folder, &tool)?))
            .await
    }

    // Starting ----------------------------------------------------------------

    /// Start a coding tool in a project. Takes the origin over, because this
    /// goes on to its end also when the client is gone: a run that is in the
    /// database and not in a terminal would keep the next one out.
    pub async fn start(
        &self,
        origin: AppOrigin,
        start: StartRun,
    ) -> Result<Versioned<CodingRun>, WorkspaceError> {
        let service = self.clone();
        to_its_end(async move { service.start_now(&origin, start).await }).await
    }

    async fn start_now(
        &self,
        origin: &AppOrigin,
        start: StartRun,
    ) -> Result<Versioned<CodingRun>, WorkspaceError> {
        let errand: Option<Arc<dyn Errand>> = start.errand.map(Arc::from);
        let (project, asked) = (start.project.clone(), start.tool);
        let adapter = self.read(move |r| tool::chosen(r, &project, asked.as_deref()));
        let adapter = adapter.await?;
        let guard = adapter.guard();
        // That of an errand is made later, in the transaction.
        let given = match errand {
            None => argument("brief", start.brief.as_deref(), guard)?,
            Some(_) => None,
        };
        let folder = match start.folder {
            Some(folder) => Some(real_folder(folder).await?),
            None => None,
        };
        let has_text = errand.is_some() || given.is_some();
        // Before a shell is started for nothing.
        let (project, at) = (start.project.clone(), folder.clone());
        let settled = self.read(move |r| rows::settle(r, &project, at.as_deref(), None, has_text));
        settled.await?;
        let tool = self.find_tool(adapter).await?;

        // Everything that can fail comes before the run is in the database.
        let run = Id::new();
        let conversation = match adapter.names_sessions() {
            true => Some(new_session_id()?),
            false => None,
        };
        let session = match &start.session {
            Some(session) => Some(Id::parse(session).map_err(|_| {
                refused(
                    "session_not_found",
                    "there is no such session in this project",
                )
            })?),
            None => None,
        };
        let new = NewRun {
            id: run.clone(),
            session,
            tool: adapter.name(),
            brief: start.brief,
            has_text,
        };
        if let Some(errand) = &errand {
            errand.look().await?;
        }
        let project = start.project.clone();
        let (id, for_it) = (run.clone(), errand.clone());
        let entered = self.write(move |tx| {
            let (project, folder) = rows::settle(tx, &project, folder.as_deref(), None, has_text)?;
            rows::enter(tx, new, &project, &folder)?;
            let text = match for_it {
                None => given,
                Some(errand) => {
                    let entered = Entered {
                        run: &id,
                        project: &project,
                        folder: &folder,
                        tool: &tool,
                    };
                    argument("errand", errand.enter(tx, &entered)?.as_deref(), guard)?
                }
            };
            Ok((folder, text, tool))
        });
        let (folder, argument, tool) = entered.await?;
        let program = Program {
            run: run.clone(),
            folder,
            folder_id: None,
            project: start.project,
            session: conversation,
            resumes: false,
            argument,
            tool,
            cols: start.cols,
            rows: start.rows,
        };
        if let Err(err) = self.run_program(origin, program, None).await {
            self.take_back(&run, errand).await;
            return Err(err);
        }
        if let Some(errand) = errand {
            self.tell_started(&run, errand).await;
        }
        self.get(run.to_string()).await
    }

    /// Start the program of a run that is in the database as `starting`. `known`
    /// is the conversation that it has been in.
    async fn run_program(
        &self,
        origin: &AppOrigin,
        program: Program,
        known: Option<String>,
    ) -> Result<(), WorkspaceError> {
        let inner = &self.inner;
        let folder_id = match program.folder_id {
            Some(known) => known,
            None => known_folder(program.folder.clone()).await?,
        };
        let adapter = program.tool.adapter;
        let hook = lock(&inner.tools).0.clone();
        let (dir, terminal) = (inner.files.clone(), Id::new());
        let (settings, id) = (adapter.settings(&hook), terminal.clone());
        let checked = hook.clone();
        let written = tokio::task::spawn_blocking(move || {
            // Without it the run would have no state, so it is an error now and
            // not a mystery later. A tool can get its path as text.
            if !checked.is_absolute() || checked.to_str().is_none() || !checked.is_file() {
                return Err("the program for hooks is missing");
            }
            let Some(settings) = settings else {
                return Ok(None);
            };
            let written = files::write(&dir, &id, &settings);
            written
                .map(Some)
                .map_err(|_| "the settings could not be written")
        });
        let written = written.await.unwrap_or(Err("interrupted"));
        let settings = written.map_err(|why| internal(&why))?;

        let launch = Launch {
            program: &program.tool.program,
            hook: &hook,
            settings: settings.as_deref(),
            session: match &program.session {
                Some(id) if program.resumes => Session::Resume(id),
                session => Session::New(session.as_deref()),
            },
            prompt: program.argument.as_ref(),
        };
        let start = Start {
            id: terminal.clone(),
            argv: adapter.launch(&launch),
            place: Place::Known {
                path: program.folder.clone(),
                folder: folder_id,
                project: program.project,
            },
            owner: Owner::CodingRun(program.run.clone()),
            inherit: Vec::new(),
            env: adapter.variables(&launch),
            cols: program.cols,
            rows: program.rows,
        };
        // Before the program, whose first hook can be faster than the answer.
        let run = program.run;
        let folder = (program.folder, folder_id);
        let (live, messages) = Live::new(run, terminal, folder, program.session, adapter);
        let key = live.run.to_string();
        lock(&inner.runs).live.insert(key, Arc::clone(&live));
        match inner.terminals.start(origin, start).await {
            Ok(_) => {
                tokio::spawn(self.clone().look_after(live, messages, known));
                Ok(())
            }
            Err(err) => {
                self.forget(&live);
                files::remove(&inner.files, &live.terminal).await;
                Err(err)
            }
        }
    }

    // Parking and going on ----------------------------------------------------

    /// Nobody does two things with a run at the same time.
    fn turn(&self, run: &str) -> Result<Turn, WorkspaceError> {
        if !lock(&self.inner.runs).busy.insert(run.to_owned()) {
            return Err(refused(
                "run_busy",
                "this run is being started, parked or resumed; try again in a moment",
            ));
        }
        Ok(Turn {
            inner: Arc::clone(&self.inner),
            run: run.to_owned(),
        })
    }

    /// End the program of a run that waits for the user, to go on with its
    /// conversation later. Its terminal still shows what it showed.
    pub async fn park(
        &self,
        origin: AppOrigin,
        id: String,
    ) -> Result<Versioned<CodingRun>, WorkspaceError> {
        let service = self.clone();
        to_its_end(async move {
            let _turn = service.turn(&id)?;
            let run = id.clone();
            service.read(move |r| rows::find(r, &run).map(drop)).await?;
            service.park_now(&origin, &id).await?;
            service.get(id).await
        })
        .await
    }

    async fn park_now(&self, origin: &AppOrigin, id: &str) -> Result<(), WorkspaceError> {
        let not_running = || refused("run_not_running", "the program of this run has ended");
        let live = self.live(id).ok_or_else(not_running)?;
        let (answer, answered) = oneshot::channel();
        let asked = live.say(Message::Park(answer)).await;
        asked.map_err(|()| not_running())?;
        match answered.await {
            Err(_) => return Err(not_running()),
            Ok(Err(busy)) => return Err(refuse_busy(busy)),
            Ok(Ok(())) => {}
        }
        // As when the user closes the window of a terminal.
        if let Err(err) = self
            .inner
            .terminals
            .kill(origin, live.terminal.as_str())
            .await
        {
            let _ = live.say(Message::NotParked).await;
            return Err(err);
        }
        live.is_over().await;
        Ok(())
    }

    /// Go on with the conversation of a run, in a new terminal. With `prompt`,
    /// one that is done or idle is parked first.
    pub async fn resume(
        &self,
        origin: AppOrigin,
        params: ResumeCodingRun,
    ) -> Result<Versioned<CodingRun>, WorkspaceError> {
        let service = self.clone();
        to_its_end(async move { service.resume_now(&origin, params.into()).await }).await
    }

    async fn resume_now(
        &self,
        origin: &AppOrigin,
        params: ResumeRun,
    ) -> Result<Versioned<CodingRun>, WorkspaceError> {
        let id = params.id;
        let delivery = params.delivery;
        let _turn = self.turn(&id)?;
        let key = id.clone();
        let found = self.read(move |r| rows::find(r, &key)).await?;
        // The tool that it was started with, whatever the project says now.
        let adapter = tool::adapter(&found.run.tool)?;
        let argument = argument("prompt", params.prompt.as_deref(), adapter.guard())?;
        let runs = !rows::OVER.contains(&found.run.state.as_str());
        let is_for = params.conversation.as_deref();
        if is_for.is_some() && found.session.as_deref() != is_for {
            return Err(elsewhere());
        }
        let busy = || {
            refused(
                "run_busy",
                "this run is at work; wait until it is done, or go to its terminal",
            )
        };
        if runs {
            let waits = [State::Done, State::Idle].map(State::as_str);
            if argument.is_none() || !waits.contains(&found.run.state.as_str()) {
                return Err(busy());
            }
        }
        let unverified = || {
            WorkspaceError::refused(
                "session_id_unverified",
                format!(
                    "Goober is not certain which conversation this run was in; {} can list them in \
                     a terminal",
                    adapter.title()
                ),
            )
        };
        let session = found.session.filter(|it| is_session_id(it));
        let session = session.ok_or_else(unverified)?;
        // Another conversation was reported after the first one, so which is the
        // real one is not certain: no text goes to either. Without text the user
        // sees which one it is.
        if found.run.session_changed && argument.is_some() {
            return Err(unverified());
        }
        let StoredText::Text(folder) = found.run.folder else {
            return Err(refused(
                "folder_not_found",
                "the folder of this run was purged, so nobody knows where it was",
            ));
        };
        let project = found.run.project_id;
        let (at, itself, of) = (folder.clone(), id.clone(), project.clone());
        let has_text = argument.is_some();
        self.read(move |r| rows::settle(r, &of, Some(&at), Some(&itself), has_text))
            .await?;
        // Everything that can be wrong is looked at before the run is ended.
        let tool = self.find_tool(adapter).await?;
        if let Some(stood) = params.stood {
            let now = self.stands(&id).await?;
            if now.is_elsewhere(Some(&session)) {
                return Err(elsewhere());
            }
            if now.takes != stood {
                return Err(busy());
            }
        }
        // A link or another folder can be in its place by now. The start looks once more,
        // at the folder that it has opened.
        let folder_id = known_folder(folder.clone()).await?;
        let live = self.live(&id);
        if live.is_some_and(|live| live.folder_id != folder_id) {
            return Err(folder_changed());
        }
        if let Some(told) = delivery.clone() {
            self.read(move |r| told.look(r)).await?;
        }
        if runs {
            self.park_now(origin, &id).await?;
        }

        // Nothing says anything about it any more, so this is how it stays. Until just
        // now the user could type in its terminal.
        let key = id.clone();
        let last = self.read(move |r| Ok((rows::find(r, &key)?.session, rows::is_empty(r, &key)?)));
        let (last, is_empty) = last.await?;
        if last.as_ref() != Some(&session) {
            return Err(elsewhere());
        }
        // Its tool has not kept a conversation in which nothing was said, and would find
        // none. Another one takes its place, and it is still the same run.
        let conversation = match is_empty {
            true => new_session_id()?,
            false => session.clone(),
        };

        let run = Id::parse(&id)?;
        let (key, at, of) = (run.clone(), folder.clone(), project.clone());
        let before = if runs {
            "parked".to_owned()
        } else {
            found.run.state
        };
        let from = before.clone();
        let (gets, told) = (argument.clone(), delivery.clone());
        let entered = self.write(move |tx| {
            rows::settle(tx, &of, Some(&at), Some(key.as_str()), has_text)?;
            rows::resume(tx, &key, &from, has_text)?;
            match (told, gets) {
                (Some(told), Some(gets)) => told.enter(tx, &key, gets.as_str()),
                _ => Ok(()),
            }
        });
        entered.await?;
        let program = Program {
            run: run.clone(),
            folder,
            folder_id: Some(folder_id),
            project,
            session: Some(conversation),
            resumes: !is_empty,
            argument,
            tool,
            cols: params.cols,
            rows: params.rows,
        };
        if let Err(err) = self.run_program(origin, program, Some(session)).await {
            let key = run.clone();
            let back = self.write(move |tx| {
                if let Some(told) = delivery.filter(|_| has_text) {
                    told.not_started(tx, &key)?;
                }
                rows::not_resumed(tx, &key, &before)
            });
            if let Err(err) = back.await {
                tracing::error!(%run, %err, "could not say that a coding run was not resumed");
            }
            return Err(err);
        }
        if let Some(told) = delivery.filter(|_| has_text) {
            let key = run.clone();
            let begun = self.write(move |tx| told.started(tx, &key));
            if let Err(err) = begun.await {
                // It runs. Only what follows from that is not written down.
                tracing::error!(%run, %err, "could not say that a coding run has got a text");
            }
        }
        self.get(id).await
    }
}

/// Do it to its end, also when whoever asked is gone.
pub(super) async fn to_its_end<T: Send + 'static>(
    job: impl Future<Output = Result<T, WorkspaceError>> + Send + 'static,
) -> Result<T, WorkspaceError> {
    let done = tokio::spawn(job).await;
    done.unwrap_or_else(|_| Err(internal(&"a coding run failed in the middle of something")))
}

/// The text for the tool, written out as its guard says. The card that asks the
/// user shows what this makes, from the same text.
pub(super) fn argument(
    field: &'static str,
    text: Option<&str>,
    guard: prompt::Guard,
) -> Result<Option<prompt::Argument>, WorkspaceError> {
    let Some(text) = text else { return Ok(None) };
    prompt::argument_for(text, guard).map(Some).map_err(|why| {
        let code = match why {
            prompt::Refused::Empty => "prompt_empty",
            prompt::Refused::TooLong => "prompt_too_long",
        };
        WorkspaceError::refused(code, format!("{field}: {why}"))
    })
}

/// The folder as the drive spells it.
async fn real_folder(path: String) -> Result<String, WorkspaceError> {
    opened(move || Ok(Folder::open(&path)?.path().to_owned())).await
}

/// Which folder it is that a run works in. That is stored as the drive has spelled it, so
/// one that has a link in it now, or another path, is another folder.
async fn known_folder(path: String) -> Result<FileId, WorkspaceError> {
    opened(move || {
        let folder = Folder::open_stored(&path)?;
        match folder.path() == path {
            true => Ok(folder.id()),
            false => Err(folder_changed()),
        }
    })
    .await
}

fn folder_changed() -> WorkspaceError {
    refused(
        "folder_changed",
        "the folder of this run was moved or replaced",
    )
}

async fn opened<T: Send + 'static>(
    open: impl FnOnce() -> Result<T, WorkspaceError> + Send + 'static,
) -> Result<T, WorkspaceError> {
    let opened = tokio::task::spawn_blocking(open);
    let failed = || refused("folder_unreadable", "folder: cannot be opened");
    opened.await.unwrap_or_else(|_| Err(failed()))
}

/// A random UUID, in the form of version 4.
fn new_session_id() -> Result<String, WorkspaceError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| internal(&err))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|it| format!("{it:02x}")).collect();
    let parts = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ];
    Ok(parts.join("-"))
}

fn refuse_busy(busy: Busy) -> WorkspaceError {
    match busy {
        Busy::State => refused("run_busy", "only a run that is done or idle can be parked"),
        Busy::Background => refused(
            "run_has_background_work",
            "something that this run has started still goes on, or it will wake up by itself; \
             parking would end that",
        ),
        Busy::BackgroundUnknown => refused(
            "run_background_unknown",
            "this run did not say whether something goes on in the background, which parking \
             would end",
        ),
    }
}

/// An event can only have words that are written in the source.
fn known_state(state: &str) -> &'static str {
    let live = State::ALL.map(State::as_str);
    let mut all = live.into_iter().chain(rows::OVER);
    all.find(|it| *it == state).unwrap_or("unknown")
}

fn refused(code: &'static str, message: &'static str) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

/// A fault in the engine. `err` goes into the log, so it must not have anything
/// in it that the user wrote.
fn internal(err: &dyn std::fmt::Display) -> WorkspaceError {
    tracing::error!(%err, "a coding run failed");
    let message = "the engine failed to handle this; its log says more";
    WorkspaceError::Refused(ErrorBody::new(ErrorCode::Internal, message))
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl From<StartCodingRun> for StartRun {
    fn from(params: StartCodingRun) -> Self {
        Self {
            project: params.project_id,
            session: params.session_id,
            brief: params.brief,
            errand: None,
            tool: params.tool,
            folder: params.folder,
            cols: params.cols,
            rows: params.rows,
        }
    }
}

/// Everything the app can ask this service for.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, service: &Agents) {
    let mut on = Methods { registry, service: service.clone() };
    on.add("coding_run.start", |it, origin, p: StartCodingRun| async move { it.start(origin, p.into()).await });
    on.add("coding_run.get", |it, _, p: ById| async move { it.get(p.id).await });
    on.add("coding_run.list", |it, _, p: ListCodingRuns| async move { it.list(p).await });
    on.add("coding_run.seen", |it, origin, p: ById| async move { it.seen(&origin, p.id).await });
    on.add("coding_run.park", |it, origin, p: ById| async move { it.park(origin, p.id).await });
    on.add("coding_run.resume", |it, origin, p: ResumeCodingRun| async move { it.resume(origin, p).await });
    on.add("coding_tool.check", |it, _, p: CheckCodingTool| async move { it.check_tool(p).await });
    on.add("coding_tool.set_path", |it, origin, p: SetCodingToolPath| async move { it.set_tool_path(&origin, p).await });
    on.add("coding_tool.hooks", |it, _, p: ShowCodingToolHooks| async move { it.tool_hooks(p).await });
    on.add("coding_tool.project_settings", |it, _, p: ProjectToolSettings| async move { it.project_settings(p).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    service: Agents,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Agents, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let service = self.service.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(service.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

/// What the compiler must refuse. Starting a coding tool takes an origin, which
/// only a request of the app has. This compiles:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::agents::{Agents, StartRun};
///
/// async fn start(agents: &Agents, origin: AppOrigin, run: StartRun) {
///     let _ = agents.start(origin, run).await;
/// }
/// ```
///
/// and these, for somebody without one, do not:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::agents::{Agents, StartRun};
///
/// async fn start(agents: &Agents, origin: AppOrigin, run: StartRun) {
///     let _ = agents.start(run).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::agents::{Agents, StartRun};
///
/// async fn park(agents: &Agents, origin: AppOrigin, run: StartRun) {
///     let _ = agents.park(String::new()).await;
/// }
/// ```
#[cfg(doctest)]
pub mod run_origin {}
