//! Which files are said to have changed. Nothing is hidden, and what nobody
//! knows is not called unchanged.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;

use projws::changes::{file, kinds, lines, pipe};
use projws::{Scene, commit, differences, git, snapshot, write};
use serde_json::{Value, json};

/// The base has two commits that the workspace lacks. In the workspace there is
/// one commit, one change that is not committed, and one new file.
#[test]
fn changes_compare() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("server/.env.sample"), &"KEY=\n".repeat(20));
        write(&main.join("a"), "a\n");
        commit(main, "two");
    });
    let base = git(&tree.main, &["rev-parse", "HEAD"]);
    for number in 0..2 {
        write(&tree.main.join("theirs"), &format!("{number}\n"));
        commit(&tree.main, "theirs");
    }
    write(&tree.path.join("committed"), "1\n2\n");
    let own = commit(&tree.path, "own");
    write(&tree.path.join("a"), "b\n");
    write(&tree.path.join("new/file"), "1\n2\n3");

    let since = scene.changes(&tree.id, "since_base");
    assert_eq!(
        kinds(&since),
        ["modified a", "added committed", "added new/file"]
    );
    assert_eq!(since["compared_with"], base);
    assert_eq!(
        (&since["complete"], &since["count"]),
        (&json!(true), &json!(3))
    );
    assert_eq!(since["has_base"], true);
    let counted = |changes: &Value, path| file(changes, path)["lines"].clone();
    assert_eq!(counted(&since, "a"), json!({"added": 1, "removed": 1}));
    assert_eq!(
        counted(&since, "committed"),
        json!({"added": 2, "removed": 0})
    );
    assert_eq!(
        counted(&since, "new/file"),
        json!({"added": 3, "removed": 0})
    );
    let untracked = |changes: &Value, path| file(changes, path)["untracked"].clone();
    assert_eq!(untracked(&since, "committed"), false);
    assert_eq!(untracked(&since, "new/file"), true);
    let last = scene.changes(&tree.id, "uncommitted");
    assert_eq!(kinds(&last), ["modified a", "added new/file"]);
    assert_eq!(last["compared_with"], own);

    // What the others did comes in with a merge. It is not a change of this
    // workspace.
    git(&tree.path, &["merge", "-q", "-m", "theirs", "main"]);
    let moved = git(&tree.main, &["rev-parse", "HEAD"]);
    let since = scene.changes(&tree.id, "since_base");
    assert_eq!(since["compared_with"], moved);
    assert_eq!(
        kinds(&since),
        ["modified a", "added committed", "added new/file"]
    );

    // The branch it was made from is gone. The commit is still known.
    git(&tree.main, &["checkout", "-q", "--detach"]);
    git(&tree.main, &["branch", "-q", "-D", "main"]);
    let since = scene.changes(&tree.id, "since_base");
    assert_eq!(since["compared_with"], base);
    assert_eq!(
        kinds(&since),
        [
            "modified a",
            "added committed",
            "added new/file",
            "added theirs"
        ]
    );

    // A new name, and what the old one says about it.
    git(&tree.path, &["mv", "server/.env.sample", "server/sample"]);
    let last = scene.changes(&tree.id, "uncommitted");
    let renamed = file(&last, "server/sample");
    assert_eq!(renamed["kind"], "renamed");
    assert_eq!(renamed["old_path"], "server/.env.sample");
    assert_eq!(renamed["secrets_hint"], true);
    assert_eq!(renamed["lines"], json!({"added": 0, "removed": 0}));
    assert_eq!(file(&last, "a")["secrets_hint"], false);
    let old = json!({"old_path": "server/.env.sample"});
    let diff = scene.diff(&tree.id, "server/sample", old);
    assert_eq!(
        (&diff["state"], &diff["secrets_hint"]),
        (&json!("same"), &json!(true))
    );
}

/// Settings that make `git status` say less, one at a time.
#[test]
fn changes_hide_nothing() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        for name in ["skipped", "assumed", "marked", "mode", "plain"] {
            write(&main.join(name), &format!("{name}\n"));
        }
        write(&main.join(".gitattributes"), "marked -diff\n");
        commit(main, "two");
    });
    let set = |name: &str, value: &str| git(&tree.path, &["config", name, value]);
    assert_eq!(scene.changed(&tree.id), [""; 0]);

    write(&tree.path.join("deep/new"), "new\n");
    set("status.showUntrackedFiles", "no");
    assert_eq!(scene.changed(&tree.id), ["added deep/new"]);
    fs::remove_dir_all(tree.path.join("deep")).expect("remove");

    // Git was told not to look at these. Whether they have changed it cannot
    // say, and `files.diff` can.
    git(&tree.path, &["update-index", "--skip-worktree", "skipped"]);
    git(
        &tree.path,
        &["update-index", "--assume-unchanged", "assumed"],
    );
    write(&tree.path.join("skipped"), "other\n");
    write(&tree.path.join("assumed"), "other\n");
    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(kinds(&changes), ["hidden assumed", "hidden skipped"]);
    assert_eq!(file(&changes, "assumed")["hidden"], "assume_unchanged");
    assert_eq!(file(&changes, "skipped")["hidden"], "skip_worktree");
    assert_eq!(file(&changes, "skipped")["lines"], Value::Null);
    assert_eq!(scene.lines(&tree.id, "assumed"), ["-assumed\n", "+other\n"]);
    assert_eq!(scene.lines(&tree.id, "skipped"), ["-skipped\n", "+other\n"]);
    // One that was deleted shows too, and those that a sparse checkout leaves
    // out are counted.
    fs::remove_file(tree.path.join("assumed")).expect("remove");
    fs::remove_file(tree.path.join("skipped")).expect("remove");
    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(kinds(&changes), ["hidden assumed"]);
    assert_eq!(
        (&changes["absent"], &changes["complete"]),
        (&json!(1), &json!(true))
    );
    assert_eq!(scene.lines(&tree.id, "assumed"), ["-assumed\n"]);
    for flag in ["--no-skip-worktree", "--no-assume-unchanged"] {
        git(&tree.path, &["update-index", flag, "assumed", "skipped"]);
    }
    git(&tree.path, &["checkout", "-q", "."]);

    // The repository says that this text is none.
    write(&tree.path.join("marked"), "other\n");
    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(kinds(&changes), ["modified marked"]);
    assert_eq!(file(&changes, "marked")["binary"], true);
    let diff = scene.diff(&tree.id, "marked", json!({}));
    assert_eq!(lines(&diff), ["marked_binary"]);
    let diff = scene.diff(&tree.id, "marked", json!({"as_text": true}));
    assert_eq!(lines(&diff), ["-marked\n", "+other\n"]);
    git(&tree.path, &["checkout", "-q", "."]);

    // Whether a file can be run.
    set("core.fileMode", "false");
    projws::changes::script(&tree.path.join("mode"), "x");
    write(&tree.path.join("mode"), "mode\n");
    assert_eq!(scene.changed(&tree.id), ["modified mode"]);
    let diff = scene.diff(&tree.id, "mode", json!({}));
    assert_eq!(diff["state"], "same");
    assert_eq!(
        (&diff["old"]["kind"], &diff["new"]["kind"]),
        (&json!("file"), &json!("executable"))
    );
    git(&tree.path, &["config", "core.fileMode", "true"]);
    git(&tree.path, &["checkout", "-q", "."]);

    // The same size and the same time as before, which git can be told to trust.
    set("core.checkStat", "minimal");
    set("core.trustctime", "false");
    let plain = tree.path.join("plain");
    let time = fs::metadata(&plain)
        .expect("there")
        .modified()
        .expect("a time");
    let same_size = fs::File::options().write(true).open(&plain).expect("opens");
    std::io::Write::write_all(&mut &same_size, b"PLAIN\n").expect("write");
    same_size.set_modified(time).expect("sets");
    drop(same_size);
    assert_eq!(scene.changed(&tree.id), ["modified plain"]);
}

/// Git can keep the names of new files in the index, where anybody who works in
/// the repository can change them.
#[test]
fn new_files_do_not_come_from_the_index() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    write(&tree.path.join("new-one"), "new\n");
    git(&tree.path, &["config", "core.untrackedCache", "true"]);
    git(&tree.path, &["config", "status.showUntrackedFiles", "all"]);
    let index = tree.main.join(".git/worktrees/one/index");
    // The tests tell git not to write the index when it only looks.
    let look = "alias.look=!GIT_OPTIONAL_LOCKS=1 git status";
    git(&tree.path, &["-c", look, "look"]);
    let mut bytes = fs::read(&index).expect("reads");
    let at = bytes.windows(7).position(|it| it == b"new-one");
    let at = at.expect("git keeps the name");
    bytes[at..at + 7].copy_from_slice(b"new-two");
    fs::write(&index, &bytes).expect("write");
    // Git looks again at a folder that is as new as the index.
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let file = fs::File::options().write(true).open(&index).expect("opens");
    file.set_modified(later).expect("sets");

    let status = git(&tree.path, &["status", "--porcelain"]);
    assert_eq!(status, "?? new-two");
    assert_eq!(scene.changed(&tree.id), ["added new-one"]);
}

/// What git cannot say in time is an error, or is said to be missing.
#[test]
fn changes_hide_nothing_after_a_timeout() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("same-size"), "one\n");
        commit(main, "two");
    });
    write(&tree.path.join("src/main.txt"), "a longer text\n");
    write(&tree.path.join("new"), "new\n");
    pipe(&tree.path.join("src/.gitignore"));
    let ask = |scene: &mut Scene| scene.ask_changes(&tree.id, "uncommitted");
    let changes = scene.with_little_time(ask)["result"].take();
    assert_eq!(kinds(&changes), ["modified src/main.txt"]);
    assert_eq!(changes["complete"], false);
    assert_eq!(changes["untracked_unknown"], true);

    // Now git waits for that too, because it has to look at a file.
    pipe(&tree.path.join(".gitattributes"));
    write(&tree.path.join("same-size"), "two\n");
    scene.app.call("test.limits", json!({"changes_ms": 2_000}));
    let answer = scene.ask_changes(&tree.id, "uncommitted");
    assert_eq!(answer["error"]["code"], "diff_timeout", "{answer}");
}

#[test]
fn what_can_become_of_a_file() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        for name in ["gone", "link", "staged", "both", "kept", "back"] {
            write(&main.join(name), &format!("{name}\n").repeat(9));
        }
        commit(main, "two");
    });
    let at = |name: &str| tree.path.join(name);
    let add = |name: &str| git(&tree.path, &["add", name]);
    fs::remove_file(at("gone")).expect("remove");
    fs::remove_file(at("link")).expect("remove");
    symlink("/etc/passwd", at("link")).expect("link");
    write(&at("staged"), "1\n");
    add("staged");
    write(&at("both"), "1\n");
    add("both");
    write(&at("both"), "2\n");
    // Changed, staged and changed back.
    write(&at("back"), "1\n");
    add("back");
    write(&at("back"), &"back\n".repeat(9));
    git(&tree.path, &["rm", "-q", "--cached", "kept"]);
    write(&at("no-more"), "1\n");
    add("no-more");
    fs::remove_file(at("no-more")).expect("remove");
    write(&at("picture"), "\0\0");
    write(&at("un der/[x]*"), "1\n");
    symlink("/etc", at("out")).expect("link");
    git(&scene.real, &["init", "-q", "own"]);
    fs::rename(scene.real.join("own"), at("own")).expect("rename");
    write(&at("own/file"), "x");

    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(
        kinds(&changes),
        [
            "modified back",
            "modified both",
            "deleted gone",
            "modified kept",
            "type_changed link",
            "staged_only no-more",
            "added out",
            "nested own",
            "added picture",
            "modified staged",
            "added un der/[x]*",
        ]
    );
    let differs = ["back", "both", "gone", "kept", "staged"];
    let differs = differs.map(|path| file(&changes, path)["staged_differs"] == true);
    assert_eq!(differs, [true, true, false, true, false]);
    for (path, lines) in [
        ("back", json!({"added": 0, "removed": 0})),
        ("gone", json!({"added": 0, "removed": 9})),
        ("kept", Value::Null),
        ("own", Value::Null),
        ("picture", Value::Null),
    ] {
        assert_eq!(file(&changes, path)["lines"], lines, "{path}");
    }
    assert_eq!(file(&changes, "picture")["binary"], true);
    // Each of them has a diff, or a reason why not.
    for (path, state) in [
        ("back", "same"),
        ("gone", "ok"),
        ("kept", "same"),
        ("link", "ok"),
        ("out", "ok"),
        ("own", "nested"),
        ("picture", "binary"),
        ("un der/[x]*", "ok"),
    ] {
        let diff = scene.diff(&tree.id, path, json!({}));
        assert_eq!(diff["state"], state, "{path}: {diff}");
    }
    // Where a link leads is its text, and nobody goes there.
    assert_eq!(scene.lines(&tree.id, "out"), ["+/etc"]);
    let link = scene.lines(&tree.id, "link");
    assert_eq!(link.last().map(String::as_str), Some("+/etc/passwd"));
    let answer = scene.ask_diff(&tree.id, "no-more", json!({}));
    assert_eq!(answer["error"]["code"], "file_not_found");
}

/// A merge that has stopped, and a repository without any commit.
#[test]
fn in_the_middle_and_at_the_start() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("a"), "a\n");
        commit(main, "two");
    });
    write(&tree.main.join("a"), "theirs\n");
    commit(&tree.main, "theirs");
    write(&tree.path.join("a"), "own\n");
    commit(&tree.path, "own");
    projws::try_git(&tree.path, &["merge", "-q", "main"]).expect_err("it stops");
    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(kinds(&changes), ["conflicted a"]);
    let diff = scene.lines(&tree.id, "a");
    assert!(diff.contains(&"+>>>>>>> main\n".to_owned()), "{diff:?}");

    let empty = scene.real.join("empty");
    fs::create_dir(&empty).expect("create");
    git(&empty, &["init", "-q"]);
    write(&empty.join("new"), "new\n");
    write(&empty.join("staged"), "staged\n");
    git(&empty, &["add", "staged"]);
    let id = scene.workspace_at(&empty);
    let changes = scene.changes(&id, "uncommitted");
    assert_eq!(kinds(&changes), ["added new", "added staged"]);
    assert_eq!(changes["compared_with"], Value::Null);
    assert_eq!(scene.lines(&id, "staged"), ["+staged\n"]);
}

#[test]
fn folder_no_diff() {
    let mut scene = Scene::new();
    let alone = scene.in_folder("alone");
    for answer in [
        scene.ask_changes(&alone, "uncommitted"),
        scene.ask_changes(&alone, "since_base"),
        scene.ask_diff(&alone, "a", json!({})),
    ] {
        assert_eq!(answer["error"]["code"], "diff_unavailable", "{answer}");
    }

    // A folder inside of a repository. What is beside it does not count.
    let (main, _) = scene.repository("shop");
    write(&main.join("apps/web/a"), "a\n");
    write(&main.join("apps/web-two/a"), "a\n");
    commit(&main, "two");
    for folder in ["apps/web", "apps/web-two", "apps", ""] {
        write(&main.join(folder).join("new"), "new\n");
    }
    write(&main.join("apps/web/a"), "b\n");
    git(&main, &["mv", "src/main.txt", "apps/web/moved"]);
    let web = scene.in_folder("shop/apps/web");
    let changes = scene.changes(&web, "uncommitted");
    assert_eq!(kinds(&changes), ["modified a", "added moved", "added new"]);
    assert_eq!(changes["has_base"], false);
    assert_eq!(scene.lines(&web, "a"), ["-a\n", "+b\n"]);
    let answer = scene.ask_changes(&web, "since_base");
    assert_eq!(answer["error"]["code"], "compare_unavailable");
    let answer = scene.ask_diff(&web, "../web-two/new", json!({}));
    assert_eq!(answer["error"]["code"], "file_path_invalid");
}

/// Looking changes nothing. Git itself writes the index when it finds out that a
/// file is the same after all.
#[test]
fn main_checkout_untouched_files() {
    let mut scene = Scene::new();
    let (main, _) = scene.repository("shop");
    write(&main.join("touched"), "same\n");
    commit(&main, "two");
    // Another time and the same contents.
    let touch = |path: &str| {
        let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let file = fs::File::options().write(true).open(main.join(path));
        file.expect("opens").set_modified(time).expect("sets");
    };
    touch("touched");
    write(&main.join("src/main.txt"), "other\n");
    let id = scene.workspace_at(&main);
    let git_dir = main.join(".git");
    let before = snapshot(&git_dir);
    for _ in 0..2 {
        assert_eq!(scene.changed(&id), ["modified src/main.txt"]);
        assert_eq!(scene.diff(&id, "touched", json!({}))["state"], "same");
        assert_eq!(scene.lines(&id, "src/main.txt"), ["-hello\n", "+other\n"]);
        let list = json!({"workspace_id": id, "folder": ""});
        assert_eq!(scene.app.call("files.list", list)["marks"], "known");
    }
    assert_eq!(differences(&git_dir, &before), [""; 0]);
    // The test can tell: this is what an ordinary look does.
    git(&main, &["diff"]);
    assert_eq!(differences(&git_dir, &before), ["index"]);
}
