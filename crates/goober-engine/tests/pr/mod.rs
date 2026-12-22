//! An engine with a project in a repository, and a stand-in for `gh`.
//!
//! No test starts the real one. An engine only looks where it is told to, and it
//! is told before anything is turned on.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::delivery::Follower;
use crate::projws::{self, Scene, git};
use crate::workspace::{App, folder_params, id};

pub const STAND_IN: &str = include_str!("../fixtures/gh/stand-in.sh");
const LIST: &str = include_str!("../fixtures/gh/list-open.json");
const PASSED: &str = include_str!("../fixtures/gh/checks-passed.json");
const MIXED: &str = include_str!("../fixtures/gh/checks-mixed.json");
const REQUIRED: &str = include_str!("../fixtures/gh/required.json");

pub const SECOND: u64 = 1_000;
pub const MINUTE: u64 = 60 * SECOND;
/// When all of it happens, in milliseconds since 1970.
pub const NOON: i64 = 1_772_366_400_000;

pub fn passed() -> Value {
    serde_json::from_str(PASSED).expect("JSON")
}

pub fn mixed() -> Value {
    serde_json::from_str(MIXED).expect("JSON")
}

pub fn required() -> Value {
    serde_json::from_str(REQUIRED).expect("JSON")
}

/// Change some fields of the first one in a list.
pub fn with(mut list: Value, change: Value) -> Value {
    for (name, value) in change.as_object().expect("an object") {
        list[0][name] = value.clone();
    }
    list
}

pub fn make_program(path: &Path, text: &str) {
    let folder = path.parent().expect("a parent");
    fs::create_dir_all(folder).expect("creates");
    fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).expect("sets the mode");
    fs::write(path, text).expect("writes");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("sets the mode");
}

pub struct Stand {
    pub scene: Scene,
    pub project: String,
    /// The id of the project's folder.
    pub folder: String,
    pub repo: PathBuf,
    ran: u64,
    /// How far the clock on the wall is ahead of that.
    ahead: i64,
}

impl Stand {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    /// `change` gets the command that starts the engine.
    pub fn with(change: impl FnOnce(&mut Command)) -> Self {
        let mut scene = Scene::with(|command, _| {
            command.env_remove("GH_CONFIG_DIR");
            change(command);
        });
        scene.app.subscribe(0);
        let repo = projws::repository(&scene.real.join("shop"));
        git(&repo, &["checkout", "-q", "-b", "feature/tea"]);
        remote(&repo, "https://github.com/acme/shop.git");
        let project = scene.app.folder(&scene.channel, "Tea", &repo);
        let folder = id(&project["workspace"]);
        let mut stand = Self {
            scene,
            project: id(&project),
            folder,
            repo,
            ran: 0,
            ahead: NOON,
        };
        make_program(&stand.gh(), STAND_IN);
        fs::create_dir(stand.says()).expect("creates");
        stand.say_text("version.json", "gh version 2.103.3 (2026-02-20)\n");
        let list = stand.list(json!({}));
        stand.say("list", &list);
        stand.say("checks", &passed());
        stand.say("required", &required());
        stand.set_up(json!({}));
        stand.pass(0);
        stand
    }

    /// One that is on, and that has been looked at once.
    pub fn looked_at() -> Self {
        let mut stand = Self::new();
        stand.turn(true);
        stand.watch(false);
        stand.until_told();
        stand
    }

    /// End the engine in the ordinary way, and start the next one.
    pub fn next_engine(self) -> Self {
        self.with_the_next(Scene::after_a_stop)
    }

    /// The same after it was killed.
    pub fn after_a_crash(self) -> Self {
        self.with_the_next(|scene| scene.after_a_crash(|_| {}))
    }

    fn with_the_next(self, next: impl FnOnce(Scene) -> Scene) -> Self {
        let scene = next(self.scene);
        let mut next = Self { scene, ..self };
        next.app().subscribe(0);
        next.set_up(json!({}));
        next.tell_the_time();
        next
    }

    pub fn app(&mut self) -> &mut Follower {
        &mut self.scene.app
    }

    /// Set where `gh` is, and what is allowed. Without a word the only place is
    /// the one of the stand-in.
    pub fn set_up(&mut self, more: Value) {
        let bin = self.gh().parent().expect("a parent").to_owned();
        let mut all = json!({"login": false, "folders": [bin]});
        for (name, value) in more.as_object().expect("an object") {
            all[name] = value.clone();
        }
        self.app().call("test.pr", all);
    }

    /// Where the stand-in is.
    pub fn gh(&self) -> PathBuf {
        self.home().join("bin/gh")
    }

    pub fn home(&self) -> PathBuf {
        let home = self.scene.home.path();
        home.canonicalize().expect("exists")
    }

    pub fn says(&self) -> PathBuf {
        self.home().join("say")
    }

    /// One open pull request for what is checked out, with these changes.
    pub fn list(&self, change: Value) -> Value {
        let list = serde_json::from_str(LIST).expect("JSON");
        let head = git(&self.repo, &["rev-parse", "HEAD"]);
        with(with(list, json!({ "headRefOid": head })), change)
    }

    /// What the stand-in prints from now on, in one step.
    pub fn say(&self, name: &str, answer: &Value) {
        self.say_text(&format!("{name}.json"), &answer.to_string());
    }

    pub fn say_text(&self, name: &str, text: &str) {
        let place = self.says().join(name);
        let next = place.with_extension("next");
        fs::write(&next, text).expect("writes");
        fs::rename(next, place).expect("renames");
    }

    /// It ends with this code, and prints what it printed before.
    pub fn end_with(&self, name: &str, code: i32) {
        self.say_text(&format!("{name}.exit"), &code.to_string());
    }

    /// It prints nothing and ends with this code.
    pub fn fail(&self, name: &str, code: i32) {
        self.end_with(name, code);
        let _ = fs::remove_file(self.says().join(format!("{name}.json")));
    }

    pub fn forget(&self, name: &str) {
        for kind in ["json", "exit", "sh"] {
            let _ = fs::remove_file(self.says().join(format!("{name}.{kind}")));
        }
    }

    /// The arguments of each start so far.
    pub fn starts(&self) -> Vec<String> {
        self.starts_and_times().into_iter().map(|it| it.1).collect()
    }

    /// The same, with what the clock said by then. A start is never written down
    /// with an earlier time than it had.
    pub fn starts_and_times(&self) -> Vec<(u64, String)> {
        let all = lines(&self.says().join("starts"));
        let one = |line: String| {
            let (time, args) = line.split_once(' ').expect("a time");
            (time.parse().expect("a number"), args.to_owned())
        };
        all.into_iter().map(one).collect()
    }

    /// When it was started for this.
    pub fn times(&self, begin: &str) -> Vec<u64> {
        let all = self.starts_and_times().into_iter();
        let some = all.filter(|(_, args)| args.starts_with(begin));
        some.map(|(time, _)| time).collect()
    }

    /// How often it was started for this.
    pub fn count(&self, begin: &str) -> usize {
        let starts = self.starts();
        starts.iter().filter(|it| it.starts_with(begin)).count()
    }

    pub fn lists(&self) -> usize {
        self.count("pr list ")
    }

    pub fn checks(&self) -> usize {
        let starts = self.starts();
        let of_all = |it: &&String| it.starts_with("pr checks ") && !it.contains("--required");
        starts.iter().filter(of_all).count()
    }

    pub fn required(&self) -> usize {
        let starts = self.starts();
        starts.iter().filter(|it| it.contains("--required")).count()
    }

    /// Let time go by. What is due then begins at once.
    pub fn pass(&mut self, ms: u64) {
        self.ran += ms;
        self.tell_the_time();
    }

    /// The Mac sleeps, or somebody sets its clock.
    pub fn shift(&mut self, ms: i64) {
        self.ahead += ms;
        self.tell_the_time();
    }

    fn tell_the_time(&mut self) {
        let wall = self.wall();
        self.say_text("time", &format!("{}\n", self.ran));
        let params = json!({"ran": self.ran, "wall": wall});
        self.app().call("test.pr_time", params);
    }

    pub fn wall(&self) -> i64 {
        self.ahead + i64::try_from(self.ran).expect("fits")
    }

    pub fn turn(&mut self, on: bool) {
        let params = json!({"id": self.project, "on": on});
        let done = self.app().call("project.set_pr_status", params);
        assert_eq!(done["on"], json!(on));
    }

    pub fn watch(&mut self, checks_shown: bool) {
        let folder = self.folder.clone();
        watch(self.app(), &folder, checks_shown);
    }

    pub fn unwatch(&mut self) {
        let params = json!({"folder_id": self.folder});
        self.app().call("pr.unwatch", params);
    }

    pub fn refresh(&mut self) -> Value {
        let params = json!({"folder_id": self.folder});
        self.app().call("pr.refresh", params)
    }

    pub fn status(&mut self) -> Value {
        let folder = self.folder.clone();
        self.status_of(&folder)
    }

    pub fn status_of(&mut self, folder: &str) -> Value {
        self.app().call("pr.status", json!({"folder_id": folder}))
    }

    pub fn words(&mut self) -> Value {
        let params = json!({"folder_id": self.folder});
        self.app().call("test.pr_words", params)
    }

    pub fn watching(&mut self) -> Value {
        self.app().call("test.pr_watching", json!({}))
    }

    /// Wait until the next look at the folder has ended.
    pub fn until_told(&mut self) {
        let folder = self.folder.clone();
        until_told(self.app(), &folder);
    }

    /// Ask for a look, and return what comes of it. It is late enough for the
    /// starts of the one before not to count for much any more, and too early for
    /// one that nobody has asked for.
    pub fn look(&mut self) -> Value {
        self.pass(MINUTE - SECOND);
        assert_eq!(self.refresh()["started"], json!(true));
        self.until_told();
        self.status()
    }

    /// The code of the problem that keeps it from having anything to show.
    pub fn problem(&mut self) -> String {
        let status = self.status();
        assert_eq!(status["state"], json!("problem"), "{status}");
        text(&status["problem"]["code"])
    }
}

pub fn watch(app: &mut Follower, folder: &str, checks_shown: bool) {
    let params = json!({"folder_id": folder, "checks_shown": checks_shown});
    app.call("pr.watch", params);
}

pub fn until_told(app: &mut Follower, folder: &str) {
    loop {
        let message = app.next();
        if message["kind"] == json!("pr.changed") {
            assert_eq!(message["payload"], json!({"folder_id": folder}));
            return;
        }
    }
}

pub fn remote(repo: &Path, address: &str) {
    git(repo, &["config", "remote.origin.url", address]);
}

pub fn text(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_else(|| panic!("no text: {value}"))
        .to_owned()
}

/// The lines that have been written to a file so far.
pub fn lines(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    // The last one may not be there as a whole.
    let whole = text.rfind('\n').map_or("", |end| &text[..end]);
    whole.lines().map(str::to_owned).collect()
}

/// Another project in a repository of its own, which is at GitHub as `name`.
/// Returns its id and that of its folder.
pub fn another(stand: &mut Stand, name: &str) -> (String, String) {
    let repo = projws::repository(&stand.scene.real.join(name));
    git(&repo, &["checkout", "-q", "-b", name]);
    remote(&repo, &format!("https://github.com/acme/{name}.git"));
    let params = folder_params(&stand.scene.channel, name, &repo);
    let project = stand.app().value("project.create", params);
    (id(&project), id(&project["workspace"]))
}
