//! The branch of a new project: what it can be called, and opening one that is
//! there already.

mod common;
mod delivery;
mod layout;
mod projws;
mod workspace;

// What the helpers for layouts need.
mod agents;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use common::wait_for;
use delivery::Follower;
use layout::Arrange;
use projws::{Scene, commit, differences, git, path, say, snapshot, state, try_git, write};
use serde_json::{Value, json};
use workspace::{App, id};

type Snapshot = BTreeMap<String, (u32, Vec<u8>)>;

/// Everything that a request that is refused has to leave as it was.
struct Before {
    main: PathBuf,
    root: PathBuf,
    files: Snapshot,
    folders: Snapshot,
    rows: Vec<Vec<String>>,
}

const ROWS: &str = "SELECT (SELECT count(*) FROM project), (SELECT count(*) FROM workspace),
    (SELECT count(*) FROM content), (SELECT count(*) FROM path_claim)";

fn folders(root: &Path) -> Snapshot {
    if root.exists() {
        snapshot(root)
    } else {
        Snapshot::new()
    }
}

impl Before {
    fn of(scene: &mut Scene, main: &Path) -> Self {
        let root = scene.root();
        Self {
            main: main.to_owned(),
            files: snapshot(main),
            folders: folders(&root),
            root,
            rows: scene.app.query(ROWS),
        }
    }

    fn check(&self, scene: &mut Scene, about: &str) {
        assert_eq!(differences(&self.main, &self.files), [""; 0], "{about}");
        assert_eq!(folders(&self.root), self.folders, "{about}");
        assert_eq!(scene.app.query(ROWS), self.rows, "{about}");
    }
}

/// The `origin` of `main`, with everything that this has now. All of it was
/// fetched.
fn upstream(scene: &Scene, main: &Path) -> PathBuf {
    let upstream = scene.real.join("upstream");
    let text = upstream.to_str().expect("text");
    git(main, &["clone", "-q", "--bare", ".", text]);
    git(main, &["remote", "add", "origin", text]);
    git(main, &["fetch", "-q", "origin"]);
    upstream
}

/// A branch with a commit of its own. Returns that.
fn branch(main: &Path, name: &str) -> String {
    git(main, &["checkout", "-q", "-b", name, "main"]);
    write(&main.join("theirs.txt"), name);
    let commit = commit(main, name);
    git(main, &["checkout", "-q", "main"]);
    commit
}

fn stored(scene: &mut Scene, project: &Value) -> Vec<String> {
    let workspace = id(&project["workspace"]);
    let sql =
        format!("SELECT base_ref, base_commit, branch FROM workspace WHERE id = '{workspace}'");
    scene.app.query(&sql).pop().expect("a row")
}

fn existing(name: &str) -> Value {
    json!({ "existing_branch": name })
}

#[test]
fn branch_name_rules() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let long = "a".repeat(200);
    let too_long = "a".repeat(300);

    // What teams use.
    for (at, name) in [
        "feature/abc-123",
        "fix",
        "pat/ABC-9_über.größe",
        "a/b/c/d",
        "50%-faster+more",
        "release/2.0",
        long.as_str(),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(try_git(&main, &["check-ref-format", "--branch", name]).is_ok());
        let made = scene.project(&repository, &format!("p{at}"), json!({"branch": name}));
        assert_eq!(state(&made), "ready", "{name}");
        assert_eq!(made["workspace"]["branch"]["text"], name);
        let current = git(&path(&made), &["branch", "--show-current"]);
        assert_eq!(current, name);
    }

    // What git refuses, and nothing of it is there afterwards.
    let before = Before::of(&mut scene, &main);
    for name in [
        "a b", "a..b", "a~1", "a^", "a:b", "a?", "a*", "a[b", "a\\b", "a@{b", "@", "/a", "a/",
        "a//b", "a.", ".a", "a/.b", "a.lock", "a.lock/b", "a\tb", "-a", "--force", "-", "",
    ] {
        let code = scene.refused(&repository, "no", json!({"branch": name}));
        // A tab moves what comes after it.
        let expected = if name.contains('\t') {
            "name_characters"
        } else {
            "branch_invalid"
        };
        assert_eq!(code, expected, "{name:?}");
        before.check(&mut scene, name);
    }
    // What git takes and nobody can see, or can't be a file.
    for (name, why) in [
        ("a\u{202e}b", "name_characters"),
        ("a\u{200b}b", "name_characters"),
        ("a\u{feff}", "name_characters"),
        ("a\nb", "name_characters"),
        (too_long.as_str(), "text_too_long"),
    ] {
        let code = scene.refused(&repository, "no", json!({"branch": name}));
        assert_eq!(code, why, "{name:?}");
        before.check(&mut scene, name);
    }
    // Left out, it is what it always was.
    let usual = scene.project(&repository, "Pay the bill", json!({}));
    assert_eq!(usual["workspace"]["branch"]["text"], "goober/pay-the-bill");
}

#[test]
fn existing_branch_opens() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let start = git(&main, &["rev-parse", "main"]);
    let tip = branch(&main, "feature/pay");
    write(&main.join("later.txt"), "x");
    commit(&main, "later on main");
    write(&main.join(".env"), "SECRET=1");
    scene.set_setup(&repository, Some("echo ready > made.txt"), &[".env"]);

    let config = fs::read(main.join(".git/config")).expect("reads");
    let before = snapshot(&main);
    let made = scene.project(&repository, "Pay", existing("feature/pay"));
    assert_eq!(state(&made), "ready");
    assert_eq!(made["workspace"]["branch"]["text"], "feature/pay");
    let tree = path(&made);
    assert!(tree.ends_with("shop/pay"));
    assert_eq!(git(&tree, &["branch", "--show-current"]), "feature/pay");
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), tip);
    assert_eq!(git(&tree, &["status", "--porcelain"]), "?? made.txt");
    assert!(tree.join(".env").exists() && tree.join("made.txt").exists());
    // What has changed on it began where it left the main branch.
    let expected = ["refs/heads/feature/pay", &start, "feature/pay"];
    assert_eq!(stored(&mut scene, &made), expected);

    // The branch, the settings and every other branch are as they were.
    for changed in differences(&main, &before) {
        assert!(changed.starts_with(".git/worktrees"), "{changed}");
    }
    assert_eq!(git(&main, &["rev-parse", "feature/pay"]), tip);
    assert_eq!(fs::read(main.join(".git/config")).expect("reads"), config);
    assert_eq!(git(&main, &["branch", "--list", "goober/*"]), "");

    // It can be meant by its full name too.
    branch(&main, "second");
    let made = scene.project(&repository, "Second", existing("refs/heads/second"));
    assert_eq!(made["workspace"]["branch"]["text"], "second");
}

#[test]
fn existing_branch_that_was_fetched() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let tips: Vec<_> = ["feature/pay", "both", "third", "odd"]
        .map(|name| branch(&main, name))
        .to_vec();
    let upstream = upstream(&scene, &main);
    for name in ["feature/pay", "third", "odd"] {
        git(&main, &["branch", "-q", "-D", name]);
    }
    // Nothing is fetched, so nobody misses it.
    fs::rename(&upstream, scene.real.join("away")).expect("rename");

    let before = snapshot(&main);
    let made = scene.project(&repository, "Pay", existing("origin/feature/pay"));
    assert_eq!(state(&made), "ready");
    assert_eq!(made["workspace"]["branch"]["text"], "feature/pay");
    let tree = path(&made);
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), tips[0]);
    let follows = ["rev-parse", "--symbolic-full-name", "@{upstream}"];
    let theirs = "refs/remotes/origin/feature/pay";
    assert_eq!(git(&tree, &follows), theirs);
    assert_eq!(stored(&mut scene, &made)[0], theirs);
    for changed in differences(&main, &before) {
        let is_new = [
            ".git/worktrees",
            ".git/refs/heads/feature",
            ".git/logs/refs/heads/feature",
            ".git/config",
        ];
        let is_new = is_new.iter().any(|it| changed.starts_with(it));
        assert!(is_new, "{changed}");
    }

    // It can be meant by its full name too.
    let made = scene.project(&repository, "Third", existing("refs/remotes/origin/third"));
    assert_eq!(git(&path(&made), &follows), "refs/remotes/origin/third");

    // One that is here as well: the name alone means that, and the other one
    // would need its name.
    let before = Before::of(&mut scene, &main);
    let code = scene.refused(&repository, "Both", existing("origin/both"));
    assert_eq!(code, "branch_exists");
    before.check(&mut scene, "both");
    let made = scene.project(&repository, "Both", existing("both"));
    assert_eq!(stored(&mut scene, &made)[0], "refs/heads/both");
    assert!(
        try_git(&path(&made), &follows).is_err(),
        "it follows nothing"
    );

    // Nothing says any more where this one came from.
    git(&main, &["config", "--remove-section", "remote.origin"]);
    let before = Before::of(&mut scene, &main);
    let code = scene.refused(&repository, "Odd", existing("origin/odd"));
    assert_eq!(code, "branch_not_followed");
    before.check(&mut scene, "odd");
}

/// The name of a remote can have a slash in it, and begin like another one.
#[test]
fn existing_branch_of_a_remote_with_an_odd_name() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    git(&main, &["remote", "add", "team/a.b", "/nowhere"]);
    for name in ["x", "y"] {
        let theirs = format!("refs/remotes/team/a.b/{name}");
        git(&main, &["update-ref", &theirs, "main"]);
    }
    let made = scene.project(&repository, "One", existing("team/a.b/x"));
    assert_eq!(made["workspace"]["branch"]["text"], "x");
    let follows = ["rev-parse", "--symbolic-full-name", "@{upstream}"];
    assert_eq!(git(&path(&made), &follows), "refs/remotes/team/a.b/x");

    // Now `y` could be of either, and git makes no branch that follows it.
    git(&main, &["remote", "add", "team", "/nowhere"]);
    let refs = json!({"id": repository});
    let refs = scene.app.call("repository.refs", refs);
    assert_eq!(refs["remotes"], json!(["team/a.b", "team"]));

    // The usual one comes first, and before it only the one of the branch that is
    // checked out.
    git(&main, &["remote", "add", "origin", "/nowhere"]);
    let remotes = |scene: &mut Scene| {
        let refs = scene.app.call("repository.refs", json!({"id": repository}));
        refs["remotes"].clone()
    };
    assert_eq!(remotes(&mut scene), json!(["origin", "team/a.b", "team"]));
    git(&main, &["config", "branch.main.remote", "team"]);
    git(&main, &["config", "branch.main.merge", "refs/heads/main"]);
    assert_eq!(remotes(&mut scene), json!(["team", "origin", "team/a.b"]));
    let refs = git(&main, &["for-each-ref"]);
    let config = fs::read(main.join(".git/config")).expect("reads");
    let code = scene.refused(&repository, "Two", existing("team/a.b/y"));
    assert_eq!(code, "branch_not_followed");
    assert_eq!(git(&main, &["for-each-ref"]), refs);
    assert_eq!(fs::read(main.join(".git/config")).expect("reads"), config);
    assert!(!scene.root().join("shop/two").exists());
}

#[test]
fn existing_branch_refused() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    for name in ["guest", "ours", "free", "Loud"] {
        branch(&main, name);
    }
    git(&main, &["tag", "v1"]);
    let guest = scene.real.join("guest");
    let guest = guest.to_str().expect("text");
    git(&main, &["worktree", "add", "-q", guest, "guest"]);
    let ours = scene.project(&repository, "Ours", existing("ours"));
    let ours = path(&ours);

    // Who has a branch is said with the list.
    let refs = json!({"id": repository});
    let refs = scene.app.call("repository.refs", refs);
    let has = |name: &str, path: &str| json!({"name": format!("refs/heads/{name}"), "path": path});
    let expected = json!([
        has("guest", guest),
        has("main", main.to_str().expect("text")),
        has("ours", ours.to_str().expect("text")),
    ]);
    assert_eq!(refs["checked_out"], expected);

    let before = Before::of(&mut scene, &main);
    for (more, why) in [
        (existing("main"), "branch_checked_out"),
        (existing("guest"), "branch_checked_out"),
        (existing("ours"), "branch_checked_out"),
        (existing("refs/heads/ours"), "branch_checked_out"),
        (existing("gone"), "branch_not_found"),
        (existing("origin/gone"), "branch_not_found"),
        (existing("v1"), "branch_not_found"),
        (existing("refs/tags/v1"), "branch_not_found"),
        (existing("HEAD"), "branch_not_found"),
        (existing("free~1"), "branch_not_found"),
        (existing("free@{0}"), "branch_not_found"),
        (existing("-d"), "branch_not_found"),
        (existing("--upload-pack=touch marker"), "branch_not_found"),
        (existing(""), "branch_not_found"),
        (existing("fr\u{202e}ee"), "name_characters"),
        // It has a name and a place to start from.
        (
            json!({"existing_branch": "free", "branch": "x"}),
            "branch_invalid",
        ),
        (
            json!({"existing_branch": "free", "base_ref": "main"}),
            "branch_invalid",
        ),
    ] {
        let code = scene.refused(&repository, "No", more.clone());
        assert_eq!(code, why, "{more}");
        before.check(&mut scene, &more.to_string());
    }
}

/// Two windows want the same one.
#[test]
fn existing_branch_for_one_project_only() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    branch(&main, "free");
    let both = ["One", "Two"].map(|name| scene.params(&repository, name, existing("free")));
    let engine = &scene.engine;
    let mut codes = thread::scope(|scope| {
        let asked = both.map(|params| {
            scope.spawn(move || {
                let answer = Follower::enter(engine).ask("project.create", params);
                answer["error"]["code"].as_str().map(str::to_owned)
            })
        });
        asked.map(|it| it.join().expect("no panic"))
    });
    codes.sort();
    assert_eq!(codes, [None, Some("branch_checked_out".to_owned())]);
    let trees = git(&main, &["worktree", "list", "--porcelain"]);
    assert_eq!(trees.matches("branch refs/heads/free").count(), 1);
}

/// Checking out the files waits until `go` is there, and fails then.
fn a_filter_that_fails(scene: &Scene, main: &Path) -> PathBuf {
    let go = scene.real.join("go");
    let filter = format!(
        "while [ ! -e '{}' ]; do sleep 0.05; done; exit 1",
        go.display()
    );
    git(main, &["config", "filter.odd.smudge", &filter]);
    git(main, &["config", "filter.odd.required", "true"]);
    write(&main.join(".git/info/attributes"), "main.txt filter=odd\n");
    go
}

#[test]
fn existing_branch_stays_when_making_fails() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let ours = branch(&main, "ours");
    branch(&main, "fetched");
    upstream(&scene, &main);
    git(&main, &["branch", "-q", "-D", "fetched"]);
    let go = a_filter_that_fails(&scene, &main);
    write(&go, "");

    let refs = ["for-each-ref"];
    let (config, before) = (
        fs::read_to_string(main.join(".git/config")).expect("reads"),
        git(&main, &refs),
    );
    let rows = scene.app.query("SELECT count(*) FROM project");
    for name in ["ours", "origin/fetched"] {
        let code = scene.refused(&repository, "One", existing(name));
        assert_eq!(code, "checkout_filter_failed", "{name}");
        assert_eq!(git(&main, &refs), before, "{name}");
        assert!(!scene.root().join("shop/one").exists(), "{name}");
        let trees = git(&main, &["worktree", "list"]);
        assert!(!trees.contains("shop/one"), "{name}");
        // Also what the new one was to follow is not there any more.
        let now = fs::read_to_string(main.join(".git/config")).expect("reads");
        assert_eq!(now, config, "{name}");
        assert_eq!(scene.app.query("SELECT count(*) FROM project"), rows);
    }
    assert_eq!(git(&main, &["rev-parse", "ours"]), ours);

    // And then it works.
    git(&main, &["config", "--remove-section", "filter.odd"]);
    let made = scene.project(&repository, "One", existing("ours"));
    assert_eq!(state(&made), "ready");
}

/// The user is in the project while its folder is being made. What they arrange
/// there is no reason to keep a project without a folder, and what they say is.
#[test]
fn a_project_that_is_used_before_its_folder_is_there() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let go = a_filter_that_fails(&scene, &main);
    let sage = scene.app.agent("sage");
    let texts = scene.app.query("SELECT count(*) FROM content");
    for used in ["", "sessions", "message"] {
        let is_begun = used == "message";
        let _ = fs::remove_file(&go);
        let params = scene.params(&repository, "One", json!({}));
        let (answer, project) = thread::scope(|scope| {
            let engine = &scene.engine;
            let asked = scope.spawn(move || Follower::enter(engine).ask("project.create", params));
            let project = wait_for("the project", || {
                let made = scene
                    .app
                    .query("SELECT project_id FROM workspace WHERE state = 'creating'");
                made.into_iter().flatten().next()
            });
            let place = json!({ "new": project });
            scene.app.set(&place, layout::stack(&[]));
            // A session is a place to begin in. Its name, its agents and its
            // tabs are nothing that anybody would miss.
            if used == "sessions" {
                let new = json!({"project_id": project, "title": "One", "agents": []});
                let session = id(&scene.app.value("session.create", new));
                let named = json!({"id": session, "title": "wombat"});
                scene.app.value("session.rename", named);
                let joins = json!({"session_id": session, "agent_id": sage});
                scene.app.value("session.add_agent", joins);
                let place = json!({ "session": session });
                scene.app.set(&place, layout::stack(&[]));
                scene.app.new_session(&project);
            }
            if is_begun {
                let session = scene.app.new_session(&project);
                say(&mut scene.app, &session);
            }
            write(&go, "");
            (asked.join().expect("no panic"), project)
        });
        let left = "SELECT (SELECT count(*) FROM project), (SELECT count(*) FROM session),
            (SELECT count(*) FROM work_layout), (SELECT count(*) FROM session_agent)";
        if is_begun {
            let made = &answer["result"]["value"];
            assert_eq!(id(made), project, "{answer}");
            assert_eq!(state(made), "missing");
            assert_eq!(scene.failure(made)["code"], "checkout_filter_failed");
            assert_eq!(scene.app.query(left)[0][..2], ["1", "1"]);
        } else {
            assert_eq!(answer["error"]["code"], "checkout_filter_failed");
            assert_eq!(scene.app.query(left), [["0", "0", "0", "0"]], "{used}");
            let now = scene.app.query("SELECT count(*) FROM content");
            assert_eq!(now, texts, "{used}");
        }
        assert_eq!(git(&main, &["branch", "--list", "goober/*"]), "");
        assert_eq!(scene.app.call("test.rebuild", json!({})), true);
    }
}

/// Goober removes a branch only if it has made it.
#[test]
fn existing_branch_outlives_its_project() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    branch(&main, "work");
    // Everything on this one is in the main branch too.
    git(&main, &["branch", "merged"]);
    branch(&main, "fetched");
    upstream(&scene, &main);
    git(&main, &["branch", "-q", "-D", "fetched"]);

    for (name, project) in [("work", "One"), ("merged", "Two")] {
        let tip = git(&main, &["rev-parse", name]);
        let made = scene.project(&repository, project, existing(name));
        scene.remove(&made);
        assert!(!path(&made).exists());
        assert_eq!(git(&main, &["rev-parse", name]), tip);
        let this = json!({"id": made["workspace"]["id"]});
        let delete = "workspace.delete_merged_branch";
        assert_eq!(scene.app.code(delete, this.clone()), "workspace_not_ours");
        assert_eq!(git(&main, &["rev-parse", name]), tip);

        // It comes back with the same branch.
        scene
            .app
            .value("workspace.restore_from_trash", this.clone());
        assert_eq!(git(&path(&made), &["branch", "--show-current"]), name);
        assert_eq!(scene.app.code(delete, this), "workspace_not_ours");
        scene.remove(&made);
        assert_eq!(git(&main, &["rev-parse", name]), tip);
    }

    // The one that was fetched is still at its remote, so a copy without a
    // commit of its own may go when the user says so. Not before.
    let made = scene.project(&repository, "Three", existing("origin/fetched"));
    write(&path(&made).join("more.txt"), "more");
    let tip = commit(&path(&made), "more");
    scene.remove(&made);
    let this = json!({"id": made["workspace"]["id"]});
    let code = scene.app.code("workspace.delete_merged_branch", this);
    assert_eq!(code, "branch_not_merged");
    assert_eq!(git(&main, &["rev-parse", "fetched"]), tip);
}

/// "Since it began" is about the branch, and not about the moment in which it
/// was opened.
#[test]
fn existing_branch_shows_what_is_on_it() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    branch(&main, "work");
    branch(&main, "fetched");
    write(&main.join("main-only.txt"), "x");
    commit(&main, "on main");
    upstream(&scene, &main);
    git(&main, &["branch", "-q", "-D", "fetched"]);
    let changed = |scene: &mut Scene, project: &Value| {
        let changes = scene.changes(&id(&project["workspace"]), "since_base");
        let files = changes["files"].as_array().expect("a list").iter();
        let names = files.map(|it| it["path"].as_str().expect("text").to_owned());
        names.collect::<Vec<_>>()
    };
    let one = scene.project(&repository, "One", existing("work"));
    let two = scene.project(&repository, "Two", existing("origin/fetched"));
    for made in [&one, &two] {
        assert_eq!(changed(&mut scene, made), ["theirs.txt"]);
        write(&path(made).join("mine.txt"), "mine");
        commit(&path(made), "mine");
        assert_eq!(changed(&mut scene, made), ["mine.txt", "theirs.txt"]);
    }
    // The same when the repository says where work starts.
    let base = json!({"id": repository, "default_base_ref": "main"});
    scene.app.value("repository.update", base);
    assert_eq!(changed(&mut scene, &one), ["mine.txt", "theirs.txt"]);
}
