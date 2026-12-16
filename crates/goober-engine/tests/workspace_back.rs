//! Ways back: what was archived or closed can be used again. And the one way
//! that has none, for the texts about people.

mod common;
mod delivery;
mod workspace;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::symlink;
use std::process::{Command, Stdio};
use std::sync::Barrier;
use std::thread;

use common::temp_dir;
use delivery::Follower;
use serde_json::{Value, json};
use workspace::worktrees::WORKTREES;
use workspace::{App, Canary, files_with, folder_params, folders, id, start, start_with};

fn kinds_since(app: &mut Follower, seq: &Value) -> Vec<String> {
    let events = format!("SELECT kind FROM events WHERE seq > {seq} ORDER BY seq");
    app.query(&events).into_iter().flatten().collect()
}

#[test]
fn agent_restore() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let channel = app.channel(&[&sage]);
    let before = app.call("agent.get", json!({"id": sage}));
    // It was never away.
    assert_eq!(app.call("agent.restore", json!({"id": sage})), before);

    app.value("agent.archive", json!({"id": sage}));
    let (_dir, code) = folders();
    let project = app.folder(&channel, "Pond", &code);
    let session = json!({"project_id": project["id"]});
    let code = app.code("session.create", session.clone());
    assert_eq!(code, "agents_required");

    let restored = app.call("agent.restore", json!({"id": sage}));
    assert_eq!(restored["value"], before["value"]);
    assert_eq!(app.call("agent.restore", json!({"id": sage})), restored);
    let made = app.value("session.create", session);
    assert_eq!(made["agents"], json!([sage]));
    for nobody in ["nobody", channel.as_str()] {
        let code = app.code("agent.restore", json!({"id": nobody}));
        assert_eq!(code, "agent_not_found");
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn session_reopen() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let channel = app.channel(&[&sage]);
    let (_dir, code) = folders();
    let project = id(&app.folder(&channel, "Pond", &code));
    let session = json!({"project_id": project, "title": "Dig"});
    let open = app.call("session.create", session);
    let params = json!({"id": open["value"]["id"]});
    let closed_seq = "SELECT closed_seq FROM session";

    assert_eq!(app.call("session.reopen", params.clone()), open);
    for end in ["session.close", "session.archive"] {
        app.value(end, params.clone());
        assert_ne!(app.query(closed_seq), [["null"]]);
        let reopened = app.call("session.reopen", params.clone());
        assert_eq!(reopened["value"], open["value"]);
        assert_eq!(app.query(closed_seq), [["null"]]);
    }
    let kinds = [
        "session.closed",
        "session.reopened",
        "session.closed",
        "session.archived",
        "session.reopened",
    ];
    assert_eq!(kinds_since(&mut app, &open["seq"]), kinds);

    // Only where there is something to go on with.
    app.value("session.archive", params.clone());
    app.value("project.close", json!({"id": project}));
    let seq = app.call("session.get", params.clone())["seq"].clone();
    let code = app.code("session.reopen", params.clone());
    assert_eq!(code, "project_closed");
    assert_eq!(app.call("session.get", params.clone())["seq"], seq);
    app.value("project.reopen", json!({"id": project}));
    let state = app.value("session.get", params.clone())["state"].clone();
    assert_eq!(state, "archived", "a project does not reopen its sessions");
    let state = app.value("session.reopen", params)["state"].clone();
    assert_eq!(state, "open");
    let code = app.code("session.reopen", json!({"id": project}));
    assert_eq!(code, "session_not_found");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn project_reopen() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let channel = app.channel(&[&sage]);
    let (_dir, real) = folders();
    for made in ["pond/reeds", "lake", "hills"] {
        fs::create_dir_all(real.join(made)).expect("create");
    }
    let (pond, lake) = (real.join("pond"), real.join("lake"));
    let project = app.folder(&channel, "Pond", &pond);
    let params = json!({"id": project["id"]});
    let open = app.call("project.get", params.clone());
    assert_eq!(app.call("project.reopen", params.clone()), open);

    app.value("project.close", params.clone());
    let reopened = app.call("project.reopen", params.clone());
    assert_eq!(reopened["value"], project);
    let kinds = kinds_since(&mut app, &open["seq"]);
    assert_eq!(kinds, ["project.closed", "project.reopened"]);
    app.value("session.create", json!({"project_id": project["id"]}));

    let closed = app.call("project.close", params.clone());
    let mut refused = |why: &str| {
        assert_eq!(app.code("project.reopen", params.clone()), why);
        assert_eq!(app.call("project.get", params.clone()), closed);
    };
    // Gone, something else in its place, and a link to where it went.
    let away = real.join("away");
    fs::rename(&pond, &away).expect("rename");
    refused("folder_not_found");
    fs::write(&pond, "x").expect("write");
    refused("folder_not_a_folder");
    fs::remove_file(&pond).expect("remove");
    symlink(&away, &pond).expect("link");
    refused("folder_changed");
    fs::remove_file(&pond).expect("remove the link");
    fs::rename(&away, &pond).expect("rename");

    // The folder of another project went into this one, and then around it.
    // Each time a link was left where it had been.
    app.folder(&channel, "Lake", &lake);
    let mut refused = |why: &str| {
        assert_eq!(app.code("project.reopen", params.clone()), why);
        let now = app.value("project.get", params.clone());
        assert_eq!(now["state"], "closed");
    };
    fs::rename(&lake, pond.join("lake")).expect("rename");
    symlink(pond.join("lake"), &lake).expect("link");
    refused("folder_contains_workspace");
    fs::remove_file(&lake).expect("remove the link");
    symlink(&real, &lake).expect("link");
    refused("folder_in_workspace");
    fs::remove_file(&lake).expect("remove the link");
    fs::rename(pond.join("lake"), &lake).expect("rename");

    app.value("project.reopen", params.clone());
    app.value("project.close", params.clone());
    app.value("project.purge", params.clone());
    assert_eq!(app.code("project.reopen", params), "project_purged");
    let code = app.code("project.reopen", json!({"id": channel}));
    assert_eq!(code, "project_not_found");
    // The folder itself is free again.
    app.folder(&channel, "Pond", &pond);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// The place of a worktree is one that a folder project could not have.
#[test]
fn project_reopen_worktree() {
    let (_dir, real) = folders();
    let root = real.join("worktrees");
    let engine = start_with(temp_dir(), |command| {
        command.env(WORKTREES, &root);
    });
    let mut app = Follower::enter(&engine);
    let channel = app.channel(&[]);
    let repository = app.call("test.seed", json!({"texts": {}}));
    let mut params = folder_params(&channel, "tree", &real);
    params["workspace"] = json!({
        "kind": "worktree", "repository_id": repository, "setup": "skip",
    });
    let project = app.value("project.create", params);
    let params = json!({"id": project["id"]});
    app.value("project.close", params.clone());
    assert_eq!(app.value("project.reopen", params.clone()), project);
    app.value("project.close", params.clone());
    fs::rename(root.join("tree"), real.join("gone")).expect("rename");
    let code = app.code("project.reopen", params);
    assert_eq!(code, "folder_not_found");
}

/// One client wants a project back while another purges it. Whoever is first
/// decides, and nobody gets an open project without a folder.
#[test]
fn project_reopen_race() {
    let engine = start();
    let (mut one, mut two) = (Follower::enter(&engine), Follower::enter(&engine));
    let channel = one.channel(&[]);
    let (_dir, real) = folders();
    for round in 0..30 {
        let folder = real.join(round.to_string());
        fs::create_dir(&folder).expect("create");
        let project = one.folder(&channel, "Pond", &folder);
        let params = json!({"id": project["id"]});
        one.value("project.close", params.clone());
        let together = Barrier::new(2);
        let ask = |app: &mut Follower, method| {
            together.wait();
            app.ask(method, params.clone())["error"]["code"].clone()
        };
        let (reopened, purged) = thread::scope(|scope| {
            let other = scope.spawn(|| ask(&mut two, "project.purge"));
            let reopened = ask(&mut one, "project.reopen");
            (reopened, other.join().expect("no panic"))
        });
        let now = one.value("project.get", params);
        if reopened.is_null() {
            assert_eq!(purged, "project_open", "round {round}");
            assert_eq!(now["state"], "open");
            assert_eq!(now["workspace"]["path"], json!({"text": folder}));
        } else {
            assert_eq!(reopened, "project_purged", "round {round}");
            assert_eq!(purged, Value::Null);
            assert_eq!(now["state"], "closed");
        }
    }
}

#[test]
fn purge_persona() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (first, second, other) = (Canary::new(), Canary::new(), Canary::new());
    let (sage, fern, moss) = (app.agent("sage"), app.agent("fern"), app.agent("moss"));
    for (agent, persona) in [(&sage, &first), (&sage, &second), (&fern, &other)] {
        app.value("agent.update", json!({"id": agent, "persona": persona.0}));
    }
    let channel = app.channel(&[&sage, &fern]);
    let (_dir, code) = folders();
    let project = app.folder(&channel, "Pond", &code);
    let session = json!({"project_id": project["id"]});
    let before = app.value("session.create", session.clone());

    let params = json!({"id": sage});
    let purged = app.call("agent.purge_persona", params.clone());
    let finished = json!({"finished": true, "blocked_by": null});
    assert_eq!(purged["value"], finished);
    let data = engine.data_dir();
    assert_eq!(files_with(&data, &[&first, &second]), [""; 0]);
    assert!(!files_with(&data, &[&other]).is_empty());

    // It takes part as before, in old sessions and in new ones.
    let now = app.value("agent.get", params.clone());
    assert_eq!(now["persona"], "purged");
    assert_eq!(now["agent"]["handle"], json!({"text": "sage"}));
    let after = app.value("session.create", session);
    for session in [&before, &after] {
        let found = app.call("test.participants", json!({"id": session["id"]}));
        assert_eq!(found["agents"][0]["id"], json!(sage));
        assert_eq!(found["agents"][0]["persona"], "purged");
        assert_eq!(found["agents"][0]["model"], "claude-opus-5");
        assert_eq!(found["agents"][1]["persona"], json!({"text": other.0}));
    }

    // Once more is the same, and one without a persona has nothing to lose.
    let again = app.call("agent.purge_persona", params.clone());
    assert_eq!(again["value"], finished);
    let none = app.call("agent.purge_persona", json!({"id": moss}));
    assert_eq!(none, json!({"seq": again["seq"], "value": finished}));
    assert_eq!(
        app.value("agent.get", json!({"id": moss}))["persona"],
        Value::Null
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.value("agent.get", params.clone()), now);

    // It can have another, and one that was taken off goes as well.
    let third = Canary::new();
    let update = |persona: &str| json!({"id": sage, "persona": persona});
    let updated = app.value("agent.update", update(&third.0));
    assert_eq!(updated["persona"], json!({"text": third.0}));
    app.value("agent.update", update(""));
    app.value("agent.archive", params.clone());
    assert!(!files_with(&data, &[&third]).is_empty());
    app.value("agent.purge_persona", params.clone());
    assert_eq!(files_with(&data, &[&third]), [""; 0]);
    assert_eq!(app.value("agent.get", params)["persona"], Value::Null);
    let code = app.code("agent.purge_persona", json!({"id": channel}));
    assert_eq!(code, "agent_not_found");
}

#[test]
fn purge_about() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let finished = json!({"finished": true, "blocked_by": null});
    let nothing = app.call("profile.purge_about", json!({}));
    assert_eq!(nothing, json!({"seq": 0, "value": finished}));

    let [first, second, name] = [(); 3].map(|()| Canary::new());
    let sage = app.agent("sage");
    app.value("agent.update", json!({"id": sage, "persona": "Quiet."}));
    let channel = app.channel(&[&sage]);
    let (_dir, code) = folders();
    let project = app.folder(&channel, "Pond", &code);
    let session = json!({"project_id": project["id"]});
    let sessions = [&first, &second].map(|about| {
        let profile = json!({"name": name.0, "call_me": name.0, "about": about.0});
        app.value("profile.update", profile);
        app.value("session.create", session.clone())
    });

    // Every session that started with one of them has lost it.
    let purged = app.call("profile.purge_about", json!({}));
    assert_eq!(purged["value"], finished);
    let data = engine.data_dir();
    assert_eq!(files_with(&data, &[&first, &second]), [""; 0]);
    for session in &sessions {
        let found = app.call("test.participants", json!({"id": session["id"]}));
        assert_eq!(found["profile"], "purged");
        assert_eq!(found["profile_now"], "purged");
        assert_eq!(found["agents"][0]["persona"], json!({"text": "Quiet."}));
        let now = app.value("session.get", json!({"id": session["id"]}));
        assert_eq!(now, *session);
    }
    // The rest of the profile was not asked for.
    let profile = app.value("profile.get", json!({}));
    let text = json!({"text": name.0});
    let expected = json!({"name": text, "call_me": text, "about": "purged"});
    assert_eq!(profile, expected);
    let again = app.call("profile.purge_about", json!({}));
    assert_eq!(again, purged);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.value("profile.get", json!({})), expected);

    // Taking it off first hides it from the profile and not from the purge.
    let third = Canary::new();
    app.value("profile.update", json!({"about": third.0}));
    app.value("profile.update", json!({"about": ""}));
    assert!(!files_with(&data, &[&third]).is_empty());
    app.value("profile.purge_about", json!({}));
    assert_eq!(files_with(&data, &[&third]), [""; 0]);
    let profile = app.value("profile.get", json!({}));
    assert_eq!(profile["about"], Value::Null);
}

/// The same promise as for projects: not done is not called done.
#[test]
fn purge_texts_not_finished() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    app.value("agent.update", json!({"id": sage, "persona": "Quiet."}));
    app.value("profile.update", json!({"about": "Likes ponds."}));

    let mut other = Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg(engine.data_dir().join("goober.db"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("sqlite3 runs");
    let mut ask = other.stdin.take().expect("stdin");
    ask.write_all(b"BEGIN; SELECT count(*) FROM events;\n")
        .expect("writes");
    let mut lines = BufReader::new(other.stdout.take().expect("stdout"));
    lines.read_line(&mut String::new()).expect("reads");

    let purges = [
        ("agent.purge_persona", json!({"id": sage})),
        ("profile.purge_about", json!({})),
    ];
    for (method, params) in &purges {
        let purged = app.value(method, params.clone());
        let blocked = json!({"finished": false, "blocked_by": "database_in_use"});
        assert_eq!(purged, blocked, "{method}");
    }
    let persona = app.value("agent.get", json!({"id": sage}))["persona"].clone();
    assert_eq!(persona, "purged");
    drop(ask);
    assert!(other.wait().expect("ends").success());
    for (method, params) in purges {
        assert_eq!(app.value(method, params)["finished"], true, "{method}");
    }
}
