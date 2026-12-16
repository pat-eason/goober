//! An engine that dies at each step of removing and recovering a workspace, and
//! what the next one makes of what it finds.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::path::Path;

use projws::removal::records;
use projws::{Scene, commit, differences, git, path, snapshot, state, write};
use serde_json::{Value, json};
use workspace::{App, id};

fn with_work(scene: &mut Scene, repository: &str, name: &str) -> Value {
    let project = scene.project(repository, name, json!({}));
    let tree = path(&project);
    write(&tree.join("src/main.txt"), "edited\n");
    write(&tree.join(".env"), "SECRET=1\n");
    project
}

fn workspace_of(project: &Value) -> Value {
    json!({"id": project["workspace"]["id"]})
}

fn is_whole(tree: &Path) {
    assert_eq!(
        git(tree, &["status", "--porcelain"]),
        " M src/main.txt",
        "the edit is there"
    );
    let env = fs::read_to_string(tree.join(".env"));
    assert_eq!(env.expect("reads"), "SECRET=1\n");
    assert_eq!(git(tree, &["branch", "--show-current"]), "goober/one");
}

/// Ask for something, and let the engine die over it.
fn dies(scene: &mut Scene, method: &str, params: Value) {
    scene.app.send(method, params);
    scene.app.wait_for_the_end();
}

/// It dies before the folder has gone.
#[test]
fn a_crash_before_the_trash() {
    for was in ["ready", "setup_failed"] {
        let mut scene = Scene::new();
        let (main, repository) = scene.repository("shop");
        if was == "setup_failed" {
            scene.set_setup(&repository, Some("exit 1"), &[]);
        }
        let one = with_work(&mut scene, &repository, "one");
        let tree = path(&one);
        let before = snapshot(&tree);
        let seen = scene.report(&one)["seen"].take();
        scene.trash_does("die before");
        let mut params = workspace_of(&one);
        params["seen"] = seen.clone();
        dies(&mut scene, "workspace.remove", params);
        let mut scene = scene.after_a_crash(|data| {
            fs::write(data.join("trash-does"), "").expect("write");
        });
        let now = scene.until(&id(&one), |state| state != "removing");
        assert_eq!(state(&now), was);
        assert_eq!(differences(&tree, &before), [""; 0]);
        assert_eq!(records(&main), ["one", "shop"]);
        assert!(scene.trashed().is_empty());
        // The yes still counts, as nothing has changed.
        assert_eq!(scene.agree(&one, &seen)["outcome"], "trashed");
        assert_eq!(scene.app.call("test.rebuild", json!({})), true);
    }
}

/// It dies after the folder has gone, and before that was stored.
#[test]
fn a_crash_after_the_trash() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    let before = snapshot(&tree);
    let mut params = workspace_of(&one);
    params["seen"] = scene.report(&one)["seen"].take();
    scene.trash_does("die after");
    dies(&mut scene, "workspace.remove", params);
    let mut scene = scene.after_a_crash(|data| {
        fs::write(data.join("trash-does"), "").expect("write");
    });
    let now = scene.until(&id(&one), |state| state != "removing");
    assert_eq!(state(&now), "trashed");
    common::wait_for("the record to be cleared", || {
        (records(&main) == ["shop"]).then_some(())
    });
    // Nobody knows its place, so the user puts it back.
    let code = scene
        .app
        .code("workspace.restore_from_trash", workspace_of(&one));
    assert_eq!(code, "trash_place_unknown");
    let there = scene.trash().join("one");
    assert_eq!(differences(&there, &before), [""; 0]);
    fs::rename(there, &tree).expect("rename");
    assert_eq!(scene.recover(&one)["outcome"], "reattached");
    is_whole(&tree);
}

/// It dies after the folder has gone, and the user is faster than the next
/// engine: the folder is back before that has cleared git's record.
#[test]
fn a_folder_that_is_back_before_the_next_engine() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    let before = snapshot(&tree);
    let mut params = workspace_of(&one);
    params["seen"] = scene.report(&one)["seen"].take();
    scene.trash_does("die after");
    dies(&mut scene, "workspace.remove", params);
    let there = scene.trash().join("one");
    let mut scene = scene.after_a_crash(|data| {
        fs::write(data.join("trash-does"), "").expect("write");
        fs::rename(there, &tree).expect("rename");
    });
    let now = scene.until(&id(&one), |state| state != "removing");
    assert_eq!(state(&now), "ready");
    assert_eq!(differences(&tree, &before), [""; 0]);
    assert_eq!(records(&main), ["one", "shop"]);
    is_whole(&tree);
}

/// It dies while it clears git's record. `marked` is when the record already
/// names a folder that is not there.
#[test]
fn a_crash_while_the_record_is_cleared() {
    for (marked, back) in [(false, false), (true, false), (true, true)] {
        let mut scene = Scene::new();
        let (main, repository) = scene.repository("shop");
        let one = with_work(&mut scene, &repository, "one");
        let tree = path(&one);
        let record = main.join(".git/worktrees/one");
        let kept = snapshot(&record);
        scene.remove(&one);
        let there = scene.trash().join("one");
        let mut scene = scene.after_a_crash(|_| {
            for (name, (_, bytes)) in &kept {
                let file = record.join(name);
                if name.contains('/') || !["logs", "refs"].contains(&name.as_str()) {
                    fs::create_dir_all(file.parent().expect("a parent")).expect("create");
                    fs::write(file, bytes).expect("write");
                }
            }
            if marked {
                let gone = tree.with_file_name(".goober-gone-one/.git");
                fs::write(record.join("gitdir"), format!("{}\n", gone.display())).expect("write");
            }
            if back {
                fs::rename(&there, &tree).expect("rename");
            }
        });
        if back {
            // Whichever is first, the new engine or the user.
            let outcome = scene.recover(&one)["outcome"].take();
            assert_eq!(outcome, "reattached");
            is_whole(&tree);
            assert_eq!(records(&main), ["one", "shop"]);
        } else {
            common::wait_for("the record to be cleared", || {
                (records(&main) == ["shop"]).then_some(())
            });
            assert_eq!(state(&scene.now(&one)), "trashed");
            let params = workspace_of(&one);
            scene.app.call("workspace.restore_from_trash", params);
            is_whole(&tree);
        }
    }
}

/// It dies at each step of giving a folder a new record. The steps are played
/// here, as git and the engine would have left them.
#[test]
fn a_crash_while_a_folder_is_attached() {
    for step in [
        "moved back",
        // The machine stopped, and git with it, at several points of this.
        "git had just begun",
        "git had not said what is checked out",
        "git was writing the index",
        "the empty worktree was being taken away",
        "empty worktree",
        "git file swapped",
        "spare removed",
    ] {
        let mut scene = Scene::new();
        let (main, repository) = scene.repository("shop");
        let one = with_work(&mut scene, &repository, "one");
        let tree = path(&one);
        // It has come back once before, so its last record had the same name as
        // the one that is being made.
        scene.remove(&one);
        scene
            .app
            .call("workspace.restore_from_trash", workspace_of(&one));
        let (before, work) = (snapshot(&tree), snapshot(&tree.join("src")));
        scene.remove(&one);
        let there = scene.trash().join("one");
        let spare = tree.with_file_name(".goober-attach-one");
        let mut scene = scene.after_a_crash(|_| {
            fs::rename(&there, &tree).expect("rename");
            if step == "moved back" {
                return;
            }
            let at = spare.to_str().expect("text");
            git(
                &main,
                &["worktree", "add", "-q", "--no-checkout", at, "goober/one"],
            );
            let record = main.join(".git/worktrees/-goober-attach-one");
            let half = |name: &str, text: &str| fs::write(record.join(name), text).expect("write");
            match step {
                "empty worktree" => return,
                "git had just begun" => {
                    half("locked", "initializing");
                    fs::remove_file(record.join("HEAD")).expect("remove");
                    fs::remove_file(record.join("commondir")).expect("remove");
                    return;
                }
                "git had not said what is checked out" => {
                    half("locked", "initializing");
                    half("HEAD", &"0".repeat(40));
                    return;
                }
                "git was writing the index" => {
                    half("index.lock", "half of it");
                    return;
                }
                "the empty worktree was being taken away" => {
                    half("locked", "initializing");
                    fs::rename(spare.join(".git"), record.join("git-file")).expect("rename");
                    return;
                }
                _ => {}
            }
            fs::rename(spare.join(".git"), tree.join(".git")).expect("rename");
            if step == "spare removed" {
                fs::remove_dir(&spare).expect("remove");
            }
        });
        // It is said to be in the Trash until it works again.
        assert_eq!(state(&scene.now(&one)), "trashed", "{step}");
        assert_eq!(scene.recover(&one)["outcome"], "reattached", "{step}");
        is_whole(&tree);
        assert_eq!(snapshot(&tree.join("src")), work);
        let changed = differences(&tree, &before);
        assert!(changed.is_empty() || changed == [".git"], "{changed:?}");
        assert_eq!(records(&main), ["one", "shop"], "{step}");
        assert!(!spare.exists(), "{step}");
        assert_eq!(state(&scene.now(&one)), "ready");
    }
}

/// It dies while git fills a folder that is made again from the branch.
#[test]
fn a_crash_while_a_folder_is_made_again() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    write(&tree.join("work"), "x");
    commit(&tree, "work");
    scene.remove(&one);
    let started = scene.real.join("started");
    let filter = format!("echo >{}; sleep 600", started.display());
    git(&main, &["config", "filter.odd.smudge", &filter]);
    write(&main.join(".git/info/attributes"), "main.txt filter=odd\n");
    scene.app.send("workspace.recover", workspace_of(&one));
    common::wait_for("git to fill it", || started.exists().then_some(()));
    let mut scene = scene.after_a_crash(|_| {
        git(&main, &["config", "--unset", "filter.odd.smudge"]);
    });
    let now = scene.until(&id(&one), |state| state != "creating");
    assert_eq!(state(&now), "setup_failed");
    // Nothing starts in it, and it can be thrown away and made again.
    let mut retry = workspace_of(&one);
    retry["setup"] = json!("skip");
    let code = scene.app.code("workspace.setup_retry", retry);
    assert_eq!(code, "workspace_incomplete");
    assert_eq!(scene.remove(&one)["outcome"], "trashed");
    assert_eq!(scene.recover(&one)["outcome"], "recreated");
    assert_eq!(git(&tree, &["status", "--porcelain"]), "");
    assert!(tree.join("work").exists());
}

/// Killed wherever it happens to be, again and again. Whatever the step was, the
/// next engine knows where the folder is, all of it is there, and the user gets
/// it back.
#[test]
fn killed_at_any_moment() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let tree = path(&one);
    let files = |dir: &Path| {
        let mut all = snapshot(dir);
        all.remove(".git");
        all
    };
    let before = files(&tree);
    let mut ends = std::collections::BTreeMap::new();
    for round in 0..16 {
        let mut params = workspace_of(&one);
        params["seen"] = scene.report(&one)["seen"].take();
        scene.app.send("workspace.remove", params);
        std::thread::sleep(std::time::Duration::from_millis(round * 12));
        scene = scene.after_a_crash(|_| {});
        let now = scene.until(&id(&one), |state| state != "removing");
        let state = state(&now);
        let there = scene.trash().join("one");
        if state == "trashed" {
            assert!(!tree.exists());
            assert_eq!(files(&there), before, "round {round}");
            // As a user would do it when Goober does not know the place.
            fs::rename(&there, &tree).expect("rename");

            // And killed while it comes back.
            scene.app.send("workspace.recover", workspace_of(&one));
            std::thread::sleep(std::time::Duration::from_millis(round * 8));
            scene = scene.after_a_crash(|_| {});
            let outcome = scene.recover(&one)["outcome"].take();
            assert!(["reattached", "returned"].iter().any(|it| outcome == *it));
        } else {
            assert_eq!(state, "ready", "round {round}");
            assert!(!there.exists());
        }
        *ends.entry(state).or_insert(0) += 1;
        assert_eq!(files(&tree), before, "round {round}");
        is_whole(&tree);
        assert_eq!(records(&main), ["one", "shop"], "round {round}: {ends:?}");
    }
    let around = fs::read_dir(tree.parent().expect("a parent")).expect("lists");
    assert_eq!(around.count(), 1, "nothing is left beside it");
}

/// The engine is asked to stop while a folder goes. It finishes that first.
#[test]
fn the_engine_waits_for_the_trash() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = with_work(&mut scene, &repository, "one");
    let mut params = workspace_of(&one);
    params["seen"] = scene.report(&one)["seen"].take();
    scene.app.send("workspace.remove", params);
    let mut scene = scene.after_a_stop();
    // It went, or it did not. There is nothing in between.
    let now = scene.until(&id(&one), |state| state != "removing");
    if state(&now) == "trashed" {
        assert_eq!(scene.trashed(), ["one"]);
        let params = workspace_of(&one);
        scene.app.call("workspace.restore_from_trash", params);
    } else {
        assert_eq!(state(&now), "ready");
        assert!(scene.trashed().is_empty());
    }
    is_whole(&path(&one));
    assert_eq!(records(&main), ["one", "shop"]);
}
