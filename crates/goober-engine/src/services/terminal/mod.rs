//! Terminals: shells and other programs of the user, and the views of them.
//!
//! A terminal belongs to the engine and not to the app. It goes on when the app
//! quits, and the app finds it again when it comes back.
//!
//! - **What runs** is an argument vector. It is started through the user's
//!   login shell, see [`crate::login`], but nothing in it is ever read by that
//!   shell as text.
//! - **Who may** is decided by types. Starting a program takes an
//!   [`AppOrigin`]. Typing takes one too, and there is no function for it: the
//!   code behind `terminal.input` is private to this module, and the method is
//!   the only thing that leads to it.
//! - **What a terminal shows**, what is typed and what was started are not in
//!   the log, not in an event and not in the database. Only the folder is in
//!   the database, and the name that the user gives it, as text that can be
//!   purged. The title that a coding tool gives it is only in memory
//!   here; its run keeps the last one.
//! - **One app at a time.** While the connection that last used a terminal is
//!   open, no other connection can look at it or type into it.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use goober_protocol::handshake::Token;
use goober_protocol::message::{Empty, ErrorBody, ErrorCode};
use goober_protocol::terminal::{
    self as wire, AttachTerminal, Attached, CloseTerminal, ClosedTerminal, DetachTerminal,
    ListTerminals, RenameTerminal, ResizeTerminal, SpawnTerminal, StreamBinding, TerminalActivity,
    TerminalInput, TerminalLimits, TerminalScreen,
};
use goober_protocol::workspace::{ById, Page, Versioned};
use goober_pty::{End, ExitStatus, GridMode, Pty, PtyError, Screen, TermSize, Terminal};
use goober_store::{Id, Store};
use nix::sys::resource::{Resource, getrlimit};
use serde::Serialize;
use subtle::ConstantTimeEq;
use tokio::runtime::Handle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::auth::new_token;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::login::Login;
use crate::process::Kernel;
use crate::registry::Registry;
use crate::spawn::{Environment, HostError, SpawnError};
use crate::subscriptions::Subscriptions;

use super::Context;
use super::workspace::WorkspaceError;
use input::Input;
use quiet::Runs;
pub(crate) use streams::{Bound, Claim, Streams};

mod input;
mod names;
mod numbers;
mod place;
mod quiet;
mod rows;
mod streams;
mod titles;

pub use place::Place;
pub use rows::Owner;

/// How long a program gets to end after the terminal was hung up.
const GRACE: Duration = Duration::from_secs(3);

/// How long one that was killed gets to disappear, and its end to be written
/// down.
const KILL_WAIT: Duration = Duration::from_secs(5);

/// How long a new view waits for the client to read the snapshots of others.
/// Not for ever, or a client that reads none could not even leave.
const SNAPSHOT_WAIT: Duration = Duration::from_secs(30);

/// Descriptors that terminals leave to the rest of the engine. Without any left
/// it could not even accept the app's connection.
const RESERVED_DESCRIPTORS: u64 = 32;

/// Where the engine listens for reports from hooks, beside its own socket.
const HOOK_SOCKET: &str = "run/hook.sock";

/// Variables that only Goober sets, and those that tell the system to load
/// other code into a program.
const OWN_PREFIXES: [&str; 2] = ["GOOBER_", "DYLD_"];

/// Every terminal of this engine. Copies are the same list.
#[derive(Clone)]
pub struct Terminals {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    /// Only for what names a terminal and says nothing else about it.
    subscriptions: Subscriptions,
    hook_socket: PathBuf,
    streams: Streams,
    /// One place for each terminal there may be.
    places: Arc<Semaphore>,
    running: Mutex<Running>,
}

#[derive(Default)]
struct Running {
    /// The engine is stopping, and nothing may start any more.
    stopping: bool,
    terminals: HashMap<String, Arc<Live>>,
}

/// A terminal that can be looked at: its program runs, or has ended and the
/// terminal was not closed yet.
struct Live {
    id: Id,
    terminal: Terminal,
    runs: Runs,
    input: Input,
    hook_token: Token,
    /// The connection that last used it.
    holder: Mutex<u64>,
    /// Counts input that can be an answer to a question.
    answers: watch::Sender<u64>,
    /// The user has ended the program, or closed its terminal.
    let_go: watch::Sender<bool>,
    /// Its end is in the database, or could not be written down.
    recorded: watch::Sender<bool>,
    /// See [`titles`].
    title: Mutex<Option<String>>,
    started: Instant,
    _place: OwnedSemaphorePermit,
}

/// What to start, and for whom.
pub struct Start {
    /// The id the terminal will have. Whoever has to prepare something under
    /// its name can do so before.
    pub id: Id,
    /// The program and its arguments. Empty for the user's shell.
    pub argv: Vec<String>,
    pub place: Place,
    pub owner: Owner,
    /// Names of variables to pass on from the engine's environment.
    pub inherit: Vec<String>,
    /// More variables for the program.
    pub env: Vec<(&'static str, String)>,
    pub cols: u16,
    pub rows: u16,
}

/// What a terminal looks like from outside at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub pid: u32,
    /// Bytes the program has printed.
    pub output_bytes: u64,
    /// Bytes sent to the program: input and answers to queries.
    pub input_bytes: u64,
    /// The program has finished and waits for its output to be taken.
    pub finishing: bool,
    pub status: Option<ExitStatus>,
}

impl Terminals {
    pub(crate) fn new(database: Database, subscriptions: Subscriptions, data_dir: &Path) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                subscriptions,
                hook_socket: data_dir.join(HOOK_SOCKET),
                streams: Streams::default(),
                places: Arc::new(Semaphore::new(TerminalLimits::TERMINALS)),
                running: Mutex::default(),
            }),
        }
    }

    pub(crate) fn streams(&self) -> Streams {
        self.inner.streams.clone()
    }

    fn running(&self) -> MutexGuard<'_, Running> {
        lock(&self.inner.running)
    }

    fn live(&self, id: &str) -> Result<Arc<Live>, WorkspaceError> {
        let live = self.running().terminals.get(id).cloned();
        live.ok_or_else(rows::not_found)
    }

    /// Find a terminal for the connection that asks, and hold it for that one.
    fn hold(&self, origin: &AppOrigin, id: &str) -> Result<Arc<Live>, WorkspaceError> {
        let live = self.live(id)?;
        let mut holder = lock(&live.holder);
        if *holder != origin.connection() && self.inner.streams.is_connected(*holder) {
            return Err(WorkspaceError::refused(
                "terminal_in_use",
                "another app is connected and uses this terminal",
            ));
        }
        *holder = origin.connection();
        drop(holder);
        Ok(live)
    }

    /// Start a program on a new terminal.
    pub async fn start(
        &self,
        origin: &AppOrigin,
        start: Start,
    ) -> Result<Versioned<wire::Terminal>, WorkspaceError> {
        check(&start)?;
        let place = Arc::clone(&self.inner.places).try_acquire_owned();
        let place = place.map_err(|_| {
            WorkspaceError::refused(
                "too_many_terminals",
                "there are as many terminals as there can be; close one first",
            )
        })?;
        let this = self.clone();
        let (connection, runtime) = (origin.connection(), Handle::current());
        // Looking at a folder and starting a program can both take their time.
        let job = move |store: &Store| this.begin(store, start, connection, place, &runtime);
        self.inner.database.run(job).await
    }

    fn begin(
        &self,
        store: &Store,
        start: Start,
        connection: u64,
        place: OwnedSemaphorePermit,
        runtime: &Handle,
    ) -> Result<Versioned<wire::Terminal>, WorkspaceError> {
        let login = Login::current();
        let hook_token = new_token().map_err(|err| internal(&err))?;
        let env = self.environment(&login, &start, &hook_token)?;
        let is_shell = start.argv.is_empty();
        let program = if is_shell {
            login.shell(env)
        } else {
            login.run(env, &start.argv)
        };
        let folder = start.place.open(store, login.home())?;
        let size = TermSize::new(start.cols, start.rows);
        let pty = Pty::open(size).map_err(|err| refuse_pty(&err))?;
        leave_room(&pty)?;

        // Before the program: from here on the folder counts as used, and a
        // terminal that runs is always one that the app can find.
        let Start {
            id,
            place: start_place,
            owner,
            ..
        } = start;
        let (entered, path) = (id.clone(), folder.path);
        let own_folder = path.clone();
        let is_of_run = matches!(owner, Owner::CodingRun(_));
        store.write(move |tx| {
            let project = start_place.check(tx, &path)?;
            rows::enter(tx, &entered, &owner, project.as_ref(), &path)?;
            Ok::<_, WorkspaceError>(())
        })?;

        let program = program.open_dir(folder.opened.into());
        let terminal = match program.host(pty, GridMode::ScreenOnly) {
            Ok(terminal) => terminal,
            Err(err) => {
                tracing::warn!(terminal = %id, code = err.code(), "could not start a program");
                let entered = id.clone();
                if let Err(err) = store.write(move |tx| rows::take_back(tx, &entered)) {
                    tracing::error!(terminal = %id, %err, "could not take a terminal back");
                }
                return Err(refuse_start(&err));
            }
        };
        tracing::info!(terminal = %id, pid = terminal.pid(), "terminal started");

        let runs = match (is_of_run, is_shell) {
            (true, _) => Runs::CodingRun,
            (false, true) => Runs::shell(terminal.pid()),
            (false, false) => Runs::Program,
        };
        let live = Arc::new(Live {
            id,
            terminal,
            runs,
            input: Input::default(),
            hook_token,
            holder: Mutex::new(connection),
            answers: watch::Sender::new(0),
            let_go: watch::Sender::new(false),
            recorded: watch::Sender::new(false),
            title: Mutex::default(),
            started: Instant::now(),
            _place: place,
        });
        let stopping = {
            let mut running = self.running();
            if running.stopping {
                live.terminal.end(End::Kill);
            }
            let key = live.id.to_string();
            running.terminals.insert(key, Arc::clone(&live));
            running.stopping
        };
        let id = live.id.to_string();
        if !stopping {
            self.screen_ready(&live.id);
        }
        if is_of_run {
            runtime.spawn(self.clone().follow_title(Arc::clone(&live), own_folder));
        }
        runtime.spawn(self.clone().record_end(live));
        self.find(store, &id)
    }

    /// Everything the program gets to know. `GOOBER_HOOK_TOKEN` is the only
    /// secret in it.
    fn environment(
        &self,
        login: &Login,
        start: &Start,
        hook_token: &Token,
    ) -> Result<Environment, WorkspaceError> {
        let build = || {
            let mut env = login
                .environment()?
                .inherit(start.inherit.iter().map(String::as_str))?
                .set("TERM", "xterm-256color")?
                .set("COLORTERM", "truecolor")?
                .set("TERM_PROGRAM", "goober")?
                .set("TERM_PROGRAM_VERSION", crate::VERSION)?
                .set("GOOBER_TERMINAL_ID", start.id.as_str())?
                .set("GOOBER_HOOK_SOCKET", &self.inner.hook_socket)?
                .set("GOOBER_HOOK_TOKEN", hook_token.expose())?;
            for (name, value) in &start.env {
                env = env.set(name, value)?;
            }
            Ok::<_, SpawnError>(env)
        };
        let env = build().map_err(|err| refuse_start(&HostError::Spawn(err)))?;
        if env.size() > TerminalLimits::VARIABLES_BYTES {
            return Err(WorkspaceError::refused(
                "environment_too_large",
                "env_allowlist: the variables are too long",
            ));
        }
        Ok(env)
    }

    /// Tell whoever follows the events that the terminal can be attached to,
    /// once, after `terminal.started`. A client that attached before it heard
    /// this has lost nothing. Built from the id alone, so it cannot carry what
    /// the terminal shows.
    fn screen_ready(&self, id: &Id) {
        let ready = wire::TerminalScreenReady { id: id.to_string() };
        self.tell(id, "terminal.screen_ready", ready);
    }

    fn tell(&self, id: &Id, kind: &str, payload: impl Serialize) {
        let sent = serde_json::to_value(payload).map_err(|err| err.to_string());
        let sent = sent.and_then(|payload| {
            let live = self.inner.subscriptions.live(kind, payload);
            live.map_err(|err| err.to_string())
        });
        if let Err(err) = sent {
            tracing::warn!(terminal = %id, kind, %err, "could not tell of a terminal");
        }
    }

    /// Wait for the end of a program and write it down.
    async fn record_end(self, live: Arc<Live>) {
        let status = live.terminal.ended().await;
        let signal = match &status {
            ExitStatus::Signal(name) => Some(name.as_str()),
            _ => None,
        };
        tracing::info!(
            terminal = %live.id,
            code = rows::exit_code(&status),
            signal,
            duration_ms = live.started.elapsed().as_millis() as u64,
            "terminal ended"
        );
        let id = live.id.clone();
        let job = move |store: &Store| store.write(move |tx| rows::leave(tx, &id, &status));
        if let Err(err) = self.inner.database.run(job).await {
            tracing::error!(terminal = %live.id, %err, "could not write down the end");
        }
        live.recorded.send_replace(true);
    }

    /// End a program, with force if it does not go by itself.
    async fn stop(&self, live: &Live) {
        live.terminal.end(End::HangUp);
        self.see_off(live).await;
    }

    /// Wait for a program that was hung up, but not for ever.
    async fn see_off(&self, live: &Live) {
        if timeout(GRACE, live.ended()).await.is_err() {
            live.terminal.end(End::Kill);
            if timeout(KILL_WAIT, live.ended()).await.is_err() {
                tracing::error!(terminal = %live.id, "a killed program is still there");
            }
        }
    }

    /// End the program of a terminal: hang up, and kill it after three seconds.
    /// The terminal can still be looked at.
    pub async fn kill(
        &self,
        origin: &AppOrigin,
        id: &str,
    ) -> Result<Versioned<wire::Terminal>, WorkspaceError> {
        let live = self.hold(origin, id)?;
        live.let_go.send_replace(true);
        self.stop(&live).await;
        self.get(id.to_owned()).await
    }

    /// Like [`kill`](Self::kill), and then let go of what the terminal showed.
    pub async fn close(&self, origin: &AppOrigin, id: &str) -> Result<(), WorkspaceError> {
        let live = self.hold(origin, id)?;
        live.let_go.send_replace(true);
        self.stop(&live).await;
        self.running().terminals.remove(id);
        Ok(())
    }

    /// Like [`close`](Self::close), but only when nothing would be lost by it.
    /// Otherwise everything goes on, and this says why.
    pub async fn close_if_idle(
        &self,
        origin: &AppOrigin,
        id: &str,
    ) -> Result<Option<TerminalActivity>, WorkspaceError> {
        let live = self.hold(origin, id)?;
        if live.terminal.exit_status().is_none() {
            if let Err(found) = live.hang_up_if_idle().await {
                return Ok(Some(found));
            }
            self.see_off(&live).await;
        }
        self.running().terminals.remove(id);
        Ok(None)
    }

    /// End every program. Nothing can be started after this.
    pub(crate) async fn shut_down(&self) {
        let all: Vec<_> = {
            let mut running = self.running();
            running.stopping = true;
            running.terminals.values().cloned().collect()
        };
        let mut stopping = JoinSet::new();
        for live in all {
            let this = self.clone();
            stopping.spawn(async move { this.stop(&live).await });
        }
        while stopping.join_next().await.is_some() {}
    }

    pub async fn get(&self, id: String) -> Result<Versioned<wire::Terminal>, WorkspaceError> {
        let this = self.clone();
        let job = move |store: &Store| this.find(store, &id);
        self.inner.database.run(job).await
    }

    fn find(&self, store: &Store, id: &str) -> Result<Versioned<wire::Terminal>, WorkspaceError> {
        let mut found = store.read(|r| rows::find(r, id))?;
        self.add_screen(&mut found.value);
        Ok(found)
    }

    async fn list(&self, params: ListTerminals) -> Result<Page<wire::Terminal>, WorkspaceError> {
        let job = move |store: &Store| store.read(|r| rows::list(r, &params));
        let mut page = self.inner.database.run(job).await?;
        page.items.iter_mut().for_each(|it| self.add_screen(it));
        Ok(page)
    }

    fn add_screen(&self, terminal: &mut wire::Terminal) {
        if let Ok(live) = self.live(&terminal.id) {
            let size = live.terminal.size();
            terminal.screen = Some(TerminalScreen {
                cols: size.cols,
                rows: size.rows,
                finishing: live.look().finishing,
                activity: None,
                title: lock(&live.title).clone(),
            });
        }
    }

    /// [`get`](Self::get), and what goes on in it at this moment.
    async fn get_with_activity(
        &self,
        id: String,
    ) -> Result<Versioned<wire::Terminal>, WorkspaceError> {
        let mut found = self.get(id).await?;
        if let (Some(screen), Ok(live)) = (&mut found.value.screen, self.live(&found.value.id)) {
            screen.activity = live.activity();
        }
        Ok(found)
    }

    /// What a terminal shows at this moment. `None` as for
    /// [`look`](Self::look).
    pub fn screen(&self, id: &str) -> Option<Screen> {
        self.live(id).ok()?.terminal.screen()
    }

    /// `None` when there is no such terminal, or no longer.
    pub fn look(&self, id: &str) -> Option<Look> {
        Some(self.live(id).ok()?.look())
    }

    /// What a coding tool says at this moment that it works on. `None` also when
    /// there is no such terminal.
    pub(crate) fn title(&self, id: &str) -> Option<String> {
        lock(&self.live(id).ok()?.title).clone()
    }

    /// Wait for the program of a terminal to end. `None` as for
    /// [`look`](Self::look).
    pub async fn ended(&self, id: &str) -> Option<ExitStatus> {
        let live = self.live(id).ok()?;
        Some(live.terminal.ended().await)
    }

    /// Changes whenever the user types something that can be the answer to a
    /// question: Return, Escape, a digit, "y" or "n". What it was is not told.
    pub fn answers(&self, id: &str) -> Option<watch::Receiver<u64>> {
        Some(self.live(id).ok()?.answers.subscribe())
    }

    /// Becomes true when the user ends the program of a terminal, which tells
    /// that apart from one that ends by itself or with the engine.
    pub(crate) fn let_go(&self, id: &str) -> Option<watch::Receiver<bool>> {
        Some(self.live(id).ok()?.let_go.subscribe())
    }

    /// The terminal whose program is among these processes, and which of them it
    /// is. Only while it runs.
    pub(crate) fn program_among(&self, pids: &[i32]) -> Option<(Id, i32)> {
        let running = self.running();
        let mut all = running.terminals.values();
        all.find_map(|live| {
            let pid = live.terminal.pid() as i32;
            let runs = pids.contains(&pid) && live.terminal.exit_status().is_none();
            runs.then(|| (live.id.clone(), pid))
        })
    }

    /// The terminal that a hook's token belongs to. Only while its program
    /// runs.
    pub fn hook_terminal(&self, token: &str) -> Option<Id> {
        let mut owner = None;
        // Looks at all of them, so that the time it takes says nothing.
        for live in self.running().terminals.values() {
            let right = live.hook_token.expose().as_bytes().ct_eq(token.as_bytes());
            if right.into() && live.terminal.exit_status().is_none() {
                owner = Some(live.id.clone());
            }
        }
        owner
    }

    /// Where hooks report to. The service of coding runs listens there.
    pub fn hook_socket(&self) -> &Path {
        &self.inner.hook_socket
    }

    fn attach(
        &self,
        origin: &AppOrigin,
        params: &AttachTerminal,
    ) -> Result<impl Future<Output = Result<Attached, WorkspaceError>> + use<>, WorkspaceError>
    {
        let live = self.hold(origin, &params.id)?;
        let seat = self.inner.streams.seat(origin.connection())?;
        let view = seat.open_view(params.view, params.credit)?;
        let number = params.view;
        Ok(async move {
            // Nothing closes this semaphore.
            let place = Arc::clone(&seat.snapshots).acquire_owned();
            let Ok(Ok(place)) = timeout(SNAPSHOT_WAIT, place).await else {
                seat.close_view(number);
                return Err(WorkspaceError::refused(
                    "stream_stalled",
                    "the stream connection is not being read",
                ));
            };
            // Not the terminal itself: a view that nobody reads must not keep one
            // that was closed.
            let recorded = live.recorded.subscribe();
            let making = tokio::task::spawn_blocking(move || live.terminal.attach());
            let Ok(attachment) = making.await else {
                seat.close_view(number);
                return Err(internal(&"a snapshot could not be made"));
            };
            let snapshot = &attachment.snapshot;
            let attached = Attached {
                cols: snapshot.size.cols,
                rows: snapshot.size.rows,
                snapshot_bytes: u32::try_from(snapshot.vt.len()).unwrap_or(u32::MAX),
            };
            seat.show(view, attachment, place, recorded);
            Ok(attached)
        })
    }

    fn detach(&self, origin: &AppOrigin, view: u32) -> Result<(), WorkspaceError> {
        self.inner
            .streams
            .seat(origin.connection())?
            .close_view(view);
        Ok(())
    }

    fn resize(&self, origin: &AppOrigin, params: &ResizeTerminal) -> Result<(), WorkspaceError> {
        check_size(params.cols, params.rows)?;
        let live = self.hold(origin, &params.id)?;
        let resized = live
            .terminal
            .resize(TermSize::new(params.cols, params.rows));
        // The size of one whose program has ended does not matter to anybody.
        if resized.is_err() && live.terminal.exit_status().is_none() {
            return Err(internal(&"a terminal could not be resized"));
        }
        Ok(())
    }

    /// Type into a terminal.
    ///
    /// The most dangerous thing the engine can do for somebody, so it is for
    /// the user's own hands only. Private on purpose, and called by the method
    /// `terminal.input` and nobody else.
    fn type_in(
        &self,
        origin: &AppOrigin,
        params: TerminalInput,
    ) -> Result<input::Written, WorkspaceError> {
        if params.data.as_bytes().len() > TerminalLimits::INPUT_BYTES {
            return Err(WorkspaceError::refused(
                "input_too_large",
                "data: send it in smaller pieces",
            ));
        }
        let live = self.hold(origin, &params.id)?;
        if live.terminal.exit_status().is_some() {
            return Err(refuse_input(&PtyError::Io(
                io::ErrorKind::BrokenPipe.into(),
            )));
        }
        if can_answer(params.data.as_bytes()) {
            live.answers.send_modify(|count| *count += 1);
        }
        Input::add(&live, params.data).map_err(|err| refuse_input(&err))
    }

    fn bind_stream(&self, origin: &AppOrigin) -> Result<StreamBinding, WorkspaceError> {
        let seat = self.inner.streams.seat(origin.connection())?;
        seat.bind().map_err(|err| internal(&err))
    }
}

impl Live {
    fn look(&self) -> Look {
        let stats = self.terminal.stats();
        let pid = self.terminal.pid();
        let status = self.terminal.exit_status();
        Look {
            pid,
            output_bytes: stats.output_bytes,
            input_bytes: stats.input_bytes,
            finishing: status.is_none() && Kernel.is_exiting(pid as i32),
            status,
        }
    }

    /// Until the program has ended and that is in the database.
    async fn ended(&self) {
        // Fails only without a sender, which is in this very value.
        let _ = self.recorded.subscribe().wait_for(|done| *done).await;
    }
}

/// Refuse what cannot be started before anything is looked up.
fn check(start: &Start) -> Result<(), WorkspaceError> {
    check_size(start.cols, start.rows)?;
    let refused = |code, message| Err(WorkspaceError::refused(code, message));
    let length: usize = start.argv.iter().map(|arg| arg.len() + 1).sum();
    if start.argv.len() > TerminalLimits::ARGS || length > TerminalLimits::ARGS_BYTES {
        return refused("arguments_too_long", "argv: too many, or too long");
    }
    if start.argv.iter().any(|arg| arg.contains('\0')) {
        return refused(
            "argument_characters",
            "argv: a zero byte cannot be passed to a program",
        );
    }
    // The shell would take such a name for an option of its own.
    if start
        .argv
        .first()
        .is_some_and(|it| it.is_empty() || it.starts_with('-'))
    {
        return refused(
            "program_invalid",
            "argv: the program's name is empty or starts with a dash",
        );
    }
    if start.inherit.len() > TerminalLimits::VARIABLES {
        return refused("environment_too_large", "env_allowlist: too many names");
    }
    let is_name = |name: &String| {
        let mut letters = name.chars();
        letters
            .next()
            .is_some_and(|it| it == '_' || it.is_ascii_alphabetic())
            && letters.all(|it| it == '_' || it.is_ascii_alphanumeric())
            && !OWN_PREFIXES.iter().any(|own| name.starts_with(own))
    };
    if !start.inherit.iter().all(is_name) {
        return refused(
            "variable_refused",
            "env_allowlist: not the name of a variable that can be passed on",
        );
    }
    Ok(())
}

pub(super) fn check_size(cols: u16, rows: u16) -> Result<(), WorkspaceError> {
    // The emulator needs two columns to hold a wide character.
    if (2..=TerminalLimits::COLS).contains(&cols) && (1..=TerminalLimits::ROWS).contains(&rows) {
        return Ok(());
    }
    Err(WorkspaceError::refused(
        "size_out_of_range",
        format!(
            "cols, rows: between 2 by 1 and {} by {}",
            TerminalLimits::COLS,
            TerminalLimits::ROWS
        ),
    ))
}

/// Whether input can be the answer to a question that a program asked. Escape
/// alone is one. With more behind it, it is an arrow key or a mouse.
fn can_answer(input: &[u8]) -> bool {
    let is_sequence = input.len() > 1 && input[0] == 0x1b;
    let letter = |byte: &u8| matches!(byte, b'0'..=b'9' | b'y' | b'Y' | b'n' | b'N');
    input == b"\x1b" || input.contains(&b'\r') || (!is_sequence && input.iter().any(letter))
}

fn leave_room(pty: &Pty) -> Result<(), WorkspaceError> {
    let (limit, _) = getrlimit(Resource::RLIMIT_NOFILE).map_err(|err| internal(&err))?;
    if u64::from(pty.highest_descriptor()) + RESERVED_DESCRIPTORS > limit {
        return Err(out_of_room());
    }
    Ok(())
}

/// The system is out of terminals, descriptors, processes or threads.
fn out_of_room() -> WorkspaceError {
    WorkspaceError::refused(
        "pty_unavailable",
        "the system has no room for another terminal; close some and try again",
    )
}

/// A fault in the engine. `err` goes into the log, so it must not have anything
/// in it that the user wrote.
fn internal(err: &dyn std::fmt::Display) -> WorkspaceError {
    tracing::error!(%err, "a terminal command failed");
    let message = "the engine failed to handle this; its log says more";
    WorkspaceError::Refused(ErrorBody::new(ErrorCode::Internal, message))
}

fn refuse_pty(err: &PtyError) -> WorkspaceError {
    match err {
        PtyError::Unavailable(_) => out_of_room(),
        err => internal(err),
    }
}

fn refuse_start(err: &HostError) -> WorkspaceError {
    match err {
        HostError::Pty(err) => refuse_pty(err),
        HostError::Spawn(SpawnError::SecretName(_)) => WorkspaceError::refused(
            "secret_in_environment",
            "env_allowlist: a variable with this name would hold a secret",
        ),
        // The argument list is too long together with the environment.
        HostError::Spawn(SpawnError::System(_, err)) => match err.raw_os_error() {
            Some(libc::E2BIG) => {
                WorkspaceError::refused("arguments_too_long", "argv: too many, or too long")
            }
            Some(libc::EAGAIN | libc::EMFILE | libc::ENFILE | libc::ENOMEM) => out_of_room(),
            _ => internal(err),
        },
        HostError::Spawn(err) => internal(err),
    }
}

fn refuse_input(err: &PtyError) -> WorkspaceError {
    match err {
        PtyError::InputStalled => WorkspaceError::refused(
            "input_stalled",
            "the program does not read what is typed; part of it was dropped",
        ),
        // The terminal is revoked the moment its program ends.
        _ => WorkspaceError::refused("terminal_ended", "the program has ended"),
    }
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn register(registry: &mut Registry, context: &Context) {
    let mut on = Methods {
        registry,
        terminals: context.terminals.clone(),
    };
    on.add("terminal.bind_stream", |it, origin, _: Empty| async move {
        it.bind_stream(&origin)
    });
    on.add(
        "terminal.spawn",
        |it, origin, params: SpawnTerminal| async move { it.start(&origin, params.into()).await },
    );
    on.add("terminal.get", |it, _, params: ById| async move {
        it.get_with_activity(params.id).await
    });
    on.add("terminal.list", |it, _, params: ListTerminals| async move {
        it.list(params).await
    });
    on.add(
        "terminal.rename",
        |it, origin, params: RenameTerminal| async move { it.rename(&origin, params).await },
    );
    on.add(
        "terminal.attach",
        |it, origin, params: AttachTerminal| async move { it.attach(&origin, &params)?.await },
    );
    on.add(
        "terminal.detach",
        |it, origin, params: DetachTerminal| async move {
            it.detach(&origin, params.view).map(|()| Empty {})
        },
    );
    on.add(
        "terminal.input",
        |it, origin, params: TerminalInput| async move {
            // Queued before this waits, so that what is typed stays in order.
            let written = it.type_in(&origin, params)?;
            match written.await {
                Ok(Ok(())) => Ok(Empty {}),
                Ok(Err(err)) => Err(refuse_input(&err)),
                Err(_) => Err(internal(&"input was dropped")),
            }
        },
    );
    on.add(
        "terminal.resize",
        |it, origin, params: ResizeTerminal| async move {
            it.resize(&origin, &params).map(|()| Empty {})
        },
    );
    on.add("terminal.kill", |it, origin, params: ById| async move {
        it.kill(&origin, &params.id).await
    });
    on.add(
        "terminal.close",
        |it, origin, params: CloseTerminal| async move {
            let refused = if params.only_if_idle {
                it.close_if_idle(&origin, &params.id).await?
            } else {
                it.close(&origin, &params.id).await?;
                None
            };
            Ok(ClosedTerminal { refused })
        },
    );
}

impl From<SpawnTerminal> for Start {
    fn from(params: SpawnTerminal) -> Self {
        let place = match (params.cwd, params.project_id) {
            (Some(path), project) => Place::Folder { path, project },
            (None, Some(project)) => Place::Project(project),
            (None, None) => Place::Home,
        };
        Self {
            id: Id::new(),
            argv: params.argv,
            place,
            owner: Owner::Shell {
                in_place_of: params.in_place_of,
            },
            inherit: params.env_allowlist,
            env: Vec::new(),
            cols: params.cols,
            rows: params.rows,
        }
    }
}

struct Methods<'a> {
    registry: &'a mut Registry,
    terminals: Terminals,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Terminals, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let terminals = self.terminals.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(terminals.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

/// What the compiler must refuse. Starting a program takes an origin, which
/// only a request of the app has:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::terminal::{Start, Terminals};
///
/// async fn start(terminals: &Terminals, origin: &AppOrigin, start: Start) {
///     let _ = terminals.start(origin, start).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::terminal::{Start, Terminals};
///
/// async fn start(terminals: &Terminals, origin: &AppOrigin, start: Start) {
///     let _ = terminals.start(start).await;
/// }
/// ```
///
/// Looking at one is for everybody in the engine:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::terminal::Terminals;
/// use goober_protocol::terminal::TerminalInput;
///
/// fn input(terminals: &Terminals, origin: &AppOrigin, params: TerminalInput) {
///     let _ = terminals.look(&params.id);
/// }
/// ```
///
/// Typing is for nobody, not even with an origin and everything else that it
/// takes:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::terminal::Terminals;
/// use goober_protocol::terminal::TerminalInput;
///
/// fn input(terminals: &Terminals, origin: &AppOrigin, params: TerminalInput) {
///     let _ = terminals.type_in(origin, params);
/// }
/// ```
///
/// The same inside this crate: `type_in` is private to its module, so another
/// service that names it does not compile (E0624).
#[cfg(doctest)]
pub mod input_enforced {}

#[cfg(test)]
impl Terminals {
    /// Pretend that there are so many terminals that only this much room is
    /// left.
    pub(crate) fn leave_places(&self, left: usize) {
        let now = self.inner.places.available_permits();
        self.inner.places.forget_permits(now - left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_told_from_arrow_keys() {
        for answer in ["\r", "\x1b", "1", "y", "N", "yes\r", "2\r"] {
            assert!(can_answer(answer.as_bytes()), "{answer:?}");
        }
        for other in ["", "\x1b[A", "\x1b[<0;10;12M", "a", "\t", " "] {
            assert!(!can_answer(other.as_bytes()), "{other:?}");
        }
    }
}
