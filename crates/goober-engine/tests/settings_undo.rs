//! Taking changes back, and deleting what somebody wrote into a setting.

mod common;
mod delivery;
mod workspace;

use std::sync::Barrier;
use std::thread;

use common::temp_dir;
use delivery::Follower;
use goober_engine::settings::RIGHT_AWAY_CHANGES;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, start, start_with};

/// Returns the id of the change.
fn set(app: &mut Follower, key: &str, value: Value) -> String {
    let done = app.value("settings.set", json!({"key": key, "value": value}));
    assert_eq!(done["values"][key], value);
    done["change_ids"][0].as_str().expect("a change").to_owned()
}

fn get(app: &mut Follower, key: &str) -> Value {
    app.value("settings.get", json!({"keys": [key]}))[key].take()
}

fn undo(app: &mut Follower, change: &str) -> Value {
    app.call("settings.undo", json!({"change_id": change}))
}

fn undo_refused(app: &mut Follower, change: &str) -> String {
    app.code("settings.undo", json!({"change_id": change}))
}

fn newest(app: &mut Follower) -> Value {
    app.call("settings.get", json!({"keys": []}))["seq"].take()
}

/// What the user wrote to the assistant.
fn said(app: &mut Follower) -> Value {
    app.call("test.said", json!({"author": "user", "to": "assistant"}))
}

/// The assistant changes something at once. Returns the whole answer.
fn tool(app: &mut Follower, message: &Value, what: Value) -> Value {
    let mut params = what;
    params["actor"] = json!("assistant");
    params["message"] = message.clone();
    app.ask("test.tool", params)
}

fn one(key: &str, value: Value) -> Value {
    json!({"set": [{"key": key, "value": value}]})
}

#[test]
fn settings_undo() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let plum = set(&mut app, "look.palette", json!("plum"));
    let undone = undo(&mut app, &plum);
    assert_eq!(undone["value"]["values"]["look.palette"], "charcoal");
    assert_eq!(undone["value"]["change_ids"], json!([]));
    let marked = app.query("SELECT undone_seq, actor FROM setting_change");
    assert_eq!(marked, [[undone["seq"].to_string(), "user".to_owned()]]);
    assert_eq!(app.query("SELECT * FROM setting"), [[""; 0]; 0]);

    // A second time changes nothing, also once it is something else.
    assert_eq!(undo(&mut app, &plum), undone);
    let paper = set(&mut app, "look.palette", json!("paper"));
    let seq = newest(&mut app);
    let again = undo(&mut app, &plum);
    assert_eq!(again["value"]["values"]["look.palette"], "paper");
    assert_eq!(again["seq"], seq);

    // Two changes of one setting come back one after the other, in the order
    // in which they can.
    let spruce = set(&mut app, "look.palette", json!("spruce"));
    assert_eq!(undo_refused(&mut app, &paper), "setting_changed_since");
    assert_eq!(get(&mut app, "look.palette"), "spruce");
    undo(&mut app, &spruce);
    assert_eq!(get(&mut app, "look.palette"), "paper");
    undo(&mut app, &paper);
    assert_eq!(get(&mut app, "look.palette"), "charcoal");

    // The value is what the first one made it, but the user chose it again.
    let first = set(&mut app, "look.palette", json!("plum"));
    set(&mut app, "look.palette", json!("paper"));
    let last = set(&mut app, "look.palette", json!("plum"));
    assert_eq!(undo_refused(&mut app, &first), "setting_changed_since");
    assert_eq!(get(&mut app, "look.palette"), "plum");
    undo(&mut app, &last);
    // Another setting is nobody's business here.
    let size = set(&mut app, "look.size", json!(16));
    set(&mut app, "look.space", json!("roomy"));
    undo(&mut app, &size);

    // Text comes back as it was, without a second copy of it.
    let manner = "Short.\n\nNo jokes.";
    set(&mut app, "assistant.manner", json!(manner));
    let empty = set(&mut app, "assistant.manner", json!(""));
    assert_eq!(get(&mut app, "assistant.manner"), "");
    let texts = "SELECT count(*) FROM content WHERE kind = 'setting'";
    let before = app.query(texts);
    undo(&mut app, &empty);
    assert_eq!(get(&mut app, "assistant.manner"), manner);
    assert_eq!(app.query(texts), before);

    // Not every change has a way back.
    let done = set(&mut app, "onboarding.done", json!(true));
    let own = json!({"actor": "user", "key": "mcp.enabled", "value": true});
    let own = app.call("test.set_own", own);
    for change in [done.as_str(), own[0].as_str().expect("a change")] {
        assert_eq!(undo_refused(&mut app, change), "setting_not_undoable");
    }
    assert_eq!(get(&mut app, "onboarding.done"), true);
    assert_eq!(get(&mut app, "mcp.enabled"), true);
    for nothing in ["nothing", "01J00000000000000000000000"] {
        assert_eq!(undo_refused(&mut app, nothing), "setting_change_not_found");
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn back_to_the_standard_look() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let standard = app.value("settings.get", json!({}));
    // Where nothing can be read any more.
    set(&mut app, "look.own_base", json!("#ffffff"));
    set(&mut app, "look.own_track", json!("#ffffff"));
    set(&mut app, "look.palette", json!("own"));
    set(&mut app, "look.size", json!(18));
    set(&mut app, "look.home_scene", json!("none"));
    set(&mut app, "look.home_animate", json!(false));
    // Not part of it.
    set(&mut app, "notify.sound", json!(true));
    let before = app.value("settings.get", json!({}));

    let reset = app.call("settings.reset", json!({"group": "look"}));
    let changes = reset["value"]["change_ids"]
        .as_array()
        .expect("ids")
        .clone();
    assert_eq!(changes.len(), 6);
    let mut expected = standard.clone();
    expected["notify.sound"] = json!(true);
    assert_eq!(app.value("settings.get", json!({})), expected);
    let again = app.call("settings.reset", json!({"group": "look"}));
    assert_eq!(again["seq"], reset["seq"]);
    for change in &changes {
        undo(&mut app, change.as_str().expect("an id"));
    }
    assert_eq!(app.value("settings.get", json!({})), before);
    let code = app.code("settings.reset", json!({"group": "everything"}));
    assert_eq!(code, "bad_params");
}

#[test]
fn undo_all_of_one_message() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    set(&mut app, "look.size", json!(16));
    let before = app.value("settings.get", json!({}));
    let message = said(&mut app);
    // Twice the same setting, and the sound.
    for (key, value) in [
        ("look.size", json!(17)),
        ("look.size", json!(18)),
        ("notify.sound", json!(true)),
    ] {
        let done = tool(&mut app, &message, one(key, value.clone()));
        assert_eq!(done["result"]["values"][key], value, "{done}");
    }
    // No fourth one, not even after an undo, and the count is per message.
    let fourth = one("look.palette", json!("plum"));
    let refused = tool(&mut app, &message, fourth.clone());
    assert_eq!(refused["error"]["code"], "setting_too_many_changes");
    assert_eq!(get(&mut app, "look.palette"), "charcoal");
    // What is so already is no change.
    let same = tool(&mut app, &message, one("look.size", json!(18)));
    assert_eq!(same["result"]["change_ids"], json!([]), "{same}");

    let all = json!({"message_id": message});
    let undone = app.value("settings.undo_all", all.clone());
    assert_eq!(undone["kept"], json!([]));
    assert_eq!(
        undone["values"],
        json!({"look.size": 16, "notify.sound": false})
    );
    assert_eq!(app.value("settings.get", json!({})), before);
    let actors = "SELECT actor, undone_seq IS NULL FROM setting_change ORDER BY seq";
    assert_eq!(app.query(actors)[1..], vec![["assistant", "0"]; 3]);
    let refused = tool(&mut app, &message, fourth.clone());
    assert_eq!(refused["error"]["code"], "setting_too_many_changes");
    let seq = newest(&mut app);
    let nothing = app.call("settings.undo_all", all);
    assert_eq!(
        nothing,
        json!({"seq": seq, "value": {"values": {}, "kept": []}})
    );

    let other = said(&mut app);
    let done = tool(&mut app, &other, fourth);
    assert_eq!(done["result"]["values"]["look.palette"], "plum");

    // Three at a time are the most, and a reset is one, however much it does.
    let third = said(&mut app);
    let four: Vec<_> = [
        ("size", 12),
        ("mono_size", 12),
        ("size", 13),
        ("mono_size", 14),
    ]
    .map(|(key, value)| json!({"key": format!("look.{key}"), "value": value}))
    .into();
    let refused = tool(&mut app, &third, json!({"set": four}));
    assert_eq!(refused["error"]["code"], "setting_too_many_changes");
    assert_eq!(RIGHT_AWAY_CHANGES, 3);
    let reset = tool(&mut app, &third, json!({"reset": "look"}));
    let changes = reset["result"]["change_ids"].as_array().expect("ids");
    assert_eq!(changes.len(), 2, "{reset}");
    for value in [12, 15] {
        let done = tool(&mut app, &third, one("look.mono_size", json!(value)));
        assert!(done["error"].is_null(), "{done}");
    }
    let refused = tool(&mut app, &third, one("look.mono_size", json!(16)));
    assert_eq!(refused["error"]["code"], "setting_too_many_changes");

    // The user has chosen a size since then. That one stays, and is named.
    set(&mut app, "look.mono_size", json!(20));
    let undone = app.value("settings.undo_all", json!({"message_id": third}));
    assert_eq!(undone["kept"], json!(["look.mono_size"]));
    assert_eq!(
        undone["values"],
        json!({"look.palette": "plum", "look.size": 16})
    );
    assert_eq!(get(&mut app, "look.mono_size"), 20);
    assert_eq!(app.call("test.rebuild", json!({})), true);

    // A card is not among what is taken back, and needs no message.
    let card = json!({"actor": "assistant", "set": [{"key": "notify.need", "value": false}]});
    app.call("test.tool", card);
    let undone = app.value("settings.undo_all", json!({"message_id": other}));
    assert_eq!(undone["values"], json!({"look.palette": "charcoal"}));
    assert_eq!(get(&mut app, "notify.need"), false);
}

/// Otherwise another id would be a new count.
#[test]
fn the_message_has_to_be_one_to_the_assistant() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (_dir, code) = workspace::folders();
    let channel = app.channel(&[]);
    let project = app.folder(&channel, "Pond", &code)["id"].take();
    let change = one("look.size", json!(16));
    for message in [
        json!("01J00000000000000000000000"),
        app.call(
            "test.said",
            json!({"author": "assistant", "to": "assistant"}),
        ),
        app.call(
            "test.said",
            json!({"author": "user", "to": "chat", "project": project}),
        ),
    ] {
        let answer = tool(&mut app, &message, change.clone());
        assert_eq!(answer["error"]["code"], "message_not_found", "{answer}");
    }
    let code = app.code("settings.undo_all", json!({"message_id": "x"}));
    assert_eq!(code, "message_not_found");
    assert_eq!(get(&mut app, "look.size"), 14);
}

#[test]
fn two_windows() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    for round in 0..10 {
        let change = set(&mut app, "look.palette", json!("plum"));
        let seq = newest(&mut app).as_u64().expect("a number");
        let barrier = Barrier::new(2);
        let answers: Vec<_> = thread::scope(|scope| {
            let windows = [(), ()].map(|()| {
                scope.spawn(|| {
                    let mut window = Follower::enter(&engine);
                    barrier.wait();
                    undo(&mut window, &change)
                })
            });
            windows.map(|it| it.join().expect("answers")).into()
        });
        assert_eq!(answers[0], answers[1], "{round}");
        assert_eq!(answers[0]["seq"], seq + 1);
        assert_eq!(get(&mut app, "look.palette"), "charcoal");
    }
    // One undoes while the other chooses: whoever comes last wins, and the undo
    // never takes back the other's choice.
    for choice in ["paper", "spruce"].repeat(5) {
        let change = set(&mut app, "look.palette", json!("plum"));
        let barrier = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                let mut window = Follower::enter(&engine);
                barrier.wait();
                let params = json!({"change_id": change});
                let answer = window.ask("settings.undo", params);
                let code = &answer["error"]["code"];
                assert!(
                    code.is_null() || code == "setting_changed_since",
                    "{answer}"
                );
            });
            let mut window = Follower::enter(&engine);
            barrier.wait();
            set(&mut window, "look.palette", json!(choice));
        });
        assert_eq!(get(&mut app, "look.palette"), choice);
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn settings_events_ids_only() {
    let engine = start_with(temp_dir(), |command| {
        command.env("GOOBER_LOG", "trace");
    });
    let mut app = Follower::enter(&engine);
    // One for the name, one it had before, one for how it talks, one for a
    // shortcut that was replaced and one for the place of the workspaces.
    let canaries: [Canary; 6] = std::array::from_fn(|_| Canary::new());
    let [earlier, name, manner, old_root, root, host] = &canaries;
    let first = set(&mut app, "assistant.name", json!(earlier.0));
    let second = set(&mut app, "assistant.name", json!(name.0));
    set(&mut app, "assistant.manner", json!(manner.0));
    for path in [old_root, root] {
        let own =
            json!({"actor": "user", "key": "workspaces_root", "value": format!("/{}", path.0)});
        app.call("test.set_own", own);
    }
    let site = json!({"host": format!("{}.example", host.0)});
    app.value("links.allow_site", site.clone());
    app.value("links.remove_site", site);
    // It can be wrong, or in the wrong place, and is not repeated.
    for params in [
        json!({"key": name.0, "value": 1}),
        json!({"key": "look.palette", "value": name.0}),
        json!({"key": "look.own_base", "value": name.0}),
        json!({"key": "assistant.model", "value": name.0}),
        json!({"key": "assistant.name", "value": format!("{}\u{202e}", name.0)}),
        json!({"key": "assistant.name", "value": name.0.repeat(50)}),
        json!({"key": "workspaces_root", "value": name.0}),
        json!({"key": "look.size", "value": {name.0.as_str(): 1}}),
    ] {
        let answer = app.ask("settings.set", params).to_string();
        assert!(answer.contains("error"), "{answer}");
        assert!(!name.is_in(answer.as_bytes()), "{answer}");
    }

    for rows in [
        "SELECT * FROM events",
        "SELECT * FROM setting",
        "SELECT * FROM setting_change",
    ] {
        let rows = app.query(rows).concat().join(" ");
        for canary in &canaries {
            assert!(!canary.is_in(rows.as_bytes()), "{rows}");
        }
    }
    let log = engine.log();
    assert!(log.contains("settings.set"));
    for canary in &canaries {
        assert!(!canary.is_in(log.as_bytes()), "{log}");
        let body = format!("SELECT 1 FROM content WHERE body LIKE '%{}%'", canary.0);
        assert_eq!(app.query(&body).len(), 1);
    }

    // The earlier names go with the one in use, and nothing else does.
    let purge = |app: &mut Follower, key: &str| {
        let purged = app.value("settings.purge", json!({"key": key}));
        assert_eq!(purged, json!({"finished": true, "blocked_by": null}));
    };
    purge(&mut app, "assistant.name");
    assert_eq!(get(&mut app, "assistant.name"), "Goober");
    assert_eq!(get(&mut app, "assistant.manner"), manner.0);
    let left = |canaries: &[&Canary]| files_with(&engine.data_dir(), canaries);
    assert_eq!(left(&[earlier, name]), [""; 0]);
    assert!(!left(&[manner]).is_empty());
    // An undo that needs one of them says so. The first one has nothing to
    // bring back, but it is not its turn.
    assert_eq!(undo_refused(&mut app, &second), "setting_text_purged");
    assert_eq!(undo_refused(&mut app, &first), "setting_changed_since");
    // From here on it works as before.
    let third = set(&mut app, "assistant.name", json!("Engine"));
    undo(&mut app, &third);
    assert_eq!(get(&mut app, "assistant.name"), "Goober");
    let seq = newest(&mut app);
    purge(&mut app, "assistant.name");
    purge(&mut app, "assistant.name");
    let again = newest(&mut app).as_u64().expect("a number");
    // The name from a moment ago, and then nothing.
    assert_eq!(again, seq.as_u64().expect("a number") + 2);

    // A setting that has its own method keeps the text it has.
    purge(&mut app, "workspaces_root");
    assert_eq!(get(&mut app, "workspaces_root"), format!("/{}", root.0));
    assert_eq!(left(&[old_root]), [""; 0]);
    purge(&mut app, "links.allowed_sites");
    assert_eq!(left(&[host]), [""; 0]);
    purge(&mut app, "assistant.manner");
    assert_eq!(left(&[manner]), [""; 0]);
    for key in ["look.palette", "limits.daily_stop", "assistant.model"] {
        let code = app.code("settings.purge", json!({"key": key}));
        assert_eq!(code, "setting_not_text");
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(get(&mut app, "assistant.name"), "Goober");
    assert_eq!(get(&mut app, "workspaces_root"), format!("/{}", root.0));
}

/// Replaying the log gives the same settings: changes of every type, undone
/// ones, purged ones, and those of the spending limits.
#[test]
fn settings_replay() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    for (key, value) in [
        ("look.palette", json!("own")),
        ("look.own_base", json!("#101820")),
        ("look.size", json!(12)),
        ("look.home_animate", json!(false)),
        ("assistant.name", json!("Engine")),
        ("assistant.model", json!("openai/gpt-5.5")),
    ] {
        set(&mut app, key, value);
    }
    let undone = set(&mut app, "look.size", json!(18));
    undo(&mut app, &undone);
    let undone = set(&mut app, "look.strip", json!("top"));
    undo(&mut app, &undone);
    set(&mut app, "assistant.manner", json!("Loud."));
    app.value("settings.purge", json!({"key": "assistant.manner"}));
    app.call(
        "limits.set",
        json!({"burst_ask": "off", "daily_stop": {"micro_usd": 7}}),
    );
    let for_plans = json!({"burst_ask": {"requests": 7}, "daily_stop": "off"});
    app.call("limits.set_plan", for_plans.clone());
    app.value("links.allow_site", json!({"host": "example.com"}));
    let message = said(&mut app);
    tool(&mut app, &message, one("look.space", json!("roomy")));
    app.value("settings.undo_all", json!({"message_id": message}));

    let before = app.value("settings.get", json!({}));
    let changes = "SELECT key, undone_seq IS NOT NULL FROM setting_change ORDER BY seq";
    let changes = app.query(changes);
    assert_eq!(changes.len(), 15);
    assert_eq!(changes.iter().filter(|it| it[1] == "1").count(), 3);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.value("settings.get", json!({})), before);
    assert_eq!(app.call("limits.get_plan", json!({})), for_plans);
    assert_eq!(before["look.size"], 12);
    assert_eq!(before["look.strip"], "left");
    assert_eq!(before["look.space"], "compact");
    assert_eq!(before["links.allowed_sites"], json!(["example.com"]));
}

#[test]
fn sites_that_open_without_a_question() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let key = "links.allowed_sites";
    let host = |host: &str| json!({ "host": host });
    assert_eq!(get(&mut app, key), json!([]));
    app.value("links.allow_site", host("docs.example.com"));
    let both = app.call("links.allow_site", host("example.com"));
    assert_eq!(
        both["value"]["values"][key],
        json!(["docs.example.com", "example.com"])
    );
    // It is there already.
    assert_eq!(app.call("links.allow_site", host("example.com")), both);
    for bad in [
        "*.example.com",
        "Example.com",
        "example.com:8443",
        "example.com/x",
        "https://example.com",
        "localhost",
        "app.localhost",
        "127.0.0.1",
        "127.1.2.3",
        "",
    ] {
        assert_eq!(
            app.code("links.allow_site", host(bad)),
            "host_invalid",
            "{bad}"
        );
    }
    // The name of one host is not that of another.
    let seq = newest(&mut app);
    app.value("links.remove_site", host("com"));
    app.value("links.remove_site", host("*"));
    assert_eq!(newest(&mut app), seq);
    let one = app.value("links.remove_site", host("docs.example.com"));
    assert_eq!(one["values"][key], json!(["example.com"]));
    app.value("links.remove_site", host("example.com"));

    // Two windows that each add one at the same moment.
    let barrier = Barrier::new(4);
    thread::scope(|scope| {
        for number in 0..4 {
            let (barrier, engine) = (&barrier, &engine);
            scope.spawn(move || {
                let mut window = Follower::enter(engine);
                barrier.wait();
                window.value(
                    "links.allow_site",
                    json!({"host": format!("a{number}.example")}),
                );
            });
        }
    });
    assert_eq!(get(&mut app, key).as_array().expect("a list").len(), 4);

    let many: Vec<_> = (0..200)
        .map(|number| format!("h{number}.example"))
        .collect();
    let full = json!({"actor": "user", "key": key, "value": many});
    app.call("test.set_own", full);
    assert_eq!(
        app.code("links.allow_site", host("example.com")),
        "setting_out_of_range"
    );
    app.value("links.allow_site", host("h7.example"));
    app.value("links.remove_site", host("h7.example"));
    app.value("links.allow_site", host("example.com"));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Goober knows its own fonts and can read them. What is on this Mac can also have
/// pictures instead of letters.
#[test]
fn settings_font_of_mac() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let message = said(&mut app);
    let own = tool(&mut app, &message, one("look.font", json!("inter")));
    assert_eq!(own["result"]["values"]["look.font"], "inter", "{own}");
    let other = json!("mac:Zapf Dingbats");
    let refused = tool(&mut app, &message, one("look.font", other.clone()));
    assert_eq!(refused["error"]["code"], "setting_needs_card", "{refused}");
    assert_eq!(get(&mut app, "look.font"), "inter");

    // The user can, and gets back what was there, from one column and the other.
    let first = set(&mut app, "look.font", json!("mac:Charter"));
    assert_eq!(get(&mut app, "look.font"), "mac:Charter");
    let second = set(&mut app, "look.font", json!("mac:Avenir Next"));
    undo(&mut app, &second);
    assert_eq!(get(&mut app, "look.font"), "mac:Charter");
    undo(&mut app, &first);
    assert_eq!(get(&mut app, "look.font"), "inter");
    // No event has the name.
    let events = app.query("SELECT payload FROM events");
    assert!(!events.iter().any(|it| it.concat().contains("Charter")));
}
