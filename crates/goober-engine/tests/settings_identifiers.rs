//! Names, colours and icons of channels and projects, and where projects are.

mod common;
mod delivery;
mod workspace;

use std::fs;

use delivery::Follower;
use goober_protocol::workspace::{Color, Icon};
use serde_json::{Value, json};
use workspace::{App, Canary, files_with, folders, id, start};

fn ids(app: &mut Follower, method: &str, params: Value) -> Vec<String> {
    let page = app.call(method, params);
    page["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(id)
        .collect()
}

fn seq(app: &mut Follower) -> Value {
    app.call("profile.get", json!({}))["seq"].take()
}

/// The last event, with what it says beside its rows.
fn last_event(app: &mut Follower) -> (String, Value) {
    let sql = "SELECT kind, json_extract(payload, '$.data') FROM events ORDER BY seq DESC LIMIT 1";
    let mut row = app.query(sql).remove(0);
    let data = serde_json::from_str(&row.remove(1)).expect("JSON");
    (row.remove(0), data)
}

#[test]
fn look_names_only() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let channel = app.channel(&[]);
    let (_dir, code) = folders();
    let project = id(&app.folder(&channel, "Pond", &code));
    for (what, id) in [("channel", &channel), ("project", &project)] {
        let method = format!("{what}.set_look");
        let get = format!("{what}.get");
        let before = app.call(&get, json!({ "id": id }));
        for bad in [
            json!({"color": "#f0b3c4"}),
            json!({"color": "Rose"}),
            json!({"color": "amber"}),
            json!({"color": ""}),
            json!({"icon": "skull"}),
            json!({"icon": "cart;"}),
            // Neither is set when one of them is wrong.
            json!({"color": "mint", "icon": "skull"}),
            json!({"color": "red", "icon": "leaf"}),
        ] {
            let mut params = bad;
            params["id"] = json!(id);
            assert_eq!(app.code(&method, params), "identifier_unknown");
        }
        let code = app.code(&method, json!({"id": id, "colour": "mint"}));
        assert_eq!(code, "bad_params");
        assert_eq!(app.call(&get, json!({ "id": id })), before);

        for color in Color::NAMES {
            for icon in Icon::NAMES {
                let look = json!({"id": id, "color": color, "icon": icon});
                let now = app.value(&method, look);
                assert_eq!((&now["color"], &now["icon"]), (&json!(color), &json!(icon)));
            }
        }
        // One without the other, and what is so already.
        let now = app.call(&method, json!({"id": id, "icon": "leaf"}));
        assert_eq!(now["value"]["color"], "grey");
        assert_eq!(now["value"]["icon"], "leaf");
        let (kind, data) = last_event(&mut app);
        assert_eq!(kind, format!("{what}.look_set"));
        let says = json!({
            "color": "grey", "icon": "leaf", "previous_color": "grey", "previous_icon": "camera",
        });
        assert_eq!(data, says);
        for same in [json!({"icon": "leaf"}), json!({"color": "grey"}), json!({})] {
            let mut params = same;
            params["id"] = json!(id);
            assert_eq!(app.call(&method, params), now);
        }
        let code = app.code(&method, json!({"id": "x", "icon": "leaf"}));
        assert_eq!(code, format!("{what}_not_found"));
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn project_move_archive() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (sage, fern) = (app.agent("sage"), app.agent("fern"));
    let garden = app.channel(&[&sage]);
    let forest = app.channel(&[&fern]);
    let (_dir, real) = folders();
    let (pond, hill) = (real.join("pond"), real.join("hill"));
    for folder in [&pond, &hill] {
        fs::create_dir(folder).expect("create");
        fs::write(folder.join("file"), "x").expect("write");
    }
    let project = app.folder(&garden, "Pond", &pond);
    let pond_id = id(&project);
    let hill_id = id(&app.folder(&garden, "Hill", &hill));
    let session = app.value("session.create", json!({"project_id": pond_id}));
    let the_rest = "SELECT * FROM session JOIN session_agent JOIN workspace JOIN content";
    let before = app.query(the_rest);

    // To another channel, with everything that belongs to it.
    let to = |channel: &str| json!({"id": pond_id, "channel_id": channel});
    let moved = app.call("project.move", to(&forest));
    let mut expected = project.clone();
    expected["channel_id"] = json!(forest);
    assert_eq!(moved["value"], expected);
    let (kind, data) = last_event(&mut app);
    assert_eq!(kind, "project.moved");
    assert_eq!(
        data,
        json!({"channel_id": forest, "previous_channel_id": garden})
    );
    assert_eq!(app.call("project.move", to(&forest)), moved);
    assert_eq!(app.query(the_rest), before);
    // The session keeps its agents, and the next one gets those of the channel.
    let same = app.value("session.get", json!({"id": session["id"]}));
    assert_eq!(same, session);
    let next = app.value("session.create", json!({"project_id": pond_id}));
    assert_eq!(
        (&next["agents"], &next["lead"]),
        (&json!([fern]), &json!(fern))
    );
    let of = |channel: &str| json!({ "channel_id": channel });
    assert_eq!(
        ids(&mut app, "project.list", of(&garden)),
        [hill_id.as_str()]
    );
    assert_eq!(
        ids(&mut app, "project.list", of(&forest)),
        [pond_id.as_str()]
    );
    for (params, code) in [
        (to("x"), "channel_not_found"),
        (to(&pond_id), "channel_not_found"),
        (
            json!({"id": garden, "channel_id": garden}),
            "project_not_found",
        ),
    ] {
        assert_eq!(app.code("project.move", params), code);
    }

    // Away it goes, with its projects and without losing anything.
    let before = app.query(the_rest);
    let the = |id: &str| json!({ "id": id });
    let archived = app.call("channel.archive", the(&garden));
    assert_eq!(archived["value"]["archived"], true);
    assert_eq!(app.call("channel.archive", the(&garden)), archived);
    assert_eq!(app.query(the_rest), before);
    assert_eq!(fs::read_to_string(hill.join("file")).expect("reads"), "x");
    let all = json!({"with_archived": true});
    let both = [garden.as_str(), forest.as_str()];
    assert_eq!(ids(&mut app, "channel.list", json!({})), [forest.as_str()]);
    assert_eq!(ids(&mut app, "channel.list", all.clone()), both);
    let projects = [pond_id.as_str(), hill_id.as_str()];
    assert_eq!(ids(&mut app, "project.list", json!({})), [pond_id.as_str()]);
    assert_eq!(ids(&mut app, "project.list", all), projects);
    // Whoever asks for it by name finds it, and can go on there.
    assert_eq!(
        ids(&mut app, "project.list", of(&garden)),
        [hill_id.as_str()]
    );
    let found = app.value("project.get", the(&hill_id));
    assert_eq!(found["state"], "open");
    app.value("session.create", json!({"project_id": hill_id}));

    // Nothing can disappear into it, and what is in it can be taken out.
    assert_eq!(app.code("project.move", to(&garden)), "channel_archived");
    let out = json!({"id": hill_id, "channel_id": forest});
    app.value("project.move", out);
    assert_eq!(ids(&mut app, "project.list", json!({})), projects);
    app.value("project.move", json!({"id": hill_id, "channel_id": forest}));

    // And back.
    let restored = app.value("channel.restore", the(&garden));
    assert_eq!(restored["archived"], false);
    app.value("project.move", to(&garden));
    assert_eq!(ids(&mut app, "channel.list", json!({})), both);
    assert_eq!(app.code("channel.restore", the("x")), "channel_not_found");

    // A closed project can be moved: its folder may be gone for ever.
    app.value("project.close", the(&hill_id));
    fs::remove_dir_all(&hill).expect("remove");
    app.value("project.move", json!({"id": hill_id, "channel_id": garden}));
    app.value("project.set_look", json!({"id": hill_id, "color": "mint"}));
    assert_eq!(ids(&mut app, "project.list", of(&garden)), projects);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A page is as long as was asked for, however many are left out on the way.
#[test]
fn pages_do_not_count_what_is_archived() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let channels: Vec<_> = (0..9).map(|_| app.channel(&[])).collect();
    for channel in channels.iter().skip(1).step_by(2) {
        app.value("channel.archive", json!({ "id": channel }));
    }
    let mut found = Vec::new();
    let mut after = Value::Null;
    loop {
        let page = app.call("channel.list", json!({"limit": 2, "after": after}));
        let items = page["items"].as_array().expect("items");
        assert!(!items.is_empty());
        found.extend(items.iter().map(id));
        after = page["next"].clone();
        if after.is_null() {
            break;
        }
        assert_eq!(items.len(), 2);
    }
    let listed: Vec<_> = channels.iter().step_by(2).cloned().collect();
    assert_eq!(found, listed);
}

#[test]
fn texts_of_channels_and_projects() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let canaries: [Canary; 4] = std::array::from_fn(|_| Canary::new());
    let [name, purpose, later, other] = &canaries;
    let channel = app.value(
        "channel.create",
        json!({"name": "Garden", "purpose": "Plants"}),
    );
    let mut expected = channel.clone();
    let channel = id(&channel);
    let changed = app.value("channel.update", json!({"id": channel, "name": " Forest "}));
    expected["name"] = json!({"text": "Forest"});
    assert_eq!(changed, expected);
    let (kind, data) = last_event(&mut app);
    assert_eq!(kind, "channel.updated");
    let old = "SELECT body FROM content WHERE id = ";
    let old = format!(
        "{old}'{}'",
        data["previous_name_content_id"].as_str().expect("an id")
    );
    assert_eq!(app.query(&old), [["Garden"]]);
    let cleared = app.value("channel.update", json!({"id": channel, "purpose": ""}));
    assert_eq!(cleared["purpose"], Value::Null);
    let before = seq(&mut app);
    for (params, code) in [
        (json!({"id": channel, "name": ""}), "name_empty"),
        (
            json!({"id": channel, "name": "a\nb", "purpose": "x"}),
            "name_characters",
        ),
        (
            json!({"id": channel, "purpose": "x".repeat(501)}),
            "text_too_long",
        ),
        (json!({"id": "x", "name": "y"}), "channel_not_found"),
    ] {
        assert_eq!(app.code("channel.update", params), code);
    }
    let same = json!({"id": channel, "name": "Forest", "purpose": ""});
    app.value("channel.update", same);
    assert_eq!(seq(&mut app), before);

    let (_dir, code) = folders();
    let project = id(&app.folder(&channel, "Pond", &code));
    let all = json!({
        "id": project, "name": name.0, "purpose": purpose.0, "coding_tool": "codex",
    });
    let updated = app.value("project.update", all);
    assert_eq!(updated["name"]["text"], name.0);
    assert_eq!(updated["purpose"]["text"], purpose.0);
    assert_eq!(updated["coding_tool"], "codex");
    // A new name is the same event as from `project.rename`.
    let kinds = app.query("SELECT kind FROM events ORDER BY seq DESC LIMIT 2");
    assert_eq!(kinds, [["project.updated"], ["project.renamed"]]);
    let update = json!({"id": project, "purpose": later.0});
    app.value("project.update", update);
    let update = json!({"id": project, "name": other.0, "coding_tool": ""});
    let updated = app.value("project.update", update);
    assert_eq!(updated["coding_tool"], Value::Null);
    assert_eq!(updated["purpose"]["text"], later.0);
    let before = seq(&mut app);
    for (params, code) in [
        (
            json!({"id": project, "name": "ok", "coding_tool": "vim"}),
            "coding_tool_unknown",
        ),
        (
            json!({"id": project, "name": "ok", "purpose": "x".repeat(501)}),
            "text_too_long",
        ),
        (json!({"id": channel, "name": "ok"}), "project_not_found"),
    ] {
        assert_eq!(app.code("project.update", params), code);
    }
    assert_eq!(seq(&mut app), before, "nothing of a refused update is kept");
    for event in app.query("SELECT payload FROM events") {
        for canary in &canaries {
            assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
        }
    }

    // Replaced names and purposes go with the project's own.
    app.value("project.close", json!({"id": project}));
    let update = json!({"id": project, "purpose": "It is back"});
    assert_eq!(app.code("project.update", update), "project_closed");
    app.value("project.purge", json!({"id": project}));
    let all: Vec<_> = canaries.iter().collect();
    assert_eq!(files_with(&engine.data_dir(), &all), [""; 0]);
    let moved = app.value(
        "project.move",
        json!({"id": project, "channel_id": channel}),
    );
    assert_eq!(moved["name"], "purged");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
