//! A build works in the project's own folder, and starting it does nothing to that
//! folder or to the repository, whatever they say that git should do.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod workspace;

use std::fs;
use std::path::{Path, PathBuf};

use handoff::{Desk, TOOLS, text, with};
use projws::changes::script;
use projws::{commit, differences, git, snapshot, try_git, write};
use serde_json::{Value, json};

/// Everything that a repository can have git run, each leaving a file here.
fn traps(at: &Path, repository: &Path) {
    let mark = |name: &str| format!("touch '{}'; cat", at.join(name).display());
    let hooks = repository.join(".git/hooks");
    for hook in [
        "post-checkout",
        "post-index-change",
        "reference-transaction",
        "pre-commit",
    ] {
        script(&hooks.join(hook), &mark(hook));
    }
    let monitor = at.with_extension("monitor");
    script(&monitor, &mark("fsmonitor"));
    let config = repository.join(".git/config");
    let before = fs::read_to_string(&config).expect("reads");
    let hostile = format!(
        "{before}[core]\n\tfsmonitor = {}\n\thooksPath = {}\n[filter \"x\"]\n\tclean = \"{}\"\n\
         \tsmudge = \"{}\"\n[alias]\n\tstatus = \"!{}\"\n",
        monitor.display(),
        hooks.display(),
        mark("clean").replace('"', "\\\""),
        mark("smudge").replace('"', "\\\""),
        mark("alias").replace('"', "\\\""),
    );
    write(&config, &hostile);
    write(&repository.join(".git/info/attributes"), "* filter=x\n");
}

fn sprung(at: &Path) -> Vec<String> {
    let names = fs::read_dir(at).expect("lists");
    let names = names.map(|it| it.expect("an entry").file_name());
    let mut names: Vec<_> = names.filter_map(|it| it.into_string().ok()).collect();
    names.sort();
    names
}

/// `handoff_main_tree_untouched` and `handoff_no_repo_hooks`: in a worktree that
/// Goober has made, with work in it that nobody has committed.
#[test]
fn handoff_no_repo_hooks() {
    for tool in TOOLS {
        let (mut desk, main) = Desk::in_repository(tool);
        let folder = desk.folder.clone();
        // Uncommitted, staged and unknown to git.
        write(&folder.join("src/main.txt"), "changed\n");
        write(&folder.join("staged"), "one\n");
        git(&folder, &["add", "staged"]);
        write(&folder.join("new"), "two\n");
        write(&main.join("src/main.txt"), "the owner's\n");
        let marks = desk.yard.home().join("marks");
        fs::create_dir(&marks).expect("creates");
        traps(&marks, &main);
        let before = [snapshot(&main), snapshot(&folder)];

        let shown = desk.preview("Do it.");
        assert_eq!(shown["folder"]["path"], json!(folder));
        assert_ne!(shown["folder"]["branch"], Value::Null);
        let (begun, at_work) = desk.begin(&shown);
        assert_eq!(at_work.call["cwd"], json!(folder));
        assert_eq!(begun["run"]["folder"]["text"], json!(folder));
        assert_eq!(
            sprung(&marks),
            [""; 0],
            "nothing of the repository's was run"
        );
        assert_eq!(differences(&main, &before[0]), [""; 0]);
        assert_eq!(differences(&folder, &before[1]), [""; 0]);
        assert_eq!(desk.count("build_worktree"), 0);

        // The traps are good ones.
        let _ = try_git(&folder, &["commit", "-qam", "x"]);
        assert!(!sprung(&marks).is_empty());
    }
}

/// The same in a checkout of the owner's own, on whatever they have checked out.
#[test]
fn handoff_main_tree_untouched() {
    for tool in TOOLS {
        let mut desk = Desk::in_checkout(tool);
        let folder = desk.folder.clone();
        write(&folder.join("src/main.txt"), "changed\n");
        commit(&folder, "more");
        write(&folder.join("src/main.txt"), "not committed\n");
        let worktrees = git(&folder, &["worktree", "list", "--porcelain"]);
        let before = snapshot(&folder);
        let shown = desk.preview("Do it.");
        assert_eq!(shown["folder"]["branch"], "work");
        assert_eq!(shown["folder"]["repository_id"], Value::Null);
        desk.begin(&shown);
        assert_eq!(differences(&folder, &before), [""; 0]);
        let after = git(&folder, &["worktree", "list", "--porcelain"]);
        assert_eq!(after, worktrees);
        assert_eq!(git(&folder, &["branch", "--show-current"]).trim(), "work");
    }
}

/// A repository can be named, and does not have to be while there is one.
#[test]
fn a_repository_that_is_named() {
    for tool in TOOLS {
        let (mut desk, _main) = Desk::in_repository(tool);
        let shown = desk.preview("Do it.");
        let folder = shown["folder"].clone();
        let repository = text(&folder["repository_id"]);
        let named = with(
            desk.params("Do it."),
            json!({ "repository_id": repository }),
        );
        let named = desk.preview_with(named);
        assert_eq!(named["folder"], folder);
        assert_eq!(named["text"], shown["text"]);
        let other = with(
            desk.params("Do it."),
            json!({"repository_id": folder["id"]}),
        );
        assert_eq!(desk.preview_refused(other), "repository_not_in_project");
        // The folders of the project are what a screen lists.
        let folders = json!({"project_id": desk.project});
        let folders = desk.app().call("workspace.folders", folders);
        assert_eq!(folders[0]["id"], folder["id"]);
        let (begun, _at_work) = desk.begin(&named);
        assert_eq!(begun["run"]["folder"]["text"], json!(desk.folder));
    }
}

/// What git would show with another name is shown as what it is.
#[test]
fn a_branch_with_a_hidden_character() {
    let mut desk = Desk::in_checkout("claude");
    let folder: PathBuf = desk.folder.clone();
    git(&folder, &["switch", "-q", "-c", "a\u{202e}b"]);
    let shown = desk.preview("Do it.");
    assert_eq!(shown["folder"]["branch"], "a<U+202E>b");
    git(&folder, &["switch", "-q", "-c", "a<U+202E>b"]);
    desk.is_changed(&shown, "preview_stale", &["branch"]);
}
