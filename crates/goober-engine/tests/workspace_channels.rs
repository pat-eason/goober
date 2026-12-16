//! Purging a channel, and agents that belong to one project.

mod common;
mod delivery;
mod workspace;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::Barrier;
use std::thread;

use common::{temp_dir, wait_for};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::worktrees::WORKTREES;
use workspace::{App, Canary, files_with, folder_params, folders, id, start, start_with};

fn the(id: &str) -> Value {
    json!({ "id": id })
}

#[test]
fn channel_purge() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let gone: [Canary; 4] = std::array::from_fn(|_| Canary::new());
    let [first, name, plants, purpose] = &gone;
    let made = json!({"name": first.0, "purpose": plants.0, "agents": [sage]});
    let channel = id(&app.value("channel.create", made));
    let update = json!({"id": channel, "name": name.0, "purpose": purpose.0});
    app.value("channel.update", update);
    let other = Canary::new();
    let update = json!({"name": other.0, "purpose": other.0});
    let neighbour = id(&app.value("channel.create", update));

    // Two projects in it, one of them purged, and something said in each.
    let (_dir, real) = folders();
    let stays: BTreeMap<_, _> = ["message", "thread title", "brief"]
        .map(|it| (it, Canary::new()))
        .into();
    let texts: BTreeMap<_, _> = stays.iter().map(|(name, it)| (*name, &it.0)).collect();
    let (pond, title) = (Canary::new(), Canary::new());
    let mut projects = Vec::new();
    for folder in ["a", "b"] {
        fs::create_dir(real.join(folder)).expect("create");
        let project = id(&app.folder(&channel, &pond.0, &real.join(folder)));
        let session = json!({"project_id": project, "title": title.0});
        let session = app.value("session.create", session);
        let mut seed = json!({"project": project, "session": session["id"], "texts": texts});
        // No two worktrees are in one place.
        for path in ["build path", "earlier build path"] {
            seed["texts"][path] = json!(format!("/{folder} {path}"));
        }
        app.call("test.seed", seed);
        projects.push(project);
    }

    // First out of the lists, and then without an open project.
    let refused = |app: &mut Follower, why: &str| {
        let before = app.call("channel.get", the(&channel));
        assert_eq!(app.code("channel.purge", the(&channel)), why);
        assert_eq!(app.call("channel.get", the(&channel)), before);
    };
    refused(&mut app, "channel_not_archived");
    app.value("channel.archive", the(&channel));
    refused(&mut app, "channel_in_use");
    app.value("project.close", the(&projects[0]));
    refused(&mut app, "channel_in_use");
    app.value("project.close", the(&projects[1]));
    app.value("project.purge", the(&projects[1]));

    // As if there had been a migration.
    let data = engine.data_dir();
    let copied = Command::new("/bin/cp")
        .args([data.join("goober.db"), data.join("goober.db.bak")])
        .status();
    assert!(copied.expect("cp runs").success());
    let gone: Vec<_> = gone.iter().collect();
    for canary in &gone {
        assert!(!files_with(&data, &[canary]).is_empty(), "{canary:?}");
    }
    let purged = app.call("channel.purge", the(&channel));
    // A title for each session and for one thread in each, and that of a review
    // in the project that was not purged.
    let said = json!({"titles": 5, "messages": 2, "briefs": 2});
    let expected = json!({
        "finished": true, "blocked_by": null, "kept": {"projects": 1, "said": said},
    });
    assert_eq!(purged["value"], expected);
    assert_eq!(files_with(&data, &gone), [""; 0]);
    for canary in stays.values().chain([&pond, &title, &other]) {
        assert!(!files_with(&data, &[canary]).is_empty(), "{canary:?}");
    }

    // Again: the same answer, and nothing new in the log.
    assert_eq!(app.call("channel.purge", the(&channel)), purged);
    let last = "SELECT kind, entity_id FROM events WHERE kind LIKE 'channel.%'
      ORDER BY seq DESC LIMIT 1";
    assert_eq!(
        app.query(last),
        [["channel.purged".to_owned(), channel.clone()]]
    );

    // It is where archived channels are, and says what happened to it.
    let left = app.value("channel.get", the(&channel));
    assert_eq!(
        (&left["name"], &left["purpose"]),
        (&json!("purged"), &json!("purged"))
    );
    assert_eq!(left["archived"], true);
    assert_eq!(left["agents"], json!([sage]));
    let listed = app.call("channel.list", json!({}));
    assert_eq!(listed["items"][0]["id"], json!(neighbour));
    assert_eq!(listed["items"].as_array().map(Vec::len), Some(1));
    let listed = app.call("channel.list", json!({"with_archived": true}));
    assert_eq!(listed["items"][0], left);

    // Nothing brings it back, and nothing goes into it. Out is fine.
    let named = json!({"id": channel, "name": "Garden"});
    assert_eq!(app.code("channel.update", named), "channel_purged");
    let said = json!({"id": channel, "purpose": "Plants"});
    assert_eq!(app.code("channel.update", said), "channel_purged");
    assert_eq!(app.code("channel.restore", the(&channel)), "channel_purged");
    assert_eq!(app.value("channel.archive", the(&channel)), left);
    fs::create_dir(real.join("c")).expect("create");
    let into = folder_params(&channel, "Pond", &real.join("c"));
    assert_eq!(app.code("project.create", into), "channel_archived");
    let out = json!({"id": projects[0], "channel_id": neighbour});
    app.value("project.move", out);
    app.value("project.reopen", the(&projects[0]));
    let back = json!({"id": projects[0], "channel_id": channel});
    assert_eq!(app.code("project.move", back), "channel_archived");
    let kept = app.value("channel.purge", the(&channel))["kept"].clone();
    let said = json!({"titles": 2, "messages": 1, "briefs": 1});
    assert_eq!(kept, json!({"projects": 0, "said": said}));

    assert_eq!(app.code("channel.purge", the(&sage)), "channel_not_found");
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.value("channel.get", the(&channel)), left);
}

/// A name or purpose that was cleared or never there is no reason to fail, and
/// a project that was reopened in there is none to keep quiet about the purge.
#[test]
fn channel_purge_again() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let purpose = Canary::new();
    let made = json!({"name": "Garden", "purpose": purpose.0});
    let channel = id(&app.value("channel.create", made));
    app.value("channel.update", json!({"id": channel, "purpose": ""}));
    let (_dir, real) = folders();
    let project = id(&app.folder(&channel, "Pond", &real));
    app.value("project.close", the(&project));
    app.value("channel.archive", the(&channel));
    assert_eq!(app.value("channel.purge", the(&channel))["finished"], true);
    assert_eq!(files_with(&engine.data_dir(), &[&purpose]), [""; 0]);
    let left = app.value("channel.get", the(&channel));
    assert_eq!(left["purpose"], Value::Null);

    app.value("project.reopen", the(&project));
    let again = app.value("channel.purge", the(&channel));
    assert_eq!(again["finished"], true);
    assert_eq!(again["kept"]["projects"], 1);
}

/// Another program is reading the database. Not done is not called done.
#[test]
fn channel_purge_not_finished() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let name = Canary::new();
    let channel = id(&app.value("channel.create", json!({"name": name.0})));
    app.value("channel.archive", the(&channel));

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

    let purged = app.value("channel.purge", the(&channel));
    assert_eq!(purged["finished"], false);
    assert_eq!(purged["blocked_by"], "database_in_use");
    assert_eq!(app.value("channel.get", the(&channel))["name"], "purged");
    drop(ask);
    assert!(other.wait().expect("ends").success());
    assert_eq!(app.value("channel.purge", the(&channel))["finished"], true);
    assert_eq!(files_with(&engine.data_dir(), &[&name]), [""; 0]);
}

/// One client wants the channel back while another purges it. It is never both.
#[test]
fn channel_purge_race() {
    let engine = start();
    let (mut one, mut two) = (Follower::enter(&engine), Follower::enter(&engine));
    for round in 0..30 {
        let channel = one.channel(&[]);
        one.value("channel.archive", the(&channel));
        let together = Barrier::new(2);
        let ask = |app: &mut Follower, method| {
            together.wait();
            app.ask(method, the(&channel))["error"]["code"].clone()
        };
        let (restored, purged) = thread::scope(|scope| {
            let other = scope.spawn(|| ask(&mut two, "channel.purge"));
            let restored = ask(&mut one, "channel.restore");
            (restored, other.join().expect("no panic"))
        });
        let now = one.value("channel.get", the(&channel));
        if restored.is_null() {
            assert_eq!(purged, "channel_not_archived", "round {round}");
            assert_eq!(
                (&now["archived"], &now["name"]),
                (&json!(false), &json!({"text": "Garden"}))
            );
        } else {
            assert_eq!(restored, "channel_purged", "round {round}");
            assert_eq!(purged, Value::Null);
            assert_eq!(
                (&now["archived"], &now["name"]),
                (&json!(true), &json!("purged"))
            );
        }
    }
}

#[test]
fn project_agents() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let [sage, fern, moss, reed, kelp] =
        ["sage", "fern", "moss", "reed", "kelp"].map(|handle| app.agent(handle));
    let garden = app.channel(&[&fern, &sage]);
    let (_dir, real) = folders();
    for folder in ["pond", "lake"] {
        fs::create_dir(real.join(folder)).expect("create");
    }
    let made = app.folder(&garden, "Pond", &real.join("pond"));
    assert_eq!(made["agents"], json!([]));
    let project = id(&made);
    let lake = id(&app.folder(&garden, "Lake", &real.join("lake")));
    let set = |agents: &[&String]| json!({"id": project, "agents": agents});

    // In the order asked for, which is not the one they were made in. One of
    // them is in the channel as well.
    let mut expected = made.clone();
    expected["agents"] = json!([reed, moss, sage]);
    let changed = app.call("project.set_agents", set(&[&reed, &moss, &sage]));
    assert_eq!(changed["value"], expected);
    let event =
        "SELECT kind, json_extract(payload, '$.data') FROM events ORDER BY seq DESC LIMIT 1";
    let event = app.query(event).remove(0);
    assert_eq!(event[0], "project.agents_set");
    let data: Value = serde_json::from_str(&event[1]).expect("JSON");
    let said = json!({"agent_ids": [reed, moss, sage], "previous_agent_ids": []});
    assert_eq!(data, said);
    assert_eq!(
        app.call("project.set_agents", set(&[&reed, &moss, &sage])),
        changed
    );
    assert_eq!(app.value("project.get", the(&project)), expected);
    let listed = app.call("project.list", json!({}));
    assert_eq!(listed["items"][0], expected);
    assert_eq!(
        listed["items"][1]["agents"],
        json!([]),
        "only in one project"
    );

    // Those of the channel first, then its own, and nobody twice.
    let session = |app: &mut Follower, project: &str| {
        let made = app.value("session.create", json!({"project_id": project}));
        (made["agents"].clone(), made["lead"].clone())
    };
    let all = (json!([fern, sage, reed, moss]), json!(fern));
    assert_eq!(session(&mut app, &project), all);
    assert_eq!(session(&mut app, &lake), (json!([fern, sage]), json!(fern)));
    // The order is the same after a rebuild.
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.value("project.get", the(&project)), expected);
    assert_eq!(session(&mut app, &project), all);

    let seq = app.call("project.get", the(&project))["seq"].clone();
    let nobody = "nobody".to_owned();
    for (agents, why) in [
        (vec![&reed, &reed], "agent_twice"),
        (vec![&nobody], "agent_not_found"),
        (vec![&garden], "agent_not_found"),
        (vec![&reed; 17], "too_many_agents"),
    ] {
        assert_eq!(app.code("project.set_agents", set(&agents)), why);
    }
    let lead = json!({"id": project, "agents": [reed], "lead": reed});
    assert_eq!(app.code("project.set_agents", lead), "bad_params");
    let params = json!({"id": garden, "agents": [reed]});
    assert_eq!(app.code("project.set_agents", params), "project_not_found");
    assert_eq!(app.call("project.get", the(&project))["seq"], seq);

    // An archived one keeps its place and is offered to nobody. It can stay
    // when the list is set, but not come in.
    app.value("agent.archive", the(&reed));
    app.value("agent.archive", the(&kelp));
    assert_eq!(app.value("project.get", the(&project)), expected);
    assert_eq!(session(&mut app, &project).0, json!([fern, sage, moss]));
    let code = app.code("project.set_agents", set(&[&reed, &kelp]));
    assert_eq!(code, "agent_archived");
    let changed = app.value("project.set_agents", set(&[&moss, &reed]));
    assert_eq!(changed["agents"], json!([moss, reed]));
    app.value("agent.restore", the(&reed));
    assert_eq!(
        session(&mut app, &project).0,
        json!([fern, sage, moss, reed])
    );

    // They go with the project, and the channel's do not.
    let forest = app.channel(&[&reed]);
    let moved = app.value("project.move", json!({"id": project, "channel_id": forest}));
    assert_eq!(moved["agents"], json!([moss, reed]));
    assert_eq!(
        session(&mut app, &project),
        (json!([reed, moss]), json!(reed))
    );
    // In a channel without any they are enough.
    let empty = app.channel(&[]);
    app.value("project.move", json!({"id": project, "channel_id": empty}));
    assert_eq!(
        session(&mut app, &project),
        (json!([moss, reed]), json!(moss))
    );

    // Closing keeps them and fixes the list, and reopening has them again.
    let closed = app.value("project.close", the(&project));
    assert_eq!(closed["agents"], json!([moss, reed]));
    assert_eq!(app.code("project.set_agents", set(&[])), "project_closed");
    let open = app.value("project.reopen", the(&project));
    assert_eq!(open["agents"], json!([moss, reed]));
    // A purge is about text, and these are ids.
    app.value("project.close", the(&project));
    app.value("project.purge", the(&project));
    let purged = app.value("project.get", the(&project));
    assert_eq!(purged["agents"], json!([moss, reed]));
    // To nobody is a list too.
    let params = json!({"id": lake, "agents": [moss]});
    app.value("project.set_agents", params);
    let none = app.value("project.set_agents", json!({"id": lake, "agents": []}));
    assert_eq!(none["agents"], json!([]));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Agents are given to a project while its worktree is being made, and then
/// that fails. Nothing is left of it all the same.
#[test]
fn project_agents_of_one_taken_back() {
    let (_dir, real) = folders();
    let root = real.join("worktrees");
    fs::create_dir(&root).expect("create");
    let engine = start_with(temp_dir(), |command| {
        command.env(WORKTREES, &root);
    });
    let (mut one, mut two) = (Follower::enter(&engine), Follower::enter(&engine));
    let sage = one.agent("sage");
    let channel = one.channel(&[]);
    let mut params = folder_params(&channel, "tree", &real);
    params["workspace"] = json!({
        "kind": "worktree", "setup": "skip", "branch": "slow",
        "repository_id": one.call("test.seed", json!({"texts": {}})),
    });
    let making = one.send("project.create", params);
    let project = wait_for("the project", || {
        let listed = two.call("project.list", json!({}));
        listed["items"].get(0).map(id)
    });
    let agents = json!({"id": project, "agents": [sage]});
    let changed = two.value("project.set_agents", agents);
    assert_eq!(changed["workspace"]["state"], "creating");
    fs::write(root.join("go"), "").expect("write");
    assert_eq!(one.answer(making)["error"]["code"], "branch_exists");
    assert_eq!(two.code("project.get", the(&project)), "project_not_found");
    let left = "SELECT (SELECT count(*) FROM project), (SELECT count(*) FROM project_agent)";
    assert_eq!(two.query(left), [["0", "0"]]);
}

/// More than fit into a session: the channel's go first.
#[test]
fn project_agents_beyond_a_session() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let agents: Vec<_> = (0..20)
        .map(|it| app.agent(&format!("agent-{it}")))
        .collect();
    let (channel, own) = agents.split_at(10);
    let channel: Vec<_> = channel.iter().map(String::as_str).collect();
    let channel = app.channel(&channel);
    let (_dir, real) = folders();
    let project = id(&app.folder(&channel, "Pond", &real));
    app.value("project.set_agents", json!({"id": project, "agents": own}));
    let made = app.value("session.create", json!({"project_id": project}));
    assert_eq!(made["agents"], json!(agents[..16]));
    // Whoever wants others says so.
    let chosen = json!({"project_id": project, "agents": own});
    assert_eq!(app.value("session.create", chosen)["agents"], json!(own));
}
