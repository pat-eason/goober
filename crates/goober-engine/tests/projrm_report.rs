//! What the user is told before a workspace goes.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use projws::removal::{group, kinds};
use projws::{Scene, commit, git, path, snapshot, state, write};
use serde_json::{Value, json};
use workspace::App;

fn one_of<'a>(report: &'a Value, kind: &str) -> &'a Value {
    let groups = report["groups"].as_array().expect("groups");
    let found = groups.iter().find(|it| it["kind"] == kind);
    found.unwrap_or_else(|| panic!("no {kind} in {report}"))
}

#[test]
fn projrm_reports_all_loss() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    write(&main.join("kept.txt"), "one\n");
    write(&main.join("hidden.txt"), "one\n");
    write(&main.join("other.txt"), "one\n");
    commit(&main, "more files");
    write(&main.join(".env"), "SHARED=1\n");
    write(&main.join("a.secret"), "one\n");
    scene.set_setup(&repository, None, &[".env", "a.secret"]);
    // Settings of the repository that would make git say less.
    for (name, value) in [
        ("status.showUntrackedFiles", "no"),
        ("status.short", "true"),
        ("status.branch", "true"),
        ("status.showStash", "true"),
        ("status.relativePaths", "true"),
        ("status.renames", "copies"),
        ("diff.ignoreSubmodules", "all"),
        ("core.quotePath", "true"),
    ] {
        git(&main, &["config", name, value]);
    }

    /// A name, what is done to the workspace, and what is then in the report.
    type Case<'a> = (&'a str, &'a dyn Fn(&Path), &'a [(&'a str, &'a [&'a str])]);
    let copied: (&str, &[&str]) = ("ignored", &[".env", "a.secret"]);
    let cases: &[Case<'_>] = &[
        ("nothing", &|_| {}, &[copied]),
        (
            "changed",
            &|tree| {
                write(&tree.join("src/main.txt"), "changed\n");
                write(&tree.join("kept.txt"), "staged\n");
                git(tree, &["add", "kept.txt"]);
                fs::remove_file(tree.join("other.txt")).expect("remove");
            },
            &[
                ("changed", &["kept.txt", "other.txt", "src/main.txt"]),
                copied,
            ],
        ),
        (
            "untracked",
            &|tree| {
                write(&tree.join("new/deep/file \u{e9} \"x\".txt"), "x");
                write(&tree.join("new/second"), "x");
            },
            &[
                (
                    "untracked",
                    &["new/deep/file \u{e9} \"x\".txt", "new/second"],
                ),
                copied,
            ],
        ),
        (
            "ignored",
            &|tree| {
                write(&tree.join("node_modules/a/index.js"), "x");
                write(&tree.join("src/.env"), "MINE=1\n");
            },
            &[(
                "ignored",
                &[".env", "a.secret", "node_modules/", "src/.env"],
            )],
        ),
        (
            "nested",
            &|tree| {
                projws::repository(&tree.join("vendor/lib"));
                projws::repository(&tree.join("node_modules/lib"));
                let bare = tree.join("store.git");
                let bare = bare.to_str().expect("text").to_owned();
                git(tree, &["init", "-q", "--bare", &bare]);
            },
            &[
                ("untracked", &["store.git/HEAD", "store.git/config"]),
                ("ignored", &[".env", "a.secret", "node_modules/"]),
                (
                    "nested_repository",
                    &["node_modules/lib", "store.git", "vendor/lib"],
                ),
            ],
        ),
        (
            "hidden",
            &|tree| {
                git(tree, &["update-index", "--skip-worktree", "hidden.txt"]);
                git(tree, &["update-index", "--assume-unchanged", "kept.txt"]);
                git(tree, &["update-index", "--skip-worktree", "other.txt"]);
                write(&tree.join("hidden.txt"), "changed and nobody sees it\n");
                // Not there, so it cannot be lost.
                fs::remove_file(tree.join("other.txt")).expect("remove");
            },
            &[copied, ("hidden", &["hidden.txt", "kept.txt"])],
        ),
        (
            "operation",
            &|tree| {
                git(tree, &["bisect", "start"]);
            },
            &[copied, ("operation", &["a bisect"])],
        ),
    ];
    for (name, change, expected) in cases {
        let project = scene.project(&repository, name, json!({}));
        let tree = path(&project);
        change(&tree);
        let before = snapshot(&tree);
        let report = scene.report(&project);
        let wanted: Vec<_> = expected.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds(&report), wanted, "{name}: {report}");
        for (kind, names) in *expected {
            let mut found = group(&report, kind).expect("a group");
            found.sort();
            // Git puts some files of its own into a repository without a
            // checkout.
            found.retain(|it| {
                let own = ["store.git/description", "store.git/info", "store.git/hooks"];
                !own.iter().any(|own| it.starts_with(own))
            });
            assert_eq!(found, *names, "{name}: {kind}");
            assert_eq!(one_of(&report, kind)["checked"], true);
        }
        let marks = one_of(&report, "ignored")["items"]
            .as_array()
            .expect("items");
        for item in marks {
            let is_copied = item["text"] == ".env" || item["text"] == "a.secret";
            assert_eq!(item["copied"], is_copied, "{name}: {item}");
        }

        let params = json!({"id": project["workspace"]["id"]});
        let asked = scene.app.call("workspace.remove", params);
        assert_eq!(asked["outcome"], "workspace_has_work", "{name}");
        assert_eq!(asked["report"], report, "{name}");
        assert_eq!(snapshot(&tree), before, "{name}: looking changes nothing");
        assert_eq!(state(&scene.now(&project)), "ready");
    }
    assert!(scene.trashed().is_empty());

    // A copy that is not the same any more is the user's own.
    let project = scene.project(&repository, "mine", json!({}));
    write(&path(&project).join(".env"), "MINE=1\n");
    let report = scene.report(&project);
    let marks: Vec<_> = one_of(&report, "ignored")["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|it| it["copied"] == true)
        .collect();
    assert_eq!(marks, [false, true]);
}

/// Commits, from where they are on no branch to where they are on many.
#[test]
fn commits_that_are_only_here() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    assert_eq!(kinds(&scene.report(&one)), [""; 0]);
    write(&tree.join("a"), "a");
    let commit_a = commit(&tree, "only here");
    let report = scene.report(&one);
    assert_eq!(
        group(&report, "branch_commit"),
        Some(vec![format!("{commit_a} only here")])
    );
    // Any of these is enough for it to be somewhere else.
    for (make, take) in [
        (["branch", "other", "goober/one"], ["branch", "-D", "other"]),
        (["tag", "v1", "goober/one"], ["tag", "-d", "v1"]),
        (
            ["update-ref", "refs/remotes/origin/x", "goober/one"],
            ["update-ref", "-d", "refs/remotes/origin/x"],
        ),
    ] {
        git(&main, &make);
        assert_eq!(kinds(&scene.report(&one)), [""; 0], "{make:?}");
        git(&main, &take);
    }
    // More than are named are counted. A name can be very long.
    let long = "long ".repeat(200);
    for number in 0..210 {
        let message = format!("{number} {long}");
        git(&tree, &["commit", "-q", "--allow-empty", "-m", &message]);
    }
    let report = scene.report(&one);
    let commits = one_of(&report, "branch_commit");
    assert_eq!(commits["count"], 211);
    let items = commits["items"].as_array().expect("items");
    assert_eq!(items.len(), 200);
    assert!(items[0]["text"].as_str().expect("text").len() <= 200);
    git(&tree, &["checkout", "-q", "--detach"]);
    assert_eq!(kinds(&scene.report(&one)), [""; 0], "the branch has them");
    git(&tree, &["commit", "-q", "--allow-empty", "-m", "detached"]);
    assert_eq!(kinds(&scene.report(&one)), ["detached_commit"]);
}

/// A repository inside of which another commit is checked out.
#[test]
fn submodules_are_listed_and_kept() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let library = projws::repository(&scene.real.join("library"));
    let one = scene.project(&repository, "one", json!({}));
    let tree = path(&one);
    let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
    let from = library.to_str().expect("text");
    git(&tree, &[&add[..], &[from, "sub dir/lib"]].concat());
    let sub = tree.join("sub dir/lib");
    write(&sub.join("work"), "x");
    let only = commit(&sub, "only in the submodule");
    let report = scene.report(&one);
    assert_eq!(
        group(&report, "submodule"),
        Some(vec!["sub dir/lib".to_owned()]),
        "{report}"
    );
    assert_eq!(group(&report, "nested_repository"), None);

    // Its repository is in git's record of the worktree, so that has to stay.
    assert_eq!(scene.remove(&one)["outcome"], "trashed");
    assert!(projws::removal::records(&main).contains(&"one".to_owned()));
    let params = json!({"id": one["workspace"]["id"]});
    assert_eq!(
        scene.app.code("workspace.recover", params.clone()),
        "workspace_unfinished_work"
    );
    scene.app.call("workspace.restore_from_trash", params);
    assert_eq!(git(&sub, &["rev-parse", "HEAD"]), only);
}

/// What cannot be looked at is said to be that.
#[test]
fn what_could_not_be_checked() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let unchecked = |report: &Value| {
        let groups = report["groups"].as_array().expect("groups");
        let groups = groups.iter().filter(|it| it["checked"] == false);
        let kinds = groups.map(|it| it["kind"].as_str().expect("a kind").to_owned());
        kinds.collect::<Vec<_>>()
    };
    let agreed = |scene: &mut Scene, project: &Value| {
        let params = json!({"id": project["workspace"]["id"]});
        let asked = scene.app.call("workspace.remove", params);
        assert_eq!(asked["outcome"], "workspace_has_work", "{asked}");
    };

    // A folder that nobody may read.
    let one = scene.project(&repository, "one", json!({}));
    let shut = path(&one).join("node_modules/shut");
    fs::create_dir_all(&shut).expect("create");
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).expect("mode");
    let report = scene.report(&one);
    assert_eq!(unchecked(&report), ["nested_repository"], "{report}");
    agreed(&mut scene, &one);
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o700)).expect("mode");

    // An index that git cannot read.
    let two = scene.project(&repository, "two", json!({}));
    let record = main.join(".git/worktrees/two");
    let index = fs::read(record.join("index")).expect("reads");
    fs::write(record.join("index"), "nonsense").expect("write");
    let report = scene.report(&two);
    assert_eq!(
        unchecked(&report),
        ["changed", "untracked", "ignored", "hidden", "submodule"],
        "{report}"
    );
    agreed(&mut scene, &two);
    fs::write(record.join("index"), index).expect("write");
    assert_eq!(kinds(&scene.report(&two)), [""; 0]);

    // A HEAD that leads nowhere.
    let head = fs::read(record.join("HEAD")).expect("reads");
    fs::write(record.join("HEAD"), "0123456789".repeat(4)).expect("write");
    let report = scene.report(&two);
    assert!(
        unchecked(&report).contains(&"detached_commit".to_owned()),
        "{report}"
    );
    let seen = report["seen"].clone();
    // Nobody can say which commits would be lost, so nothing goes.
    assert_eq!(scene.remove_refused(&two, &seen), "commits_not_kept");
    assert!(path(&two).exists() && scene.trashed().is_empty());
    assert_eq!(state(&scene.now(&two)), "ready");
    fs::write(record.join("HEAD"), head).expect("write");

    // More than is read.
    for number in 0..200 {
        let name = format!("{number}-{}", "x".repeat(100));
        write(&path(&two).join(name), "");
    }
    scene.app.call("test.limits", json!({"output": 2000}));
    let report = scene.report(&two);
    let expected = ["changed", "untracked", "ignored"];
    assert_eq!(unchecked(&report), expected, "{report}");
    scene.app.call("test.limits", json!({}));
    let report = scene.report(&two);
    assert_eq!(one_of(&report, "untracked")["count"], 200);
}

/// A report starts nothing that the repository names.
#[test]
fn a_report_runs_nothing() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let ran = scene.real.join("ran");
    write(
        &main.join(".gitattributes"),
        "*.txt filter=odd\n*.bin filter=process diff=odd\n",
    );
    write(&main.join("a.bin"), "one\n");
    commit(&main, "with filters");
    let one = scene.project(&repository, "one", json!({}));
    let two = scene.project(&repository, "two", json!({}));
    let tree = path(&one);
    // Of the same length, or git need not read them to know.
    write(&tree.join("src/main.txt"), "HELLO\n");
    write(&tree.join("a.bin"), "ONE\n");
    // Set by a program that ran in the workspace.
    let run = format!("echo $0 >>{}; cat", ran.display());
    let hook = main.join(".git/hooks/post-index-change");
    write(&hook, &format!("#!/bin/sh\n{run}\n"));
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("mode");
    for name in [
        "filter.odd.clean",
        "filter.odd.smudge",
        "filter.process.process",
        "core.fsmonitor",
        "diff.odd.command",
        "diff.odd.textconv",
        "core.sshCommand",
        "core.pager",
        "core.editor",
        "gpg.program",
    ] {
        git(&main, &["config", name, &run]);
    }
    git(&main, &["config", "filter.odd.required", "true"]);
    git(&main, &["config", "filter.process.required", "true"]);
    let report = scene.report(&one);
    let changed = group(&report, "changed").expect("a group");
    assert_eq!(changed, ["a.bin", "src/main.txt"]);
    assert_eq!(scene.agree(&one, &report["seen"])["outcome"], "trashed");
    assert!(!ran.exists(), "{:?}", fs::read_to_string(&ran));

    // One whose name git would take for something else. Then nobody looks.
    let name = format!("[filter \"a=b\"]\n\tclean = {run}\n");
    let config = main.join(".git/config");
    let text = fs::read_to_string(&config).expect("reads");
    fs::write(&config, text + &name).expect("write");
    let _ = fs::remove_file(&ran);
    let report = scene.report(&two);
    assert_eq!(one_of(&report, "changed")["checked"], false);
    assert!(!ran.exists());
}
