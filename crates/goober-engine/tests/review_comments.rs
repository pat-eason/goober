//! Comments on the lines of files: how they are stored, and how they stand with
//! their lines after these have changed.

mod common;
mod delivery;
mod projws;
mod review;
mod workspace;

use std::fs;

use delivery::Follower;
use projws::{Scene, commit, git, write};
use review::{Reviews, at, bodies, removed};
use serde_json::{Value, json};
use workspace::{App, id};

/// A comment stays with the lines that it was written about, and says what has
/// become of them. It never goes after them.
#[test]
fn review_anchor_stable() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("cart.txt"), "one\ntwo\nthree\nfour\nfive\n");
        write(&main.join("dos.txt"), "one\r\ntwo\r\n");
        commit(main, "two");
    });
    let (folder, path) = (&tree.id, &tree.path);
    let cart = path.join("cart.txt");
    let app = &mut scene.app;
    // One in the middle that nobody has changed, and two lines at the end.
    let two = id(&app.say(folder, at("cart.txt", 2, 2), "two", "Why two?"));
    let end = id(&app.say(folder, at("cart.txt", 4, 5), "four\nfive", "And these?"));
    let dos = id(&app.say(folder, at("dos.txt", 2, 2), "two\r", "A line end"));
    for comment in [&two, &end, &dos] {
        assert_eq!(app.lines_of(folder, comment), "current");
    }
    let places = |app: &mut delivery::Follower| {
        let all = app.comments(folder).into_iter();
        all.map(|it| (it["place"].clone(), it["quote"].clone(), it["body"].clone()))
            .collect::<Vec<_>>()
    };
    let before = places(app);

    // Something else in the file, which moves nothing.
    write(&cart, "ONE\ntwo\nthree\nfour\nfive\nsix\n");
    assert_eq!(app.lines_of(folder, &two), "current");
    // A commit changes no line.
    commit(path, "more");
    assert_eq!(app.lines_of(folder, &two), "current");
    // The line itself, in the folder and then in a commit.
    write(&cart, "ONE\nTWO\nthree\nfour\nfive\n");
    assert_eq!(app.lines_of(folder, &two), "changed");
    assert_eq!(app.lines_of(folder, &end), "current");
    commit(path, "changed");
    assert_eq!(app.lines_of(folder, &two), "changed");
    // It says the same one line further down. That is another place.
    write(&cart, "zero\none\ntwo\nthree\nfour\nfive\n");
    assert_eq!(app.lines_of(folder, &two), "changed");
    assert_eq!(app.lines_of(folder, &end), "changed");
    write(&cart, "one\n");
    assert_eq!(app.lines_of(folder, &end), "changed");
    fs::remove_file(&cart).expect("remove");
    assert_eq!(app.lines_of(folder, &two), "file_missing");
    // And back to what it was.
    write(&cart, "one\ntwo\nthree\nfour\nfive\n");
    for comment in [&two, &end, &dos] {
        assert_eq!(app.lines_of(folder, comment), "current");
    }
    assert_eq!(places(app), before, "none of them has moved");
}

/// Lines that were removed are not in the file any more. The diff has them.
#[test]
fn review_anchor_on_removed_lines() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("cart.txt"), "one\ntwo\nthree\nfour\n");
        commit(main, "two");
    });
    let (folder, path) = (&tree.id, &tree.path);
    let cart = path.join("cart.txt");
    write(&cart, "one\nfour\n");
    let app = &mut scene.app;
    let gone = app.say(
        folder,
        removed("cart.txt", 2, 3),
        "two\nthree",
        "Keep these",
    );
    let gone = id(&gone);
    assert_eq!(app.lines_of(folder, &gone), "current");
    // Somebody took one of them back.
    write(&cart, "one\nthree\nfour\n");
    assert_eq!(app.lines_of(folder, &gone), "changed");
    write(&cart, "one\ntwo\nthree\nfour\n");
    assert_eq!(app.lines_of(folder, &gone), "changed");
    write(&cart, "one\nfour\n");
    assert_eq!(app.lines_of(folder, &gone), "current");
    // Since the last commit nothing was removed. Since the start of the branch it
    // was.
    let mut since_base = removed("cart.txt", 2, 3);
    since_base["compare"] = json!("since_base");
    let base = id(&app.say(folder, since_base, "two\nthree", "Keep these"));
    git(path, &["add", "-A"]);
    commit(path, "gone");
    assert_eq!(app.lines_of(folder, &gone), "changed");
    assert_eq!(app.lines_of(folder, &base), "current");
}

/// The first answer got lost, so the app asks again.
#[test]
fn review_added_once() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let place = at("src/main.txt", 1, 1);
    let app = &mut scene.app;
    let mut comment = app.comment(&tree.id, place, "hello", "Say more");
    let first = app.value("review.add", comment.clone());
    assert_eq!(first["client_id"], comment["client_id"]);
    assert_eq!(first["state"], "draft");
    // What was written since then is for `review.update`.
    comment["body"] = json!("Say much more");
    let again = app.value("review.add", comment);
    assert_eq!(again, first);
    assert_eq!(app.comments(&tree.id).len(), 1);

    // Not even in the moment in which the engine dies.
    let mut scene = scene.after_a_crash(|_| {});
    let kept = scene.app.comments(&tree.id);
    assert_eq!(bodies(&kept), ["Say more"]);
}

/// Whoever writes has to have seen what the comment says now.
#[test]
fn review_two_windows() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let app = &mut scene.app;
    let place = at("src/main.txt", 1, 1);
    let made = app.say(&tree.id, place, "hello", "One");
    let change = |made: &Value, body: &str| json!({"id": made["id"], "body": body, "revision": made["revision"]});
    let here = app.value("review.update", change(&made, "Two"));
    assert_ne!(here["revision"], made["revision"]);
    // The other window has seen "One".
    let late = app.code("review.update", change(&made, "Three"));
    assert_eq!(late, "comment_changed");
    assert_eq!(bodies(&app.comments(&tree.id)), ["Two"]);
    // The same text is no change, so nobody has to look again.
    let same = app.value("review.update", change(&here, "Two"));
    assert_eq!(same["revision"], here["revision"]);

    app.value("review.delete", json!({"id": made["id"]}));
    let gone = app.code("review.update", change(&here, "Four"));
    assert_eq!(gone, "comment_not_found");
}

/// What was replaced is gone for good once the user has finished writing.
#[test]
fn review_keeps_no_older_text() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let app = &mut scene.app;
    let texts = "SELECT body FROM content WHERE kind = 'comment_body' ORDER BY created_seq";
    let mut now = app.say(&tree.id, at("src/main.txt", 1, 1), "hello", "O");
    let mut write = |app: &mut delivery::Follower, body: &str, writing: bool| {
        let params = json!({
            "id": now["id"], "body": body, "revision": now["revision"], "writing": writing,
        });
        now = app.value("review.update", params);
    };
    write(app, "On", true);
    write(app, "One", true);
    assert_eq!(app.query(texts).concat(), ["O", "On", "One"]);
    // The engine ends in the middle of it. The next one clears up.
    let mut scene = scene.after_a_crash(|_| {});
    let app = &mut scene.app;
    assert_eq!(app.query(texts).concat(), ["One"]);
    write(app, "One more", true);
    write(app, "One more", false);
    assert_eq!(app.query(texts).concat(), ["One more"]);
}

/// Only the user says that a comment is done, and they can take it back.
#[test]
fn review_done_and_back() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let app = &mut scene.app;
    let made = app.say(&tree.id, at("src/main.txt", 1, 1), "hello", "One");
    let done = |is: bool| json!({"id": made["id"], "done": is});
    for _ in 0..2 {
        let now = app.value("review.mark_done", done(true));
        assert_eq!(now["state"], "done");
    }
    let change = json!({"id": made["id"], "body": "Two", "revision": 0});
    assert_eq!(app.code("review.update", change), "comment_done");
    for _ in 0..2 {
        let now = app.value("review.mark_done", done(false));
        assert_eq!(now["state"], "draft", "what it was before");
    }
    let events =
        app.query("SELECT kind FROM events WHERE entity_type = 'review_comment' ORDER BY seq");
    let kinds = ["added", "done", "reopened"].map(|it| format!("review_comment.{it}"));
    assert_eq!(events.concat(), kinds, "nothing twice");
}

#[test]
fn review_limits() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let folder = &tree.id;
    let app = &mut scene.app;
    let good =
        |app: &delivery::Follower| app.comment(folder, at("src/main.txt", 1, 1), "hello", "Text");
    let mut refused = |change: &dyn Fn(&mut Value)| {
        let mut params = good(app);
        change(&mut params);
        app.code("review.add", params)
    };
    assert_eq!(refused(&|it| it["body"] = json!(" \n\t")), "comment_empty");
    let long = "é".repeat(10_001);
    assert_eq!(refused(&|it| it["body"] = json!(long)), "text_too_long");
    assert_eq!(
        refused(&|it| it["workspace_id"] = json!("nowhere")),
        "workspace_not_found"
    );
    for client in ["", "a b", "../x", "é", &"a".repeat(65), &"ab".repeat(32)] {
        let code = refused(&|it| it["client_id"] = json!(client));
        assert_eq!(code, "client_id_invalid", "{client}");
    }
    for (first, last) in [(0, 0), (0, 1), (2, 1), (1, 201)] {
        let code = refused(&|it| it["place"] = at("src/main.txt", first, last));
        assert_eq!(code, "lines_out_of_range", "{first} to {last}");
    }
    let code = refused(&|it| it["quote"] = json!("one\ntwo"));
    assert_eq!(code, "quote_has_other_lines");
    for path in ["/etc/hosts", "../x", "a/../../x", ".git/config", ""] {
        let wanted = match path {
            ".git/config" => "file_in_git",
            _ => "file_path_invalid",
        };
        for field in ["path", "old_path"] {
            let code = refused(&|it| it["place"][field] = json!(path));
            assert_eq!(code, wanted, "{path}");
        }
    }
    assert_eq!(app.comments(folder), [Value::Null; 0], "none was stored");

    // The most that there can be, and only so much of each line.
    let lines = vec!["é".repeat(1_500); 200].join("\n");
    let mut most = app.comment(
        folder,
        at("src/main.txt", 1, 200),
        &lines,
        &"é".repeat(10_000),
    );
    most["client_id"] = json!("a".repeat(63) + "-");
    let most = app.value("review.add", most);
    let quote = most["quote"].as_str().expect("text");
    assert!(quote.split('\n').all(|it| it == "é".repeat(1_000)));
    assert_eq!(quote.split('\n').count(), 200);
}

#[test]
fn review_only_so_many() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let app = &mut scene.app;
    let place = at("src/main.txt", 1, 1);
    // Not all at once: nobody reads the answers until then.
    for _ in 0..25 {
        let sent = [(); 20].map(|()| {
            let comment = app.comment(&tree.id, place.clone(), "hello", "One of many");
            app.send("review.add", comment)
        });
        for answer in app.answers(sent) {
            assert!(answer["error"].is_null(), "{answer}");
        }
    }
    let more = app.comment(&tree.id, place, "hello", "One more");
    assert_eq!(app.code("review.add", more.clone()), "review_full");
    // Those that are done do not count.
    let first = app.comments(&tree.id).remove(0);
    app.value("review.mark_done", json!({"id": first["id"], "done": true}));
    app.value("review.add", more);
}

/// However much they and their lines say, the app gets all that are not done. Those
/// that are done make room for it, and the ones that were done first go first.
#[test]
fn review_list_fits_in_one_answer() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let app = &mut scene.app;
    // Such a character takes six bytes in an answer, so there is no longer one.
    let lines = vec!["\u{1}".repeat(1_000); 200].join("\n");
    let body = "\u{1}".repeat(9_999) + ".";
    let most = |app: &Follower| app.comment(&tree.id, at("a.txt", 1, 200), &lines, &body);
    let mut done = Vec::new();
    for _ in 0..5 {
        let comment = most(app);
        let there = app.value("review.add", comment);
        let more = most(app);
        assert_eq!(app.code("review.add", more), "review_full");
        app.value("review.mark_done", json!({"id": there["id"], "done": true}));
        done.push(there["id"].clone());
    }
    let last = most(app);
    let last = app.value("review.add", last);
    let listed: Vec<_> = app
        .comments(&tree.id)
        .iter()
        .map(|it| it["id"].clone())
        .collect();
    assert_eq!(listed, [done[4].clone(), last["id"].clone()]);

    // Neither one that is open again nor a longer text may be too much for it.
    let again = json!({"id": done[0], "done": false});
    assert_eq!(app.code("review.mark_done", again), "review_full");
    app.value("review.mark_done", json!({"id": last["id"], "done": true}));
    let short = app.say(&tree.id, at("b.txt", 1, 200), &lines, "short");
    let other = app.say(&tree.id, at("c.txt", 1, 1), "x", &"\u{1}".repeat(8_000));
    let longer = json!({"id": short["id"], "revision": short["revision"], "body": body});
    assert_eq!(app.code("review.update", longer), "review_full");
    let shorter = json!({"id": other["id"], "revision": other["revision"], "body": "x"});
    app.value("review.update", shorter);
}

/// By their files, and in each of these by their lines, whenever they were written.
#[test]
fn review_order() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let app = &mut scene.app;
    for (place, body) in [
        (at("b.txt", 1, 1), "5"),
        (at("a.txt", 10, 10), "4"),
        (at("a.txt", 9, 9), "3"),
        (removed("a.txt", 9, 9), "2"),
        (at("B.txt", 7, 7), "1"),
        (at("b.txt", 1, 1), "6"),
    ] {
        app.say(&tree.id, place, "x", body);
    }
    let all = app.comments(&tree.id);
    assert_eq!(bodies(&all), ["1", "2", "3", "4", "5", "6"]);
}

/// A line of a file that may contain secrets is stored nowhere, whoever sends it.
#[test]
fn review_keeps_no_secret_lines() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let canary = workspace::Canary::new();
    let app = &mut scene.app;
    let paths = [".env", ".ENV", "deep/.env.local", "id_ed25519", ".npmrc"];
    for path in paths {
        write(&tree.path.join(path), &format!("KEY={}\n", canary.0));
        let made = app.say(&tree.id, at(path, 1, 1), &canary.0, "Why here?");
        assert_eq!(made["quote"], Value::Null, "{path}");
        assert_eq!(app.lines_of(&tree.id, &id(&made)), "unknown", "{path}");
    }
    // It was one of these before it was moved.
    let mut moved = at("settings.txt", 1, 1);
    moved["old_path"] = json!(".env");
    let made = app.say(&tree.id, moved, &canary.0, "And here?");
    assert_eq!(made["quote"], Value::Null);
    let found = projws::files_with(&scene.engine, &[&canary]);
    assert_eq!(found, [""; 0]);
}

/// Neither the folder that was removed nor the project that was closed takes a
/// comment with it.
#[test]
fn review_folder_away() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let place = at("src/main.txt", 1, 1);
    let made = id(&scene.app.say(&tree.id, place, "hello", "Still here"));
    let project = scene.app.value("project.get", json!({"id": tree.project}));
    assert_eq!(scene.remove(&project)["outcome"], "trashed");
    let away = scene.app.comments(&tree.id);
    assert_eq!(bodies(&away), ["Still here"]);
    assert_eq!(scene.app.lines_of(&tree.id, &made), "unknown");
    scene.recover(&project);
    assert_eq!(scene.app.lines_of(&tree.id, &made), "current");
}

/// The tables say the same when they are made again from the events.
#[test]
fn review_rebuild_identical() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |_| {});
    let app = &mut scene.app;
    let place = at("src/main.txt", 1, 1);
    let made = [(); 3].map(|()| app.say(&tree.id, place.clone(), "hello", "Text"));
    app.value(
        "review.mark_done",
        json!({"id": made[0]["id"], "done": true}),
    );
    app.value("review.delete", json!({"id": made[1]["id"]}));
    let change = json!({"id": made[2]["id"], "body": "More", "revision": made[2]["revision"]});
    app.value("review.update", change);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
