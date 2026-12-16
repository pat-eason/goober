//! Getting a workspace back, giving one up, and deleting its branch.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use projws::removal::{group, records};
use projws::{Scene, commit, differences, git, path, snapshot, state, write};
use serde_json::{Value, json};
use workspace::{App, id};

/// A workspace with a commit, an edit and an ignored file.
fn with_work(scene: &mut Scene, repository: &str, name: &str) -> Value {
    let project = scene.project(repository, name, json!({}));
    let tree = path(&project);
    write(&tree.join("done.txt"), "committed\n");
    commit(&tree, "work");
    write(&tree.join("src/main.txt"), "edited\n");
    write(&tree.join("new.txt"), "new\n");
    write(&tree.join(".env"), "SECRET=1\n");
    project
}

fn workspace_of(project: &Value) -> Value {
    json!({"id": project["workspace"]["id"]})
}

/// Everything but the file that says where git's record is.
fn files(dir: &Path) -> BTreeMap<String, (u32, Vec<u8>)> {
    let mut all = snapshot(dir);
    all.remove(".git");
    all
}

fn beside(project: &Value, what: &str) -> PathBuf {
    let path = path(project);
    let name = path.file_name().expect("a name").to_str().expect("text");
    path.with_file_name(format!("{name}-{what}"))
}

/// What a user would look at in a workspace that came back.
fn works(tree: &Path, branch: &str) {
    assert_eq!(git(tree, &["branch", "--show-current"]), branch);
    let status = git(tree, &["status", "--porcelain"]);
    assert_eq!(status, " M src/main.txt\n?? new.txt");
    let env = fs::read_to_string(tree.join(".env"));
    assert_eq!(env.expect("reads"), "SECRET=1\n");
    commit(tree, "goes on");
    let around = fs::read_dir(tree.parent().expect("a parent")).expect("lists");
    for entry in around {
        let name = entry.expect("an entry").file_name();
        assert!(!name.to_string_lossy().starts_with('.'), "{name:?} is left");
    }
}

#[test]
fn recover_gone() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    write(&main.join(".env"), "SHARED=1\n");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    // Outside of Goober. The record of the worktree is still there.
    fs::rename(&tree, beside(&one, "away")).expect("rename");
    scene.app.call("workspace.check", json!({}));
    assert_eq!(state(&scene.now(&one)), "missing");
    let back = scene.recover(&one);
    assert_eq!(
        back,
        json!({
            "outcome": "recreated",
            "recovered_lost": ["uncommitted_changes", "untracked_files", "ignored_files"],
            "rescued": null,
        })
    );
    assert_eq!(state(&scene.now(&one)), "ready");
    let read = |name: &str| fs::read_to_string(tree.join(name)).ok();
    assert_eq!(read("done.txt").as_deref(), Some("committed\n"));
    assert_eq!(read("src/main.txt").as_deref(), Some("hello\n"));
    assert_eq!((read(".env"), read("new.txt")), (None, None));
    assert_eq!(git(&tree, &["status", "--porcelain"]), "");
    assert_eq!(git(&tree, &["branch", "--show-current"]), "goober/one");
    assert_eq!(scene.recover(&one), json!({"outcome": "returned"}));

    // After it went to the Trash, with the setup this time. And nobody has
    // looked whether it is there.
    scene.set_setup(&repository, Some("echo ran >ran"), &[".env"]);
    scene.remove(&one);
    let mut params = workspace_of(&one);
    params["setup"] = json!("run");
    let back = scene.app.call("workspace.recover", params);
    assert_eq!(back["outcome"], "recreated");
    assert_eq!(state(&scene.settled(&id(&one))), "ready");
    assert!(tree.join("ran").exists() && tree.join(".env").exists());
    assert_eq!(scene.trashed(), ["one"], "the old one is still there");
    let code = scene
        .app
        .code("workspace.restore_from_trash", workspace_of(&one));
    assert_eq!(code, "workspace_not_trashed");
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// Commits on no branch are kept, also when only git's record knows them.
#[test]
fn a_folder_that_was_deleted_with_commits_on_no_branch() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    for (name, verb) in [("one", "recover"), ("two", "forget")] {
        let project = scene.project(&repository, name, json!({}));
        let tree = path(&project);
        git(&tree, &["checkout", "-q", "--detach"]);
        write(&tree.join("only"), name);
        let only = commit(&tree, "only here");
        fs::remove_dir_all(&tree).expect("remove");
        scene.app.call("workspace.check", json!({}));
        let method = format!("workspace.{verb}");
        let done = scene.app.call(&method, workspace_of(&project));
        let branch = format!("goober/rescued/{}", id(&project["workspace"]));
        assert_eq!(done["rescued"], *branch, "{verb}");
        assert_eq!(git(&main, &["rev-parse", &branch]), only, "{verb}");
    }
    assert_eq!(records(&main), ["one", "shop"]);
}

#[test]
fn recover_reattach() {
    for how in ["by hand", "from the Trash"] {
        let mut scene = Scene::new();
        let (main, repository) = scene.repository("shop");
        let one = with_work(&mut scene, &repository, "one");
        let tree = path(&one);
        let tip = git(&main, &["rev-parse", "goober/one"]);
        let before = files(&tree);
        assert_eq!(scene.remove(&one)["outcome"], "trashed");
        assert_eq!(records(&main), ["shop"]);
        let expected = json!({"outcome": "reattached", "branch_moved": false});
        let back = if how == "by hand" {
            fs::rename(scene.trash().join("one"), &tree).expect("rename");
            // Only looking does not make it work again.
            let checked = scene.app.call("workspace.check", json!({}));
            assert_eq!(checked["returned"], json!([]));
            assert_eq!(state(&scene.now(&one)), "trashed");
            scene.recover(&one)
        } else {
            scene
                .app
                .call("workspace.restore_from_trash", workspace_of(&one))
        };
        assert_eq!(back, expected, "{how}");
        assert_eq!(files(&tree), before, "{how}");
        assert_eq!(state(&scene.now(&one)), "ready");
        assert_eq!(git(&main, &["rev-parse", "goober/one"]), tip);
        assert_eq!(records(&main), ["one", "shop"]);
        works(&tree, "goober/one");
        assert!(scene.trashed().is_empty());

        // As good as new: it can go again.
        assert_eq!(scene.remove(&one)["outcome"], "trashed");
    }
}

/// The folder was away for so long that git has cleared its record.
#[test]
fn a_folder_that_git_has_forgotten() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let (tree, away) = (path(&one), beside(&one, "away"));
    fs::rename(&tree, &away).expect("rename");
    scene.app.call("workspace.check", json!({}));
    git(&main, &["worktree", "prune"]);
    fs::rename(&away, &tree).expect("rename");
    // It is there, and nothing in it would work.
    let checked = scene.app.call("workspace.check", json!({}));
    assert_eq!(checked["returned"], json!([]));
    assert_eq!(state(&scene.now(&one)), "missing");
    let back = scene.recover(&one);
    // Nobody has written down what was checked out.
    let expected = json!({"outcome": "reattached", "branch_moved": null});
    assert_eq!(back, expected);
    works(&tree, "goober/one");
    assert_eq!(state(&scene.now(&one)), "ready");
}

/// A folder that comes back after git has given its record to another worktree,
/// or after the branch has gone on.
#[test]
fn recover_reattach_later() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    scene.remove(&one);
    // Git names its records after the folder.
    let other = scene.real.join("one");
    let other = other.to_str().expect("text");
    git(&main, &["worktree", "add", "-q", "-b", "other", other]);
    let other_before = snapshot(Path::new(other));
    // Somebody is on the branch at the moment.
    let guest = scene.real.join("guest");
    let guest = guest.to_str().expect("text");
    git(&main, &["worktree", "add", "-q", guest, "goober/one"]);
    write(&Path::new(guest).join("theirs.txt"), "x");
    commit(Path::new(guest), "somebody else's");

    fs::rename(scene.trash().join("one"), &tree).expect("rename");
    let before = snapshot(&tree);
    let code = scene.app.code("workspace.recover", workspace_of(&one));
    assert_eq!(code, "branch_checked_out");
    assert_eq!(differences(&tree, &before), [""; 0]);
    assert_eq!(state(&scene.now(&one)), "trashed");
    git(&main, &["worktree", "remove", guest]);

    let back = scene.recover(&one);
    assert_eq!(back, json!({"outcome": "reattached", "branch_moved": true}));
    let status = git(&tree, &["status", "--porcelain"]);
    assert!(status.contains("D theirs.txt"), "{status}");
    assert_eq!(differences(Path::new(other), &other_before), [""; 0]);
    assert_eq!(git(Path::new(other), &["status", "--porcelain"]), "");
    assert_eq!(
        git(Path::new(other), &["branch", "--show-current"]),
        "other"
    );
}

/// It comes back on the branch that was checked out, not on the one it was made
/// with.
#[test]
fn another_branch_was_checked_out() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    git(&tree, &["checkout", "-q", "-b", "mine"]);
    write(&tree.join("mine.txt"), "x");
    commit(&tree, "on mine");
    write(&tree.join("src/main.txt"), "edited\n");
    write(&tree.join("new.txt"), "new\n");
    write(&tree.join(".env"), "SECRET=1\n");
    scene.remove(&one);
    scene
        .app
        .call("workspace.restore_from_trash", workspace_of(&one));
    works(&tree, "mine");
}

/// The branch is gone, so there is nothing to make a worktree of.
#[test]
fn recover_without_its_branch() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    scene.remove(&one);
    git(&main, &["branch", "-D", "goober/one"]);
    let code = scene.app.code("workspace.recover", workspace_of(&one));
    assert_eq!(code, "branch_not_found");
    assert!(!tree.exists());
    assert_eq!(state(&scene.now(&one)), "trashed");
    let params = workspace_of(&one);
    let code = scene.app.code("workspace.restore_from_trash", params);
    assert_eq!(code, "branch_not_found");
    assert!(
        tree.join(".env").exists(),
        "the folder is back all the same"
    );
}

#[test]
fn restore_never_overwrites() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    scene.remove(&one);
    let there = scene.trash().join("one");
    let before = snapshot(&there);
    let refused = |scene: &mut Scene, code: &str| {
        let params = workspace_of(&one);
        let got = scene.app.code("workspace.restore_from_trash", params);
        assert_eq!(got, code);
        assert_eq!(state(&scene.now(&one)), "trashed");
    };
    // Even an empty folder, which a plain move would replace.
    fs::create_dir(&tree).expect("create");
    refused(&mut scene, "path_exists");
    write(&tree.join("mine"), "x");
    refused(&mut scene, "path_exists");
    let code = scene.app.code("workspace.recover", workspace_of(&one));
    assert_eq!(code, "path_exists");
    assert_eq!(differences(&there, &before), [""; 0]);
    assert!(tree.join("mine").exists());
    fs::remove_dir_all(&tree).expect("remove");

    // Another folder has its name in the Trash by now.
    let saved = scene.trash().join("saved");
    fs::rename(&there, &saved).expect("rename");
    refused(&mut scene, "not_in_trash");
    write(&there.join("not"), "this one");
    refused(&mut scene, "not_in_trash");
    assert!(there.join("not").exists() && !tree.exists());
    fs::remove_dir_all(&there).expect("remove");
    fs::rename(&saved, &there).expect("rename");
    scene
        .app
        .call("workspace.restore_from_trash", workspace_of(&one));
    works(&tree, "goober/one");

    // Nobody knows where it went.
    scene.trash_does("say nothing");
    let done = scene.remove(&one);
    assert_eq!(done["outcome"], "trashed");
    let place = scene.trash().join("one");
    assert_eq!(done["trash_path"], place.to_str().expect("text"));
}

/// Worktrees that Goober did not make, and whose folders happen to be away.
#[test]
fn other_worktrees_untouched() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let place = scene.real.join("theirs");
    let text = place.to_str().expect("text").to_owned();
    git(&main, &["worktree", "add", "-q", "-b", "theirs", &text]);
    write(&place.join("work"), "x");
    let away = scene.real.join("theirs-away");
    fs::rename(&place, &away).expect("rename");
    let record = main.join(".git/worktrees/theirs");
    let before = snapshot(&record);

    let one = with_work(&mut scene, &repository, "one");
    let two = with_work(&mut scene, &repository, "two");
    let three = with_work(&mut scene, &repository, "three");
    scene.remove(&one);
    scene.recover(&one);
    // One that is gone, and one that is there.
    fs::rename(path(&two), beside(&two, "away")).expect("rename");
    scene.app.call("workspace.check", json!({}));
    let kept = snapshot(&path(&three));
    for project in [&two, &three] {
        let done = scene.app.call("workspace.forget", workspace_of(project));
        assert_eq!(done, json!({"rescued": null}));
        let now = scene.now(project);
        assert_eq!(state(&now), "forgotten");
        assert_eq!(now["state"], "closed");
    }
    assert_eq!(records(&main), ["one", "shop", "theirs", "three"]);
    assert_eq!(differences(&path(&three), &kept), [""; 0]);
    git(&path(&three), &["status"]);
    assert!(beside(&two, "away").join(".env").exists());
    assert_eq!(
        git(&main, &["branch", "--list", "goober/*"])
            .lines()
            .count(),
        3
    );

    assert_eq!(differences(&record, &before), [""; 0]);
    fs::rename(&away, &place).expect("rename");
    assert_eq!(git(&place, &["status", "--porcelain"]), "?? work");
    // Doing it again is fine.
    scene.app.call("workspace.forget", workspace_of(&two));
    let code = scene.app.code("workspace.recover", workspace_of(&two));
    assert_eq!(code, "workspace_forgotten");
}

/// The whole drive with the workspaces is away, not only one folder.
#[test]
fn a_drive_that_is_not_attached() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let drive = scene.root();
    let away = drive.with_file_name("workspaces-away");
    fs::rename(&drive, &away).expect("rename");
    scene.app.call("workspace.check", json!({}));
    assert_eq!(state(&scene.now(&one)), "missing");
    scene.app.call("workspace.forget", workspace_of(&one));
    fs::rename(&away, &drive).expect("rename");
    assert_eq!(records(&main), ["one", "shop"]);
    works(&path(&one), "goober/one");
}

#[test]
fn setup_log_deleted() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    scene.set_setup(&repository, Some("echo a secret"), &[]);
    let log = |scene: &Scene, project: &Value| {
        let dir = scene.root().with_file_name("logs/workspace-setup");
        dir.join(format!("{}.log", id(&project["workspace"])))
    };
    for (name, method) in [("one", "workspace.remove"), ("two", "workspace.forget")] {
        let project = scene.project(&repository, name, json!({}));
        let file = log(&scene, &project);
        assert!(file.exists());
        scene.app.call(method, workspace_of(&project));
        assert!(!file.exists(), "{method}");
    }
}

#[test]
fn branch_kept_unless_merged() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    write(&tree.join("a"), "a");
    let tip = commit(&tree, "work");
    let delete = |scene: &mut Scene| {
        let params = workspace_of(&one);
        let answer = scene.app.ask("workspace.delete_merged_branch", params);
        answer["error"]["code"].as_str().map(str::to_owned)
    };
    let there = || !git(&main, &["branch", "--list", "goober/one"]).is_empty();
    assert_eq!(delete(&mut scene).as_deref(), Some("branch_checked_out"));
    scene.remove(&one);
    assert!(there(), "removing never deletes it");
    assert_eq!(delete(&mut scene).as_deref(), Some("branch_not_merged"));
    // Merged, but into something else than it came from.
    git(&main, &["branch", "elsewhere", "goober/one"]);
    assert_eq!(delete(&mut scene).as_deref(), Some("branch_not_merged"));
    // The main checkout is on another branch.
    git(&main, &["checkout", "-q", "-b", "mine"]);
    git(&main, &["branch", "-f", "main", "goober/one"]);
    // Somebody uses it.
    let guest = scene.real.join("guest");
    let guest = guest.to_str().expect("text").to_owned();
    git(&main, &["worktree", "add", "-q", &guest, "goober/one"]);
    assert_eq!(delete(&mut scene).as_deref(), Some("branch_checked_out"));
    git(&main, &["worktree", "remove", &guest]);
    assert!(there());
    assert_eq!(delete(&mut scene), None);
    assert!(!there());
    assert_eq!(git(&main, &["rev-parse", "main"]), tip);
    assert_eq!(delete(&mut scene).as_deref(), Some("branch_not_found"));

    // Made from a commit and not a branch: nothing else need lead to it.
    let start = git(&main, &["rev-parse", "main"]);
    let two = scene.project(&repository, "two", json!({"base_ref": start}));
    scene.remove(&two);
    let params = workspace_of(&two);
    let code = scene.app.code("workspace.delete_merged_branch", params);
    assert_eq!(code, "branch_not_merged");
}

/// The repository has gone from where it was.
#[test]
fn without_the_main_checkout() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let away = scene.real.join("shop-away");
    fs::rename(&main, &away).expect("rename");
    let before = snapshot(&path(&one));
    for method in ["report", "remove", "recover", "delete_merged_branch"] {
        let method = format!("workspace.{method}");
        let code = scene.app.code(&method, workspace_of(&one));
        assert_eq!(code, "repository_missing", "{method}");
    }
    assert_eq!(state(&scene.now(&one)), "ready");
    scene.app.call("workspace.forget", workspace_of(&one));
    assert_eq!(differences(&path(&one), &before), [""; 0]);
}

/// A worktree that git did not finish can be removed, and made again.
#[test]
fn an_unfinished_worktree() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    for (name, has_head) in [("one", true), ("two", false)] {
        let project = scene.project(&repository, name, json!({}));
        let record = main.join(".git/worktrees").join(name);
        fs::write(record.join("locked"), "initializing").expect("write");
        fs::remove_file(record.join("index")).expect("remove");
        if !has_head {
            // Git writes this first, and the branch later.
            fs::write(record.join("HEAD"), "0".repeat(40)).expect("write");
        }
        let code = scene.app.code("workspace.recover", workspace_of(&project));
        assert_eq!(code, "workspace_incomplete");
        let report = scene.report(&project);
        assert!(group(&report, "changed").is_some(), "{report}");
        assert_eq!(scene.remove(&project)["outcome"], "trashed");
        assert!(!records(&main).contains(&name.to_owned()));
        assert_eq!(scene.recover(&project)["outcome"], "recreated");
        assert_eq!(git(&path(&project), &["status", "--porcelain"]), "");
    }
}
