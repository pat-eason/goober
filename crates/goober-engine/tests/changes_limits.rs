//! Nothing in a workspace makes the engine wait for ever, or read without an
//! end, and nobody else waits with whoever asked.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs::{self, File};
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use projws::changes::{file, kinds, lines, pipe};
use projws::files::Look;
use projws::{Scene, commit, git, state, write};
use serde_json::{Value, json};

/// The limits as they are for a user.
#[test]
fn the_limits() {
    let limits = goober_worktree::GitLimits::default();
    assert_eq!(limits.changes.as_secs(), 10);
    assert_eq!(limits.output, 8 * 1024 * 1024);
    use goober_worktree::{changes, diff};
    assert_eq!(changes::FILES, 5_000);
    assert_eq!((diff::LINES, diff::BYTES), (5_000, 200 * 1024));
    assert_eq!(diff::MOST_BYTES, 2 * 1024 * 1024);
}

/// Pipes in the places of files that git reads. Each question has an answer or
/// an error, and git is gone afterwards.
#[test]
fn git_bounded() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("same-size"), "one\n");
        write(&main.join("other"), "one\n");
        commit(main, "two");
    });
    write(&tree.path.join("same-size"), "two\n");
    write(&tree.path.join("new"), "new\n");
    let list = |scene: &mut Scene| scene.ask_changes(&tree.id, "uncommitted");
    let all = ["added new", "modified same-size"];
    assert_eq!(scene.changed(&tree.id), all);

    // What git does not know is unknown, and what it knows is there.
    let ignore = tree.path.join("deep/.gitignore");
    fs::create_dir(tree.path.join("deep")).expect("create");
    pipe(&ignore);
    let changes = scene.with_little_time(list)["result"].take();
    assert_eq!(kinds(&changes), ["modified same-size"]);
    assert_eq!(changes["untracked_unknown"], true);
    scene.wait_for_no_children();
    fs::remove_file(&ignore).expect("remove");

    // The same in a setting, of the repository and of the user.
    let excludes = scene.real.join("excludes");
    pipe(&excludes);
    let excludes = excludes.to_str().expect("text");
    git(&tree.path, &["config", "core.excludesFile", excludes]);
    let changes = scene.with_little_time(list)["result"].take();
    assert_eq!(kinds(&changes), ["modified same-size"]);
    assert_eq!(changes["complete"], false);
    git(&tree.path, &["config", "--unset", "core.excludesFile"]);
    assert_eq!(scene.changed(&tree.id), all);

    // Git reads this one before it looks at a file, so it can say nothing.
    let attributes = tree.path.join(".gitattributes");
    pipe(&attributes);
    let short = json!({"changes_ms": 2_000, "marks_ms": 2_000});
    scene.app.call("test.limits", short.clone());
    let answer = list(&mut scene);
    assert_eq!(answer["error"]["code"], "diff_timeout", "{answer}");
    let answer = scene.ask_diff(&tree.id, "same-size", json!({}));
    assert_eq!(answer["error"]["code"], "diff_timeout", "{answer}");
    scene.wait_for_no_children();
    // The files are there, and only their marks are missing.
    let list_of = scene.app.list(&tree.id, "")["result"].take();
    assert_eq!(list_of["marks"], "unknown");
    let names = list_of["entries"].as_array().expect("entries");
    assert!(names.iter().any(|it| it["name"] == "same-size"));
    scene.wait_for_no_children();
    fs::remove_file(&attributes).expect("remove");

    // Settings that never end, in the repository.
    let config = tree.main.join(".git/config");
    let plain = fs::read_to_string(&config).expect("reads");
    let include = format!("{plain}[include]\n\tpath = {excludes}\n");
    write(&config, &include);
    let answer = list(&mut scene);
    assert_eq!(answer["error"]["code"], "diff_timeout", "{answer}");
    scene.wait_for_no_children();
    write(&config, &plain);
    scene.app.call("test.limits", json!({}));
    assert_eq!(scene.changed(&tree.id), all);

    // A file that git knows has become a pipe. The others go on.
    pipe(&tree.path.join("other"));
    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(
        kinds(&changes),
        ["added new", "modified other", "modified same-size"]
    );
    let counted = json!({"added": 1, "removed": 1});
    assert_eq!(file(&changes, "same-size")["lines"], counted);
    let answer = scene.ask_diff(&tree.id, "other", json!({}));
    assert_eq!(answer["error"]["code"], "file_not_regular", "{answer}");
    pipe(&tree.path.join("new"));
    let answer = scene.ask_diff(&tree.id, "new", json!({}));
    assert_eq!(answer["error"]["code"], "file_not_regular", "{answer}");
}

/// While git waits for one workspace, a new one is made from the same
/// repository, and others are looked at.
#[test]
fn a_look_that_waits_is_alone_with_it() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let other = scene.tree("other", |_| {});
    write(&tree.path.join("src/main.txt"), "HELLO\n");
    write(&other.path.join("src/main.txt"), "HELLO\n");
    pipe(&tree.path.join(".gitattributes"));
    let ask = json!({"workspace_id": tree.id, "compare": "uncommitted"});
    let waiting = scene.app.send("workspace.changes", ask.clone());
    let started = "git to start";
    common::wait_for(started, || (!scene.children().is_empty()).then_some(()));

    let made = scene.project(&tree.repository, "two", json!({}));
    assert_eq!(state(&made), "ready");
    assert_eq!(scene.changed(&other.id), ["modified src/main.txt"]);
    let text = scene.app.text(&tree.id, "src/main.txt");
    assert_eq!(text, Ok("HELLO\n".to_owned()));

    // This look knows already which commit it compares with. So whoever asks after
    // the next commit does not get its answer.
    let commit = ["commit-tree", "-m", "next", "-p", "HEAD", "HEAD^{tree}"];
    let commit = git(&tree.path, &commit);
    git(&tree.path, &["update-ref", "HEAD", &commit]);
    let next = scene.app.send("workspace.changes", ask);

    // It was waiting all the time, and goes on once there is something to read.
    // Whoever looks for the file after that finds none.
    let away = scene.real.join("pipe");
    fs::rename(tree.path.join(".gitattributes"), &away).expect("rename");
    drop(File::options().write(true).open(&away).expect("opens"));
    let answer = scene.app.answer(waiting);
    assert_eq!(kinds(&answer["result"]), ["modified src/main.txt"]);
    let answer = scene.app.answer(next);
    assert_eq!(kinds(&answer["result"]), ["modified src/main.txt"]);
    assert_eq!(answer["result"]["compared_with"], commit);
}

/// Files that are larger than anybody reads, and one that grows all the time.
#[test]
fn a_file_without_an_end() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("large"), "one\n");
        write(&main.join("log"), "one\n");
        commit(main, "two");
    });
    // A text of one gigabyte. It takes no room on the drive, but for its start.
    for name in ["large", "large-new"] {
        let mut large = File::create(tree.path.join(name)).expect("create");
        large.write_all(b"text\n").expect("write");
        large.set_len(1024 * 1024 * 1024).expect("sets");
    }
    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(kinds(&changes), ["modified large", "added large-new"]);
    assert_eq!(file(&changes, "large-new")["lines"], Value::Null);
    for name in ["large", "large-new"] {
        for more in [json!({}), json!({"show_anyway": true, "as_text": true})] {
            let diff = scene.diff(&tree.id, name, more);
            assert_eq!(diff["state"], "too_large", "{name}");
            assert_eq!((&diff["hunks"], &diff["lines"]), (&json!([]), &Value::Null));
        }
        fs::remove_file(tree.path.join(name)).expect("remove");
    }
    git(&tree.path, &["checkout", "-q", "."]);

    let log = tree.path.join("log");
    let ended = Arc::new(AtomicBool::new(false));
    let writer = thread::spawn({
        let ended = Arc::clone(&ended);
        move || {
            let mut log = File::options().append(true).open(log).expect("opens");
            while !ended.load(Ordering::Relaxed) {
                log.write_all(b"one more line\n").expect("write");
                thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    });
    for _ in 0..5 {
        assert_eq!(scene.changed(&tree.id), ["modified log"]);
        let diff = scene.diff(&tree.id, "log", json!({}));
        // It was read while it had this many lines, and they are all there.
        let lines = lines(&diff);
        assert!(lines[0] == " one\n" && lines.len() > 1, "{diff}");
    }
    ended.store(true, Ordering::Relaxed);
    writer.join().expect("ends");
}

#[test]
fn diff_limits() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let numbered = |lines: usize| -> String { (0..lines).map(|it| format!("{it}\n")).collect() };
    let put = |name: &str, text: &str| write(&tree.path.join(name), text);
    // As many lines as are shown, and one more.
    put("a", &numbered(5_000));
    put("b", &numbered(5_001));
    put("c", &numbered(6_000));
    // As many bytes, and more.
    put("d", &"x".repeat(200 * 1024));
    put("e", &"x".repeat(200 * 1024 + 1));
    let mut ask = |name: &str, more: Value| scene.diff(&tree.id, name, more);
    let anyway = || json!({"show_anyway": true});
    for (name, state) in [
        ("a", "ok"),
        ("b", "large"),
        ("c", "large"),
        ("d", "ok"),
        ("e", "large"),
    ] {
        let diff = ask(name, json!({}));
        assert_eq!(diff["state"], state, "{name}");
        if state == "large" {
            assert_eq!(diff["hunks"], json!([]), "{name}");
            let diff = ask(name, anyway());
            assert_eq!(diff["state"], "ok", "{name}");
        }
    }
    assert_eq!(
        ask("c", json!({}))["lines"],
        json!({"added": 6_000, "removed": 0})
    );
    assert_eq!(lines(&ask("c", anyway())).len(), 6_000);

    // A little under two megabytes, and a little over it.
    let megabytes = 2 * 1024 * 1024;
    put("f", &"0123456789abcde\n".repeat(megabytes / 16 - 1));
    put("g", &"0123456789abcde\n".repeat(megabytes / 16 + 1));
    assert_eq!(lines(&ask("f", anyway())).len(), megabytes / 16 - 1);
    let diff = ask("g", anyway());
    assert_eq!(
        (&diff["state"], &diff["hunks"]),
        (&json!("too_large"), &json!([]))
    );

    // What a frame has no room for: each of these takes six bytes there.
    put(
        "h",
        &"\u{1}\u{1}\u{1}\u{1}\u{1}\u{1}\u{1}\n".repeat(megabytes / 8 - 1),
    );
    let diff = ask("h", anyway());
    assert_eq!(
        (&diff["state"], &diff["hunks"]),
        (&json!("too_large"), &json!([]))
    );

    // Pictures and the like.
    fs::write(tree.path.join("i"), b"\x89PNG\r\n\x1a\n\0\0\0").expect("write");
    let diff = ask("i", anyway());
    assert_eq!(
        (&diff["state"], &diff["hunks"]),
        (&json!("binary"), &json!([]))
    );
    fs::write(tree.path.join("j"), b"caf\xe9\n").expect("write");
    assert_eq!(ask("j", anyway())["state"], "not_utf8");
}

/// More files than are listed.
#[test]
fn a_list_that_is_too_long() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let folder = tree.path.join("many");
    fs::create_dir(&folder).expect("create");
    for number in 0..6_000 {
        fs::write(folder.join(format!("{number:04}")), "x").expect("write");
    }
    write(&tree.path.join("src/main.txt"), "other\n");
    let changes = scene.changes(&tree.id, "uncommitted");
    assert_eq!(kinds(&changes).len(), 5_000);
    assert_eq!(changes["count"], 6_001);
    assert_eq!(changes["complete"], false);
    // What git knows is there, whatever is new.
    file(&changes, "src/main.txt");
}
