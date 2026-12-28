//! An engine with a project, and a stand-in for the coding tool.
//!
//! No test starts a real one. The home folder is a new one, and its start-up
//! file sets the whole search path, so a tool that this machine has is not
//! found either.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use nix::fcntl::{FcntlArg, OFlag, fcntl};
use serde_json::{Value, json};

use crate::common::{Client, PATIENCE, wait_for};
use crate::projws::Scene;
use crate::workspace::{App, folder_params, id};

const TOOL: &str = include_str!("fake-tool.pl");

/// The real program that hooks run. It is another package, so cargo does not
/// promise to have built it for these tests.
///
/// Several test programs can start at once and each wants it. A lock beside the
/// build lets one build it and the others wait, and then they find it built.
pub fn hook_program() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let this = std::env::current_exe().expect("this binary");
        let dir = this.ancestors().nth(2).expect("the directory of the build");
        let lock = fs::File::create(dir.join("goober-hook.lock")).expect("makes the lock");
        lock.lock().expect("waits for the other builds");
        let mut cargo = Command::new(env!("CARGO"));
        cargo
            .args(["build", "--quiet", "--offline", "--package", "goober-hook"])
            .arg("--target-dir")
            .arg(dir.parent().expect("a parent"))
            .current_dir(env!("CARGO_MANIFEST_DIR"));
        if dir.ends_with("release") {
            cargo.arg("--release");
        }
        let built = cargo.output().expect("runs cargo");
        assert!(
            built.status.success(),
            "cargo could not build goober-hook for the tests ({}):\n{}",
            built.status,
            String::from_utf8_lossy(&built.stderr)
        );
        let program = dir.join("goober-hook");
        assert!(program.is_file(), "cargo built no {}", program.display());
        program
    })
}

/// An engine, a tool that its user has installed, and a project.
pub struct Yard {
    pub scene: Scene,
    pub project: String,
    /// The workspace, as the drive spells it.
    pub folder: PathBuf,
}

impl Yard {
    pub fn new() -> Self {
        let mut yard = Self::without_tool();
        yard.install(&yard.home().join("bin/claude"));
        yard
    }

    pub fn without_tool() -> Self {
        Self::with(|_| {})
    }

    pub fn with(change: impl FnOnce(&mut Command)) -> Self {
        let mut scene = Scene::with(|command, _| change(command));
        let start = "export PATH=\"$HOME/bin:/usr/bin:/bin\"\n";
        fs::write(scene.home.path().join(".zprofile"), start).expect("writes");
        let folder = scene.real.join("garden");
        fs::create_dir(&folder).expect("creates");
        let params = folder_params(&scene.channel, "garden", &folder);
        let project = id(&scene.app.value("project.create", params));
        let mut yard = Self {
            scene,
            project,
            folder,
        };
        yard.waits(json!({}));
        yard
    }

    /// Set how long things take, and which program hooks run.
    pub fn waits(&mut self, mut times: Value) {
        times["hook"] = json!(hook_program());
        self.scene.app.call("test.agents", times);
    }

    /// Kill the engine, or end it in the ordinary way, and start the next one.
    pub fn next_engine(self, killed: bool) -> Self {
        let scene = if killed {
            self.scene.after_a_crash(|_| {})
        } else {
            self.scene.after_a_stop()
        };
        let mut next = Self { scene, ..self };
        next.waits(json!({}));
        next
    }

    pub fn home(&self) -> PathBuf {
        self.scene.home.path().to_owned()
    }

    pub fn install(&mut self, path: &Path) {
        fs::create_dir_all(path.parent().expect("a parent")).expect("creates");
        fs::write(path, TOOL).expect("writes");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("may run");
    }

    /// Another folder with a project.
    pub fn another(&mut self, name: &str) -> (String, PathBuf) {
        let folder = self.scene.real.join(name);
        fs::create_dir(&folder).expect("creates");
        let params = folder_params(&self.scene.channel, name, &folder);
        (id(&self.scene.app.value("project.create", params)), folder)
    }

    pub fn params(&self, more: Value) -> Value {
        let mut params = json!({"project_id": self.project, "cols": 80, "rows": 24});
        for (name, value) in more.as_object().expect("an object") {
            params[name] = value.clone();
        }
        params
    }

    /// Start a run that has to start. Returns its id and its tool, once that
    /// has reported its start.
    pub fn start(&mut self, more: Value) -> (String, Tool) {
        let params = self.params(more);
        let run = self.scene.app.value("coding_run.start", params);
        (id(&run), Tool::of(self, &run))
    }

    pub fn start_refused(&mut self, more: Value) -> String {
        let params = self.params(more);
        self.scene.app.code("coding_run.start", params)
    }

    pub fn resume(&mut self, run: &str, more: Value) -> Tool {
        let params = resume_params(run, more);
        let run = self.scene.app.value("coding_run.resume", params);
        Tool::of(self, &run)
    }

    pub fn resume_refused(&mut self, run: &str, more: Value) -> String {
        self.scene
            .app
            .code("coding_run.resume", resume_params(run, more))
    }

    pub fn park(&mut self, run: &str) -> Value {
        self.scene.app.value("coding_run.park", json!({"id": run}))
    }

    pub fn park_refused(&mut self, run: &str) -> String {
        self.scene.app.code("coding_run.park", json!({"id": run}))
    }

    pub fn get(&mut self, run: &str) -> Value {
        self.scene.app.value("coding_run.get", json!({"id": run}))
    }

    /// Wait until a run is in this state.
    pub fn until(&mut self, run: &str, state: &str) -> Value {
        wait_for(state, || {
            let found = self.get(run);
            (found["state"] == state).then_some(found)
        })
    }

    /// The states that a run has been in, from its events.
    pub fn history(&mut self, run: &str) -> Vec<String> {
        let rows = self.scene.app.query(&format!(
            "SELECT kind FROM events WHERE entity_id = '{run}' ORDER BY seq"
        ));
        let names = rows.into_iter().flatten();
        names.map(|it| it.replace("coding_run.", "")).collect()
    }

    /// How often the tool was asked for its version.
    pub fn asked(&self) -> usize {
        let asked = fs::read_to_string(self.home().join("asked-version"));
        asked.unwrap_or_default().lines().count()
    }

    /// The settings files that the engine has at the moment.
    pub fn settings_files(&self) -> Vec<PathBuf> {
        let dir = self.scene.engine.run_dir().join("hooks");
        let entries = fs::read_dir(dir).into_iter().flatten();
        entries.map(|it| it.expect("an entry").path()).collect()
    }
}

fn resume_params(run: &str, more: Value) -> Value {
    let mut params = json!({"id": run, "cols": 80, "rows": 24});
    for (name, value) in more.as_object().expect("an object") {
        params[name] = value.clone();
    }
    params
}

/// The stand-in, at work in one terminal.
pub struct Tool {
    dir: PathBuf,
    pub terminal: String,
    /// What it was started with, as it says.
    pub call: Value,
    ordered: usize,
    /// Its run, and a connection to the engine that asks about it.
    run: String,
    engine: Client,
}

/// What the engine says about the reports of a run.
struct Counted {
    taken: u64,
    open: u64,
}

impl Tool {
    pub fn of(yard: &Yard, run: &Value) -> Self {
        let terminal = run["terminal_id"].as_str().expect("a terminal").to_owned();
        let dir = yard.home().join("tools").join(&terminal);
        let call = wait_for("the tool starts", || fs::read(dir.join("call")).ok());
        Self {
            dir,
            terminal,
            call: serde_json::from_slice(&call).expect("JSON"),
            ordered: 0,
            run: id(run),
            engine: yard.scene.engine.enter(),
        }
    }

    /// None when its program has ended, also when the run goes on with another one.
    fn counted(&mut self) -> Option<Counted> {
        let it = self.engine.call("test.reports", json!({"id": self.run}));
        if it["terminal"] != self.terminal.as_str() {
            return None;
        }
        let number = |name: &str| it[name].as_u64();
        Some(Counted {
            taken: number("taken")?,
            open: number("open")?,
        })
    }

    /// Once the engine has looked at every connection of the run's hooks.
    fn settled(&mut self) -> Option<u64> {
        let started = Instant::now();
        loop {
            let counted = self.counted()?;
            if counted.open == 0 {
                return Some(counted.taken);
            }
            assert!(started.elapsed() < PATIENCE, "timed out: the engine reads");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn session(&self) -> String {
        self.call["session"].as_str().expect("an id").to_owned()
    }

    pub fn argv(&self) -> Vec<String> {
        serde_json::from_value(self.call["argv"].clone()).expect("texts")
    }

    pub fn pid(&self) -> i32 {
        self.call["pid"].as_i64().expect("a pid") as i32
    }

    /// The token of its terminal. Never print it, also not in a failure.
    pub fn token(&self) -> String {
        fs::read_to_string(self.dir.join("token")).expect("reads")
    }

    /// Give it an order without waiting for anything.
    pub fn tell(&mut self, order: Value) {
        // It has the pipe open for as long as it runs. Without the flag this would
        // wait forever for one that has ended. A long order has to wait, though.
        let mut orders = fs::File::options()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(self.dir.join("orders"))
            .expect("its program is still there");
        fcntl(&orders, FcntlArg::F_SETFL(OFlag::empty())).expect("sets it back");
        writeln!(orders, "{order}").expect("writes");
        self.ordered += 1;
    }

    /// And wait until it was carried out. Returns what came of it.
    pub fn order(&mut self, order: Value) -> Value {
        self.tell(order);
        wait_for("an order is carried out", || {
            let done = fs::read_to_string(self.dir.join("done")).ok()?;
            // The last line can be half there.
            let lines: Vec<_> = done.split_inclusive('\n').collect();
            let line = lines.get(self.ordered - 1)?.strip_suffix('\n')?;
            let mut line: Value = serde_json::from_str(line).expect("JSON");
            Some(line["result"].take())
        })
    }

    /// Run the hooks of an event, as the tool does it.
    pub fn fire(&mut self, event: &str, input: Value) {
        self.fire_as(json!({"fire": event, "input": input, "wait": true}));
    }

    /// The same with another order, and until the report has counted.
    ///
    /// A hook gives up when it has not reached the engine within its time, which
    /// on a busy machine can happen to any of them. Then the same event is fired
    /// again, but only when it is certain that the first did not count: the hook
    /// has ended, and the engine has nothing of its run open, so nothing of it
    /// can count any more.
    pub fn fire_as(&mut self, order: Value) {
        let started = Instant::now();
        loop {
            let Some(before) = self.settled() else {
                // Its program has ended, so nothing counts.
                return self.fire_once(order);
            };
            self.fire_once(order.clone());
            match self.settled() {
                Some(after) if after > before => return,
                None => return,
                Some(_) => {}
            }
            assert!(started.elapsed() < PATIENCE, "timed out: the report counts");
        }
    }

    /// Fire once, whether the report counts or not.
    pub fn fire_once(&mut self, order: Value) {
        let results = self.order(order);
        for result in results.as_array().expect("a list") {
            assert_eq!(*result, json!({"status": 0, "printed": ""}));
        }
        assert_eq!(results.as_array().map(Vec::len), Some(1), "there is a hook");
    }

    pub fn prompted(&mut self) {
        self.fire("UserPromptSubmit", json!({"prompt": "go on"}));
    }

    /// The end of a turn after which nothing goes on.
    pub fn done(&mut self) {
        self.fire("Stop", json!({"background_tasks": [], "session_crons": []}));
    }

    pub fn asks(&mut self, command: &str) {
        self.fire(
            "PermissionRequest",
            json!({"tool_name": "Bash", "tool_input": {"command": command}}),
        );
    }
}
