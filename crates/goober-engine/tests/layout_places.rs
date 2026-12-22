//! Where every program is: in one tab, in every window the same, after a crash
//! too, and never running unseen.

mod agents;
mod common;
mod delivery;
mod layout;
mod projws;
mod workspace;

use std::collections::BTreeSet;

use agents::Yard;
use layout::{Arrange, Shop, another_window, drawer, new_id, session, split, stack, stacks, tab};
use serde_json::{Value, json};
use workspace::App;

fn set(place: &Value, layout: Value, base: &Value) -> Value {
    json!({"place": place, "layout": layout, "base_version": base})
}

/// The chat of a session, and these terminals beside it.
fn with_terminals(session: &str, terminals: &[&str]) -> Value {
    let mut tabs = vec![tab("session", session)];
    tabs.extend(terminals.iter().map(|it| tab("terminal", *it)));
    stack(&tabs)
}

#[test]
fn layout_persists_and_shared() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let app = &mut yard.scene.app;
    let own = app.new_session(&project);
    let terminal = app.shell(Some(&project));
    let place = session(&own);
    let mut other = another_window(&yard.scene.engine);
    let app = &mut yard.scene.app;
    app.subscribe(0);
    other.subscribe(0);
    let base = app.layout(&place);
    assert_eq!(other.layout(&place), base);

    let mut params = set(&place, with_terminals(&own, &[&terminal]), &base["version"]);
    params["drawer"] = drawer(json!({}));
    let kept = app.call("work_layout.set", params.clone());
    assert_eq!(other.layout(&place), kept);
    // Both are told, and only which place it is.
    for window in [&mut *app, &mut other] {
        let told: Vec<_> = window.pushed_so_far();
        let told: Vec<_> = told
            .iter()
            .filter(|it| it["kind"] == "work_layout.changed")
            .map(|it| it["payload"].clone())
            .collect();
        let expected = json!({"place": place, "version": kept["version"]});
        assert_eq!(told, [expected]);
    }

    // The other window still had the old one, and must not undo this.
    let stale = other.ask("work_layout.set", params.clone());
    assert_eq!(stale["error"]["code"], "layout_stale", "{stale}");
    params["base_version"] = json!(kept["version"].as_i64().expect("a number") + 1);
    let from_nowhere = other.ask("work_layout.set", params);
    assert_eq!(from_nowhere["error"]["code"], "layout_stale");
    assert_eq!(app.layout(&place), kept);
    assert_eq!(app.pushed_so_far(), [Value::Null; 0], "nobody is told");
    let next = other.set(&place, with_terminals(&own, &[]));
    assert_eq!(next["drawer"], kept["drawer"]);
    assert_ne!(next["version"], kept["version"]);
    let last = app.set(&place, kept["layout"].clone());

    for killed in [false, true] {
        yard = yard.next_engine(killed);
        assert_eq!(yard.scene.app.layout(&place), last, "killed: {killed}");
    }
    let mut other = another_window(&yard.scene.engine);
    assert_eq!(other.layout(&place), last);
    // It is a table of its own, which a rebuild of the others leaves alone.
    assert_eq!(yard.scene.app.call("test.rebuild", json!({})), true);
    assert_eq!(yard.scene.app.layout(&place), last);
}

#[test]
fn one_process_one_tab() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let (run, tool) = yard.start(json!({}));
    let app = &mut yard.scene.app;
    let [one, two] = [(); 2].map(|()| app.new_session(&project));
    let terminal = app.shell(Some(&project));
    let (first, second) = (session(&one), session(&two));
    let both = |own: &str| {
        let tabs = [
            tab("session", own),
            tab("terminal", &*terminal),
            tab("coding_run", &*run),
        ];
        stack(&tabs)
    };
    assert_eq!(app.place_of("terminal", &terminal), Value::Null);
    let kept = app.set(&first, both(&one));
    assert_eq!(app.place_of("terminal", &terminal), first);
    assert_eq!(app.place_of("coding_run", &run), first);
    assert_eq!(app.set_refused(&second, both(&two)), "tab_elsewhere");
    let new = json!({ "new": project });
    let to_come = tab("session", Value::Null);
    let layout = stack(&[to_come, tab("terminal", &*terminal)]);
    assert_eq!(app.set_refused(&new, layout), "tab_elsewhere");
    assert_eq!(app.layout(&first), kept);

    // It is the run's terminal, so it has no tab, wherever that is.
    let as_shell = with_terminals(&two, &[&tool.terminal]);
    assert_eq!(app.set_refused(&second, as_shell), "tab_is_coding_run");

    // Closing the tab there makes room for one here.
    app.set(&first, with_terminals(&one, &[]));
    assert_eq!(app.place_of("coding_run", &run), Value::Null);
    app.set(&second, both(&two));
    assert_eq!(app.place_of("coding_run", &run), second);
    app.set(&second, with_terminals(&two, &[]));

    // Two windows want it for two sessions at the same moment, again and again.
    // One gets it, and the other is told.
    let mut other = another_window(&yard.scene.engine);
    let app = &mut yard.scene.app;
    for _ in 0..20 {
        let versions = [&first, &second].map(|it| app.layout(it)["version"].clone());
        let ids = [
            app.send(
                "work_layout.set",
                set(&first, with_terminals(&one, &[&terminal]), &versions[0]),
            ),
            other.send(
                "work_layout.set",
                set(&second, with_terminals(&two, &[&terminal]), &versions[1]),
            ),
        ];
        let answers = [app.answer(ids[0]), other.answer(ids[1])];
        let codes: Vec<_> = answers
            .iter()
            .filter_map(|it| it["error"]["code"].as_str())
            .collect();
        assert_eq!(codes, ["tab_elsewhere"], "{answers:?}");
        let name = format!("terminal {terminal}");
        let tabs = [app.tabs_in(&first), app.tabs_in(&second)].concat();
        assert_eq!(tabs.iter().filter(|it| **it == name).count(), 1);
        let refs = "SELECT count(*) FROM work_layout_ref WHERE kind = 'terminal'";
        assert_eq!(app.query(refs), [["1"]]);
        app.set(&first, with_terminals(&one, &[]));
        app.set(&second, with_terminals(&two, &[]));
    }
}

#[test]
fn elsewhere_listed_and_taken() {
    let mut yard = Yard::new();
    let shop = Shop::new(&mut yard);
    let project = shop.project.clone();
    let (shed, _) = yard.another("shed");
    let (run, mut tool) = shop.start(&mut yard, "a");
    tool.prompted();
    yard.until(&run, "working");
    let (ended, mut ended_tool) = shop.start(&mut yard, "b");
    ended_tool.order(json!({"exit": 0}));
    yard.until(&ended, "ended");
    let app = &mut yard.scene.app;
    let [here, closed, archived, purged] = [(); 4].map(|()| app.new_session(&project));
    let place = session(&here);
    let [free, open, in_closed, in_archived, in_purged] =
        [(); 5].map(|()| app.shell(Some(&project)));
    let foreign = app.shell(Some(&shed));
    let of_nobody = app.shell(None);
    let over = app.shell(Some(&project));
    app.call("terminal.close", json!({"id": over}));
    app.wait_until_ended(&over);
    let named = json!({"id": in_closed, "name": "dev server"});
    app.value("terminal.rename", named);

    app.set(&place, with_terminals(&here, &[&open]));
    let run_there = split(
        with_terminals(&closed, &[&in_closed]),
        stack(&[tab("coding_run", &*run)]),
    );
    app.set(&session(&closed), run_there);
    let there = with_terminals(&archived, &[&in_archived]);
    app.set(&session(&archived), there);
    app.set(&session(&purged), with_terminals(&purged, &[&in_purged]));
    let ids = |list: &[Value]| -> Vec<String> {
        let ids = list.iter().map(|it| it["ref"].as_str().expect("an id"));
        ids.map(str::to_owned).collect()
    };
    // As long as the sessions are open, each is where the user put it.
    assert_eq!(ids(&app.elsewhere(&project)), [&*free]);

    app.value("session.close", json!({"id": closed}));
    app.value("session.close", json!({"id": archived}));
    app.value("session.archive", json!({"id": archived}));
    app.value("session.purge", json!({"id": purged}));
    let list = app.elsewhere(&project);
    assert_eq!(
        ids(&list),
        [&*run, &*free, &*in_closed, &*in_archived, &*in_purged],
        "in the order in which they started"
    );
    let of = |id: &str| list.iter().find(|it| it["ref"] == id).expect("is listed");
    for (id, was) in [
        (&run, session(&closed)),
        (&free, Value::Null),
        (&in_closed, session(&closed)),
        (&in_archived, session(&archived)),
        (&in_purged, Value::Null),
    ] {
        assert_eq!(of(id)["was"], was);
        assert!(of(id)["created_at"].as_i64().expect("a time") > 0);
    }
    assert_eq!(of(&run)["kind"], "coding_run");
    assert_eq!(of(&run)["state"], "working");
    assert_eq!(of(&run)["tool"], "claude");
    assert_eq!(of(&in_closed)["kind"], "terminal");
    assert_eq!(of(&in_closed)["state"], "running");
    assert_eq!(of(&in_closed)["name"], json!({"text": "dev server"}));
    assert_eq!(of(&free)["name"], Value::Null);
    assert_eq!(ids(&app.elsewhere(&shed)), [&*foreign]);
    let nobodys = app.call("work_layout.elsewhere", json!({}));
    assert_eq!(ids(nobodys.as_array().expect("a list")), [&*of_nobody]);

    // Into a pane that the user chose.
    let now = app.set(
        &place,
        split(
            with_terminals(&here, &[&open]),
            stack(&[tab("plan", &*here)]),
        ),
    );
    let pane = stacks(&now["layout"])[1].clone();
    let take = |kind: &str, id: &str, now: &Value| {
        json!({
            "kind": kind, "ref": id, "place": place, "stack": pane["id"],
            "base_version": now["version"],
        })
    };
    app.subscribe(0);
    let _ = app.pushed_so_far();
    let taken = app.call("work_layout.take", take("coding_run", &run, &now));
    let into = stacks(&taken["layout"])[1].clone();
    assert_eq!(into["tabs"][0], pane["tabs"][0]);
    assert_eq!(into["tabs"][1]["ref"], *run);
    assert_eq!(into["active"], into["tabs"][1]["id"], "it is shown");
    assert_eq!(app.layout(&place), taken);
    let told: Vec<_> = app
        .pushed_so_far()
        .iter()
        .filter(|it| it["kind"] == "work_layout.changed")
        .map(|it| it["payload"]["place"].clone())
        .collect();
    assert_eq!(told, [session(&closed), place.clone()]);
    // Nothing is left there, not even the pane.
    assert_eq!(
        app.tabs_in(&session(&closed)),
        [format!("session {closed}"), format!("terminal {in_closed}")]
    );
    assert_eq!(app.place_of("coding_run", &run), place);

    // Who still has the old layout has not seen that, and cannot take more.
    let late = take("terminal", &in_closed, &now);
    assert_eq!(app.code("work_layout.take", late), "layout_stale");
    let mut now = taken;
    for id in [&free, &in_closed, &in_archived, &in_purged] {
        now = app.call("work_layout.take", take("terminal", id, &now));
        assert_eq!(app.place_of("terminal", id), place);
    }
    assert_eq!(app.elsewhere(&project), [Value::Null; 0]);
    // What is there already is not moved again.
    let again = app.call("work_layout.take", take("terminal", &free, &now));
    assert_eq!(again, now);

    let mut refused = |params: Value, why: &str| {
        assert_eq!(app.code("work_layout.take", params), why);
        assert_eq!(app.layout(&place), now);
    };
    refused(take("terminal", &foreign, &now), "program_not_found");
    refused(take("terminal", &of_nobody, &now), "program_not_found");
    refused(take("terminal", &new_id(), &now), "program_not_found");
    refused(take("terminal", "x", &now), "program_not_found");
    refused(take("terminal", &tool.terminal, &now), "tab_is_coding_run");
    let mut nowhere = take("coding_run", &ended, &now);
    nowhere["stack"] = json!(new_id());
    refused(nowhere, "pane_not_found");

    // From a session that is open it is not taken: the user finds it there.
    let next = app.new_session(&project);
    let there = app.layout(&session(&next));
    let steal = json!({
        "kind": "terminal", "ref": free, "place": session(&next),
        "stack": stacks(&there["layout"])[0]["id"], "base_version": there["version"],
    });
    assert_eq!(app.code("work_layout.take", steal), "tab_elsewhere");
}

/// Sixteen fit, and the one more that runs is listed, however it was asked for.
#[test]
fn no_room_is_no_loss() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let app = &mut yard.scene.app;
    let own = app.new_session(&project);
    let place = session(&own);
    let terminals: Vec<_> = (0..17).map(|_| app.shell(Some(&project))).collect();
    let most: Vec<_> = terminals[..16].iter().map(String::as_str).collect();
    let now = app.set(&place, with_terminals(&own, &most));
    let more = json!({
        "kind": "terminal", "ref": terminals[16], "place": place,
        "stack": stacks(&now["layout"])[0]["id"], "base_version": now["version"],
    });
    let refused = app.code("work_layout.take", more);
    assert_eq!(refused, "layout_too_many_programs");
    assert_eq!(app.layout(&place), now);
    let list = app.elsewhere(&project);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["ref"], *terminals[16]);
}

#[test]
fn ended_things_keep_place() {
    let mut yard = Yard::new();
    let shop = Shop::new(&mut yard);
    let project = shop.project.clone();
    let (ended, mut ended_tool) = shop.start(&mut yard, "a");
    let (working, mut tool) = shop.start(&mut yard, "b");
    tool.prompted();
    yard.until(&working, "working");
    ended_tool.order(json!({"exit": 0}));
    yard.until(&ended, "ended");
    let app = &mut yard.scene.app;
    let own = app.new_session(&project);
    let place = session(&own);
    let [running, closed] = [(); 2].map(|()| app.shell(Some(&project)));
    let of_nobody = app.shell(None);
    let kept = app.set(
        &place,
        split(
            with_terminals(&own, &[&running, &closed]),
            stack(&[tab("coding_run", &*ended), tab("coding_run", &*working)]),
        ),
    );
    let home = json!("home");
    let at_home = app.set(&home, stack(&[tab("terminal", &*of_nobody)]));
    app.call("terminal.close", json!({"id": closed}));
    app.wait_until_ended(&closed);
    assert_eq!(app.layout(&place), kept, "one that has ended stays");

    let mut yard = yard.next_engine(true);
    let app = &mut yard.scene.app;
    assert_eq!(app.layout(&place), kept);
    assert_eq!(app.layout(&home), at_home);
    assert_eq!(app.state_of(&running), "lost");
    assert_eq!(app.state_of(&of_nobody), "lost");
    assert_ne!(app.state_of(&closed), "running");
    assert_eq!(yard.get(&working)["state"], "lost");
    assert_eq!(yard.get(&ended)["state"], "ended");
    let app = &mut yard.scene.app;
    // None of them runs, so none has to be looked for.
    assert_eq!(app.elsewhere(&project), [Value::Null; 0]);
    let marks = app.call("work_layout.marks", json!({"project_id": project}));
    assert_eq!(marks, json!([]));

    // The conversation of a run can go on, and then it is in the same tab.
    let resumed = yard.resume(&working, json!({}));
    yard.until(&working, "idle");
    let app = &mut yard.scene.app;
    assert_eq!(app.layout(&place), kept);
    assert_eq!(app.place_of("coding_run", &working), place);
    let list = app.elsewhere(&project);
    assert_eq!(list, [Value::Null; 0], "{}", resumed.terminal);

    // The row of a terminal is gone, and so is its tab. The rest stays.
    let db = layout::database(&yard.scene.engine.data_dir());
    let deleted = db.execute("DELETE FROM terminal WHERE id = ?1", [&running]);
    assert_eq!(deleted.expect("deletes"), 1);
    let app = &mut yard.scene.app;
    let left = app.tabs_in(&place);
    let expected = [
        format!("session {own}"),
        format!("terminal {closed}"),
        format!("coding_run {ended}"),
        format!("coding_run {working}"),
    ];
    assert_eq!(left, expected);
    let now = app.layout(&place)["layout"].clone();
    app.set(&place, now);
    assert_eq!(app.tabs_in(&place), expected);
}

#[test]
fn last_and_marks() {
    let mut yard = Yard::new();
    let shop = Shop::new(&mut yard);
    let project = shop.project.clone();
    let (shed, _) = yard.another("shed");
    let (working, mut tool) = shop.start(&mut yard, "a");
    tool.prompted();
    yard.until(&working, "working");
    let (asking, mut tool) = shop.start(&mut yard, "b");
    tool.prompted();
    tool.asks("ls");
    yard.until(&asking, "needs_you");
    let (idle, _) = shop.start(&mut yard, "c");
    yard.until(&idle, "idle");
    let app = &mut yard.scene.app;
    let last = |app: &mut delivery::Follower, project: &str| {
        let last = app.call("work_layout.last", json!({"project_id": project}));
        last["session_id"].clone()
    };
    let [one, two, three] = [(); 3].map(|()| app.new_session(&project));
    assert_eq!(last(app, &project), Value::Null, "none was shown yet");
    let touch = |app: &mut delivery::Follower, place: Value| {
        assert_eq!(
            app.call("work_layout.touch", json!({ "place": place })),
            json!({})
        );
    };
    touch(app, session(&one));
    touch(app, session(&two));
    assert_eq!(last(app, &project), *two);
    touch(app, session(&one));
    touch(app, json!("home"));
    touch(app, json!({ "new": shed }));
    assert_eq!(last(app, &project), *one);
    assert_eq!(last(app, &shed), Value::Null);
    // To look at a session is no change of its layout.
    assert_eq!(app.layout(&session(&one))["version"], 0);

    // What goes on is told for each session.
    let terminals = [(); 4].map(|()| app.shell(Some(&project)));
    let [first, second, third, loose] = &terminals;
    let layout = split(
        with_terminals(&one, &[first, second]),
        stack(&[tab("coding_run", &*working), tab("coding_run", &*asking)]),
    );
    app.set(&session(&one), layout);
    app.set(&session(&two), with_terminals(&two, &[third]));
    let layout = stack(&[tab("session", &*three), tab("coding_run", &*idle)]);
    app.set(&session(&three), layout);
    let marks = app.call("work_layout.marks", json!({"project_id": project}));
    let list = marks.as_array().expect("a list");
    let of = |place: Value| {
        let found = list.iter().find(|it| it["place"] == place);
        let found = found.unwrap_or_else(|| panic!("no {place} in {marks}"));
        let counts = ["terminals_running", "runs_working", "waiting"];
        counts.map(|it| found[it].as_u64().expect("a number"))
    };
    assert_eq!(of(session(&one)), [2, 1, 1]);
    assert_eq!(of(session(&two)), [1, 0, 0]);
    assert_eq!(of(Value::Null), [1, 0, 0]);
    // Nothing goes on where a tool waits for its next task, so it is left out.
    assert_eq!(list.len(), 3, "{marks}");
    // Numbers, ids and words of a closed list, and nothing else.
    let ids: BTreeSet<_> = [&one, &two, &three, &working, &asking, &idle, loose].into();
    let words = ["run_asks", "coding_run"];
    let mut texts = Vec::new();
    all_texts(&marks, &mut texts);
    for text in texts {
        assert!(ids.contains(&text) || words.contains(&&*text), "{text}");
    }

    let mut yard = yard.next_engine(true);
    let app = &mut yard.scene.app;
    assert_eq!(last(app, &project), *one);
    // One that is closed is not the one to come back to.
    app.value("session.close", json!({"id": one}));
    assert_eq!(last(app, &project), *two);
    app.value("session.purge", json!({"id": two}));
    assert_eq!(last(app, &project), Value::Null);
    let unknown = json!({"project_id": new_id()});
    for method in ["last", "marks", "elsewhere"] {
        let method = format!("work_layout.{method}");
        assert_eq!(app.code(&method, unknown.clone()), "project_not_found");
    }
}

fn all_texts(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::String(text) => found.push(text.clone()),
        Value::Array(list) => list.iter().for_each(|it| all_texts(it, found)),
        Value::Object(fields) => fields.values().for_each(|it| all_texts(it, found)),
        _ => {}
    }
}
