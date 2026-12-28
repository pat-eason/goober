//! What the user calls a terminal, and that no program has a say in it or in
//! what a tab is.

mod agents;
mod common;
mod delivery;
mod layout;
mod projws;
mod workspace;

use std::collections::BTreeSet;
use std::path::Path;

use agents::Yard;
use layout::{
    Arrange, all_stored, another_window, database, session, sources, stack, tab, told,
    until_it_can_resume,
};
use projws::files_with;
use serde_json::{Value, json};
use workspace::{App, Canary, id};

#[test]
fn terminal_rename() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let (run, tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    let app = &mut yard.scene.app;
    let shell = app.shell(Some(&project));
    let of_nobody = app.shell(None);
    let rename = |id: &str, name: &str| json!({"id": id, "name": name});
    let words = [(); 2].map(|()| Canary::new());

    // That of a coding run has a name of its own like any other.
    for terminal in [&shell, &of_nobody, &tool.terminal] {
        // Without what goes on in it, which only this one is asked for.
        let get = |app: &mut delivery::Follower| {
            let mut found = app.value("terminal.get", json!({"id": terminal}));
            found["screen"]["activity"].take();
            found
        };
        let before = get(app);
        assert_eq!(before["name"], Value::Null, "nobody has named it");
        let named = app.value("terminal.rename", rename(terminal, " dev server\t"));
        assert_eq!(named["name"], json!({"text": "dev server"}));
        assert_eq!(get(app), named);
        // Everything else of it is as it was.
        let mut same = before.clone();
        same["name"] = named["name"].clone();
        assert_eq!(named, same);

        let hidden = "log\u{202e}txt.exe\u{200b}\u{7}";
        let named = app.value("terminal.rename", rename(terminal, hidden));
        let shown = json!({"text": "log<U+202E>txt.exe<U+200B><U+0007>"});
        assert_eq!(named["name"], shown);
        // Undo sends back what was there.
        let back = app.value("terminal.rename", rename(terminal, "dev server"));
        assert_eq!(back["name"], json!({"text": "dev server"}));
        let again = shown["text"].as_str().expect("a text");
        let again = app.value("terminal.rename", rename(terminal, again));
        assert_eq!(again["name"], shown);
        let none = app.value("terminal.rename", rename(terminal, "  "));
        assert_eq!(none, before, "an empty name is none");
    }
    let refused = |app: &mut delivery::Follower, id: &str, name: &str| {
        app.refusal("terminal.rename", rename(id, name))
    };
    let (code, message) = refused(app, &shell, &"x".repeat(101));
    assert_eq!(code, "text_too_long");
    assert!(message.contains("100 characters"), "{message}");
    // Written out it is longer, and that is what everybody would see.
    let (code, _) = refused(app, &shell, &"\u{202e}".repeat(20));
    assert_eq!(code, "text_too_long");
    for unknown in ["x", &project] {
        assert_eq!(refused(app, unknown, "y").0, "terminal_not_found");
    }
    let of_run = app.code("terminal.rename", rename(&run, "y"));
    assert_eq!(of_run, "terminal_not_found");

    // Told to every window, without the name. The same name again is no news.
    let mut other = another_window(&yard.scene.engine);
    let app = &mut yard.scene.app;
    let seq = app.call("terminal.get", json!({"id": shell}))["seq"].clone();
    other.subscribe(seq.as_u64().expect("a number"));
    for word in &words {
        for _ in 0..2 {
            app.value("terminal.rename", rename(&shell, &word.0));
        }
    }
    let last = app.agent("last");
    let told = told(&mut other, "terminal.renamed", &last);
    assert_eq!(told.len(), 2, "{told:?}");
    assert_eq!(told[0]["entity_id"], *shell);
    assert!(
        !words
            .iter()
            .any(|it| it.is_in(json!(told).to_string().as_bytes()))
    );
    // The log of events knows which text it was before, for the purge.
    let earlier = "SELECT c.body FROM events AS e JOIN content AS c
         ON c.id = json_extract(e.payload, '$.data.previous_name_content_id')
         WHERE e.kind = 'terminal.renamed' ORDER BY e.seq DESC";
    assert_eq!(app.query(earlier)[0], [&*words[0].0]);
    let events = app.query("SELECT kind || entity_id || payload FROM events");
    for event in events.iter().flatten() {
        assert!(
            !words.iter().any(|it| it.is_in(event.as_bytes())),
            "{event}"
        );
    }
    let named = json!({"text": words[1].0});
    let mut yard = yard.next_engine(true);
    let app = &mut yard.scene.app;
    let found = app.value("terminal.get", json!({"id": shell}));
    assert_eq!((&found["name"], &found["state"]), (&named, &json!("lost")));
    let list = app.call("terminal.list", json!({}));
    let mut listed = list["items"].as_array().expect("a list").iter();
    let listed = listed.find(|it| id(it) == shell);
    assert_eq!(listed.expect("is listed")["name"], named);
    // It can still get a name, or lose it, when it has ended.
    let left = app.value("terminal.rename", rename(&shell, "old"));
    assert_eq!(left["name"], json!({"text": "old"}));
    assert_eq!(app.call("test.rebuild", json!({})), true);

    // A purge gets the name and the ones before it.
    assert!(!files_with(&yard.scene.engine, &[&words[0], &words[1]]).is_empty());
    let app = &mut yard.scene.app;
    app.value("project.close", json!({"id": project}));
    let purged = app.value("project.purge", json!({"id": project}));
    assert_eq!(purged["finished"], true);
    let left = files_with(&yard.scene.engine, &[&words[0], &words[1]]);
    assert_eq!(left, [""; 0]);
    let app = &mut yard.scene.app;
    let found = app.value("terminal.get", json!({"id": shell}));
    assert_eq!(found["name"], "purged");
}

/// For the user a run that goes on is the same thing, though its program is in
/// another terminal.
#[test]
fn a_run_keeps_its_name() {
    let mut yard = Yard::new();
    let (run, tool) = yard.start(json!({}));
    until_it_can_resume(&mut yard, &run, "idle");
    let rename = |id: &str, name: &str| json!({"id": id, "name": name});
    let app = &mut yard.scene.app;
    app.value("terminal.rename", rename(&tool.terminal, "the parser"));
    yard.park(&run);
    let next = yard.resume(&run, json!({}));
    assert_ne!(next.terminal, tool.terminal);
    let app = &mut yard.scene.app;
    let named = |app: &mut delivery::Follower, id: &str| {
        app.value("terminal.get", json!({"id": id}))["name"].clone()
    };
    assert_eq!(named(app, &next.terminal), json!({"text": "the parser"}));
    // Each has it for itself from then on.
    app.value("terminal.rename", rename(&next.terminal, ""));
    assert_eq!(named(app, &tool.terminal), json!({"text": "the parser"}));
    until_it_can_resume(&mut yard, &run, "idle");
    yard.park(&run);
    let last = yard.resume(&run, json!({}));
    let app = &mut yard.scene.app;
    assert_eq!(named(app, &last.terminal), Value::Null);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A shell that prints all that a coding tool prints stays a shell without a
/// name.
#[test]
fn layout_kinds_never_from_output() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let title = Canary::new();
    let app = &mut yard.scene.app;
    let own = app.new_session(&project);
    let place = session(&own);
    // The words are in a file, so that they are in no argument.
    let script = yard.folder.join("loud.sh");
    let word = &title.0;
    let text = format!(
        "for end in '\\007' '\\033\\\\'; do
           for code in 0 1 2 9 99 777; do printf \"\\033]$code;claude {word}$end\"; done
         done
         printf '\\033]633;P;Title={word}\\007\\033[21t\\033kclaude {word}\\033\\\\'
         printf '{{\"kind\":\"coding_run\",\"ref\":\"{own}\"}}\\n'
         printf 'printed\\n'
         exec cat\n"
    );
    projws::write(&script, &text);
    let app = &mut yard.scene.app;
    let shell = app.program(Some(&project), &["/bin/sh", "loud.sh"]);
    let before = app.set(
        &place,
        stack(&[tab("session", &*own), tab("terminal", &*shell)]),
    );
    app.wait_until_shown(&shell, "printed");
    assert_eq!(app.layout(&place), before);
    assert_eq!(
        app.tabs_in(&place),
        [format!("session {own}"), format!("terminal {shell}")]
    );
    let found = app.value("terminal.get", json!({"id": shell}));
    assert_eq!(found["name"], Value::Null);
    assert!(!title.is_in(all_stored(app).as_bytes()));
    let as_run = stack(&[tab("session", &*own), tab("coding_run", &*shell)]);
    assert_eq!(app.set_refused(&place, as_run), "tab_not_found");

    // In no row, and in no file of the engine's.
    let everything = files_with(&yard.scene.engine, &[&title]);
    assert_eq!(everything, [""; 0]);

    // The user's own name stays, whatever the program says next.
    let app = &mut yard.scene.app;
    let named = json!({"id": shell, "name": "mine"});
    app.value("terminal.rename", named);
    let more = "\u{1b}]0;claude\u{7}more\r";
    app.call("terminal.input", json!({"id": shell, "data": more}));
    app.wait_until_shown(&shell, "more");
    let found = app.value("terminal.get", json!({"id": shell}));
    assert_eq!(found["name"], json!({"text": "mine"}));
}

/// The database itself keeps a shell from being a run's terminal in a layout.
#[test]
fn a_terminal_of_a_run_cannot_be_entered() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let (_, tool) = yard.start(json!({}));
    let app = &mut yard.scene.app;
    let own = app.new_session(&project);
    app.set(
        &session(&own),
        stack(&[tab("session", &*own), tab("plan", &*own)]),
    );
    let db = database(&yard.scene.engine.data_dir());
    let refused = db.execute(
        "INSERT INTO work_layout_ref (kind, ref, place_kind, place_id)
         VALUES ('terminal', ?1, 'session', ?2)",
        [&tool.terminal, &own],
    );
    let why = refused.expect_err("belongs to the run").to_string();
    assert!(why.contains("belongs to a coding run"), "{why}");
}

/// Whether code changes a row of `terminal` and its name with it. No table of the
/// log is changed in another way.
fn names_a_terminal(code: &str) -> bool {
    code.split("RowChange::").skip(1).any(|after| {
        let mut open = 0;
        let end = after.find(|it| {
            open += i32::from(it == '(') - i32::from(it == ')');
            it == ')' && open == 0
        });
        let change = &after[..end.unwrap_or(after.len())];
        change.contains("\"terminal\"") && change.contains("name_content_id")
    })
}

/// Which code writes a layout or the name of a terminal, over all crates. Who
/// adds a place to this list has to be sure that what is written there comes
/// from the user, and from nothing that a program, a file or an agent said.
#[test]
fn few_places_write_a_layout() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("a parent");
    let mut writes = BTreeSet::new();
    let mut names = BTreeSet::new();
    for entry in std::fs::read_dir(crates).expect("lists") {
        let dir = entry.expect("an entry").path();
        if !dir.join("src").is_dir() {
            continue;
        }
        let name = dir
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        for (file, code) in sources(&dir) {
            let code = code.split("#[cfg(test)]").next().unwrap_or_default();
            let place = format!("{name}/{file}");
            let calls = [
                "set_work_layout(",
                "forget_work_layout(",
                "show_work_layout(",
                "INTO work_layout",
                "UPDATE work_layout",
                "DELETE FROM work_layout",
                "\"work_layout_file\"",
            ];
            if calls.iter().any(|it| code.contains(it)) {
                writes.insert(place.clone());
            }
            if names_a_terminal(code) {
                names.insert(place);
            }
        }
    }
    let engine = |file: &str| format!("goober-engine/src/services/{file}");
    let short = |all: BTreeSet<String>| -> BTreeSet<String> {
        let long = |it: String| it.replacen('/', "/src/", 1);
        all.into_iter().map(long).collect()
    };
    let expected = [
        engine("work_layout.rs"),
        // Takes it away together with a project whose folder could not be made.
        engine("workspace/projects.rs"),
        // Takes the layout away that a purged project has for its next session.
        engine("workspace/purge.rs"),
        // Only says of the tables that the search has nothing of them.
        "goober-search/src/catalog.rs".to_owned(),
        "goober-store/src/work_layout.rs".to_owned(),
    ];
    assert_eq!(short(writes), expected.into());
    let expected = [
        engine("terminal/names.rs"),
        // Gives the next terminal of a run the name of the one before it.
        engine("terminal/rows.rs"),
    ];
    assert_eq!(short(names), expected.into());

    // The service has no way to what a program shows or a tool reports.
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (file, code) in sources(top) {
        let of_layouts = file.starts_with("services/work_layout");
        if !of_layouts && file != "services/terminal/names.rs" {
            continue;
        }
        let code = code.split("#[cfg(test)]").next().unwrap_or_default();
        for word in [
            "goober_term",
            "hooks",
            "goober_agents",
            ".screen(",
            "title(",
        ] {
            assert!(!code.contains(word), "{file} knows {word}");
        }
    }
}
