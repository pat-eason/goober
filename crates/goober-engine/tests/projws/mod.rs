//! An engine, and repositories that the tests make for it.
//!
//! Every repository is in a fresh directory, and so is the home folder. Git
//! gets no settings from this machine, the engine gets no ssh agent, and no
//! address in any of these repositories leads anywhere.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use goober_engine::project_workspace::Limits;
use goober_engine::{AppOrigin, Context, Registry, agents};
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::workspace::ById;
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value as Stored,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{Engine, PATIENCE, play_the_engine_with, temp_dir};
use crate::delivery::Follower;
use crate::workspace::{self, App, id};

pub mod changes;
mod documents;
pub mod errand;
pub mod files;
pub mod inbox;
mod pr;
pub mod removal;

/// Not a test. [`Scene`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    if std::env::var_os(crate::common::PLAY_THE_ENGINE).is_some() {
        // As the real engine is when the app starts it. The shell of a setup
        // would otherwise want the terminal that these tests were started in.
        let _ = nix::unistd::setsid();
    }
    play_the_engine_with(removal::trash, |context, registry| {
        workspace::add_methods(context, registry);
        add_methods(context, registry);
        removal::add_methods(context, registry);
        errand::add_methods(context, registry);
        inbox::add_methods(context, registry);
        documents::add_methods(context, registry);
        pr::add_methods(context, registry);
    });
}

#[derive(Deserialize)]
#[serde(default)]
struct Times {
    look_ms: u64,
    work_ms: u64,
    repository_ms: u64,
    /// What the engine takes for a minute when it counts the time of a setup.
    setup_minute_ms: u64,
    changes_ms: u64,
    marks_ms: u64,
    output: usize,
}

impl Default for Times {
    fn default() -> Self {
        let limits = Limits::default();
        let ms = |time: Duration| u64::try_from(time.as_millis()).expect("fits");
        Self {
            look_ms: ms(limits.git.look),
            work_ms: ms(limits.git.work),
            repository_ms: ms(limits.repository),
            setup_minute_ms: ms(limits.setup_minute),
            // A machine with much to do can need more than a user waits for.
            changes_ms: 120_000,
            marks_ms: 120_000,
            output: limits.git.output,
        }
    }
}

#[derive(Deserialize)]
struct Become {
    workspace: String,
    state: String,
    trash: Option<String>,
}

fn add_methods(context: &Context, registry: &mut Registry) {
    let service = context.project_workspaces.clone();
    registry.method("test.limits", move |_: AppOrigin, times: Times| {
        let mut limits = Limits::default();
        limits.git.look = Duration::from_millis(times.look_ms);
        limits.git.work = Duration::from_millis(times.work_ms);
        limits.git.changes = Duration::from_millis(times.changes_ms);
        limits.git.marks = Duration::from_millis(times.marks_ms);
        limits.git.list = limits.git.marks;
        limits.git.output = times.output;
        limits.repository = Duration::from_millis(times.repository_ms);
        limits.setup_minute = Duration::from_millis(times.setup_minute_ms);
        service.set_limits(limits);
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    workspace::on_store(context, registry, "test.become", become_state);
    files::add_methods(context, registry);
    let terminals = context.terminals.clone();
    registry.method("test.terminal", move |_: AppOrigin, params: ById| {
        let look = terminals.look(&params.id);
        let screen = terminals.screen(&params.id);
        let seen = json!({
            "input_bytes": look.map(|it| it.input_bytes),
            "text": screen.map(|it| it.text()),
        });
        async { Ok::<_, ErrorBody>(seen) }
    });
    let agents = context.agents.clone();
    registry.method("test.reports", move |_: AppOrigin, params: ById| {
        let counted = agents.reports(&params.id);
        let counted = counted.map(
            |(terminal, taken, open)| json!({"terminal": terminal, "taken": taken, "open": open}),
        );
        async { Ok::<_, ErrorBody>(counted) }
    });
    let agents = context.agents.clone();
    registry.method("test.agents", move |_: AppOrigin, times: AgentTimes| {
        agents.set_hook_program(times.hook);
        agents.set_limits(agents::Limits {
            waits: agents::Waits {
                start: Duration::from_millis(times.start_ms),
                sign: Duration::from_millis(times.sign_ms),
            },
            tick: Duration::from_millis(20),
            version: Duration::from_millis(times.version_ms),
            read: Duration::from_millis(times.read_ms),
            title: Duration::from_millis(times.title_ms),
        });
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
}

/// For coding runs. The waits are far longer than any test, so that nothing
/// happens by itself on a slow machine.
#[derive(Deserialize)]
struct AgentTimes {
    hook: PathBuf,
    #[serde(default = "long")]
    start_ms: u64,
    #[serde(default = "long")]
    sign_ms: u64,
    #[serde(default = "long")]
    version_ms: u64,
    #[serde(default = "long")]
    read_ms: u64,
    #[serde(default = "long")]
    title_ms: u64,
}

fn long() -> u64 {
    3_600_000
}

/// Put a workspace into a state that another service will bring about.
fn become_state(store: &Store, params: Become) -> Result<Value, StoreError> {
    store.write(move |tx| {
        let id = Id::parse(&params.workspace)?;
        let state = goober_protocol::workspace::WorkspaceState::from_name(&params.state);
        let state = state.expect("a state").as_str();
        let mut set = vec![("state", state.into()), ("updated_seq", Stored::SEQ)];
        let trash: Option<ContentId> = params.trash.map(|path| tx.text(ContentKind::PATH, path));
        if let Some(trash) = &trash {
            set.push(("trash_content_id", trash.into()));
        }
        let row = RowChange::update("workspace", [("id", (&id).into())], set);
        tx.append(NewEvent::new(Actor::System, "test.changed", "workspace", &id).row(row))?;
        Ok::<_, StoreError>(())
    })?;
    Ok(json!({}))
}

/// Run git the way a user would, with none of this machine's settings.
pub fn try_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("/usr/bin/git")
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("HOME", "/var/empty")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "user.name=A Tester",
            "-c",
            "user.email=tester@example.invalid",
        ])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("runs git");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
    if output.status.success() {
        Ok(text(&output.stdout))
    } else {
        Err(text(&output.stderr))
    }
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    try_git(dir, args).unwrap_or_else(|err| panic!("git {args:?}: {err}"))
}

pub fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    fs::write(path, text).expect("write");
}

pub fn commit(repo: &Path, message: &str) -> String {
    git(repo, &["add", "."]);
    git(repo, &["commit", "-q", "-m", message]);
    git(repo, &["rev-parse", "HEAD"])
}

/// A repository with one commit on `main`, which ignores `.env` files.
pub fn repository(path: &Path) -> PathBuf {
    fs::create_dir_all(path).expect("create");
    git(path, &["init", "-q", "-b", "main"]);
    write(&path.join(".gitignore"), ".env\n*.secret\nnode_modules/\n");
    write(&path.join("src/main.txt"), "hello\n");
    commit(path, "one");
    path.to_owned()
}

/// Everything in a directory: what it is, its mode and its contents.
pub fn snapshot(dir: &Path) -> BTreeMap<String, (u32, Vec<u8>)> {
    let mut all = BTreeMap::new();
    let mut next = vec![dir.to_owned()];
    while let Some(dir_now) = next.pop() {
        for entry in fs::read_dir(&dir_now).expect("lists") {
            let path = entry.expect("an entry").path();
            let found = path.symlink_metadata().expect("is there");
            let name = path.strip_prefix(dir).expect("inside").to_str();
            let bytes = if found.is_dir() {
                next.push(path.clone());
                Vec::new()
            } else if found.is_symlink() {
                let target = fs::read_link(&path).expect("reads");
                target.to_string_lossy().into_owned().into_bytes()
            } else if found.is_file() {
                fs::read(&path).expect("reads")
            } else {
                Vec::new()
            };
            all.insert(name.expect("text").to_owned(), (found.mode(), bytes));
        }
    }
    all
}

/// The names that are new, gone or different.
pub fn differences(dir: &Path, before: &BTreeMap<String, (u32, Vec<u8>)>) -> Vec<String> {
    let after = snapshot(dir);
    let names = before.keys().chain(after.keys());
    let mut names: Vec<_> = names
        .filter(|name| before.get(*name) != after.get(*name))
        .cloned()
        .collect();
    names.sort();
    names.dedup();
    names
}

/// An engine with a client, a channel and places for repositories.
pub struct Scene {
    pub app: Follower,
    pub channel: String,
    pub engine: Engine,
    /// The directory for repositories, as the drive spells it.
    pub real: PathBuf,
    pub home: TempDir,
    _dir: TempDir,
}

impl Scene {
    pub fn new() -> Self {
        Self::with(|_, _| {})
    }

    /// `change` gets the command that starts the engine, and the directory for
    /// repositories.
    pub fn with(change: impl FnOnce(&mut Command, &Path)) -> Self {
        let (dir, real) = workspace::folders();
        Self::in_dir(dir, real, temp_dir(), temp_dir(), change)
    }

    /// With the engine's data inside `data`.
    pub fn with_data(data: TempDir) -> Self {
        let (dir, real) = workspace::folders();
        Self::in_dir(dir, real, temp_dir(), data, |_, _| {})
    }

    fn in_dir(
        dir: TempDir,
        real: PathBuf,
        home: TempDir,
        data: TempDir,
        change: impl FnOnce(&mut Command, &Path),
    ) -> Self {
        let mut command = Command::new(std::env::current_exe().expect("this binary"));
        command
            .env("HOME", home.path())
            .env("SHELL", "/bin/zsh")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("SSH_AUTH_SOCK")
            .env_remove("ZDOTDIR");
        change(&mut command, &real);
        let engine = Engine::played_by("projws::engine_process", data, command);
        let mut app = Follower::enter(&engine);
        let channel = app.query("SELECT id FROM channel LIMIT 1");
        let channel = match channel.into_iter().flatten().next() {
            Some(channel) => channel,
            None => app.channel(&[]),
        };
        Self {
            app,
            channel,
            engine,
            real,
            home,
            _dir: dir,
        }
    }

    /// Kill the engine, do something, and start another one with its data.
    pub fn after_a_crash(self, meanwhile: impl FnOnce(&Path)) -> Self {
        self.engine.signal(nix::sys::signal::Signal::SIGKILL);
        self.next_engine(meanwhile)
    }

    /// The same after an ordinary end.
    pub fn after_a_stop(self) -> Self {
        self.engine.signal(nix::sys::signal::Signal::SIGTERM);
        self.next_engine(|_| {})
    }

    fn next_engine(self, meanwhile: impl FnOnce(&Path)) -> Self {
        let Self {
            app,
            engine,
            real,
            home,
            _dir,
            ..
        } = self;
        drop(app);
        let (_, data) = engine.wait();
        meanwhile(&data.path().join("d"));
        Self::in_dir(_dir, real, home, data, |_, _| {})
    }

    /// Make a repository and add it. Returns its path and its id.
    pub fn repository(&mut self, name: &str) -> (PathBuf, String) {
        let path = repository(&self.real.join(name));
        let id = self.add(&path);
        (path, id)
    }

    pub fn add(&mut self, path: &Path) -> String {
        let added = self.app.value("repository.add", json!({"main_path": path}));
        id(&added["repository"])
    }

    pub fn params(&self, repository: &str, name: &str, more: Value) -> Value {
        let mut workspace = json!({
            "kind": "worktree", "repository_id": repository, "setup": "run",
        });
        for (field, value) in more.as_object().expect("an object") {
            workspace[field] = value.clone();
        }
        json!({"channel_id": self.channel, "name": name, "workspace": workspace})
    }

    /// A project that has to be made. Returns it as it is once its setup has
    /// ended.
    pub fn project(&mut self, repository: &str, name: &str, more: Value) -> Value {
        let params = self.params(repository, name, more);
        let made = self.app.value("project.create", params);
        self.settled(&id(&made))
    }

    pub fn refused(&mut self, repository: &str, name: &str, more: Value) -> String {
        let params = self.params(repository, name, more);
        self.app.code("project.create", params)
    }

    /// Wait until nothing goes on in the workspace of a project.
    pub fn settled(&mut self, project: &str) -> Value {
        let busy = ["creating", "setup_running"];
        self.until(project, |state| !busy.contains(&state))
    }

    pub fn until(&mut self, project: &str, done: impl Fn(&str) -> bool) -> Value {
        let started = Instant::now();
        loop {
            let project = self.app.value("project.get", json!({"id": project}));
            let state = state(&project);
            if done(&state) {
                return project;
            }
            assert!(started.elapsed() < PATIENCE, "it stays {state}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn set_setup(&mut self, repository: &str, command: Option<&str>, files: &[&str]) {
        let params = json!({
            "id": repository,
            "setup_command": command.unwrap_or_default(),
            "copy_files": files,
        });
        self.app.value("repository.set_setup", params);
    }

    /// What `workspace.setup_retry` takes from a user who sees the command that
    /// the repository has now.
    pub fn retry(&mut self, project: &Value) -> Value {
        let workspace = &project["workspace"];
        let repository = json!({"id": workspace["repository_id"]});
        let now = self.app.value("repository.get", repository);
        json!({
            "id": workspace["id"],
            "setup": "run",
            "setup_command_id": now["setup_command_id"],
        })
    }

    pub fn log(&mut self, project: &Value) -> Value {
        let id = &project["workspace"]["id"];
        self.app.call("workspace.setup_log", json!({"id": id}))
    }

    /// Why the setup of a project failed.
    pub fn failure(&mut self, project: &Value) -> Value {
        self.log(project)["failure"].take()
    }

    /// Where worktrees go, as the drive spells it.
    pub fn root(&self) -> PathBuf {
        let data = self.engine.data_dir().canonicalize().expect("exists");
        data.join("workspaces")
    }
}

/// Say something in a session. There is no key for any provider here, so it is
/// stored and nobody is asked.
pub fn say(app: &mut Follower, session: &str) {
    let limits = json!({"burst_ask": "off", "daily_stop": "off"});
    app.call("limits.set", limits);
    let message = json!({"session_id": session, "text": "Look at the cart."});
    app.value("session.send_message", message);
}

pub fn state(project: &Value) -> String {
    let state = project["workspace"]["state"].as_str();
    state.expect("a state").to_owned()
}

pub fn path(project: &Value) -> PathBuf {
    let path = project["workspace"]["path"]["text"].as_str();
    path.expect("a path").into()
}

/// Files of the engine's own: the database with everything beside it, and the
/// logs. Not the worktrees and the Trash, which are in the same place during
/// development.
pub fn files_with(engine: &Engine, canaries: &[&workspace::Canary]) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(engine.data_dir()).expect("lists") {
        let path = entry.expect("an entry").path();
        let is_the_users = path.ends_with("workspaces") || path.ends_with("trash");
        if path.is_dir() && !is_the_users {
            found.extend(workspace::files_with(&path, canaries));
        } else if path.is_file() {
            let bytes = fs::read(&path).expect("reads");
            let has = canaries.iter().any(|it| it.is_in(&bytes));
            found.extend(has.then(|| path.display().to_string()));
        }
    }
    let log = engine.log();
    let has = canaries.iter().any(|it| it.is_in(log.as_bytes()));
    found.extend(has.then(|| "the log of the engine".to_owned()));
    found
}
