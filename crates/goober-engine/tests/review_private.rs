//! What a user writes about lines of files, and what these lines say, is in the
//! database and nowhere else, and all of it can be deleted.

mod common;
mod delivery;
mod projws;
mod review;
mod workspace;

use std::collections::BTreeSet;
use std::path::Path;

use goober_engine::describe_protocol;
use projws::{Scene, files_with, write};
use review::{Reviews, at, removed};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

/// Have a backup of the database as it is now, which a purge must reach too.
fn back_up(dir: &Path) {
    let copy = dir.join("goober.db.bak");
    rusqlite::Connection::open(dir.join("goober.db"))
        .expect("opens")
        .execute("VACUUM INTO ?1", [copy.to_str().expect("UTF-8")])
        .expect("copies");
}

/// Nothing of it gets into an event, into the log or into a refusal.
#[test]
fn review_events_ids_only() {
    let mut scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let tree = scene.tree("shop", |_| {});
    let canary = Canary::new();
    let word = &canary.0;
    write(&tree.path.join(word), &format!("{word}\n"));
    let folder = tree.id.as_str();
    let app = &mut scene.app;

    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let mut ask = |method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = app.ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer["error"].to_string());
        }
        answer["result"]["value"].clone()
    };

    let mut last = 0;
    let mut comment = |place: Value| {
        last += 1;
        json!({
            "workspace_id": folder, "client_id": format!("c-{last}"), "place": place,
            "quote": word, "body": word,
        })
    };
    let made = ask("review.add", comment(at(word, 1, 1)));
    assert_eq!(made["body"], *word, "its caller gets it");
    let mut moved = removed(word, 1, 1);
    moved["old_path"] = json!(format!("{word}.old"));
    ask("review.add", comment(moved));
    for path in [
        format!("/{word}"),
        format!("../{word}"),
        format!(".git/{word}"),
        format!("{word}\0"),
        word.repeat(500),
    ] {
        ask("review.add", comment(at(&path, 1, 1)));
    }
    ask("review.add", comment(at(word, 1, 2)));
    ask("review.add", comment(at(word, 0, 2)));
    for field in [
        "workspace_id",
        "client_id",
        "place",
        "quote",
        "body",
        "more",
    ] {
        let mut bad = comment(at(word, 1, 1));
        bad[field] = json!({ word: word });
        ask("review.add", bad);
        let mut bad = comment(at(word, 1, 1));
        bad[field] = json!(format!("{word} {}", word.repeat(500)));
        ask("review.add", bad);
    }
    for field in ["path", "side", "compare", "start_line", "more"] {
        let mut bad = comment(at(word, 1, 1));
        bad["place"][field] = json!(format!("{word}\0"));
        ask("review.add", bad);
    }
    let revision = &made["revision"];
    let change = |id: &Value, revision: &Value, body: &str| json!({"id": id, "revision": revision, "body": body});
    ask("review.update", change(&json!(word), revision, word));
    ask("review.update", change(&made["id"], &json!(word), word));
    ask("review.update", change(&made["id"], &json!(1), word));
    let long = word.repeat(500);
    ask("review.update", change(&made["id"], revision, &long));
    let more = format!("{word} more");
    let now = ask("review.update", change(&made["id"], revision, &more));
    assert_eq!(now["body"], more);
    for of in [json!(folder), json!(word), json!({ word: word })] {
        ask("review.list", json!({ "workspace_id": of }));
    }
    for id in [&json!(word), &made["id"]] {
        ask("review.mark_done", json!({"id": id, "done": true}));
        ask("review.mark_done", json!({"id": id, "done": word}));
        ask("review.update", change(id, &now["revision"], word));
        ask("review.delete", json!({ "id": id }));
    }
    // Without a coding tool. With one it is in `reviewc_private.rs`.
    let to = json!({"kind": "run", "run_id": word});
    for what in [
        json!({"kind": "note", "text": word}),
        json!({"kind": "comments", "ids": [word]}),
        json!({ word: word }),
    ] {
        let params = json!({"workspace_id": folder, "what": what, "to": to});
        ask("review.preview", params);
    }
    for method in ["review.send", "review.copied"] {
        ask(method, json!({ "preview_id": word }));
    }
    let of = json!({"preview_id": word, "cols": 80, "rows": 24});
    ask("review.send", of);
    for method in ["review.send_now", "review.cancel"] {
        ask(method, json!({ "id": word }));
        ask(method, json!({"id": word, "cols": 80, "rows": 24}));
    }

    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| it["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = all.filter(|it| it.starts_with("review.")).collect();
    assert_eq!(called, all, "none was forgotten");

    assert!(failures.len() > 25, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    let events = app
        .query("SELECT kind || entity_id || payload FROM events WHERE entity_type LIKE 'review%'");
    // Three were added, one of them with a very long line. One was changed, marked
    // as done and deleted.
    assert_eq!(events.len(), 6);
    let events = app.query("SELECT kind || entity_id || payload FROM events");
    for event in events.iter().flatten() {
        assert!(!canary.is_in(event.as_bytes()), "{event}");
    }
    let log = scene.engine.log();
    assert!(log.contains("review.update"), "{log}");
    assert!(!canary.is_in(log.as_bytes()), "{log}");
}

/// Deleting a comment reaches everything that it ever said: the database and its
/// log, and a backup of it.
#[test]
fn review_purge_all_copies() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let words: Vec<Canary> = (0..5).map(|_| Canary::new()).collect();
    let [path, line, draft, text, other] = &words[..] else {
        panic!("five");
    };
    let app = &mut scene.app;
    let made = app.say(&tree.id, at(&path.0, 1, 1), &line.0, &draft.0);
    let change = json!({
        "id": made["id"], "body": text.0, "revision": made["revision"], "writing": true,
    });
    app.value("review.update", change);
    app.say(&tree.id, at("src/main.txt", 1, 1), "hello", &other.0);
    back_up(&scene.engine.data_dir());
    let all: Vec<_> = words.iter().collect();
    for word in &all {
        let files = files_with(&scene.engine, &[word]);
        assert!(files.len() >= 2, "in the backup as well: {files:?}");
    }

    let purged = scene.app.value("review.delete", json!({"id": made["id"]}));
    assert_eq!(purged["finished"], true, "{purged}");
    let left = files_with(&scene.engine, &all[..4]);
    assert_eq!(left, [""; 0]);
    let kept = scene.app.comments(&tree.id);
    assert_eq!(review::bodies(&kept), [other.0.as_str()]);
    let gone = json!({"id": made["id"]});
    let code = scene.app.code("review.delete", gone);
    assert_eq!(code, "comment_not_found");
}

/// So does the purge of a project, for its own folder and for those that its builds
/// have for themselves.
#[test]
fn review_purge_with_the_project() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let build = scene.add_row(json!({
        "kind": "build_worktree", "project": tree.project, "path": tree.path.join("x"),
        "branch": "b", "base": projws::git(&tree.path, &["rev-parse", "HEAD"]),
    }));
    let build = build.as_str().expect("an id").to_owned();
    let words: Vec<Canary> = (0..4).map(|_| Canary::new()).collect();
    let all: Vec<_> = words.iter().collect();
    let app = &mut scene.app;
    let [own, own_line, of_build, build_line] = &words[..] else {
        panic!("four");
    };
    app.say(&tree.id, at("src/main.txt", 1, 1), &own_line.0, &own.0);
    let made = app.say(&build, at("src/main.txt", 1, 1), &build_line.0, &of_build.0);
    assert_eq!(review::bodies(&app.comments(&build)), [of_build.0.as_str()]);
    assert_eq!(app.comments(&tree.id).len(), 1, "each has its own");
    app.value("review.mark_done", json!({"id": id(&made), "done": true}));

    app.value("project.close", json!({"id": tree.project}));
    let purged = app.value("project.purge", json!({"id": tree.project}));
    assert_eq!(purged["finished"], true, "{purged}");
    assert_eq!(files_with(&scene.engine, &all), [""; 0]);
    let list = json!({"workspace_id": tree.id});
    let code = scene.app.code("review.list", list);
    assert_eq!(code, "workspace_not_found");
}
