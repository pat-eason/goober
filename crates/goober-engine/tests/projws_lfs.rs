//! A repository whose files go through a filter, and a computer that doesn't
//! have the program for it.
//!
//! Git LFS writes its filter into the settings of the user's home folder. When
//! its program is gone, or was never there, that filter is still named.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::path::Path;

use projws::{Scene, commit, differences, git, path, snapshot, state, write};
use serde_json::json;
use workspace::id;

/// No computer has this program.
const MISSING: &str = "goober-tests-have-no-such-program";
/// No computer has settings for a filter of this name.
const OWN: &str = "goober-tests-own";

/// What Git LFS writes into the settings of the user, for another program.
fn settings(filter: &str, program: &str, required: bool) -> String {
    format!(
        "[filter \"{filter}\"]\n\tclean = {program} clean -- %f\n\tsmudge = {program} smudge -- %f\n\
         \tprocess = {program} filter-process\n\trequired = {required}\n"
    )
}

/// Only what a program says that git talks to for as long as it works.
fn talks(filter: &str, script: &Path) -> String {
    format!(
        "[filter \"{filter}\"]\n\tprocess = /bin/sh {}\n\trequired = true\n",
        script.display()
    )
}

/// A repository with one file that `filter` manages.
fn managed(scene: &mut Scene, name: &str, filter: &str) -> (std::path::PathBuf, String) {
    let (main, repository) = scene.repository(name);
    write(&main.join("picture.bin"), "a picture\n");
    write(
        &main.join(".gitattributes"),
        &format!("*.bin filter={filter}\n"),
    );
    commit(&main, "a picture");
    (main, repository)
}

#[test]
fn lfs_program_missing() {
    let mut scene = Scene::new();
    let own = scene.home.path().join(".gitconfig");
    // The name can be anything that stands in a file of the repository.
    for (number, filter) in ["lfs", OWN, "a=b.c"].into_iter().enumerate() {
        let (main, repository) = managed(&mut scene, &format!("shop-{number}"), filter);
        // Git asks such a program for every file, also when the user can do
        // without the filter. Since 2.55 it goes on then, with the file as it is
        // stored, and that is for git to say.
        for required in [true, false] {
            fs::write(&own, settings(filter, MISSING, required)).expect("write");
            let before = snapshot(&main);
            let params = scene.params(&repository, "one", json!({}));
            let answer = scene.app.ask("project.create", params);
            if !required && answer["error"].is_null() {
                assert!(git_version(&main) >= (2, 55), "{answer}");
                let made = scene.settled(&id(&answer["result"]["value"]));
                assert_eq!(state(&made), "ready", "{filter}");
                let text = fs::read_to_string(path(&made).join("picture.bin"));
                assert_eq!(text.expect("reads"), "a picture\n");
                continue;
            }
            assert_eq!(
                answer["error"]["code"], "checkout_filter_failed",
                "{filter}, {required}"
            );
            // Nothing of it is left.
            let empty = [".git/logs/refs/heads", ".git/refs/heads", ".git/worktrees"];
            let changed = differences(&main, &before);
            assert!(
                changed.iter().all(|it| empty.contains(&it.as_str())),
                "{changed:?}"
            );
            assert_eq!(git(&main, &["branch", "--list", "goober/*"]), "");
        }
        // As soon as the program is there, it works.
        let works = "\tclean = cat\n\tsmudge = cat\n\trequired = true\n";
        fs::write(&own, format!("[filter \"{filter}\"]\n{works}")).expect("write");
        let made = scene.project(&repository, "two", json!({}));
        assert_eq!(state(&made), "ready", "{filter}");
        let text = fs::read_to_string(path(&made).join("picture.bin"));
        assert_eq!(text.expect("reads"), "a picture\n");
    }
}

fn git_version(dir: &Path) -> (u32, u32) {
    let said = git(dir, &["version"]);
    let mut parts = said
        .trim_start_matches("git version ")
        .split('.')
        .map(|part| part.parse().expect("a number"));
    (parts.next().expect("two"), parts.next().expect("two"))
}

#[test]
fn without_settings_a_filter_is_nothing() {
    let mut scene = Scene::new();
    let (_, repository) = managed(&mut scene, "shop", OWN);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(state(&made), "ready");
    let text = fs::read_to_string(path(&made).join("picture.bin"));
    assert_eq!(text.expect("reads"), "a picture\n");
}

/// It starts, and doesn't get to the end.
#[test]
fn a_filter_that_stops_in_the_middle() {
    let mut scene = Scene::new();
    let (_, repository) = managed(&mut scene, "shop", OWN);
    let script = scene.real.join("filter.sh");
    fs::write(scene.home.path().join(".gitconfig"), talks(OWN, &script)).expect("write");
    let hello = "0016git-filter-server\\n000eversion=2\\n0000";
    let can = "0015capability=clean\\n0016capability=smudge\\n0000";
    for (what, says) in [
        ("nothing at all", String::new()),
        ("half of its first line", "0016git-fil".to_owned()),
        ("who it is", hello.to_owned()),
        ("what it can do", format!("{hello}{can}")),
        (
            "half of a file",
            format!("{hello}{can}0013status=success\\n0000000ea pic"),
        ),
        (
            "that it can't",
            format!("{hello}{can}0011status=error\\n0000"),
        ),
    ] {
        write(&script, &format!("printf '{says}'\n"));
        let code = scene.refused(&repository, "one", json!({}));
        assert_eq!(code, "checkout_filter_failed", "after {what}");
        assert!(!scene.root().join("shop/one").exists(), "after {what}");
    }
}

/// The filters of the user run for the list of changes as well.
#[test]
fn a_list_of_changes_says_it_too() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("picture.bin"), "a picture\n");
        let marks = format!("*.bin filter={OWN}\n");
        write(&main.join(".gitattributes"), &marks);
        commit(main, "a picture");
    });
    fs::write(
        scene.home.path().join(".gitconfig"),
        settings(OWN, MISSING, true),
    )
    .expect("write");
    // Of the same length, so that git has to read it.
    write(&tree.path.join("picture.bin"), "A PICTURE\n");
    let answer = scene.ask_changes(&tree.id, "uncommitted");
    assert_eq!(answer["error"]["code"], "checkout_filter_failed");
}

/// Git can fail for many reasons. Only one of them is a filter.
#[test]
fn another_failure_is_not_told_as_a_filter() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    // A name that the drive takes for `.git`. Git refuses to write it.
    let blob = git(&main, &["hash-object", "-w", "src/main.txt"]);
    let entry = format!("100644,{blob},.g\u{200c}it/file");
    git(&main, &["config", "core.protectHFS", "false"]);
    git(&main, &["update-index", "--add", "--cacheinfo", &entry]);
    git(&main, &["commit", "-q", "-m", "odd"]);
    git(&main, &["reset", "-q", "--hard", "HEAD~1"]);
    let odd = git(&main, &["rev-parse", "ORIG_HEAD"]);
    let code = scene.refused(&repository, "one", json!({"base_ref": odd}));
    assert_eq!(code, "worktree_not_made");
}
