//! What has changed in one file.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use projws::changes::{kinds, lines, pipe, script};
use projws::files::Look;
use projws::{Scene, commit, git, repository, write};
use serde_json::{Value, json};
use workspace::Canary;

/// Write a diff the way git does, without its first lines.
fn as_git_does(diff: &Value) -> String {
    let mut text = String::new();
    let range = |hunk: &Value, side: &str| {
        let start = &hunk[format!("{side}_start")];
        let lines = &hunk[format!("{side}_lines")];
        match lines == 1 {
            true => format!("{start}"),
            false => format!("{start},{lines}"),
        }
    };
    for hunk in diff["hunks"].as_array().expect("hunks") {
        let (old, new) = (range(hunk, "old"), range(hunk, "new"));
        let section = hunk["section"].as_str().expect("a text");
        let space = if section.is_empty() { "" } else { " " };
        writeln!(text, "@@ -{old} +{new} @@{space}{section}").expect("writes");
        let hunk = json!({"state": "ok", "hunks": [hunk]});
        for line in lines(&hunk) {
            text.push_str(&line);
            if !line.ends_with('\n') {
                text.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
    text
}

fn says_git(top: &Path, args: &[&str]) -> String {
    let mut all = vec!["-c", "diff.autoRefreshIndex=false", "diff"];
    all.extend(args);
    let said = git(top, &all);
    let from = said.find("@@ -").expect("a diff");
    said[from..].to_owned()
}

#[test]
fn diff_hunks() {
    let mut scene = Scene::new();
    let numbered = |from: usize, to: usize| -> String {
        (from..to)
            .map(|it| format!("fn line_{it}() {{}}\n"))
            .collect()
    };
    let cases = [
        (
            "middle",
            numbered(0, 40),
            numbered(0, 40).replace("_20(", "_x("),
        ),
        ("two places", numbered(0, 40), {
            let text = numbered(0, 40).replace("_3(", "_x(");
            text.replace("_30(", "_y(").replace("fn line_31() {}\n", "")
        }),
        (
            "close",
            numbered(0, 40),
            numbered(0, 40).replace("_3(", "_x(").replace("_15(", "_y("),
        ),
        (
            "not so close",
            numbered(0, 40),
            numbered(0, 40).replace("_3(", "_x(").replace("_16(", "_y("),
        ),
        ("start", numbered(0, 9), format!("new\n{}", numbered(0, 9))),
        ("end", numbered(0, 9), format!("{}new\n", numbered(0, 9))),
        ("no end", "a\nb\nc".to_owned(), "a\nb\nd".to_owned()),
        ("end added", "a\nb".to_owned(), "a\nb\n".to_owned()),
        ("end gone", "a\nb\n".to_owned(), "a\nb".to_owned()),
        (
            "ends of Windows",
            "a\r\nb\r\n".to_owned(),
            "a\r\nc\r\n".to_owned(),
        ),
        ("other ends", "a\nb\n".to_owned(), "a\r\nb\r\n".to_owned()),
        ("emptied", "a\nb\n".to_owned(), String::new()),
        ("was empty", String::new(), "a\nb\n".to_owned()),
        ("one line", "a\n".to_owned(), "b\n".to_owned()),
        (
            "empty lines",
            "\n\n\na\n\n\n".to_owned(),
            "\n\n\nb\n\n\n".to_owned(),
        ),
        (
            "looks like a diff",
            "-- a\n+++ b\n@@ -1 +1 @@\n".to_owned(),
            "--- a\n\\ No newline\n".to_owned(),
        ),
        ("spaces", "a  b\n".to_owned(), "a b \n".to_owned()),
        ("n\u{fc}r", "\u{fc}\n".to_owned(), "\u{e4}\n".to_owned()),
    ];
    let tree = scene.tree("shop", |main| {
        for (name, before, _) in &cases {
            write(&main.join(name), before);
        }
        write(&main.join("deleted"), "a\nb");
        commit(main, "two");
    });
    for (name, _, after) in &cases {
        write(&tree.path.join(name), after);
    }
    fs::remove_file(tree.path.join("deleted")).expect("remove");
    for name in cases.iter().map(|it| it.0).chain(["deleted"]) {
        let diff = scene.diff(&tree.id, name, json!({}));
        let wanted = says_git(&tree.path, &["--inter-hunk-context=5", "HEAD", "--", name]);
        // The end of all of it was taken off what git says.
        assert_eq!(as_git_does(&diff).trim_end(), wanted, "{name}");
        let shown = lines(&diff);
        let count = |sign| shown.iter().filter(|it| it.starts_with(sign)).count();
        let counted = json!({"added": count('+'), "removed": count('-')});
        assert_eq!(diff["lines"], counted, "{name}");
    }

    // Five lines that nobody would see otherwise are shown, and six aren't.
    for (name, hunks) in [("close", 1), ("not so close", 2)] {
        let diff = scene.diff(&tree.id, name, json!({}));
        assert_eq!(
            diff["hunks"].as_array().map(Vec::len),
            Some(hunks),
            "{name}"
        );
    }

    // All of the file, with what has changed in its place.
    let all = scene.diff(&tree.id, "two places", json!({"all_lines": true}));
    let wanted = says_git(&tree.path, &["-U999", "HEAD", "--", "two places"]);
    assert_eq!(as_git_does(&all).trim_end(), wanted);
    assert_eq!(all["hunks"][0]["new_lines"], 39);
    assert_eq!(all["lines"], json!({"added": 2, "removed": 3}));

    let shown = scene.lines(&tree.id, "ends of Windows");
    assert_eq!(shown, [" a\r\n", "-b\r\n", "+c\r\n"]);

    // One with another name, which git finds itself when it looks at all files.
    git(&tree.path, &["mv", "two places", "moved"]);
    let old = json!({"old_path": "two places"});
    let diff = scene.diff(&tree.id, "moved", old);
    let text = as_git_does(&diff);
    let wanted = numbered(0, 40).lines().count();
    assert!(lines(&diff).len() < wanted, "{text}");
    assert_eq!(diff["lines"], json!({"added": 2, "removed": 3}));
    // Without the old name all of it is new.
    let diff = scene.diff(&tree.id, "moved", json!({}));
    assert_eq!(diff["old"], Value::Null);

    // The same as at the start is no change, and says so.
    write(&tree.path.join("middle"), &numbered(0, 40));
    assert_eq!(scene.lines(&tree.id, "middle"), ["same"]);
    let answer = scene.ask_diff(&tree.id, "never", json!({}));
    assert_eq!(answer["error"]["code"], "file_not_found");
}

/// Files that git does not know are read by Goober itself, which goes through no
/// link and waits for no pipe.
/// Git can be told to take one object for another. With that, whoever has
/// changed a file could have it shown as if nothing were different.
#[test]
fn nothing_stands_in_for_what_was_committed() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("file"), "old\n");
        commit(main, "two");
    });
    let ask = |args: &[&str]| git(&tree.path, args);
    let base = ask(&["rev-parse", "HEAD"]);
    write(&tree.path.join("file"), "new\n");
    let blob = ask(&["hash-object", "-w", "file"]);
    let info = format!("100644,{blob},file");
    ask(&["update-index", "--cacheinfo", &info]);
    let folder = ask(&["write-tree"]);
    ask(&["reset", "-q"]);
    let made_up = ask(&["commit-tree", &folder, "-m", "x"]);

    let stands_in = [
        ("HEAD:file", &blob),
        ("HEAD^{tree}", &folder),
        ("HEAD", &made_up),
    ];
    for (real, other) in stands_in {
        let real = ask(&["rev-parse", real]);
        ask(&["replace", &real, other]);
        assert_eq!(ask(&["diff", "HEAD"]), "", "git goes by it: {real}");
        assert_eq!(scene.changed(&tree.id), ["modified file"]);
        assert_eq!(scene.lines(&tree.id, "file"), ["-old\n", "+new\n"]);
        ask(&["replace", "-d", &real]);
    }

    // The commit that the workspace was made from gets this one for a parent, and
    // this one has none. So nothing would seem to have changed since.
    let last = commit(&tree.path, "three");
    let grafts = tree.main.join(".git/info/grafts");
    write(&grafts, &format!("{last}\n{base} {last}\n"));
    assert_eq!(ask(&["merge-base", &base, &last]), last, "git goes by it");
    let changes = scene.changes(&tree.id, "since_base");
    assert_eq!(kinds(&changes), ["modified file"]);
    assert_eq!(changes["compared_with"], json!(base));
}

#[test]
fn untracked_via_files() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("lib/a"), "inside\n");
        commit(main, "two");
    });
    let secret = Canary::new();
    let outside = scene.real.join("outside");
    write(&outside.join("a"), &secret.0);
    write(&outside.join("b"), &secret.0);
    let at = |name: &str| tree.path.join(name);
    write(&at("new"), "one\ntwo");
    symlink(&outside, at("way")).expect("link");
    symlink(outside.join("a"), at("link")).expect("link");
    pipe(&at("pipe"));
    // A folder that git knows is a link now.
    fs::remove_dir_all(at("lib")).expect("remove");
    symlink(&outside, at("lib")).expect("link");

    let changes = scene.changes(&tree.id, "uncommitted");
    let wanted = [
        "added lib",
        "deleted lib/a",
        "added link",
        "added new",
        "added way",
    ];
    assert_eq!(kinds(&changes), wanted);
    assert_eq!(scene.lines(&tree.id, "new"), ["+one\n", "+two"]);
    // The text of a link is where it leads, and that is all.
    let target = |path: &Path| [format!("+{}", path.display())];
    assert_eq!(scene.lines(&tree.id, "way"), target(&outside));
    assert_eq!(scene.lines(&tree.id, "link"), target(&outside.join("a")));
    let mut answers = vec![changes.to_string()];
    for (path, code) in [
        ("way/a", "file_not_found"),
        ("way/b", "file_not_found"),
        ("lib/b", "file_not_found"),
        ("pipe", "file_not_regular"),
        (".git", "file_in_git"),
        (".git/HEAD", "file_in_git"),
        ("../outside/a", "file_path_invalid"),
        ("/etc/hosts", "file_path_invalid"),
    ] {
        for more in [json!({}), json!({"as_text": true, "show_anyway": true})] {
            let answer = scene.ask_diff(&tree.id, path, more);
            assert_eq!(answer["error"]["code"], code, "{path}: {answer}");
            answers.push(answer.to_string());
        }
    }
    // What the folder had before is from the commit. What is behind the link is
    // not there.
    let diff = scene.diff(&tree.id, "lib/a", json!({}));
    assert_eq!(lines(&diff), ["-inside\n"]);
    answers.push(diff.to_string());
    for answer in answers {
        assert!(!secret.is_in(answer.as_bytes()), "{answer}");
    }
}

/// What a repository inside of the workspace has in it is its own.
#[test]
fn a_repository_inside() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        repository(&main.join("sub"));
        commit(main, "with a link to a commit");
    });
    fs::remove_dir(tree.path.join("sub")).expect("remove");
    let sub = repository(&tree.path.join("sub"));
    let own = repository(&tree.path.join("own"));
    write(&own.join("file"), "x\n");
    write(&sub.join("file"), "x\n");
    commit(&sub, "more");
    assert_eq!(scene.changed(&tree.id), ["nested own", "nested sub"]);
    // Nor is a file in there called new.
    for path in ["own", "sub", "own/file", "own/src/main.txt", "sub/file"] {
        assert_eq!(scene.lines(&tree.id, path), ["nested"], "{path}");
    }
    let made = scene.app.list(&tree.id, "own")["result"].take();
    assert_eq!(made["marks"], "known", "{made}");
}

/// A filter of the user writes to the file while git looks at it, as an agent
/// could at any time.
#[test]
fn a_file_that_changes_meanwhile() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("file"), "one\n");
        write(&main.join(".gitattributes"), "file filter=late\n");
        commit(main, "two");
    });
    let filter = scene.real.join("filter");
    let config = format!("[filter \"late\"]\n\tclean = {}\n", filter.display());
    write(&scene.home.path().join(".gitconfig"), &config);
    let (file, real) = (tree.path.join("file"), scene.real.clone());
    let then = |what: &str| {
        write(&file, "two\n");
        let places = format!("cd '{}'\nfile='{}'", real.display(), file.display());
        script(&filter, &format!("cat\n{places}\n{what}"));
    };

    // Once. The id is of what is shown.
    then("[ -e once ] || echo late >> \"$file\"\ntouch once");
    let diff = scene.diff(&tree.id, "file", json!({}));
    assert_eq!(lines(&diff), ["-one\n", "+two\n", "+late\n"]);
    assert!(diff["content_id"].is_string(), "{diff}");
    let same = scene.diff(&tree.id, "file", json!({}));
    assert_eq!(diff, same);

    // All the time, like a log. It is shown, and nobody can say what was seen.
    then("echo late >> \"$file\"");
    let diff = scene.diff(&tree.id, "file", json!({}));
    assert_eq!(
        (&diff["state"], &diff["content_id"]),
        (&json!("ok"), &Value::Null)
    );

    // Another file every time.
    then("echo late > other\nmv other \"$file\"");
    let answer = scene.ask_diff(&tree.id, "file", json!({}));
    assert_eq!(answer["error"]["code"], "file_changing", "{answer}");
}

/// What the app gets to know a content by, to mark it as seen.
#[test]
fn the_id_of_what_was_seen() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let file = tree.path.join("file");
    let mut id = |text: &str| {
        write(&file, text);
        let diff = scene.diff(&tree.id, "file", json!({}));
        diff["content_id"].as_str().expect("an id").to_owned()
    };
    let (one, two) = (id("one\n"), id("two\n"));
    assert_ne!(one, two);
    assert_eq!(id("one\n"), one);
    fs::remove_file(&file).expect("remove");
    symlink("one\n", &file).expect("link");
    let link = scene.diff(&tree.id, "file", json!({}));
    assert_ne!(link["content_id"], one.as_str());
    // It has one for a deleted file too, and it is another one.
    fs::remove_file(tree.path.join("src/main.txt")).expect("remove");
    let gone = scene.diff(&tree.id, "src/main.txt", json!({}));
    assert_eq!(gone["new"], Value::Null);
    assert_ne!(gone["content_id"], one.as_str());
}
