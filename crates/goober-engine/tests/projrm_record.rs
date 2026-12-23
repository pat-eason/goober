//! Git's record of a worktree says which repository it is a part of. A program
//! that ran in the worktree can have changed that.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use goober_engine::project_workspace_runner::ChildRunner;
use goober_worktree::{Cleared, Git, GitLimits, has_record};
use projws::removal::kinds;
use projws::{Scene, commit, differences, git, path, repository, snapshot, state, write};
use serde_json::json;
use tokio::sync::watch;
use workspace::App;

const RESCUE: &str = "goober/rescued/x";

/// A worktree with a commit that nothing but its HEAD leads to.
fn detached(main: &Path, tree: &Path) -> String {
    let at = tree.to_str().expect("text");
    git(main, &["worktree", "add", "-q", "--detach", at]);
    write(&tree.join("work"), "x");
    commit(tree, "only here")
}

/// Another repository at `to` that has this commit as well, on a branch. Git
/// finds nothing in there that would be lost. Returns its `.git` directory.
fn copy_with(main: &Path, commit: &str, to: &Path) -> PathBuf {
    git(main, &["branch", "for-the-copy", commit]);
    let text = |path: &Path| path.to_str().expect("text").to_owned();
    git(main, &["clone", "-q", &text(main), &text(to)]);
    git(main, &["branch", "-D", "for-the-copy"]);
    to.join(".git")
}

#[tokio::test]
async fn record_needs_its_commondir() {
    let (_dir, real) = workspace::folders();
    let main = repository(&real.join("shop"));
    let tree = real.join("trees/one");
    let only = detached(&main, &tree);
    let other = copy_with(&main, &only, &real.join("other"));
    fs::rename(&tree, real.join("away")).expect("rename");

    let (_, stopping) = watch::channel(false);
    let tool = Git::new(Arc::new(ChildRunner::new(stopping)), GitLimits::default());
    let shop = tool.inspect(&main).await.expect("a repository");
    let record = main.join(".git/worktrees/one");
    let file = record.join("commondir");
    let right = fs::read_to_string(&file).expect("reads");
    let write_it = |text: &str| fs::write(&file, text).expect("write");
    let wrong: [(&str, &dyn Fn()); 11] = [
        ("another repository", &|| {
            write_it(&format!("{}\n", other.display()));
        }),
        ("nothing at all", &|| write_it("../../gone\n")),
        ("no text", &|| write_it("")),
        ("itself", &|| write_it(".\n")),
        ("a second line", &|| write_it("../..\nmore\n")),
        ("a record beside it", &|| write_it("../one\n")),
        ("a link to the right text", &|| {
            fs::write(record.join("text"), &right).expect("write");
            symlink("text", &file).expect("link");
        }),
        ("a link to nothing", &|| {
            symlink("text", &file).expect("link")
        }),
        ("a pipe", &|| projws::changes::pipe(&file)),
        ("a folder", &|| fs::create_dir(&file).expect("create")),
        ("no file", &|| {}),
    ];
    let refs = || git(&main, &["for-each-ref"]);
    let (refs_before, other_before) = (refs(), snapshot(&other));
    // While git makes a record it has a lock of git's own, and so could one that
    // was changed later. That only counts for a record without the file.
    let begun = record.join("locked");
    let cases = wrong.iter().flat_map(|it| [(it, false), (it, true)]);
    for (&(what, change), is_locked) in cases {
        if is_locked && what == "no file" {
            continue;
        }
        let _ = fs::remove_file(&file);
        change();
        if is_locked {
            fs::write(&begun, "initializing").expect("write");
        }
        let before = snapshot(&record);
        let cleared = tool.clear_record(&shop, &tree, RESCUE).await;
        let refused = cleared.expect_err(what);
        assert_eq!(refused.code, "repository_unreadable", "{what}");
        let refused = tool.rescue(&shop, &record, RESCUE).await.expect_err(what);
        assert_eq!(refused.code, "repository_unreadable", "{what}");
        let refused = has_record(&shop.common_dir, &tree).expect_err(what);
        assert_eq!(refused.code, "repository_unreadable", "{what}");
        assert_eq!(differences(&record, &before), [""; 0], "{what}");
        assert_eq!(differences(&other, &other_before), [""; 0], "{what}");
        assert_eq!(refs(), refs_before, "{what}");
        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir(&file);
        let _ = fs::remove_file(record.join("text"));
        let _ = fs::remove_file(&begun);
    }

    // Both spellings are right. The commit gets its branch, here.
    write_it(&format!("{}\n", main.join(".git").display()));
    assert_eq!(has_record(&shop.common_dir, &tree), Ok(true));
    write_it(&right);
    assert_eq!(has_record(&shop.common_dir, &tree), Ok(true));
    let (cleared, rescued) = tool
        .clear_record(&shop, &tree, RESCUE)
        .await
        .expect("clears");
    assert_eq!(cleared, Cleared::Gone);
    assert_eq!(rescued.map(|it| it.branch).as_deref(), Some(RESCUE));
    assert_eq!(git(&main, &["rev-parse", RESCUE]), only);
    assert!(!record.exists());
    assert_eq!(has_record(&shop.common_dir, &tree), Ok(false));
}

/// Git writes that file early, but not first. A record without it is one that
/// git was stopped over, or one that was made to look like that. So it can be
/// cleared, and a commit that it leads to gets a branch as always.
#[tokio::test]
async fn a_record_that_has_barely_begun() {
    let (_dir, real) = workspace::folders();
    let main = repository(&real.join("shop"));
    let tree = real.join("trees/one");
    let only = detached(&main, &tree);
    fs::remove_dir_all(&tree).expect("remove");
    let record = main.join(".git/worktrees/one");
    fs::write(record.join("locked"), "initializing").expect("write");
    let (_, stopping) = watch::channel(false);
    let tool = Git::new(Arc::new(ChildRunner::new(stopping)), GitLimits::default());
    let shop = tool.inspect(&main).await.expect("a repository");

    // With the file it has to be the right one all the same.
    fs::write(record.join("commondir"), "../../gone\n").expect("write");
    let refused = tool.clear_record(&shop, &tree, RESCUE).await;
    assert_eq!(refused.expect_err("no").code, "repository_unreadable");
    assert!(record.exists());

    fs::remove_file(record.join("commondir")).expect("remove");

    // A HEAD that nobody can make sense of, or of a commit that is not here.
    let head = record.join("HEAD");
    for text in ["nonsense\n", "", &format!("{}\n", "1".repeat(40))] {
        fs::write(&head, text).expect("write");
        let refused = tool.clear_record(&shop, &tree, RESCUE).await;
        assert_eq!(refused.expect_err("no").code, "commits_not_kept", "{text}");
        assert!(record.exists());
    }
    fs::write(&head, format!("{only}\n")).expect("write");
    // The record is somewhere else, and only a link to it is here.
    let elsewhere = real.join("elsewhere");
    fs::rename(&record, &elsewhere).expect("rename");
    symlink(&elsewhere, &record).expect("link");
    let before = snapshot(&elsewhere);
    let refused = tool.clear_record(&shop, &tree, RESCUE).await;
    assert_eq!(refused.expect_err("no").code, "record_not_cleared");
    assert_eq!(differences(&elsewhere, &before), [""; 0]);
    fs::remove_file(&record).expect("remove");
    fs::rename(&elsewhere, &record).expect("rename");
    git(&main, &["branch", "-D", RESCUE]);

    let (cleared, rescued) = tool
        .clear_record(&shop, &tree, RESCUE)
        .await
        .expect("clears");
    assert_eq!(cleared, Cleared::Gone);
    assert_eq!(rescued.map(|it| it.branch).as_deref(), Some(RESCUE));
    assert_eq!(git(&main, &["rev-parse", RESCUE]), only);
    assert!(!record.exists());
}

/// What git has written when it is stopped over a new worktree. A program that
/// works in one can leave the same.
fn as_if_just_begun(record: &Path) {
    fs::write(record.join("locked"), "initializing").expect("write");
    fs::remove_file(record.join("commondir")).expect("remove");
}

/// All that only git can say.
const FROM_GIT: [&str; 6] = [
    "changed",
    "untracked",
    "ignored",
    "hidden",
    "detached_commit",
    "submodule",
];

/// Nobody looked, and the report says so.
fn assert_unknown(report: &serde_json::Value) {
    assert_eq!(kinds(report), FROM_GIT);
    for group in report["groups"].as_array().expect("groups") {
        assert_eq!(group["checked"], json!(false), "{group}");
    }
}

/// A program makes the record look as if git had just begun it, and gives it all
/// that git needs to take it for a repository of its own. In that one there is
/// nothing to lose.
#[test]
fn a_report_without_git_is_never_empty() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    git(&tree, &["checkout", "-q", "--detach"]);
    write(&tree.join("work"), "x");
    let only = commit(&tree, "only here");
    let record = main.join(".git/worktrees/one");
    as_if_just_begun(&record);
    symlink(main.join(".git/objects"), record.join("objects")).expect("link");
    write(&record.join("refs/heads/pretend"), &format!("{only}\n"));
    // It works: git would say that nothing is only here.
    let (dir, work) = (record.to_str().expect("text"), tree.to_str().expect("text"));
    let as_git_would = ["--git-dir", dir, "--work-tree", work];
    let ask = |args: &[&str]| git(&main, &[&as_git_would, args].concat());
    assert_eq!(ask(&["status", "--porcelain"]), "");
    assert_eq!(ask(&["rev-list", "HEAD", "--not", "--branches"]), "");

    assert_unknown(&scene.report(&one));
    // Without the extra click nothing happens.
    let params = json!({"id": one["workspace"]["id"]});
    let asked = scene.app.call("workspace.remove", params);
    assert_eq!(asked["outcome"], "workspace_has_work");
    assert_unknown(&asked["report"]);
    assert!(tree.join("work").exists() && scene.trashed().is_empty());

    let before = snapshot(&tree);
    let done = scene.remove(&one);
    assert_eq!(done["outcome"], "trashed");
    assert_eq!(differences(&scene.trash().join("one"), &before), [""; 0]);
    // The commit is safe all the same.
    let branch = done["rescued"].as_str().expect("a branch");
    assert_eq!(git(&main, &["rev-parse", branch]), only);
    assert!(!record.exists());
}

/// The same with no more in the record than git writes first.
#[test]
fn a_folder_that_git_had_just_begun() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let bare = |record: &Path| {
        let path = fs::read(record.join("gitdir")).expect("reads");
        fs::remove_dir_all(record).expect("remove");
        fs::create_dir(record).expect("create");
        fs::write(record.join("gitdir"), path).expect("write");
        fs::write(record.join("locked"), "initializing").expect("write");
    };
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    write(&tree.join("draft"), "x");
    bare(&main.join(".git/worktrees/one"));
    assert_unknown(&scene.report(&one));
    let done = scene.remove(&one);
    assert_eq!(done["outcome"], "trashed");
    assert_eq!(done["rescued"], json!(null));
    let params = json!({"id": one["workspace"]["id"]});
    scene.app.call("workspace.restore_from_trash", params);
    assert!(tree.join("draft").exists() && tree.join("src/main.txt").exists());

    // Only when nothing is in the folder is there nothing to look at.
    let two = scene.project(&repository, "two", json!({}));
    let tree = path(&two);
    bare(&main.join(".git/worktrees/two"));
    for entry in fs::read_dir(&tree).expect("reads") {
        let entry = entry.expect("an entry");
        if entry.file_name() == ".git" {
            continue;
        }
        if entry.path().is_dir() {
            fs::remove_dir_all(entry.path()).expect("remove");
        } else {
            fs::remove_file(entry.path()).expect("remove");
        }
        let left = fs::read_dir(&tree).expect("reads").count();
        let report = scene.report(&two);
        if left > 1 {
            assert_unknown(&report);
        } else {
            assert_eq!(kinds(&report), [""; 0]);
        }
    }
    // Unless the record says that a commit was made.
    let commit = git(&main, &["rev-parse", "main"]);
    let head = main.join(".git/worktrees/two/HEAD");
    fs::write(&head, format!("{commit}\n")).expect("write");
    assert_eq!(kinds(&scene.report(&two)), ["detached_commit"]);
    // What older versions of git write first.
    fs::write(&head, format!("{}\n", "0".repeat(40))).expect("write");
    assert_eq!(kinds(&scene.report(&two)), [""; 0]);
    let params = json!({"id": two["workspace"]["id"]});
    assert_eq!(
        scene.app.call("workspace.remove", params)["outcome"],
        "trashed"
    );
}

/// The path in a record that has barely begun has to be right as in any other.
#[test]
fn a_record_that_has_barely_begun_names_its_own_folder() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    let seen = scene.report(&one)["seen"].take();
    let record = main.join(".git/worktrees/one");
    as_if_just_begun(&record);
    let right = fs::read(record.join("gitdir")).expect("reads");
    let link = scene.real.join("link");
    symlink(tree.parent().expect("a parent"), &link).expect("link");
    let guest = scene.real.join("guest");
    fs::create_dir(&guest).expect("create");
    write(&guest.join("theirs"), "x");
    fs::copy(tree.join(".git"), guest.join(".git")).expect("copy");
    let stays = |scene: &mut Scene, what: &str| {
        let folders = [&tree, &guest, &record];
        let before = folders.map(|it| snapshot(it));
        let params = json!({"id": one["workspace"]["id"]});
        let code = scene.app.code("workspace.report", params);
        assert_eq!(code, "workspace_not_recognized", "{what}");
        let code = scene.remove_refused(&one, &seen);
        assert_eq!(code, "workspace_not_recognized", "{what}");
        for (folder, before) in folders.iter().zip(&before) {
            assert_eq!(differences(folder, before), [""; 0], "{what}");
        }
        assert!(scene.trashed().is_empty(), "{what}");
    };
    // The record names a folder outside, or this one by a link.
    for (what, folder) in [("outside", &guest), ("by a link", &link.join("one"))] {
        let line = format!("{}\n", folder.join(".git").display());
        fs::write(record.join("gitdir"), line).expect("write");
        stays(&mut scene, what);
    }
    fs::write(record.join("gitdir"), &right).expect("write");
    // There is a link where the folder was.
    let away = scene.real.join("away");
    fs::rename(&tree, &away).expect("rename");
    symlink(&guest, &tree).expect("link");
    stays(&mut scene, "a link in its place");
    fs::remove_file(&tree).expect("remove");
    fs::rename(&away, &tree).expect("rename");
    assert_eq!(scene.remove(&one)["outcome"], "trashed");
}

/// Nothing goes to the Trash as long as nobody can say what would be lost.
#[test]
fn a_workspace_whose_record_leads_elsewhere_stays() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    git(&tree, &["checkout", "-q", "--detach"]);
    write(&tree.join("work"), "x");
    let only = commit(&tree, "only here");
    let other = copy_with(&main, &only, &scene.real.join("other"));
    let file = main.join(".git/worktrees/one/commondir");
    let right = fs::read_to_string(&file).expect("reads");
    let seen = scene.report(&one)["seen"].take();
    fs::write(&file, format!("{}\n", other.display())).expect("write");

    // What the other repository says would not be about this folder.
    let before = snapshot(&other);
    let params = json!({"id": one["workspace"]["id"]});
    let code = scene.app.code("workspace.report", params);
    assert_eq!(code, "repository_unreadable");
    assert_eq!(scene.remove_refused(&one, &seen), "repository_unreadable");
    assert!(tree.exists() && scene.trashed().is_empty());
    assert_eq!(state(&scene.now(&one)), "ready");
    assert_eq!(differences(&other, &before), [""; 0]);

    fs::write(&file, right).expect("write");
    let done = scene.remove(&one);
    assert_eq!(done["outcome"], "trashed");
    let branch = done["rescued"].as_str().expect("a branch");
    assert_eq!(git(&main, &["rev-parse", branch]), only);
}

/// The engine ended before it had cleared the record, and something changed that
/// record before the next one started.
#[test]
fn a_record_that_was_changed_while_no_engine_ran() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    let record = main.join(".git/worktrees/one");
    let kept = snapshot(&record);
    scene.remove(&one);
    assert!(!record.exists());
    let other = projws::repository(&scene.real.join("other")).join(".git");
    let mut before = Default::default();
    let mut scene = scene.after_a_crash(|_| {
        for (name, (_, bytes)) in &kept {
            let file = record.join(name);
            if name.contains('/') || !["logs", "refs"].contains(&name.as_str()) {
                fs::create_dir_all(file.parent().expect("a parent")).expect("create");
                fs::write(file, bytes).expect("write");
            }
        }
        fs::write(record.join("commondir"), format!("{}\n", other.display())).expect("write");
        before = snapshot(&record);
    });
    common::wait_for("the engine to look at it", || {
        let log = scene.engine.log();
        log.contains("repository_unreadable").then_some(())
    });
    assert_eq!(differences(&record, &before), [""; 0]);
    assert_eq!(state(&scene.now(&one)), "trashed");
    // The folder is still there to be had.
    let params = json!({"id": one["workspace"]["id"]});
    scene.app.call("workspace.restore_from_trash", params);
    assert!(tree.join("src/main.txt").exists());
}
