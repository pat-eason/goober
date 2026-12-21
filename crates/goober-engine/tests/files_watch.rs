//! Being told that something changed in a workspace, and only then.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::path::PathBuf;

use common::wait_for;
use delivery::Follower;
use projws::files::Look;
use projws::{Scene, commit, git, path, write};
use serde_json::{Value, json};
use workspace::{App, id};

/// The next live message of one of these kinds. What comes before it is dropped.
fn next_of(app: &mut Follower, kinds: &[&str]) -> Value {
    loop {
        let pushed = app.next();
        if kinds.iter().any(|kind| pushed["kind"] == *kind) {
            return pushed;
        }
    }
}

fn next(app: &mut Follower, kind: &str) -> Value {
    next_of(app, &[kind])["payload"].clone()
}

/// Wait for a change that is like this. One can come in several parts, and the
/// system can also tell of what happened just before.
fn until(app: &mut Follower, is_it: impl Fn(&Value) -> bool) -> Value {
    loop {
        let changed = next(app, "files.changed");
        if is_it(&changed) {
            return changed;
        }
    }
}

/// A few workspaces in folders, and a connection that follows the events.
fn folders<const N: usize>(scene: &mut Scene) -> [(PathBuf, String); N] {
    scene.app.call("events.subscribe", json!({"since_seq": 0}));
    std::array::from_fn(|number| {
        let name = format!("pond-{number}");
        let ws = scene.in_folder(&name);
        (scene.real.join(name), ws)
    })
}

#[test]
fn files_watch_bounded() {
    let mut scene = Scene::new();
    let [(one, a), (two, b), (_, c)] = folders(&mut scene);
    write(&one.join("src/deep/file"), "x");
    for _ in 0..2 {
        assert_eq!(scene.app.watch(&a)["result"], json!({}));
    }
    assert_eq!(scene.app.watching(), 1);
    write(&one.join("src/deep/file"), "y");
    let changed = until(&mut scene.app, |it| it["count"] != 0);
    let wanted = json!({
        "workspace_id": a, "count": changed["count"], "git_changed": false, "missed": false,
    });
    assert_eq!(changed, wanted);

    // Nobody looks at the second one. What is told next is about the first.
    write(&two.join("file"), "x");
    write(&one.join("other"), "x");
    assert_eq!(next(&mut scene.app, "files.changed")["workspace_id"], a);

    // Two at once and no more, whoever asks.
    assert_eq!(scene.app.watch(&b)["result"], json!({}));
    let mut other = Follower::enter(&scene.engine);
    assert_eq!(other.watch(&a)["error"]["code"], "not_subscribed");
    other.subscribe(0);
    assert_eq!(other.watch(&c)["error"]["code"], "watch_limit");
    assert_eq!(scene.app.watch(&c)["error"]["code"], "watch_limit");
    // Who looks at the second one hears nothing of the first.
    assert_eq!(other.watch(&b)["result"], json!({}));
    write(&one.join("second"), "x");
    until(&mut scene.app, |it| it["workspace_id"] == *a);
    write(&two.join("second"), "x");
    assert_eq!(next(&mut other, "files.changed")["workspace_id"], b);
    // Another one who looks at the same is told the same.
    assert_eq!(other.watch(&a)["result"], json!({}));
    assert_eq!(scene.app.watching(), 2);
    write(&one.join("third"), "x");
    for app in [&mut scene.app, &mut other] {
        until(app, |it| it["workspace_id"] == *a);
    }

    // It ends with the last one who looks.
    scene.app.unwatch(&a);
    assert_eq!(scene.app.watching(), 2);
    other.unwatch(&b);
    other.unwatch("x");
    assert_eq!(scene.app.watching(), 2);
    scene.app.unwatch(&b);
    assert_eq!(scene.app.watching(), 1);
    assert_eq!(scene.app.watch(&c)["result"], json!({}));
    // Also when their connection just ends.
    drop(other);
    wait_for("the watch to end", || {
        (scene.app.watching() == 1).then_some(())
    });
    scene.app.unwatch(&c);
    assert_eq!(scene.app.watching(), 0);
}

/// Many files written at once are one message or a few, and not one for each.
#[test]
fn files_watch_merges() {
    let mut scene = Scene::new();
    let [(top, ws)] = folders(&mut scene);
    for number in 0..30 {
        write(&top.join(format!("{number}/file")), "x");
    }
    scene.app.watch(&ws);
    for round in 0..40 {
        for number in 0..30 {
            fs::write(top.join(format!("{number}/file")), format!("{round}")).expect("write");
        }
    }
    next(&mut scene.app, "files.changed");
    fs::rename(&top, scene.real.join("away")).expect("rename");
    let mut messages = 1;
    loop {
        let pushed = scene.app.next();
        match pushed["kind"].as_str() {
            Some("files.changed") => messages += 1,
            Some("files.watch_ended") => break,
            _ => {}
        }
    }
    // For 1,200 writes. Usually it is one or two.
    println!("{messages} messages");
    assert!(messages < 1_200, "{messages} messages");
}

/// What git does in its own files is told as that.
#[test]
fn files_watch_git() {
    let mut scene = Scene::new();
    let (repo, repository) = scene.repository("pond");
    let project = scene.project(&repository, "Pond", json!({}));
    let (top, ws) = (path(&project), id(&project["workspace"]));
    scene.app.subscribe(0);
    scene.app.watch(&ws);
    let in_git = |it: &Value| it["git_changed"] == true;
    write(&top.join("new"), "x");
    git(&top, &["add", "new"]);
    until(&mut scene.app, in_git);
    commit(&top, "One");
    until(&mut scene.app, in_git);
    // Moves the branch and touches neither the index nor HEAD.
    git(&top, &["reset", "-q", "--soft", "HEAD~1"]);
    until(&mut scene.app, in_git);
    // What happens in the main checkout is none of its business. After this the
    // next message is about a file here, and git has nothing to do with it.
    let _ = scene.app.pushed_so_far();
    write(&repo.join("elsewhere"), "x");
    commit(&repo, "Two");
    write(&top.join("here"), "x");
    let changed = until(&mut scene.app, |it| it["count"] != 0);
    assert_eq!(changed["git_changed"], false);
    scene.app.unwatch(&ws);

    // A folder that is a checkout of its own has these files in it.
    let ws = scene.workspace_at(&projws::repository(&scene.real.join("own")));
    let top = scene.real.join("own");
    scene.app.watch(&ws);
    write(&top.join("new"), "x");
    commit(&top, "One");
    until(&mut scene.app, in_git);
}

/// When the folder goes, so does the watch, and the client hears of it.
#[test]
fn files_watch_ends_with_the_folder() {
    let mut scene = Scene::new();
    let [(one, a), (two, b)] = folders(&mut scene);
    scene.app.watch(&a);
    scene.app.watch(&b);
    fs::rename(&one, scene.real.join("away")).expect("rename");
    let ended = next(&mut scene.app, "files.watch_ended");
    assert_eq!(ended, json!({"workspace_id": a}));
    // The workspace is being removed. The first change after that is the last.
    let removing = json!({"workspace": b, "state": "removing"});
    scene.app.call("test.become", removing);
    write(&two.join("file"), "x");
    let ended = next(&mut scene.app, "files.watch_ended");
    assert_eq!(ended, json!({"workspace_id": b}));
    assert_eq!(scene.app.watching(), 0);
    let gone = scene.app.watch(&a)["error"]["code"].clone();
    assert_eq!(gone, "folder_changed");
}

/// Looking at a workspace keeps nobody from removing it. What goes to the Trash
/// is not read and not watched there, and can be once it is back.
#[test]
fn files_of_a_workspace_that_goes_to_the_trash() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("pond");
    let project = scene.project(&repository, "Pond", json!({}));
    let ws = id(&project["workspace"]);
    write(&path(&project).join("new"), "work");
    scene.app.subscribe(0);
    for _ in 0..2 {
        assert_eq!(scene.app.watch(&ws)["result"], json!({}));
        assert_eq!(scene.remove(&project)["outcome"], "trashed");
        next(&mut scene.app, "files.watch_ended");
        assert_eq!(scene.app.watching(), 0);
        let refused = Err("workspace_not_ready".to_owned());
        assert_eq!(scene.app.text(&ws, "new"), refused);
        let back = json!({"id": ws});
        scene.app.call("workspace.restore_from_trash", back);
        scene.settled(&id(&project));
        assert_eq!(scene.app.text(&ws, "new").as_deref(), Ok("work"));
    }
}

/// A folder that was away for a moment is either still watched or said not to
/// be, which depends on when the engine looks. Nobody is left waiting.
#[test]
fn files_watch_of_a_folder_that_is_back() {
    let mut scene = Scene::new();
    scene.app.call("events.subscribe", json!({"since_seq": 0}));
    let ws = scene.in_folder("around/pond");
    let (around, away) = (scene.real.join("around"), scene.real.join("away"));
    let mut watched = 0;
    for round in 0..6 {
        assert_eq!(scene.app.watch(&ws)["result"], json!({}));
        fs::rename(&around, &away).expect("rename");
        if round % 2 == 1 {
            next(&mut scene.app, "files.watch_ended");
            fs::rename(&away, &around).expect("rename");
            continue;
        }
        fs::rename(&away, &around).expect("rename");
        write(&around.join("pond/file"), &format!("{round}"));
        loop {
            let told = next_of(&mut scene.app, &["files.changed", "files.watch_ended"]);
            if told["kind"] == "files.watch_ended" {
                break;
            }
            // Without this one it was only about the move.
            if told["payload"]["count"] != 0 {
                watched += 1;
                scene.app.unwatch(&ws);
                break;
            }
        }
        assert_eq!(scene.app.watching(), 0);
        let _ = scene.app.pushed_so_far();
    }
    println!("{watched} of 3 were still watched");
}

/// What git ignores is not worth a message.
#[test]
fn files_watch_ignored() {
    let mut scene = Scene::new();
    let [(top, ws)] = folders(&mut scene);
    let install = |round: &str| {
        for number in 0..9 {
            write(&top.join(format!("node_modules/{number}/file")), round);
        }
    };
    install("first");
    write(&top.join("src/file"), "x");
    let ignore = json!({"names": ["node_modules"]});
    scene.app.call("test.ignore", ignore);
    scene.app.watch(&ws);
    install("second");
    write(&top.join("src/file"), "y");
    // The folder itself and `src`, and not the nine others.
    let few = |count: &Value| count.as_u64().expect("a number") <= 2;
    let changed = next(&mut scene.app, "files.changed");
    assert!(few(&changed["count"]), "{changed}");
    fs::rename(&top, scene.real.join("away")).expect("rename");
    loop {
        let pushed = scene.app.next();
        match pushed["kind"].as_str() {
            Some("files.changed") => assert!(few(&pushed["payload"]["count"]), "{pushed}"),
            Some("files.watch_ended") => break,
            _ => {}
        }
    }
}

/// Not a test of anything: prints what watching and listing cost.
#[test]
#[ignore = "a measurement; run it alone in a release build"]
fn files_measure() {
    use std::time::{Duration, Instant};
    let mut scene = Scene::new();
    let all: [(PathBuf, String); 100] = folders(&mut scene);
    let pid = scene.engine.pid().to_string();
    let used = || {
        let ps = std::process::Command::new("/bin/ps")
            .args(["-o", "cputime=", "-p", &pid])
            .output();
        String::from_utf8_lossy(&ps.expect("runs").stdout)
            .trim()
            .to_owned()
    };
    let large = all[0].0.join("large");
    for number in 0..200_000 {
        write(&large.join(format!("{number}")), "");
    }
    let started = Instant::now();
    scene.app.list(&all[0].1, "large");
    println!("200,000 names: {:?}", started.elapsed());
    for (what, watched) in [("no watch", 0), ("two watches", 2)] {
        for (_, ws) in &all[..watched] {
            scene.app.watch(ws);
        }
        std::thread::sleep(Duration::from_secs(5));
        let before = used();
        std::thread::sleep(Duration::from_secs(30));
        println!("{what}: {before} and, 30 s later, {}", used());
    }
    let started = Instant::now();
    write(&all[0].0.join("file"), "x");
    until(&mut scene.app, |it| it["count"] != 0);
    println!("told after {:?}", started.elapsed());
}

/// With many projects nothing is watched by itself.
#[test]
fn files_watch_costs_nothing_for_others() {
    let mut scene = Scene::new();
    let all: [(PathBuf, String); 100] = folders(&mut scene);
    assert_eq!(scene.app.watching(), 0);
    for (_, ws) in &all {
        scene.app.list(ws, "");
        let answer = scene.app.watch(ws);
        assert_eq!(answer["result"], json!({}), "{answer}");
        assert_eq!(scene.app.watching(), 1);
        scene.app.unwatch(ws);
    }
    let _ = scene.app.pushed_so_far();
    for (top, _) in &all {
        write(&top.join("file"), "x");
    }
    assert_eq!(scene.app.watching(), 0);
    let pushed = scene.app.pushed_so_far();
    assert!(pushed.iter().all(|it| it["kind"] != "files.changed"));
    assert_eq!(scene.app.query("SELECT count(*) FROM project"), [["100"]]);
}
