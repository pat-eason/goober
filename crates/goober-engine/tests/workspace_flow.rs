//! The workspace service over the real socket: making things, listing them, and
//! following what happens to them.

mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use delivery::Follower;
use serde_json::{Value, json};
use workspace::{App, folder_params, folders, id, start};

fn text(value: &Value) -> &str {
    value["text"].as_str().expect("text")
}

#[test]
fn workspace_flow() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (_dir, code) = folders();

    // Nobody has said anything yet.
    let nothing = json!({"seq": 0, "value": {"name": null, "call_me": null, "about": null}});
    assert_eq!(app.call("profile.get", json!({})), nothing);
    let about = "Likes short answers.\n\n  Uses tabs.\n";
    let profile = app.value(
        "profile.update",
        json!({"name": " Sam Example ", "call_me": "Sam", "about": about}),
    );
    assert_eq!(text(&profile["name"]), "Sam Example");
    assert_eq!(text(&profile["about"]), about);
    assert_eq!(app.value("profile.get", json!({})), profile);

    let sage = app.value(
        "agent.create",
        json!({
            "handle": "sage", "name": "Sage", "provider": "anthropic", "model": "claude-opus-5",
            "persona": "Asks first.",
        }),
    );
    assert_eq!(text(&sage["persona"]), "Asks first.");
    let sage = id(&sage["agent"]);
    let fern = app.agent("fern");
    let agents = app.call("agent.list", json!({}));
    let handles = agents["items"].as_array().expect("agents").iter();
    let handles: Vec<_> = handles.map(|agent| text(&agent["handle"])).collect();
    assert_eq!(handles, ["sage", "fern"]);
    assert_eq!(agents["next"], Value::Null);

    let channel = app.value(
        "channel.create",
        json!({"name": "Garden", "purpose": "Plants", "agents": [sage, fern]}),
    );
    assert_eq!(channel["agents"], json!([sage, fern]));
    assert_eq!(channel["lead"], json!(sage));
    assert_eq!(channel["color"], "rose");
    let channels = app.call("channel.list", json!({}));
    assert_eq!(channels["items"], json!([channel]));

    let project = app.folder(&id(&channel), "Pond", &code);
    assert_eq!(project["workspace"]["kind"], "folder");
    assert_eq!(project["workspace"]["state"], "ready");
    assert_eq!(
        text(&project["workspace"]["path"]),
        code.to_str().expect("text")
    );
    assert_eq!(project["workspace"]["branch"], Value::Null);
    let projects = app.call("project.list", json!({"channel_id": channel["id"]}));
    assert_eq!(projects["items"], json!([project]));

    let made = app.call(
        "session.create",
        json!({"project_id": project["id"], "title": "Dig it"}),
    );
    let session = &made["value"];
    assert_eq!(session["agents"], json!([sage, fern]));
    assert_eq!(session["lead"], json!(sage));
    assert_eq!(session["state"], "open");
    let sessions = app.call("session.list", json!({"project_id": project["id"]}));
    assert_eq!(sessions["items"], json!([session]));
    assert_eq!(sessions["seq"], made["seq"]);

    // One by one they look the same.
    for (method, item) in [
        ("channel.get", &channel),
        ("project.get", &project),
        ("session.get", session),
    ] {
        assert_eq!(app.value(method, json!({"id": item["id"]})), *item);
    }
    // And all of it can be rebuilt from the log.
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn workspace_resume() {
    let engine = start();
    let mut writer = Follower::enter(&engine);
    let mut client = Follower::enter(&engine);
    let channels = client.call("channel.list", json!({}));
    let seen = client.subscribe(channels["seq"].as_u64().expect("a number"));
    let first = writer.channel(&[]);
    let event = client.next();
    assert_eq!(event["kind"], "channel.created");
    assert_eq!(event["entity_id"], json!(first));
    let last = event["seq"].as_u64().expect("a number");
    assert_eq!(last, seen + 1);
    drop(client);

    // All of this happens while the client is away.
    let sage = writer.agent("sage");
    let channel = writer.channel(&[&sage]);
    let (_dir, code) = folders();
    let project = writer.folder(&channel, "Pond", &code);
    let session = writer.value("session.create", json!({"project_id": project["id"]}));
    writer.value("session.archive", json!({"id": session["id"]}));
    writer.value(
        "project.rename",
        json!({"id": project["id"], "name": "Lake"}),
    );

    let mut client = Follower::enter(&engine);
    let newest = client.subscribe(last);
    let events: Vec<_> = (last..newest).map(|_| client.next()).collect();
    let kinds: Vec<_> = events.iter().map(|event| event["kind"].as_str()).collect();
    let expected = [
        "agent.created",
        "channel.created",
        "project.created",
        "workspace.created",
        "session.created",
        // For the ledger every session has an end, also one that is put away
        // without being closed first.
        "session.closed",
        "session.archived",
        "project.renamed",
    ];
    assert_eq!(kinds, expected.map(Some));
    let numbers: Vec<_> = events.iter().map(|event| event["seq"].as_u64()).collect();
    assert_eq!(numbers, (last + 1..=newest).map(Some).collect::<Vec<_>>());
    assert!(events.iter().all(|event| event["actor"] == "user"));
    assert_eq!(events[4]["entity_id"], session["id"]);
    assert_eq!(events[4]["data"]["project_id"], project["id"]);
    assert_eq!(client.pushed_so_far(), Vec::<Value>::new());
}

/// A client that reads a list and follows from its `seq` knows every item, and
/// is told of none that it has, however the writes fall around the reading.
#[test]
fn workspace_snapshot_seq() {
    const ROUNDS: usize = 300;
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let channel = app.channel(&[&sage]);
    let (_dir, code) = folders();
    let project = id(&app.folder(&channel, "Pond", &code));
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        let _stop = Stop(&stop);
        for _ in 0..2 {
            scope.spawn(|| {
                let mut writer = Follower::enter(&engine);
                while !stop.load(Ordering::Relaxed) {
                    let session = writer.value("session.create", json!({"project_id": project}));
                    writer.value("session.close", json!({"id": session["id"]}));
                }
            });
        }
        // The state of the newest sessions, and of one that is watched closely.
        for round in 0..ROUNDS {
            let mut client = Follower::enter(&engine);
            let page = client.call("session.list", json!({"project_id": project, "limit": 50}));
            let since = page["seq"].as_u64().expect("a number");
            let mut open = BTreeSet::new();
            let mut known = BTreeSet::new();
            for item in page["items"].as_array().expect("items") {
                known.insert(id(item));
                if item["state"] == "open" {
                    open.insert(id(item));
                }
            }
            let newest = client.subscribe(since);
            for _ in since..newest {
                let event = client.next();
                let about = event["entity_id"].as_str().expect("an id").to_owned();
                match event["kind"].as_str().expect("a kind") {
                    "session.created" => {
                        assert!(known.insert(about.clone()), "round {round}: told twice");
                        open.insert(about);
                    }
                    "session.closed" => {
                        assert!(open.remove(&about), "round {round}: missed or told twice");
                    }
                    other => panic!("{other}"),
                }
            }
            // Two writers, each with at most one session open at any moment.
            assert!(open.len() <= 2, "round {round}: {open:?}");
        }
    });
}

#[test]
fn workspace_pages() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let channel = app.channel(&[&sage]);
    let (_dir, code) = folders();
    let project = id(&app.folder(&channel, "Pond", &code));
    let made: Vec<_> = (0..7)
        .map(|_| id(&app.value("session.create", json!({"project_id": project}))))
        .collect();
    let mut all = |method: &str, limit: u64| {
        let (mut items, mut after, mut pages) = (Vec::new(), None, 0);
        loop {
            let mut params = json!({"limit": limit});
            if let Some(after) = after {
                params["after"] = json!(after);
            }
            let page = app.call(method, params);
            let found = page["items"].as_array().expect("items");
            assert!(found.len() as u64 <= limit.max(1));
            items.extend(found.iter().map(id));
            pages += 1;
            after = page["next"].as_u64();
            if after.is_none() {
                return (items, pages);
            }
        }
    };
    let newest_first: Vec<_> = made.iter().rev().cloned().collect();
    assert_eq!(all("session.list", 3), (newest_first.clone(), 3));
    assert_eq!(all("session.list", 7), (newest_first.clone(), 1));
    assert_eq!(all("session.list", 0), (newest_first, 7));
    assert_eq!(all("project.list", 1), (vec![project], 1));
    assert_eq!(all("channel.list", 1), (vec![channel], 1));
    assert_eq!(all("agent.list", 1), (vec![sage], 1));
}

#[test]
fn workspace_sessions() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (sage, fern, moss) = (app.agent("sage"), app.agent("fern"), app.agent("moss"));
    let channel = app.value(
        "channel.create",
        json!({"name": "Garden", "agents": [sage, fern, moss], "lead": fern}),
    );
    let (_dir, code) = folders();
    let project = id(&app.folder(&id(&channel), "Pond", &code));
    let mut make = |more: Value| {
        let mut params = json!({"project_id": project});
        for (name, value) in more.as_object().expect("an object") {
            params[name] = value.clone();
        }
        let answer = app.ask("session.create", params);
        (
            answer["result"]["value"].clone(),
            answer["error"]["code"].clone(),
        )
    };

    // The channel decides, unless the request does.
    let (usual, _) = make(json!({}));
    assert_eq!(usual["agents"], json!([sage, fern, moss]));
    assert_eq!(usual["lead"], json!(fern));
    assert_eq!(usual["title"], Value::Null);
    let (chosen, _) = make(json!({"agents": [moss, sage]}));
    assert_eq!(chosen["agents"], json!([moss, sage]));
    assert_eq!(chosen["lead"], json!(moss));
    let (chosen, _) = make(json!({"agents": [moss, sage], "lead": sage}));
    assert_eq!(chosen["lead"], json!(sage));
    for (params, why) in [
        (
            json!({"agents": [moss], "lead": sage}),
            "lead_not_in_agents",
        ),
        (json!({"agents": [moss, moss]}), "agent_twice"),
        (json!({"agents": ["nobody"]}), "agent_not_found"),
        (json!({"agents": [project]}), "agent_not_found"),
        (json!({"agents": [], "lead": sage}), "lead_not_in_agents"),
    ] {
        assert_eq!(make(params.clone()).1, why, "{params}");
    }

    // Nobody has to take part, if the request says so. Then nobody answers, and
    // somebody can join later.
    let (alone, _) = make(json!({"agents": [], "title": "Dig"}));
    assert_eq!(alone["agents"], json!([]));
    assert_eq!(alone["lead"], Value::Null);
    let off = json!({"burst_ask": "off", "daily_stop": "off"});
    app.call("limits.set", off);
    let said = json!({"session_id": id(&alone), "text": "Hello?"});
    assert_eq!(app.code("session.send_message", said), "nobody_to_answer");
    let joins = json!({"session_id": id(&alone), "agent_id": moss});
    let joined = app.value("session.add_agent", joins);
    assert_eq!(joined["session"]["agents"], json!([moss]));

    // An archived agent joins nothing new and leaves nothing it is in.
    app.value("agent.archive", json!({"id": fern}));
    let made = app.value("session.create", json!({"project_id": project}));
    assert_eq!(made["agents"], json!([sage, moss]));
    assert_eq!(made["lead"], json!(sage));
    let before = app.value("session.get", json!({"id": usual["id"]}));
    assert_eq!(before["agents"], json!([sage, fern, moss]));
    let with_fern = json!({"project_id": project, "agents": [fern]});
    assert_eq!(app.code("session.create", with_fern), "agent_archived");
    let keep = json!({"id": channel["id"], "agents": [fern, sage]});
    let kept = app.value("channel.set_agents", keep.clone());
    assert_eq!(kept["agents"], json!([fern, sage]));
    assert_eq!(kept["lead"], json!(fern));
    let out = json!({"id": channel["id"], "agents": [sage], "lead": sage});
    app.value("channel.set_agents", out);
    assert_eq!(app.code("channel.set_agents", keep), "agent_archived");

    // Names, and the ways to an end.
    let session = id(&usual);
    let rename = |title: &str| json!({"id": session, "title": title});
    let renamed = app.value("session.rename", rename(" Dig "));
    assert_eq!(text(&renamed["title"]), "Dig");
    let untitled = app.value("session.rename", rename(""));
    assert_eq!(untitled["title"], Value::Null);
    let closed = app.call("session.close", json!({"id": session}));
    assert_eq!(closed["value"]["state"], "closed");
    // Once is enough: nothing is written the second time.
    assert_eq!(app.call("session.close", json!({"id": session})), closed);
    let archived = app.call("session.archive", json!({"id": session}));
    assert_eq!(archived["value"]["state"], "archived");
    assert_eq!(app.call("session.close", json!({"id": session})), archived);
    assert_eq!(
        app.call("session.archive", json!({"id": session})),
        archived
    );

    // Not in a project that is closed, or is none.
    app.value("project.close", json!({"id": project}));
    let params = json!({"project_id": project});
    assert_eq!(app.code("session.create", params), "project_closed");
    let params = json!({"project_id": session});
    assert_eq!(app.code("session.create", params), "project_not_found");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// What the chat service is told about a session.
#[test]
fn workspace_participants() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.value("profile.update", json!({"about": "before"}));
    let (sage, fern) = (app.agent("sage"), app.agent("fern"));
    let persona = json!({"id": fern, "persona": "Quiet."});
    app.value("agent.update", persona);
    let channel = app.channel(&[&fern, &sage]);
    let (_dir, code) = folders();
    let project = app.folder(&channel, "Pond", &code);
    let session = app.value("session.create", json!({"project_id": project["id"]}));
    app.value("profile.update", json!({"about": "after"}));
    app.value("agent.archive", json!({"id": sage}));

    let found = app.call("test.participants", json!({"id": session["id"]}));
    assert_eq!(text(&found["profile"]), "before");
    assert_eq!(text(&found["profile_now"]), "after");
    assert_eq!(found["state"], "open");
    assert_eq!(found["lead"], json!(fern));
    let agent = |id: &str, handle: &str, persona: Value, archived: bool| {
        json!({
            "id": id, "handle": {"text": handle}, "provider": "anthropic",
            "model": "claude-opus-5", "persona": persona, "archived": archived,
        })
    };
    let expected = json!([
        agent(&fern, "fern", json!({"text": "Quiet."}), false),
        agent(&sage, "sage", Value::Null, true),
    ]);
    assert_eq!(found["agents"], expected);
    // Not a session.
    let nobody = app.call("test.participants", json!({"id": project["id"]}));
    assert_eq!(nobody, Value::Null);
}

#[test]
fn workspace_limits() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let channel = app.channel(&[&sage]);
    let (_dir, code) = folders();
    let project = id(&app.folder(&channel, "Pond", &code));
    let session = id(&app.value("session.create", json!({"project_id": project})));
    let seq = app.call("profile.get", json!({}))["seq"].clone();

    let long = |length: usize| "\u{e9}".repeat(length);
    let agent = |field: &str, value: Value| {
        let mut params = json!({
            "handle": "fern", "name": "Fern", "provider": "openai", "model": "gpt-5",
        });
        params[field] = value;
        ("agent.create", params)
    };
    let crowd: Vec<_> = (0..17).map(|_| sage.clone()).collect();
    let mut in_a_bad_folder = folder_params(&channel, "Pond", &code);
    in_a_bad_folder["workspace"]["path"] = json!(format!("/{}", "x/".repeat(600)));
    for ((method, params), why) in [
        (agent("name", json!(long(101))), "text_too_long"),
        (agent("name", json!(" \n")), "name_empty"),
        (agent("name", json!("a\u{202e}b")), "name_characters"),
        (agent("persona", json!(long(20_001))), "text_too_long"),
        (agent("provider", json!("acme")), "provider_unknown"),
        (agent("model", json!("sk-not-a-model")), "model_invalid"),
        (agent("model", json!("")), "model_invalid"),
        (agent("color", json!("rose")), "bad_params"),
        (agent("name", json!(7)), "bad_params"),
        (
            ("profile.update", json!({"about": long(10_001)})),
            "text_too_long",
        ),
        (
            ("profile.update", json!({"call_me": "a\nb"})),
            "name_characters",
        ),
        (
            ("channel.create", json!({"name": long(101)})),
            "text_too_long",
        ),
        (
            ("channel.create", json!({"name": "x", "purpose": long(501)})),
            "text_too_long",
        ),
        (
            ("channel.create", json!({"name": "x", "agents": crowd})),
            "too_many_agents",
        ),
        (
            (
                "channel.set_agents",
                json!({"id": channel, "agents": crowd}),
            ),
            "too_many_agents",
        ),
        (
            (
                "session.create",
                json!({"project_id": project, "agents": crowd}),
            ),
            "too_many_agents",
        ),
        (
            ("session.rename", json!({"id": session, "title": long(201)})),
            "text_too_long",
        ),
        (
            ("project.rename", json!({"id": project, "name": long(101)})),
            "text_too_long",
        ),
        (("project.create", in_a_bad_folder), "folder_path_too_long"),
    ] {
        assert_eq!(app.code(method, params.clone()), why, "{method}");
    }
    // None of that left anything.
    assert_eq!(app.call("profile.get", json!({}))["seq"], seq);

    // As much as is allowed, and as it was given.
    let persona = format!("{}\n\t\u{200b} ", long(19_996));
    let made = app.value("agent.create", agent("persona", json!(persona)).1);
    assert_eq!(text(&made["persona"]), persona);
}
