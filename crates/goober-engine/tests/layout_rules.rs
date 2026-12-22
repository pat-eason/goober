//! What a layout and a drawer can be, and that a bad one that is stored does not
//! keep a session from opening.

mod agents;
mod common;
mod delivery;
mod layout;
mod projws;
mod workspace;

use agents::Yard;
use layout::{
    Arrange, drawer, file_tab, folder_of, new_id, session, split, stack, stacks, store_layout, tab,
    tabs,
};
use projws::write;
use serde_json::{Value, json};
use workspace::{App, id};

/// A thread, without anything said in it.
fn thread(yard: &mut Yard, of: &str) -> String {
    let id = new_id();
    let db = layout::database(&yard.scene.engine.data_dir());
    db.execute(
        "INSERT INTO thread (id, session_id, status, created_seq, updated_seq)
         SELECT ?1, id, 'open', created_seq, created_seq FROM session WHERE id = ?2",
        [&id, of],
    )
    .expect("inserts");
    id
}

/// Splits inside of each other, with a stack at the end of each.
fn deep(nodes: usize, inner: &Value) -> Value {
    (1..nodes).fold(stack(std::slice::from_ref(inner)), |inner, _| {
        split(stack(&[tab("thread", new_id())]), inner)
    })
}

#[test]
fn layout_validated() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let (other_project, _) = yard.another("shed");
    write(&yard.folder.join("notes.txt"), "one\n");
    let (run, tool) = yard.start(json!({}));
    let runs_terminal = tool.terminal.clone();
    let own = yard.scene.app.new_session(&project);
    let others = yard.scene.app.new_session(&project);
    let thread_here = thread(&mut yard, &own);
    let thread_there = thread(&mut yard, &others);
    let app = &mut yard.scene.app;
    let place = session(&own);
    let terminal = app.shell(Some(&project));
    let foreign = app.shell(Some(&other_project));
    let of_nobody = app.shell(None);
    let folder = folder_of(app, &project);
    let file = app.file_ref(&own, &folder, "notes.txt");
    let file_there = app.file_ref(&others, &folder, "notes.txt");
    let chat = || tab("session", &*own);

    // One of each kind.
    let good = split(
        stack(&[chat(), tab("plan", &*own), tab("thread", &*thread_here)]),
        split(
            stack(&[tab("terminal", &*terminal), tab("coding_run", &*run)]),
            stack(&[file_tab(&file, true), file_tab(&file, false)]),
        ),
    );
    let kept = app.set(&place, good.clone());
    assert_eq!(kept["layout"], good);
    assert_eq!(app.layout(&place), kept);
    // The same again is no change, and so no other window has to look.
    assert_eq!(app.set(&place, good.clone()), kept);

    let mut refused = |layout: Value, why: &str, about: &str| {
        assert_eq!(app.set_refused(&place, layout), why, "{about}");
    };
    let with = |tabs: &[Value]| stack(&[&[chat()], tabs].concat());

    refused(deep(7, &chat()), "layout_too_deep", "seven");
    let threads = |count: usize| {
        let tabs: Vec<_> = (0..count).map(|_| tab("thread", new_id())).collect();
        with(&tabs)
    };
    refused(threads(48), "layout_too_many_tabs", "49");
    let programs: Vec<_> = (0..17).map(|_| tab("terminal", new_id())).collect();
    refused(with(&programs), "layout_too_many_programs", "17");
    let mut mixed = programs[..9].to_vec();
    mixed.extend((0..8).map(|_| tab("coding_run", new_id())));
    refused(with(&mixed), "layout_too_many_programs", "9 and 8");

    let previews = [file_tab(&file, true), file_tab(&file, true)];
    refused(with(&previews), "layout_invalid", "two previews");
    for ratio in [json!(0.01), json!(0.99), json!(-1), json!(3)] {
        let mut narrow = split(stack(&[chat()]), stack(&[tab("terminal", &*terminal)]));
        narrow["split"]["ratio"] = ratio.clone();
        refused(narrow, "layout_invalid", &ratio.to_string());
    }
    for ratio in [json!("half"), json!(null)] {
        let mut narrow = split(stack(&[chat()]), stack(&[tab("terminal", &*terminal)]));
        narrow["split"]["ratio"] = ratio.clone();
        refused(narrow, "bad_params", &ratio.to_string());
    }
    for kind in ["browser", "claude", "changes", "Terminal", ""] {
        refused(with(&[tab(kind, &*terminal)]), "bad_params", kind);
    }

    let bad = "tab_not_found";
    for kind in ["thread", "plan", "coding_run", "terminal"] {
        refused(with(&[tab(kind, new_id())]), bad, kind);
        refused(with(&[tab(kind, Value::Null)]), bad, kind);
        refused(with(&[tab(kind, "x")]), bad, kind);
    }
    refused(stack(&[tab("session", Value::Null)]), bad, "no session yet");
    refused(stack(&[tab("session", &*others)]), bad, "another session");
    refused(with(&[tab("plan", &*others)]), bad, "another one's plan");
    let gone = json!({"ref": new_id(), "folder_id": folder});
    refused(with(&[file_tab(&gone, false)]), bad, "no such file");
    let moved = json!({"ref": file["ref"], "folder_id": new_id()});
    refused(with(&[file_tab(&moved, false)]), bad, "of another folder");
    refused(with(&[file_tab(&file_there, false)]), bad, "opened there");
    refused(
        with(&[tab("thread", &*thread_there)]),
        bad,
        "a thread there",
    );
    refused(with(&[tab("terminal", &*foreign)]), bad, "another project");
    refused(with(&[tab("terminal", &*of_nobody)]), bad, "of no project");
    // One kind cannot be drawn as another one.
    refused(with(&[tab("terminal", &*run)]), bad, "a run as a terminal");
    refused(with(&[tab("coding_run", &*terminal)]), bad, "a shell");
    refused(
        with(&[tab("coding_run", &*runs_terminal)]),
        bad,
        "its shell",
    );
    let as_shell = with(&[tab("terminal", &*runs_terminal)]);
    refused(as_shell, "tab_is_coding_run", "its shell");

    refused(with(&[chat()]), "layout_invalid", "two chats");
    let one = tab("terminal", &*terminal);
    let mut again = one.clone();
    again["id"] = json!(new_id());
    refused(with(&[one.clone(), again]), "layout_invalid", "twice");
    let same_id = with(&[one.clone(), {
        let mut plan = tab("plan", &*own);
        plan["id"] = one["id"].clone();
        plan
    }]);
    refused(same_id, "layout_invalid", "one id for two");
    let empty = split(stack(&[chat()]), stack(&[]));
    refused(empty, "layout_invalid", "an empty pane");
    let mut titled = one.clone();
    titled["title"] = json!("claude");
    refused(with(&[titled]), "bad_params", "a title");

    assert_eq!(app.layout(&place), kept, "nothing has changed it");
}

/// The words of a refusal say what to do, and nothing of what was sent.
#[test]
fn refusals_are_for_people() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let app = &mut yard.scene.app;
    let own = app.new_session(&project);
    let place = session(&own);
    let chat = || tab("session", &*own);
    let many: Vec<_> = (0..48).map(|_| tab("thread", new_id())).collect();
    let (one, half) = (chat(), stack(&[]));
    for layout in [
        deep(7, &chat()),
        stack(&many),
        stack(&[chat(), tab("terminal", new_id())]),
        split(stack(&[one]), half),
    ] {
        let params = json!({"place": place, "layout": layout, "base_version": 0});
        let (code, message) = app.refusal("work_layout.set", params);
        assert!(message.len() < 200 && message.contains(' '), "{message}");
        for word in [code.as_str(), &own, "ref", "null", "node", "stack"] {
            assert!(!message.contains(word), "{message}");
        }
    }
}

/// Whatever is stored there, a session opens, and what was good in it stays.
#[test]
fn a_bad_layout_does_not_keep_a_session_from_opening() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let own = yard.scene.app.new_session(&project);
    let place = session(&own);
    let terminal = yard.scene.app.shell(Some(&project));
    let chat = tab("session", &*own);
    let shell = tab("terminal", &*terminal);
    let both = split(
        stack(std::slice::from_ref(&chat)),
        stack(std::slice::from_ref(&shell)),
    );
    let kept = yard.scene.app.set(&place, both.clone());
    let names = [format!("session {own}"), format!("terminal {terminal}")];

    let mut unknown = both.clone();
    unknown["split"]["direction"] = json!("diagonal");
    unknown["split"]["ratio"] = json!(12);
    let mut no_chat = both.clone();
    no_chat["split"]["a"] = stack(&[tab("browser", new_id())]);
    let mut gone = both.clone();
    gone["split"]["b"] = stack(&[tab("terminal", new_id()), shell, tab("thread", new_id())]);
    let two = split(both.clone(), stack(&[chat]));
    for (stored, about) in [
        (json!(null).to_string(), "nothing"),
        (json!([1, 2]).to_string(), "no layout"),
        (json!({"stack": "x"}).to_string(), "no stack"),
        (json!({"tree": both}).to_string(), "from a later version"),
        (unknown.to_string(), "words that nobody knows"),
        (no_chat.to_string(), "no chat"),
        (gone.to_string(), "things that are gone"),
        (two.to_string(), "two chats"),
    ] {
        store_layout(&yard, &own, &stored);
        let app = &mut yard.scene.app;
        let read = app.layout(&place);
        let mut found = tabs(&read["layout"]);
        found.sort();
        assert_eq!(found, names, "{about}: {read}");
        assert_eq!(app.layout(&place), read, "{about}: again");
        assert_eq!(read["version"], kept["version"], "reading stores nothing");
        // A window can go on from what it got.
        let again = app.set(&place, read["layout"].clone());
        assert_eq!(again, read, "{about}");
    }

    // The pane that had what is gone keeps its place, and what is left is shown.
    store_layout(&yard, &own, &gone.to_string());
    let read = yard.scene.app.layout(&place)["layout"].clone();
    assert_eq!(read["split"]["id"], both["split"]["id"]);
    let panes = stacks(&read);
    assert_eq!(panes[1]["active"], panes[1]["tabs"][0]["id"]);

    // With nothing but the chat there is one pane.
    let app = &mut yard.scene.app;
    app.call("terminal.close", json!({"id": terminal}));
    let alone = app.set(&place, stack(&[tab("session", &*own)]));
    store_layout(&yard, &own, "[]");
    let read = yard.scene.app.layout(&place);
    assert_eq!(tabs(&read["layout"]), names[..1]);
    assert_eq!(read["layout"]["stack"]["tabs"][0]["flags"], Value::Null);
    assert_eq!(read["version"], alone["version"]);
}

/// The chat can be closed in no window.
#[test]
fn the_chat_is_always_there() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let app = &mut yard.scene.app;
    let own = app.new_session(&project);
    let place = session(&own);
    let terminal = app.shell(Some(&project));
    for (layout, rest) in [
        (stack(&[]), None),
        (stack(&[tab("terminal", &*terminal)]), Some(&terminal)),
    ] {
        app.set(&place, layout);
        let mut names = vec![format!("session {own}")];
        names.extend(rest.map(|it| format!("terminal {it}")));
        assert_eq!(app.tabs_in(&place), names);
    }
}

#[test]
fn layout_place_is_session() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let (shed, _) = yard.another("shed");
    let app = &mut yard.scene.app;
    let new = json!({ "new": project });

    // A project that nobody has opened yet.
    let first = app.layout(&new);
    assert_eq!(tabs(&first["layout"]), ["session -"]);
    assert_eq!(first["version"], 0);
    assert_eq!(first["drawer"], Value::Null);
    assert_eq!(app.layout(&new), first, "with the same ids each time");

    // Nothing but a session, a project that has none yet, and home is a place.
    let ask = |place: Value| json!({ "place": place });
    let refused = |app: &mut delivery::Follower, place| app.code("work_layout.get", ask(place));
    assert_eq!(
        refused(app, json!({ "session": project })),
        "session_not_found"
    );
    for place in [json!({ "project": project }), json!(project), json!(null)] {
        assert_eq!(refused(app, place), "bad_params");
    }
    for unknown in [json!(new_id()), json!("x")] {
        let found = refused(app, json!({ "new": unknown }));
        assert_eq!(found, "project_not_found");
    }

    // Arranged before anything was said, and then something is.
    let terminal = app.shell(Some(&project));
    let shell = tab("terminal", &*terminal);
    let to_come = tab("session", Value::Null);
    let both = split(stack(std::slice::from_ref(&to_come)), stack(&[shell]));
    let arranged = app.set(&new, both.clone());
    assert_eq!(arranged["layout"], both);
    for (kind, of) in [("thread", new_id()), ("plan", new_id()), ("file", new_id())] {
        let mut bad = tab(kind, of);
        if kind == "file" {
            bad["flags"] = json!({"folder": new_id(), "preview": false, "view": "diff"});
        }
        let layout = stack(&[to_come.clone(), bad]);
        assert_eq!(app.set_refused(&new, layout), "tab_not_allowed", "{kind}");
    }
    let own = app.new_session(&project);
    let foreign = app.new_session(&shed);
    let wrong = json!({"project_id": project, "session_id": foreign});
    assert_eq!(app.code("work_layout.adopt", wrong), "session_not_found");
    assert_eq!(app.layout(&new), arranged);

    let adopt = json!({"project_id": project, "session_id": own});
    let adopted = app.call("work_layout.adopt", adopt.clone());
    let mut expected = both;
    expected["split"]["a"]["stack"]["tabs"][0]["ref"] = json!(own);
    assert_eq!(adopted["layout"], expected);
    assert_eq!(adopted["place"], session(&own));
    assert_eq!(app.layout(&session(&own)), adopted);
    assert_eq!(app.place_of("terminal", &terminal), session(&own));
    // The project is as if nobody had opened it, for the next session.
    assert_eq!(app.layout(&new), first);
    // Another window that says the same changes nothing.
    assert_eq!(app.call("work_layout.adopt", adopt.clone()), adopted);
    app.set(&new, stack(&[tab("session", Value::Null)]));
    assert_eq!(app.call("work_layout.adopt", adopt), adopted);

    // A session is no tab of another one's place.
    let place = session(&own);
    let layout = stack(&[tab("session", &*foreign)]);
    assert_eq!(app.set_refused(&place, layout), "tab_not_found");
    let with_foreign = stack(&[tab("session", &*own), tab("session", &*foreign)]);
    assert_eq!(app.set_refused(&place, with_foreign), "tab_not_found");

    // Terminals without a project have a place, and nothing else is in there.
    let home = json!("home");
    let nothing = app.layout(&home);
    assert_eq!(tabs(&nothing["layout"]), [""; 0]);
    for (kind, of) in [
        ("session", json!(own)),
        ("session", json!(null)),
        ("plan", json!(own)),
        ("thread", json!(new_id())),
    ] {
        let layout = stack(&[tab(kind, of)]);
        assert_eq!(app.set_refused(&home, layout), "tab_not_allowed", "{kind}");
    }
    let mut file = tab("file", new_id());
    file["flags"] = json!({"folder": new_id(), "preview": false, "view": "diff"});
    assert_eq!(app.set_refused(&home, stack(&[file])), "tab_not_allowed");
    let of_nobody = app.shell(None);
    app.set(&home, stack(&[tab("terminal", &*of_nobody)]));
    assert_eq!(app.tabs_in(&home), [format!("terminal {of_nobody}")]);
    let of_project = app.shell(Some(&project));
    let layout = stack(&[tab("terminal", &*of_project)]);
    assert_eq!(app.set_refused(&home, layout), "tab_not_found");
}

#[test]
fn drawer_state_validated() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let (shed, _) = yard.another("shed");
    write(&yard.folder.join("notes.txt"), "one\n");
    let app = &mut yard.scene.app;
    let own = app.new_session(&project);
    let other = app.new_session(&project);
    let place = session(&own);
    let folder = folder_of(app, &project);
    let foreign = folder_of(app, &shed);
    let file = app.file_ref(&own, &folder, "notes.txt");
    let file_there = app.file_ref(&other, &folder, "notes.txt");

    let first = app.layout(&place)["drawer"].clone();
    assert_eq!(first["open"], false);
    assert_eq!(first["folder"], Value::Null);
    let mut kept = drawer(json!({}));
    for (more, why) in [
        (json!({}), None),
        (json!({"part": "files", "width": 280}), None),
        (json!({"part": "pull_request", "width": 640}), None),
        (json!({"compare": "uncommitted"}), None),
        (json!({"folder": folder, "selection": file["ref"]}), None),
        (json!({"part": "blame"}), Some("bad_params")),
        (json!({"part": "terminal"}), Some("bad_params")),
        (json!({"compare": "main"}), Some("bad_params")),
        (json!({"title": "x"}), Some("bad_params")),
        (json!({"width": -5}), Some("bad_params")),
        (json!({"width": 279}), Some("drawer_invalid")),
        (json!({"width": 641}), Some("drawer_invalid")),
        (json!({"selection": new_id()}), Some("drawer_invalid")),
        (json!({"selection": "notes.txt"}), Some("drawer_invalid")),
        // The same file, and the session has to have opened it.
        (
            json!({"selection": file_there["ref"]}),
            Some("drawer_invalid"),
        ),
        (json!({"folder": foreign}), Some("drawer_invalid")),
        (json!({"folder": project}), Some("drawer_invalid")),
        (json!({"folder": new_id()}), Some("drawer_invalid")),
    ] {
        let drawer = drawer(more);
        let answer = app.set_drawer(&place, drawer.clone());
        assert_eq!(answer["error"]["code"].as_str(), why, "{drawer}");
        if why.is_none() {
            assert_eq!(answer["result"]["drawer"], drawer);
            kept = drawer;
        }
        assert_eq!(app.layout(&place)["drawer"], kept);
    }
    // Who moves a tab says nothing about the drawer, and it stays.
    let layout = stack(&[tab("session", &*own), tab("plan", &*own)]);
    assert_eq!(app.set(&place, layout)["drawer"], kept);

    let of_nobody = app.shell(None);
    let home = json!("home");
    app.set(&home, stack(&[tab("terminal", &*of_nobody)]));
    for place in [home, json!({ "new": project })] {
        let answer = app.set_drawer(&place, drawer(json!({})));
        assert_eq!(answer["error"]["code"], "drawer_invalid", "{place}");
        assert_eq!(app.layout(&place)["drawer"], Value::Null);
    }

    // A path that the drawer shows and no tab does comes with it.
    kept = drawer(json!({"folder": folder, "selection": file["ref"], "width": 300}));
    let answer = app.set_drawer(&place, kept.clone());
    assert_eq!(
        answer["result"]["files"],
        json!([{"ref": file["ref"], "folder_id": folder, "path": {"text": "notes.txt"}}])
    );
    let before = app.layout(&place);
    let mut yard = yard.next_engine(true);
    let app = &mut yard.scene.app;
    assert_eq!(app.layout(&place), before);

    // The folder is given up, and then the drawer is not about it any more.
    app.value("project.close", json!({"id": project}));
    let db = layout::database(&yard.scene.engine.data_dir());
    let changed = db.execute(
        "UPDATE workspace SET state = 'forgotten' WHERE id = ?1",
        [&folder],
    );
    assert_eq!(changed.expect("updates"), 1);
    let app = &mut yard.scene.app;
    let left = app.layout(&place)["drawer"].clone();
    assert_eq!(left["folder"], Value::Null);
    assert_eq!(left["width"], 300);
    assert_eq!(id(&app.value("session.get", json!({"id": own}))), own);
}
