//! A project whose folder git could not make, although the user is at work in it
//! already: what it says, and how it gets its folder after all.

mod common;
mod delivery;
mod layout;
mod projws;
mod workspace;

// What the helpers for layouts need.
mod agents;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use common::wait_for;
use delivery::Follower;
use layout::Arrange;
use nix::sys::signal::{Signal, killpg};
use projws::{Scene, commit, git, path, say, state, write};
use serde_json::{Value, json};
use workspace::{App, id};

/// A filter of the repository that waits for `go`, prints something to read and
/// fails. Nobody but the user may see what it prints.
struct Filter {
    main: PathBuf,
    go: PathBuf,
    /// The group of processes that git is in, once it is that far.
    group: PathBuf,
}

const WORDS: &str = "the token is 1234";

impl Filter {
    fn new(scene: &Scene, main: &Path) -> Self {
        let it = Self {
            main: main.to_owned(),
            go: scene.real.join("go"),
            group: scene.real.join("group"),
        };
        let (go, group) = (it.go.display(), it.group.display());
        let smudge = format!(
            "ps -o pgid= -p $$ >{group}.new; mv {group}.new {group}; \
             while [ ! -e {go} ]; do sleep 0.05; done; \
             echo \"{WORDS} in $HOME/shop\" >&2; exit 1"
        );
        git(main, &["config", "filter.odd.smudge", &smudge]);
        git(main, &["config", "filter.odd.required", "true"]);
        write(&main.join(".git/info/attributes"), "main.txt filter=odd\n");
        it
    }

    /// From here on everything works.
    fn is_mended(&self) {
        git(&self.main, &["config", "--remove-section", "filter.odd"]);
    }

    fn kill(&self) {
        let group = fs::read_to_string(&self.group).expect("reads");
        let group = nix::unistd::Pid::from_raw(group.trim().parse().expect("a number"));
        killpg(group, Signal::SIGKILL).expect("is there");
    }
}

/// Ask for a project, and begin a session in it while git works. Returns the
/// project, and the number of the request.
fn begin(scene: &mut Scene, filter: &Filter, params: Value) -> String {
    let _ = fs::remove_file(&filter.group);
    let mut other = Follower::enter(&scene.engine);
    other.send("project.create", params);
    let project = wait_for("the project", || {
        let sql = "SELECT project_id FROM workspace WHERE state = 'creating'";
        scene.app.query(sql).into_iter().flatten().next()
    });
    wait_for("git to fill it", || filter.group.exists().then_some(()));
    let session = scene.app.new_session(&project);
    say(&mut scene.app, &session);
    // Who asked can go away meanwhile. It is made all the same.
    drop(other);
    project
}

/// The same, and git fails.
fn fails(scene: &mut Scene, filter: &Filter, params: Value) -> Value {
    let _ = fs::remove_file(&filter.go);
    let project = begin(scene, filter, params);
    write(&filter.go, "");
    scene.settled(&project)
}

fn recover(project: &Value, more: Value) -> Value {
    let mut params = json!({"id": project["workspace"]["id"], "setup": "run"});
    for (field, value) in more.as_object().expect("an object") {
        params[field] = value.clone();
    }
    params
}

fn stored(scene: &mut Scene, project: &Value) -> Vec<String> {
    let workspace = id(&project["workspace"]);
    let sql =
        format!("SELECT base_ref, base_commit, branch FROM workspace WHERE id = '{workspace}'");
    scene.app.query(&sql).pop().expect("a row")
}

/// Nothing of a worktree is there: no folder, no record and no branch. `refs` are
/// those from before.
fn nothing_is_left(scene: &Scene, main: &Path, folder: &str, refs: &str) {
    assert!(!scene.root().join("shop").join(folder).exists());
    let listed = git(main, &["worktree", "list"]);
    assert!(!listed.contains(&format!("shop/{folder} ")), "{listed}");
    assert_eq!(git(main, &["for-each-ref"]), refs, "{folder}");
}

/// A branch `theirs`, and one of a remote that is only fetched.
fn branches(scene: &Scene, main: &Path) {
    for name in ["theirs", "fetched"] {
        git(main, &["checkout", "-q", "-b", name, "main"]);
        write(&main.join("theirs.txt"), name);
        commit(main, name);
        git(main, &["checkout", "-q", "main"]);
    }
    let upstream = scene.real.join("upstream");
    let upstream = upstream.to_str().expect("text");
    git(main, &["clone", "-q", "--bare", ".", upstream]);
    git(main, &["remote", "add", "origin", upstream]);
    git(main, &["fetch", "-q", "origin"]);
    git(main, &["branch", "-q", "-D", "fetched"]);
}

#[test]
fn unmade_is_told_and_made_with_the_same_choices() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    branches(&scene, &main);
    git(&main, &["branch", "release"]);
    scene.set_setup(&repository, Some("echo set up >ran"), &[]);
    let home = scene.home.path().to_str().expect("text").to_owned();

    for (at, (more, branch, follows)) in [
        (json!({}), "goober/p0", None),
        (
            json!({"base_ref": "refs/heads/release", "branch": "pat/abc-1"}),
            "pat/abc-1",
            None,
        ),
        (json!({"existing_branch": "theirs"}), "theirs", None),
        (
            json!({"existing_branch": "origin/fetched"}),
            "fetched",
            Some("origin/fetched"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let filter = Filter::new(&scene, &main);
        let refs = git(&main, &["for-each-ref"]);
        let folder = format!("p{at}");
        let params = scene.params(&repository, &folder, more);
        let project = fails(&mut scene, &filter, params);
        assert_eq!(state(&project), "missing", "{branch}");
        nothing_is_left(&scene, &main, &folder, &refs);

        // Why, in a word for the app and in those of git for the user.
        let log = scene.log(&project);
        assert_eq!(log["unmade"], true);
        assert_eq!(log["failure"]["code"], "checkout_filter_failed");
        let text = log["text"].as_str().expect("text");
        assert!(text.contains(&format!("{WORDS} in ~/shop")), "{text}");
        assert!(text.contains("filter"), "{text}");
        assert!(!text.contains("hint:"), "{text}");
        assert!(!text.contains(&home), "{text}");
        // It is in that file, and in nothing that is kept for longer.
        for table in ["SELECT payload FROM events", "SELECT body FROM content"] {
            for row in scene.app.query(table).into_iter().flatten() {
                assert!(!row.contains(WORDS) && !row.contains("smudge"), "{row}");
            }
        }

        // Nothing starts for it anywhere else, and never in the user's checkout.
        let argv = json!(["/usr/bin/touch", "started"]);
        let mut spawn = json!({"argv": argv, "cols": 80, "rows": 24});
        spawn["project_id"] = project["id"].clone();
        let code = scene.app.code("terminal.spawn", spawn);
        assert_eq!(code, "workspace_not_ready");
        let mut start = json!({"tool": "claude", "cols": 80, "rows": 24});
        start["project_id"] = project["id"].clone();
        let code = scene.app.code("coding_run.start", start);
        assert_eq!(code, "workspace_not_ready");
        assert_eq!(
            scene.app.query("SELECT count(*) FROM terminal"),
            [["0"]],
            "{branch}"
        );
        assert!(!main.join("started").exists());

        let before = stored(&mut scene, &project);
        filter.is_mended();
        let made = scene
            .app
            .call("workspace.recover", recover(&project, json!({})));
        assert_eq!(made, json!({"outcome": "made"}));
        let project = scene.settled(&id(&project));
        assert_eq!(state(&project), "ready", "{branch}");
        assert_eq!(stored(&mut scene, &project), before, "{branch}");
        let tree = path(&project);
        assert_eq!(git(&tree, &["branch", "--show-current"]), branch);
        assert!(tree.join("ran").exists(), "the setup ran");
        let upstream = projws::try_git(
            &tree,
            &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
        );
        assert_eq!(upstream.ok().as_deref(), follows, "{branch}");
        let log = scene.log(&project);
        assert_eq!((&log["unmade"], &log["text"]), (&json!(false), &json!("")));
        assert_eq!(log["failure"], Value::Null);
        // The session was there all the time.
        let sql = format!(
            "SELECT count(*) FROM session WHERE project_id = '{}'",
            id(&project)
        );
        assert_eq!(scene.app.query(&sql), [["1"]]);
    }
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// The name of the branch is taken by the time it is tried again.
#[test]
fn unmade_can_get_another_branch() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let filter = Filter::new(&scene, &main);
    let params = scene.params(&repository, "One", json!({"branch": "pat/one"}));
    let project = fails(&mut scene, &filter, params);
    filter.is_mended();
    // Somebody else's, with their work on it.
    git(&main, &["checkout", "-q", "-b", "pat/one"]);
    write(&main.join("theirs.txt"), "x");
    let theirs = commit(&main, "theirs");
    git(&main, &["checkout", "-q", "main"]);

    let refs = git(&main, &["for-each-ref"]);
    for (more, code) in [
        (json!({}), "branch_exists"),
        (json!({"branch": "PAT/One"}), "branch_exists"),
        (json!({"branch": "pat/one/two"}), "branch_blocked"),
        (json!({"branch": "-x"}), "branch_invalid"),
        (json!({"branch": "a\u{202e}b"}), "name_characters"),
        (json!({"branch": ""}), "branch_invalid"),
    ] {
        let params = recover(&project, more.clone());
        assert_eq!(scene.app.code("workspace.recover", params), code, "{more}");
        assert_eq!(state(&scene.settled(&id(&project))), "missing");
        assert_eq!(git(&main, &["for-each-ref"]), refs);
        assert!(!scene.root().join("shop/one").exists());
    }

    let params = recover(&project, json!({"branch": "pat/one-more"}));
    let made = scene.app.call("workspace.recover", params);
    assert_eq!(made["outcome"], "made");
    let project = scene.settled(&id(&project));
    assert_eq!(project["workspace"]["branch"]["text"], "pat/one-more");
    let now = git(&path(&project), &["branch", "--show-current"]);
    assert_eq!(now, "pat/one-more");
    assert_eq!(git(&main, &["rev-parse", "pat/one"]), theirs);
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);

    // It has its branch now, and keeps it.
    let params = recover(&project, json!({"branch": "pat/other"}));
    assert_eq!(
        scene.app.code("workspace.recover", params),
        "branch_invalid"
    );
    // Its folder can go away and come back like any other.
    fs::remove_dir_all(path(&project)).expect("remove");
    scene.app.call("workspace.check", json!({}));
    assert_eq!(scene.log(&project)["unmade"], false);
    let params = recover(&project, json!({}));
    let back = scene.app.call("workspace.recover", params);
    assert_eq!(back["outcome"], "recreated");
}

/// What was the reason the first time is not the reason the second time.
#[test]
fn unmade_says_why_the_last_try_failed() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    git(&main, &["branch", "release"]);
    let refs = git(&main, &["for-each-ref"]);
    let filter = Filter::new(&scene, &main);
    let params = scene.params(&repository, "One", json!({"base_ref": "release"}));
    let project = fails(&mut scene, &filter, params);
    git(
        &main,
        &["config", "filter.odd.smudge", "echo again >&2; exit 1"],
    );
    let code = scene
        .app
        .code("workspace.recover", recover(&project, json!({})));
    assert_eq!(code, "checkout_filter_failed");
    let now = scene.settled(&id(&project));
    assert_eq!(state(&now), "missing");
    nothing_is_left(&scene, &main, "one", &refs);
    let log = scene.log(&project);
    let text = log["text"].as_str().expect("text");
    assert!(text.contains("again") && !text.contains(WORDS), "{text}");
    assert_eq!(log["unmade"], true);

    // Where it was to start from is gone. Nothing begins, and nothing is lost.
    git(&main, &["branch", "-q", "-D", "release"]);
    let code = scene
        .app
        .code("workspace.recover", recover(&project, json!({})));
    assert_eq!(code, "base_ref_not_found");
    assert_eq!(state(&scene.settled(&id(&project))), "missing");
    // The user can always let go of it.
    let forget = json!({"id": now["workspace"]["id"]});
    scene.app.call("workspace.forget", forget);
    assert_eq!(scene.log(&project)["text"], "");
}

/// The engine ends while git works. The next one comes to the same state, and
/// never waits for something that nobody makes.
#[test]
fn unmade_when_the_engine_ends() {
    for how in [
        "it is stopped",
        "nothing is there",
        "an empty folder",
        "somebody's folder",
        "half of it",
    ] {
        let mut scene = Scene::new();
        let (main, repository) = scene.repository("shop");
        let filter = Filter::new(&scene, &main);
        let params = scene.params(&repository, "One", json!({"branch": "pat/one"}));
        let project = begin(&mut scene, &filter, params);
        let tree = scene.root().join("shop/one");
        let place = tree.clone();
        let mut scene = if how == "it is stopped" {
            scene.after_a_stop()
        } else {
            scene.after_a_crash(|_| {
                filter.kill();
                if how == "half of it" {
                    write(&place.join("mine.txt"), "x");
                    return;
                }
                fs::remove_dir_all(&place).expect("remove");
                match how {
                    "an empty folder" => {
                        use std::os::unix::fs::DirBuilderExt;
                        let mut private = fs::DirBuilder::new();
                        private.mode(0o700).create(&place).expect("create");
                    }
                    "somebody's folder" => write(&place.join("mine.txt"), "x"),
                    _ => {}
                }
            })
        };
        filter.is_mended();
        let now = scene.settled(&project);
        let log = scene.log(&now);
        assert_eq!(log["unmade"], true, "{how}");
        // One that has the time says so itself.
        let code = if how == "it is stopped" {
            "engine_stopping"
        } else {
            "engine_stopped"
        };
        assert_eq!(log["failure"]["code"], code, "{how}");

        let made = recover(&now, json!({}));
        if how == "half of it" || how == "somebody's folder" {
            let (expected, code) = if how == "half of it" {
                ("setup_failed", "workspace_incomplete")
            } else {
                ("missing", "path_exists")
            };
            assert_eq!(state(&now), expected);
            // There is something in it, and Goober can't know whose.
            assert_eq!(scene.app.code("workspace.recover", made.clone()), code);
            assert!(tree.join("mine.txt").exists(), "{how}");
            if how == "half of it" {
                let gone = scene.remove(&now);
                assert_eq!(gone["outcome"], "trashed", "{gone}");
                assert!(scene.trash().join("one/mine.txt").exists());
            } else {
                fs::remove_dir_all(&tree).expect("remove");
            }
        } else {
            assert_eq!(state(&now), "missing", "{how}");
        }
        let outcome = scene.app.call("workspace.recover", made);
        assert_eq!(outcome["outcome"], "made", "{how}");
        let now = scene.settled(&project);
        assert_eq!(state(&now), "ready", "{how}");
        assert_eq!(git(&tree, &["branch", "--show-current"]), "pat/one");
        assert_eq!(git(&tree, &["status", "--porcelain"]), "", "{how}");
        let sessions = scene.app.query("SELECT count(*) FROM session");
        assert_eq!(sessions, [["1"]], "{how}");
    }
}

/// Nobody has begun anything in it, so nothing of it stays.
#[test]
fn unmade_and_unused_is_taken_back() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let filter = Filter::new(&scene, &main);
    write(&filter.go, "");
    let logs = scene.engine.data_dir().join("logs/workspace-setup");
    let texts = scene.app.query("SELECT count(*) FROM content");
    let refs = git(&main, &["for-each-ref"]);
    let code = scene.refused(&repository, "One", json!({}));
    assert_eq!(code, "checkout_filter_failed");
    nothing_is_left(&scene, &main, "one", &refs);
    let rows = "SELECT (SELECT count(*) FROM project), (SELECT count(*) FROM workspace)";
    assert_eq!(scene.app.query(rows), [["0", "0"]]);
    assert_eq!(scene.app.query("SELECT count(*) FROM content"), texts);
    // Also not what git said about it.
    let kept = fs::read_dir(&logs).map(|it| it.count()).unwrap_or_default();
    assert_eq!(kept, 0);
}

/// Two windows try it at the same time.
#[test]
fn unmade_is_made_once() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let filter = Filter::new(&scene, &main);
    let params = scene.params(&repository, "One", json!({}));
    let project = fails(&mut scene, &filter, params);
    filter.is_mended();
    let engine = &scene.engine;
    let answers = thread::scope(|scope| {
        let asked = [0, 1].map(|_| {
            let params = recover(&project, json!({}));
            scope.spawn(move || {
                let answer = Follower::enter(engine).ask("workspace.recover", params);
                let outcome = &answer["result"]["outcome"];
                outcome.as_str().map(str::to_owned)
            })
        });
        asked.map(|it| it.join().expect("no panic"))
    });
    let made = answers.iter().flatten().filter(|it| *it == "made");
    assert_eq!(made.count(), 1, "{answers:?}");
    // The other one is refused, or finds that it is there.
    let other = answers.iter().flatten().find(|it| *it != "made");
    assert!(other.is_none_or(|it| it == "returned"), "{answers:?}");
    assert_eq!(state(&scene.settled(&id(&project))), "ready");
    let trees = git(&main, &["worktree", "list"]);
    assert_eq!(trees.lines().count(), 2, "{trees}");
}
