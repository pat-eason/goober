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
use projws::{Scene, commit, differences, git, path, repository, snapshot, state, write};
use serde_json::json;
use tokio::sync::watch;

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
    let wrong: [(&str, &dyn Fn()); 10] = [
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
        ("a pipe", &|| projws::changes::pipe(&file)),
        ("a folder", &|| fs::create_dir(&file).expect("create")),
        ("no file", &|| {}),
    ];
    let refs = || git(&main, &["for-each-ref"]);
    let (refs_before, other_before) = (refs(), snapshot(&other));
    for (what, change) in wrong {
        let _ = fs::remove_file(&file);
        change();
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
/// git was stopped over, and then nothing was ever done with it.
#[tokio::test]
async fn a_record_that_has_barely_begun() {
    let (_dir, real) = workspace::folders();
    let main = repository(&real.join("shop"));
    let tree = real.join("trees/one");
    detached(&main, &tree);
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
    let cleared = tool.clear_record(&shop, &tree, RESCUE).await;
    assert_eq!(cleared, Ok((Cleared::Gone, None)));
    assert!(!record.exists());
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
    fs::write(&file, format!("{}\n", other.display())).expect("write");

    let before = snapshot(&other);
    let seen = scene.report(&one)["seen"].take();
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
