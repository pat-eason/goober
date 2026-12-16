//! Moving a workspace to the Trash: what goes, what stays, and when nothing
//! happens at all. The Trash is a folder in a temporary directory.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use projws::removal::{group, kinds, records};
use projws::{Scene, commit, differences, git, path, snapshot, state, write};
use serde_json::{Value, json};
use workspace::{App, folder_params, id};

/// No commit of anybody's.
const COMMIT: &str = "0123456789012345678901234567890123456789";

/// A workspace with work in it: an edit, a new file and an ignored one.
fn with_work(scene: &mut Scene, repository: &str, name: &str) -> Value {
    let project = scene.project(repository, name, json!({}));
    let tree = path(&project);
    write(&tree.join("src/main.txt"), "edited\n");
    write(&tree.join("new.txt"), "new\n");
    write(&tree.join(".env"), "SECRET=1\n");
    project
}

fn beside(project: &Value, what: &str) -> PathBuf {
    let path = path(project);
    let name = path.file_name().expect("a name").to_str().expect("text");
    path.with_file_name(format!("{name}-{what}"))
}

#[test]
fn remove_moves_to_trash() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let two = scene.project(&repository, "two", json!({}));
    let tree = path(&one);
    let before = snapshot(&tree);

    // Without a yes there is only the report.
    let params = json!({"id": one["workspace"]["id"]});
    let asked = scene.app.call("workspace.remove", params);
    assert_eq!(asked["outcome"], "workspace_has_work");
    assert_eq!(
        kinds(&asked["report"]),
        ["changed", "untracked", "ignored"],
        "{asked}"
    );
    assert_eq!(asked["report"], scene.report(&one));
    assert_eq!(differences(&tree, &before), [""; 0]);
    assert_eq!(state(&scene.now(&one)), "ready");

    let done = scene.agree(&one, &asked["report"]["seen"]);
    assert_eq!(done["outcome"], "trashed", "{done}");
    let there = scene.trash().join("one");
    assert_eq!(done["trash_path"], there.to_str().expect("text"));
    assert_eq!(differences(&there, &before), [""; 0], "every byte of it");
    assert!(!tree.exists());
    assert_eq!(state(&scene.now(&one)), "trashed");
    assert_eq!(scene.now(&one)["state"], "open", "the project stays");

    // The branch stays, and of the records only the one of this worktree goes.
    assert_eq!(
        git(&main, &["branch", "--list", "goober/*"])
            .lines()
            .count(),
        2
    );
    assert_eq!(records(&main), ["shop", "two"]);
    git(&path(&two), &["status"]);
    let stored = scene
        .app
        .query("SELECT c.body FROM workspace AS w JOIN content AS c ON c.id = w.trash_content_id");
    assert_eq!(stored.len(), 1);
    assert!(stored[0][0].contains(there.to_str().expect("text")));

    let code = scene.remove_refused(&one, &asked["report"]["seen"]);
    assert_eq!(code, "workspace_trashed");
    let params = json!({"id": one["workspace"]["id"]});
    assert_eq!(
        scene.app.code("workspace.report", params),
        "workspace_trashed"
    );
    // With nothing in it there is nothing to ask.
    let params = json!({"id": two["workspace"]["id"]});
    let done = scene.app.call("workspace.remove", params);
    assert_eq!(done["outcome"], "trashed");
    assert_eq!(scene.trashed(), ["one", "two"]);
    assert_eq!(records(&main), ["shop"]);
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// Nothing of the main checkout changes, whatever is done with a workspace.
#[test]
fn projrm_main_untouched() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let two = with_work(&mut scene, &repository, "two");
    // Work of the user's own there.
    git(&main, &["checkout", "-q", "-b", "mine"]);
    write(&main.join("src/main.txt"), "staged\n");
    git(&main, &["add", "."]);
    write(&main.join("src/main.txt"), "not staged\n");
    write(&main.join("untracked"), "x");
    write(&main.join(".env"), "MAIN=1\n");
    let files = || {
        let mut all = snapshot(&main);
        // Branches and the records of worktrees are in there.
        all.retain(|name, _| !name.starts_with(".git/"));
        let git_file = |name: &str| fs::read(main.join(".git").join(name)).expect("reads");
        (all, ["HEAD", "index", "config"].map(git_file))
    };
    let before = files();
    let check = |what: &str| assert!(files() == before, "{what}");

    scene.remove(&one);
    check("remove");
    fs::rename(scene.trash().join("one"), path(&one)).expect("rename");
    assert_eq!(scene.recover(&one)["outcome"], "reattached");
    check("recover a folder");
    scene.remove(&one);
    assert_eq!(scene.recover(&one)["outcome"], "recreated");
    check("recover a branch");
    fs::rename(path(&two), beside(&two, "away")).expect("rename");
    let forget = json!({"id": two["workspace"]["id"]});
    scene.app.call("workspace.check", json!({}));
    scene.app.call("workspace.forget", forget);
    check("forget");
    assert_eq!(git(&main, &["branch", "--show-current"]), "mine");
}

#[test]
fn trash_failed() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    git(&tree, &["checkout", "-q", "--detach"]);
    commit(&tree, "on no branch");
    let (before, git_before) = (snapshot(&tree), snapshot(&main.join(".git")));
    let seen = scene.report(&one)["seen"].take();
    scene.trash_does("fail");
    assert_eq!(scene.remove_refused(&one, &seen), "trash_failed");
    assert_eq!(differences(&tree, &before), [""; 0]);
    let changed = differences(&main.join(".git"), &git_before);
    // The branch for the commit was made and taken back.
    let changed: Vec<_> = changed
        .iter()
        .filter(|it| !it.contains("goober/rescued") && *it != "logs/refs/heads/goober")
        .collect();
    assert!(changed.is_empty(), "{changed:?}");
    assert_eq!(git(&main, &["branch", "--list", "goober/rescued/*"]), "");
    assert_eq!(state(&scene.now(&one)), "ready");
    assert!(scene.trashed().is_empty());

    // The report still holds, and the next try works.
    scene.trash_does("");
    assert_eq!(scene.agree(&one, &seen)["outcome"], "trashed");
}

/// Somebody moves the folder away and puts another one there, just before the
/// system takes what is at the path.
#[test]
fn a_folder_that_was_swapped() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    for (name, does) in [("one", "swap"), ("two", "swap with a link")] {
        let project = with_work(&mut scene, &repository, name);
        let other = beside(&project, "other");
        write(&other.join("precious"), "not of this workspace");
        let (tree, work) = (path(&project), snapshot(&path(&project)));
        let seen = scene.report(&project)["seen"].take();
        scene.trash_does(does);
        let code = scene.remove_refused(&project, &seen);
        assert_eq!(code, "folder_changed", "{does}");
        assert!(scene.trashed().is_empty(), "{does}: {:?}", scene.trashed());
        let away = beside(&project, "away");
        assert_eq!(differences(&away, &work), [""; 0], "{does}");
        if does == "swap" {
            assert!(tree.join("precious").exists(), "it is where it was put");
        } else {
            assert!(tree.is_symlink() && other.join("precious").exists());
        }
        assert!(records(&main).contains(&name.to_owned()), "{does}");
        assert_eq!(state(&scene.now(&project)), "ready");
        scene.trash_does("");
    }
}

/// What is at the path is not the folder that was made there.
#[test]
fn only_the_folder_that_was_made() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let (other, _) = scene.repository("other");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    let seen = scene.report(&one)["seen"].take();
    let away = beside(&one, "away");
    fs::rename(&tree, &away).expect("rename");
    let mut put = |what: &str, code: &str, make: &dyn Fn(&Path)| {
        make(&tree);
        assert_eq!(scene.remove_refused(&one, &seen), code, "{what}");
        assert!(scene.trashed().is_empty(), "{what}");
        let gone = beside(&one, what);
        if tree.symlink_metadata().is_ok() {
            fs::rename(&tree, gone).expect("rename");
        }
    };
    let strange = "workspace_not_recognized";
    put("nothing", "workspace_missing", &|_| {});
    put("a-link", strange, &|tree| {
        symlink(&away, tree).expect("link");
    });
    put("a-folder", strange, &|tree| {
        write(&tree.join("file"), "mine");
    });
    put("a-clone", strange, &|tree| {
        git(&main, &["clone", "-q", ".", tree.to_str().expect("text")]);
    });
    // A worktree, and even one of the same repository, that somebody moved here.
    for (what, from) in [("same", &main), ("other", &other)] {
        put(what, strange, &|tree| {
            let made = scene_path(tree, what);
            let made_at = made.to_str().expect("text");
            git(from, &["worktree", "add", "-q", "--detach", made_at]);
            fs::rename(&made, tree).expect("rename");
        });
    }
    // The folder around it is reached by a link.
    fs::rename(&away, &tree).expect("rename");
    let around = tree.parent().expect("a parent").to_owned();
    let real = around.with_file_name("shop-real");
    fs::rename(&around, &real).expect("rename");
    symlink(&real, &around).expect("link");
    let code = scene.remove_refused(&one, &seen);
    assert_eq!(code, "workspace_not_recognized", "a link on the way");
    fs::remove_file(&around).expect("remove");
    fs::rename(&real, &around).expect("rename");

    // All is as it was, so the yes still counts.
    assert_eq!(scene.agree(&one, &seen)["outcome"], "trashed");
}

fn scene_path(tree: &Path, what: &str) -> PathBuf {
    tree.with_file_name(format!("made-{what}"))
}

/// A yes is for what the user saw.
#[test]
fn a_yes_is_for_what_was_shown() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    write(&tree.join("node_modules/a/index.js"), "x");
    let seen = scene.report(&one)["seen"].take();
    let mut asks_again = |what: &str| {
        let done = scene.agree(&one, &seen);
        assert_eq!(done["outcome"], "workspace_changed", "{what}: {done}");
        assert!(tree.exists() && scene.trashed().is_empty(), "{what}");
        assert_eq!(state(&scene.now(&one)), "ready", "{what}");
        let now = scene.report(&one);
        assert_eq!(done["report"], now, "{what}");
        assert_ne!(now["seen"], seen, "{what}");
    };

    write(&tree.join("src/main.txt"), "EDITED\n");
    asks_again("another edit of the same length");
    write(&tree.join("src/main.txt"), "edited\n");
    asks_again("the old text, written again");
    write(&tree.join(".env"), "SECRET=2\n");
    asks_again("an ignored file");
    write(&tree.join("more.txt"), "");
    asks_again("a new file");
    fs::remove_file(tree.join("more.txt")).expect("remove");
    git(&tree, &["add", "new.txt"]);
    asks_again("something was staged");
    commit(&tree, "all of it");
    asks_again("a commit");
    git(&tree, &["checkout", "-q", "--detach"]);
    asks_again("another HEAD");
    git(&tree, &["update-index", "--assume-unchanged", ".gitignore"]);
    asks_again("a hidden file");
    git(&main, &["branch", "new"]);
    let seen = scene.report(&one)["seen"].take();
    // This says nothing about what is in there.
    write(&tree.join("node_modules/a/cache.js"), "x");
    scene.app.call("workspace.check", json!({}));
    assert_eq!(
        scene.agree(&one, &json!("not a report"))["outcome"],
        "workspace_changed"
    );
    // And a yes to one workspace is none to another.
    let two = scene.project(&repository, "two", json!({}));
    let empty = scene.report(&two);
    assert_eq!(kinds(&empty), [""; 0]);
    // Nothing but HEAD is different, and that is in no group.
    git(&path(&two), &["checkout", "-q", "--detach"]);
    let detached = scene.agree(&two, &empty["seen"]);
    assert_eq!(detached["outcome"], "workspace_changed");
    assert_eq!(kinds(&detached["report"]), [""; 0]);
    // Another commit, which others have too.
    let start = git(&main, &["rev-parse", "main"]);
    write(&main.join("later.txt"), "x");
    commit(&main, "later");
    git(&path(&two), &["checkout", "-q", "--detach", "main"]);
    let moved = scene.agree(&two, &detached["report"]["seen"]);
    assert_eq!(moved["outcome"], "workspace_changed");
    assert_eq!(kinds(&moved["report"]), [""; 0]);
    // This one is the same as the other was, but for its name.
    let three = scene.project(&repository, "three", json!({}));
    git(&path(&three), &["checkout", "-q", "--detach", &start]);
    let other = scene.agree(&three, &detached["report"]["seen"]);
    assert_eq!(other["outcome"], "workspace_changed");
    assert_eq!(scene.agree(&one, &seen)["outcome"], "trashed");
}

#[test]
fn detached_commits_kept() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    git(&tree, &["checkout", "-q", "--detach"]);
    write(&tree.join("a"), "a");
    let first = commit(&tree, "first one");
    write(&tree.join("b"), "b");
    let second = commit(&tree, "second one");
    let report = scene.report(&one);
    let commits = group(&report, "detached_commit").expect("a group");
    let expected = [format!("{second} second one"), format!("{first} first one")];
    assert_eq!(commits, expected);
    let done = scene.remove(&one);
    let branch = format!("goober/rescued/{}", id(&one["workspace"]));
    assert_eq!(done["rescued"], *branch);
    assert_eq!(git(&main, &["rev-parse", &branch]), second);

    // The folder comes back on that commit. New ones get a branch of their own.
    scene.app.call(
        "workspace.restore_from_trash",
        json!({"id": one["workspace"]["id"]}),
    );
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), second);
    assert_eq!(git(&tree, &["branch", "--show-current"]), "");
    assert_eq!(git(&tree, &["status", "--porcelain"]), "");
    let asked = scene.remove(&one);
    assert_eq!(asked["rescued"], Value::Null, "there is a branch");
    scene.app.call(
        "workspace.restore_from_trash",
        json!({"id": one["workspace"]["id"]}),
    );
    write(&tree.join("c"), "c");
    let third = commit(&tree, "third one");
    let done = scene.remove(&one);
    assert_eq!(done["rescued"], format!("{branch}-2"));
    assert_eq!(git(&main, &["rev-parse", &format!("{branch}-2")]), third);
    assert_eq!(git(&main, &["rev-parse", &branch]), second);
}

#[test]
fn projrm_in_use() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    scene.set_setup(&repository, Some("echo $$ >pid; sleep 600"), &[]);
    let params = scene.params(&repository, "busy", json!({}));
    let busy = scene.app.value("project.create", params);
    let busy = scene.until(&id(&busy), |state| state == "setup_running");
    assert_eq!(
        scene.remove_refused(&busy, &Value::Null),
        "workspace_in_use"
    );
    assert_eq!(state(&scene.now(&busy)), "setup_running");
    let cancel = json!({"id": busy["workspace"]["id"]});
    scene.app.call("workspace.setup_cancel", cancel);
    scene.set_setup(&repository, None, &[]);

    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    let seen = scene.report(&one)["seen"].take();
    let agent = scene.app.agent("ana");
    let session = json!({"project_id": one["id"], "agents": [agent]});
    let session = id(&scene.app.value("session.create", session));
    let inside = tree.join("src");
    let row = |kind: &str, path: &Path, state: &str| json!({"kind": kind, "project": one["id"], "path": path, "state": state});
    for (what, row, end) in [
        ("a terminal", row("terminal", &tree, "running"), "exited"),
        (
            "a folder inside",
            row("terminal", &inside, "running"),
            "exited",
        ),
        ("an agent", row("coding_run", &inside, "idle"), "ended"),
        (
            "one that is done",
            row("coding_run", &tree, "done"),
            "ended",
        ),
        (
            "a reply",
            row("burst", Path::new(&session), "running"),
            "finished",
        ),
    ] {
        let table = row["kind"].clone();
        let running = scene.add_row(row);
        for seen in [&seen, &Value::Null] {
            assert_eq!(
                scene.remove_refused(&one, seen),
                "workspace_in_use",
                "{what}"
            );
        }
        assert!(tree.exists(), "{what}");
        assert_eq!(state(&scene.now(&one)), "ready", "{what}");
        let ended = json!({"table": table, "id": running, "state": end});
        scene.app.call("test.state", ended);
    }

    // Beside it, and a run that only waits.
    let sibling = tree.with_file_name("one-more");
    scene.add_row(row("terminal", &sibling, "running"));
    let done = scene.agree(&one, &seen);
    assert_eq!(done["outcome"], "trashed", "{done}");
    let two = scene.project(&repository, "two", json!({}));
    let parked = scene.add_row(json!({
        "kind": "coding_run", "project": two["id"], "path": path(&two), "state": "parked",
    }));
    let report = scene.report(&two);
    assert_eq!(
        group(&report, "parked_run"),
        Some(vec![parked.as_str().expect("an id").to_owned()])
    );
    assert_eq!(scene.remove(&two)["outcome"], "trashed");
}

/// While it goes, nothing starts in it, and only one of two removes it.
#[test]
fn one_at_a_time() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let seen = scene.report(&one)["seen"].take();
    let params = json!({"id": one["workspace"]["id"], "seen": seen});
    let mut clients: Vec<_> = (0..4)
        .map(|_| delivery::Follower::enter(&scene.engine))
        .collect();
    for client in &mut clients {
        client.send("workspace.remove", params.clone());
    }
    let mut done = 0;
    for client in &mut clients {
        let answer = client.answer(1);
        if answer["result"]["outcome"] == "trashed" {
            done += 1;
        } else {
            let code = answer["error"]["code"].as_str().expect("a code");
            let known = ["workspace_busy", "workspace_trashed"];
            assert!(known.contains(&code), "{answer}");
        }
    }
    assert_eq!(done, 1);
    assert_eq!(scene.trashed(), ["one"]);
    let spawn = json!({"project_id": one["id"], "argv": ["true"], "cols": 80, "rows": 24});
    let (code, message) = scene.app.refusal("terminal.spawn", spawn);
    assert_eq!(code, "workspace_not_ready");
    assert!(message.contains("recover"), "{message}");
}

#[test]
fn projrm_not_ours() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let workspace = id(&one["workspace"]);
    let seen = scene.report(&one)["seen"].take();
    let change = json!({"table": "workspace", "id": workspace, "ours": false});
    scene.app.call("test.state", change);
    let (before, records_before) = (snapshot(&path(&one)), records(&main));
    for seen in [seen, Value::Null] {
        assert_eq!(scene.remove_refused(&one, &seen), "workspace_not_ours");
    }
    let params = json!({"id": workspace});
    let code = scene.app.code("workspace.delete_merged_branch", params);
    assert_eq!(code, "workspace_not_ours");
    assert_eq!(differences(&path(&one), &before), [""; 0]);
    assert_eq!(records(&main), records_before);
    assert_eq!(state(&scene.now(&one)), "ready");
    assert!(scene.trashed().is_empty());
}

#[test]
fn remove_nested_worktree() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let (other, _) = scene.repository("other");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    let refused = |scene: &mut Scene, what: &str, code: &str| {
        let seen = scene.report(&one)["seen"].take();
        for seen in [seen, Value::Null] {
            assert_eq!(scene.remove_refused(&one, &seen), code, "{what}");
        }
        assert!(tree.exists() && scene.trashed().is_empty(), "{what}");
        assert_eq!(state(&scene.now(&one)), "ready", "{what}");
    };
    let nested = "workspace_has_nested_worktree";
    // Of this repository or another one, also where git ignores it.
    for (from, at) in [(&main, "deep/down/wt"), (&other, "node_modules/wt")] {
        let place = tree.join(at);
        let place = place.to_str().expect("text");
        git(from, &["worktree", "add", "-q", "--detach", place]);
        let report = scene.report(&one);
        assert_eq!(group(&report, "nested_worktree"), Some(vec![at.to_owned()]));
        refused(&mut scene, at, nested);
        git(from, &["worktree", "remove", place]);
    }
    // A repository that a worktree somewhere else needs.
    let inner = projws::repository(&tree.join("inner"));
    let elsewhere = scene.real.join("elsewhere");
    let elsewhere = elsewhere.to_str().expect("text");
    git(&inner, &["worktree", "add", "-q", "--detach", elsewhere]);
    refused(&mut scene, "a repository with a worktree", nested);
    git(&inner, &["worktree", "remove", elsewhere]);

    // A place that Goober has given to something else. Nothing in the folder
    // tells that. In a project of its own, because the row stays.
    let two = scene.project(&repository, "two", json!({}));
    scene.add_row(json!({
        "kind": "build_worktree", "project": one["id"], "path": path(&two).join("build"),
        "branch": "goober/build", "base": COMMIT,
    }));
    let code = scene.remove_refused(&two, &Value::Null);
    assert_eq!(code, "workspace_has_other_project");
    // A repository in the list of Goober's.
    let listed = scene.add(&inner);
    refused(&mut scene, "a repository", "workspace_has_other_project");
    scene.app.call("repository.remove", json!({"id": listed}));

    // One that nobody needs is listed, and goes along.
    let report = scene.report(&one);
    assert_eq!(
        group(&report, "nested_repository"),
        Some(vec!["inner".to_owned()])
    );
    let before = snapshot(&inner);
    assert_eq!(scene.remove(&one)["outcome"], "trashed");
    let there = scene.trash().join("one/inner");
    assert_eq!(differences(&there, &before), [""; 0]);
}

/// A branch is in the way of those that commits are kept on.
#[test]
fn commits_that_cannot_be_kept() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({"branch": "mine"}));
    let tree = path(&one);
    git(&main, &["branch", "goober"]);
    git(&tree, &["checkout", "-q", "--detach"]);
    write(&tree.join("a"), "a");
    commit(&tree, "only here");
    let seen = scene.report(&one)["seen"].take();
    assert_eq!(scene.remove_refused(&one, &seen), "commits_not_kept");
    assert!(tree.exists() && scene.trashed().is_empty());
    assert_eq!(state(&scene.now(&one)), "ready");
}

/// The user has told git to keep it.
#[test]
fn a_locked_worktree_stays() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    let place = tree.to_str().expect("text");
    git(&main, &["worktree", "lock", "--reason", "on loan", place]);
    let seen = scene.report(&one)["seen"].take();
    assert_eq!(scene.remove_refused(&one, &seen), "workspace_locked");
    assert!(tree.exists());
    git(&main, &["worktree", "unlock", place]);
    assert_eq!(scene.remove(&one)["outcome"], "trashed");
}

/// A folder that the user chose is never moved, wherever it is.
#[test]
fn folder_never_touched() {
    let mut scene = Scene::new();
    // It would make the test fail in a loud way.
    scene.trash_does("die before");
    let plain = scene.real.join("plain");
    write(&plain.join("precious"), "canary");
    write(&plain.join(".git"), "gitdir: /nowhere");
    let before = snapshot(&plain);
    for verb in ["remove", "forget"] {
        let params = folder_params(&scene.channel, verb, &plain);
        let project = scene.app.value("project.create", params);
        let report = scene.report(&project);
        assert_eq!(report["files_stay"], true);
        let params = json!({"id": project["workspace"]["id"]});
        let code = scene.app.code("workspace.recover", params.clone());
        assert_eq!(code, "workspace_is_folder");
        let done = scene.app.call(&format!("workspace.{verb}"), params);
        if verb == "remove" {
            assert_eq!(done, json!({"outcome": "unlinked"}));
        }
        let now = scene.now(&project);
        assert_eq!(
            (state(&now).as_str(), &now["state"]),
            ("forgotten", &json!("closed"))
        );
        assert_eq!(differences(&plain, &before), [""; 0]);
    }

    // Even one where worktrees are made, which only an older root can lead to.
    let root = scene.real.join("root");
    let inside = root.join("shop/mine");
    write(&inside.join("precious"), "canary");
    let before = snapshot(&root);
    let params = folder_params(&scene.channel, "inside", &inside);
    let project = scene.app.value("project.create", params);
    let set = scene.app.ask("workspace.set_root", json!({"path": root}));
    let params = json!({"id": project["workspace"]["id"]});
    let done = scene.app.call("workspace.remove", params);
    assert_eq!(done, json!({"outcome": "unlinked"}), "{set}");
    assert_eq!(differences(&root, &before), [""; 0]);
    assert!(scene.trashed().is_empty());
}

/// While git is in the middle of something, its record has things that are
/// nowhere else.
#[test]
fn an_operation_survives_the_trash() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    write(&main.join("src/main.txt"), "main\n");
    commit(&main, "theirs");
    write(&tree.join("src/main.txt"), "one\n");
    commit(&tree, "ours");
    write(&tree.join("later.txt"), "x");
    let failed = projws::try_git(&tree, &["rebase", "main"]);
    failed.expect_err("a conflict");
    let status = git(&tree, &["status", "--porcelain"]);
    assert!(status.contains("UU src/main.txt"), "{status}");

    let report = scene.report(&one);
    let expected = Some(vec!["a rebase".to_owned()]);
    assert_eq!(group(&report, "operation"), expected);
    assert_eq!(scene.remove(&one)["outcome"], "trashed");
    assert!(records(&main).contains(&"one".to_owned()), "it has to stay");
    // A new folder would lose it.
    let params = json!({"id": one["workspace"]["id"]});
    let code = scene.app.code("workspace.recover", params.clone());
    assert_eq!(code, "workspace_unfinished_work");
    assert_eq!(state(&scene.now(&one)), "trashed");
    let mut scene = scene.after_a_stop();
    assert!(records(&main).contains(&"one".to_owned()), "also later");

    let back = scene.app.call("workspace.restore_from_trash", params);
    assert_eq!(back, json!({"outcome": "returned"}));
    assert_eq!(git(&tree, &["status", "--porcelain"]), status);
    git(&tree, &["rebase", "--abort"]);
    let text = fs::read_to_string(tree.join("src/main.txt"));
    assert_eq!(text.expect("reads"), "one\n");
}
