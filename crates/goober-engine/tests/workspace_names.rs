//! Handles, colours and icons, and what renaming leaves behind.

mod common;
mod delivery;
mod workspace;

use std::collections::BTreeMap;
use std::sync::Barrier;
use std::thread;

use delivery::Follower;
use goober_protocol::workspace::{Color, Icon};
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, folder_params, folders, id, start};

fn agent(handle: &str) -> Value {
    json!({"handle": handle, "name": "An agent", "provider": "openai", "model": "gpt-5"})
}

#[test]
fn workspace_handles() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    for good in ["ab", "sage", "a-_9", &"x".repeat(32)] {
        app.value("agent.create", agent(good));
    }
    for bad in [
        "",
        "a",
        &"x".repeat(33),
        "Sage2",
        "SAGE",
        "sAge",
        "9lives",
        "-dash",
        "_under",
        "two words",
        "@sage",
        "caf\u{e9}",
        "s\u{430}ge",
        "sage\n",
        " sage",
    ] {
        assert_eq!(
            app.code("agent.create", agent(bad)),
            "handle_invalid",
            "{bad:?}"
        );
    }
    // The chat speaks under this name itself.
    assert_eq!(app.code("agent.create", agent("goober")), "handle_reserved");
    assert_eq!(app.code("agent.create", agent("sage")), "handle_taken");

    // The same rules when one is changed.
    let moss = app.agent("moss");
    for (handle, why) in [
        ("sage", "handle_taken"),
        ("Moss", "handle_invalid"),
        ("goober", "handle_reserved"),
    ] {
        let params = json!({"id": moss, "handle": handle});
        assert_eq!(app.code("agent.update", params), why, "{handle}");
    }
    // Its own is not taken, and giving it again changes nothing.
    let seq = app.call("agent.get", json!({"id": moss}))["seq"].clone();
    let same = app.call("agent.update", json!({"id": moss, "handle": "moss"}));
    assert_eq!(same["seq"], seq);
    app.value("agent.update", json!({"id": moss, "handle": "lichen"}));
    app.agent("moss");
}

/// Two clients ask for one handle at the same moment. One gets it, and the
/// other is told why not, in words that are not the database's.
#[test]
fn workspace_handles_race() {
    let engine = start();
    let mut clients: Vec<_> = (0..4).map(|_| Follower::enter(&engine)).collect();
    for round in 0..50 {
        let together = Barrier::new(clients.len());
        let handle = format!("agent-{round}");
        let mut codes: Vec<_> = thread::scope(|scope| {
            let running: Vec<_> = clients
                .iter_mut()
                .map(|client| {
                    scope.spawn(|| {
                        together.wait();
                        let answer = client.ask("agent.create", agent(&handle));
                        answer["error"]["code"].as_str().map(str::to_owned)
                    })
                })
                .collect();
            let done = running.into_iter().map(|it| it.join().expect("no panic"));
            done.collect()
        });
        codes.sort();
        let taken = || Some("handle_taken".to_owned());
        assert_eq!(codes, [None, taken(), taken(), taken()], "round {round}");
    }
}

#[test]
fn archived_agent_keeps_handle() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let (_, in_use) = app.refusal("agent.create", agent("sage"));
    assert!(!in_use.contains("archived"), "{in_use}");

    let archived = app.call("agent.archive", json!({"id": sage}));
    assert_eq!(archived["value"]["agent"]["archived"], true);
    assert_eq!(app.call("agent.archive", json!({"id": sage})), archived);
    let (code, message) = app.refusal("agent.create", agent("sage"));
    assert_eq!(code, "handle_taken");
    assert!(
        message.contains("archived") && message.contains("Rename"),
        "{message}"
    );

    // What the message offers.
    app.value("agent.update", json!({"id": sage, "handle": "old-sage"}));
    app.value("agent.create", agent("sage"));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn identifiers_next() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let look = |made: &Value| {
        let text = |field: &str| made[field].as_str().expect("a name").to_owned();
        (text("color"), text("icon"))
    };
    let nth = |place: usize| {
        let color = Color::ALL[place % 8].as_str().to_owned();
        (color, Icon::ALL[place % 18].as_str().to_owned())
    };
    let colors = [
        "rose",
        "lilac",
        "periwinkle",
        "sky",
        "mint",
        "sage",
        "sand",
        "grey",
        "rose",
        "lilac",
    ];
    for (place, color) in colors.iter().enumerate() {
        let made = app.value("channel.create", json!({"name": "Garden"}));
        assert_eq!(look(&made), nth(place));
        assert_eq!(made["color"], *color);
    }
    // Chosen ones are taken as they are, also when the pair is in use.
    let chosen = json!({"name": "Garden", "color": "rose", "icon": "cart"});
    let made = app.value("channel.create", chosen);
    assert_eq!(look(&made), nth(0));
    let half = json!({"name": "Garden", "icon": "bell"});
    let made = app.value("channel.create", half);
    assert_eq!(look(&made), (nth(11).0, "bell".to_owned()));

    // Projects have a round of their own.
    let channel = id(&made);
    let (_dir, real) = folders();
    for place in 0..20 {
        let folder = real.join(place.to_string());
        std::fs::create_dir(&folder).expect("create");
        assert_eq!(look(&app.folder(&channel, "Pond", &folder)), nth(place));
    }

    let seq = app.call("channel.list", json!({}))["seq"].clone();
    for (field, value) in [
        ("color", "#f0b3c4"),
        ("color", "Rose"),
        ("color", "amber"),
        ("color", ""),
        ("icon", "skull"),
        ("icon", "rose"),
    ] {
        let mut params = json!({"name": "Garden"});
        params[field] = json!(value);
        let code = app.code("channel.create", params);
        assert_eq!(code, "identifier_unknown", "{field} {value}");
        let folder = real.join("more");
        std::fs::create_dir_all(&folder).expect("create");
        let mut params = folder_params(&channel, "Pond", &folder);
        params[field] = json!(value);
        let code = app.code("project.create", params);
        assert_eq!(code, "identifier_unknown", "{field} {value}");
    }
    assert_eq!(app.call("channel.list", json!({}))["seq"], seq);
}

/// Clients that ask at the same moment get different colours.
#[test]
fn identifiers_next_race() {
    let engine = start();
    let given: Vec<_> = thread::scope(|scope| {
        let running: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let mut app = Follower::enter(&engine);
                    let mut make = || app.value("channel.create", json!({"name": "Garden"}));
                    (0..20).map(|_| make()["color"].clone()).collect::<Vec<_>>()
                })
            })
            .collect();
        let done = running.into_iter().map(|it| it.join().expect("no panic"));
        done.flatten().collect()
    });
    let mut counts = BTreeMap::new();
    for color in given {
        *counts.entry(color.to_string()).or_insert(0) += 1;
    }
    assert_eq!(counts.len(), 8);
    assert!(counts.values().all(|count| *count == 10), "{counts:?}");
}

#[test]
fn rename_keeps_old_name_until_purge() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let channel = app.channel(&[]);
    let (_dir, real) = folders();
    let (old, new) = (Canary::new(), Canary::new());
    let project = id(&app.folder(&channel, &old.0, &real));
    let rename = |name: &str| json!({"id": project, "name": name});

    // The assistant renames it, as a card of its own would.
    let renamed = app.call("test.rename_as_assistant", rename(&new.0));
    assert_eq!(renamed["value"]["name"], json!({"text": new.0}));
    let event = format!(
        "SELECT actor, json_extract(payload, '$.data.previous_name_content_id') FROM events
         WHERE seq = {}",
        renamed["seq"]
    );
    let event = app.query(&event);
    assert_eq!(event[0][0], "assistant");

    // Undoing that needs nothing but the event: the old name is still there.
    let previous = format!("SELECT body FROM content WHERE id = '{}'", event[0][1]);
    let previous = app.query(&previous);
    assert_eq!(previous, [[old.0.clone()]]);
    let undone = app.call("test.rename_as_assistant", rename(&previous[0][0]));
    assert_eq!(undone["value"]["name"], json!({"text": old.0}));
    app.value("project.rename", rename("Pond"));
    let names = "SELECT count(*) FROM content WHERE kind = 'name' AND body IN";
    let names = format!("{names} ('{}', '{}')", old.0, new.0);
    assert_eq!(app.query(&names), [["3"]]);
    assert!(!files_with(&engine.data_dir(), &[&old, &new]).is_empty());

    // Giving it the name it has writes nothing.
    let same = app.call("project.rename", rename(" Pond "));
    let closed = app.call("project.close", json!({"id": project}));
    assert_eq!(
        closed["seq"].as_u64(),
        same["seq"].as_u64().map(|seq| seq + 1)
    );
    assert_eq!(app.code("project.rename", rename("Lake")), "project_closed");

    // The purge reaches all of them.
    let purged = app.value("project.purge", json!({"id": project}));
    assert_eq!(purged["finished"], true);
    assert_eq!(app.query(&names), [["0"]]);
    assert_eq!(files_with(&engine.data_dir(), &[&old, &new]), [""; 0]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
