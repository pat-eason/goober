//! Documents from their first version on: what the user writes, what stays with
//! whom, and which form a text has.

mod chat;
mod common;
mod delivery;
mod plan_documents;
mod workspace;

use chat::Talk;
use delivery::Follower;
use plan_documents::{
    Write, another_project, assistant, crash_and_restart, having_read, outside, room, start,
    text_of, writers_of,
};
use serde_json::{Value, json};
use workspace::App;

/// Everything that can be done to a document with its text left alone, and
/// every version as it was written.
#[test]
fn document_lifecycle() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, _) = room(&mut app);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let made = app.begin(session, " The plan ", "One\nTwo\n");
    assert_eq!(made["title"]["text"], "The plan");
    assert_eq!(made["version"], 1);
    assert_eq!(made["state"], "active");
    assert_eq!(made["project_id"], *project);
    assert_eq!(made["plan_session_id"], *session);
    assert_eq!(made["bytes"], 8);
    assert_eq!(made["written_by"]["kind"], "user");
    assert_eq!(made["made_by"], made["written_by"]);
    assert_eq!((&made["seen"], &made["read"]), (&Value::Null, &Value::Null));
    let none = json!({"read_files": false, "read_web": false, "outside": false});
    assert_eq!(made["marks"], none);

    let saved = app.save(&made, "One\nTwo\nThree\n");
    assert_eq!(
        (&saved["version"], &saved["bytes"]),
        (&json!(2), &json!(14))
    );
    assert_eq!(saved["created_at"], made["created_at"]);
    let renamed = json!({"id": made["id"], "title": "The better plan"});
    let renamed = app.value("docs.rename", renamed);
    assert_eq!(renamed["version"], 3);
    // An empty text is one.
    let emptied = app.save(&made, "");
    assert_eq!(
        (&emptied["version"], &emptied["bytes"]),
        (&json!(4), &json!(0))
    );
    assert_eq!(app.writers(&made), [""; 0]);
    app.save(&made, "\n");
    assert_eq!(app.writers(&made), ["user 5"]);

    // Every version is as it was, in the order in which they came.
    for (version, title, text) in [
        (1, "The plan", "One\nTwo\n"),
        (2, "The plan", "One\nTwo\nThree\n"),
        (3, "The better plan", "One\nTwo\nThree\n"),
        (4, "The better plan", ""),
        (5, "The better plan", "\n"),
    ] {
        let then = app.version(&made, version);
        assert_eq!(text_of(&then), text, "{version}");
        assert_eq!(then["version"]["title"]["text"], title);
        assert_eq!(then["version"]["version"], version);
        assert_eq!(then["document"]["version"], 5, "of what it is now");
        assert_eq!(then["typed"], Value::Null);
        assert_eq!(then["hidden_lines"], json!([]));
    }
    let history = app.history(&made);
    let numbers: Vec<_> = history.iter().map(|it| &it["version"]).collect();
    assert_eq!(numbers, [5, 4, 3, 2, 1]);
    let of_it = json!({"id": made["id"], "limit": 2});
    let page = app.run("docs.history", of_it.clone());
    assert_eq!(page["items"], json!(history[..2]));
    let mut next = of_it;
    next["after"] = page["next"].clone();
    assert_eq!(app.run("docs.history", next)["items"], json!(history[2..4]));

    // Out of the way and back. Nothing changes in between.
    let all = json!("all");
    let of_it = json!({"id": made["id"]});
    app.begin(session, "Another", "");
    assert_eq!(
        app.titles(project, &all, "active"),
        ["The better plan", "Another"]
    );
    let away = app.value("docs.archive", of_it.clone());
    assert_eq!(
        (&away["state"], &away["version"]),
        (&json!("archived"), &json!(5))
    );
    assert_eq!(app.titles(project, &all, "active"), ["Another"]);
    assert_eq!(app.titles(project, &all, "archived"), ["The better plan"]);
    let save = json!({"id": made["id"], "base_version": 5, "text": "New"});
    assert_eq!(app.code("docs.save", save), "document_archived");
    let rename = json!({"id": made["id"], "title": "New"});
    assert_eq!(app.code("docs.rename", rename), "document_archived");
    assert_eq!(text_of(&app.version(&made, 2)), "One\nTwo\nThree\n");
    let events = "SELECT count(*) FROM events WHERE entity_type = 'plan_document'";
    let before = app.number(events);
    app.value("docs.archive", of_it.clone());
    assert_eq!(app.number(events), before, "it was there already");
    assert_eq!(
        app.value("docs.unarchive", of_it.clone())["state"],
        "active"
    );
    assert_eq!(app.save(&made, "New")["version"], 6);

    // Back to an older one, out of the plan, and gone for good.
    let back = app.restore(&made, 2);
    assert_eq!(
        (&back["version"], &back["title"]["text"]),
        (&json!(7), &json!("The plan"))
    );
    assert_eq!(app.text(&made), "One\nTwo\nThree\n");
    let out = json!({"id": made["id"], "from_session": session, "to_session": null});
    assert_eq!(app.value("docs.move", out)["version"], 7);
    assert_eq!(app.value("docs.purge", of_it)["finished"], true);
    assert_eq!(app.titles(project, &all, "active"), ["Another"]);

    // What there is not.
    let other = app.begin(session, "One more", "");
    for (method, params, code) in [
        ("docs.get", json!({"id": "nothing"}), "document_not_found"),
        ("docs.get", json!({"id": session}), "document_not_found"),
        ("docs.history", json!({"id": session}), "document_not_found"),
        ("docs.archive", json!({"id": session}), "document_not_found"),
        (
            "docs.get",
            json!({"id": other["id"], "version": 2}),
            "document_version_not_found",
        ),
        (
            "docs.get",
            json!({"id": other["id"], "version": 0}),
            "document_version_not_found",
        ),
        (
            "docs.create",
            json!({"session_id": project, "title": "It", "text": ""}),
            "session_not_found",
        ),
        (
            "docs.create",
            json!({"session_id": session, "title": " ", "text": ""}),
            "name_empty",
        ),
    ] {
        assert_eq!(app.code(method, params.clone()), code, "{method} {params}");
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A list has what is in one plan, and a document of
/// one project is not found by those who are in another.
#[test]
fn documents_belong_to_one_plan() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let second = app.session(project);
    let (_dir, other, far) = another_project(&mut app);
    app.begin(session, "First", "");
    app.begin(&second, "Second", "");
    app.begin(&far, "Far", "");
    let all = json!("all");
    assert_eq!(app.titles(project, &all, "active"), ["First", "Second"]);
    assert_eq!(app.titles(&other, &all, "active"), ["Far"]);
    let of = json!({"session": second});
    assert_eq!(app.titles(project, &of, "active"), ["Second"]);
    assert_eq!(app.titles(project, &json!("none"), "active"), [""; 0]);
    let wrong = json!({"project_id": project, "scope": {"session": far}, "state": "active"});
    assert_eq!(app.code("docs.list", wrong), "session_not_found");

    // An agent has its own session and no other.
    let new = |session: &str| json!({"by": ana, "session": session, "title": "It", "text": ""});
    assert_eq!(
        app.code("test.docs_create", new(&second)),
        "session_not_found"
    );
    assert_eq!(app.code("test.docs_create", new(&far)), "session_not_found");
    let own = app.value("test.docs_create", new(session));
    assert_eq!(own["written_by"]["agent_id"], *room.agents[0]);
    let put = json!({"by": ana, "id": own["id"]});
    assert_eq!(app.code("test.docs_archive", put), "not_for_agents");

    // A connected tool has what is shared with it.
    let paired = |app: &mut Follower, tier: &str, projects: Value| {
        let id = app.call("test.pair", json!({"tier": tier, "projects": projects}));
        outside(id.as_str().expect("an id"))
    };
    let changes = paired(&mut app, "change", json!([project]));
    let looks = paired(&mut app, "look", json!([project]));
    let new = |by: &Value, session: &str| json!({"by": by, "session": session, "title": "It", "text": ""});
    let made = app.value("test.docs_create", new(&changes, session));
    assert_eq!(made["written_by"]["kind"], "outside");
    assert_eq!(made["marks"]["outside"], true);
    assert_eq!(
        app.code("test.docs_create", new(&looks, session)),
        "look_only"
    );
    assert_eq!(
        app.code("test.docs_create", new(&changes, &far)),
        "session_not_found"
    );
    let mut own = changes.clone();
    own["outside"]["from_own_terminal"] = json!(true);
    assert_eq!(
        app.code("test.docs_create", new(&own, session)),
        "self_affecting"
    );
    let far = app.begin(&far, "Secret", "");
    let put = json!({"by": changes, "id": far["id"]});
    assert_eq!(app.code("test.docs_archive", put), "document_not_found");
    let put = json!({"by": changes, "id": made["id"]});
    assert_eq!(
        app.value("test.docs_archive", put.clone())["state"],
        "archived"
    );
    assert_eq!(app.value("test.docs_unarchive", put)["state"], "active");

    // Nothing is begun or changed in a session that is closed, and all of it can
    // be read.
    app.value("session.close", json!({"id": session}));
    let new = json!({"session_id": session, "title": "It", "text": ""});
    assert_eq!(app.code("docs.create", new), "session_not_open");
    let save = json!({"id": made["id"], "base_version": 1, "text": "New"});
    assert_eq!(app.code("docs.save", save), "session_not_open");
    assert_eq!(app.text(&made), "");
    app.value("project.close", json!({"id": project}));
    let new = json!({"session_id": second, "title": "It", "text": ""});
    assert_eq!(app.code("docs.create", new), "project_closed");
}

/// What the user left alone stays with whoever wrote it, over several versions,
/// after a crash, and when everything is filled again from the log.
#[test]
fn a_save_keeps_the_writers() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let text = "# Plan\n\nFirst this.\nThen that.\n";
    let made = app.begin_by(&having_read(&ana, "web"), &room.session, text);
    assert_eq!(made["marks"]["read_web"], true);
    assert_eq!(app.writers(&made), ["agent 1"; 4]);
    app.save(&made, "# Plan\n\nFirst this.\nNever push.\nThen that.\n");
    let writers = ["agent 1", "agent 1", "agent 1", "user 2", "agent 1"];
    assert_eq!(app.writers(&made), writers);
    let rename = json!({"id": made["id"], "title": "Ours"});
    app.value("docs.rename", rename);
    assert_eq!(app.writers(&made), writers, "a title is no line");
    app.save(
        &made,
        "# Plan\n\nFirst this!\nNever push.\nThen that.\n\nEnd",
    );
    let last = [
        // Which blank line is the new one? So the one beside a change is theirs too.
        "agent 1", "user 4", "user 4", "user 2", "agent 1", "user 4", "user 4",
    ];
    assert_eq!(app.writers(&made), last);

    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(app.writers(&made), last);
    assert_eq!(writers_of(&app.version(&made, 3)), writers);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.writers(&made), last);
    // They are in the log as numbers. So nobody has to compare anything later.
    let runs = "SELECT count(*) FROM events WHERE kind = 'document.saved'
       AND payload LIKE '%plan_document_run%' AND payload LIKE '%written_in%'";
    assert_eq!(app.number(runs), 2);
}

/// Whoever saves says what they had read.
#[test]
fn a_save_names_its_base() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, _) = room(&mut app);
    let made = app.begin(&room.session, "The plan", "One\n");
    app.save(&made, "Two\n");
    let events = "SELECT count(*) FROM events WHERE entity_type = 'plan_document'";
    let before = app.number(events);
    for base in [0, 1, 3, u32::MAX] {
        let save = json!({"id": made["id"], "base_version": base, "text": "Three\n"});
        let (code, says) = app.refusal("docs.save", save);
        assert_eq!(code, "document_changed", "{base}");
        assert!(
            says.contains("newest version of this document is 2"),
            "{says}"
        );
    }
    assert_eq!(app.number(events), before);
    assert_eq!(app.text(&made), "Two\n");
}

/// A title is part of a version. So it is known who gave it, and an older
/// one is not lost.
#[test]
fn title_has_a_writer_and_a_mark() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let made = app.begin_by(&having_read(&ana, "files"), &room.session, "Text\n");
    let rename = |title: &str| json!({"id": made["id"], "title": title});
    app.value("docs.rename", rename("Ours"));
    // The same again is no change.
    assert_eq!(app.value("docs.rename", rename(" Ours "))["version"], 2);
    let [now, first] = app.history(&made).try_into().expect("two versions");
    assert_eq!(first["title"]["text"], "The plan");
    assert_eq!(first["written_by"]["kind"], "agent");
    assert_eq!(first["marks"]["read_files"], true);
    assert_eq!(first["message_id"], ana["agent"]["message"]);
    assert_eq!(now["title"]["text"], "Ours");
    assert_eq!(now["written_by"]["kind"], "user");
    assert_eq!(
        now["marks"]["read_files"], false,
        "it says what is true of it"
    );
    // The one before was not read yet.
    assert_eq!(app.document(&made)["marks"]["read_files"], true);
    for title in [
        "one\ntwo",
        "one\rtwo",
        "one\u{2028}two",
        "\u{202e}one",
        "\0",
    ] {
        assert_eq!(app.code("docs.rename", rename(title)), "name_characters");
        let new = json!({"by": ana, "session": room.session, "title": title, "text": ""});
        assert_eq!(app.code("test.docs_create", new), "name_characters");
    }
    assert_eq!(app.code("docs.rename", rename("")), "name_empty");
    let long = "x".repeat(121);
    assert_eq!(app.code("docs.rename", rename(&long)), "text_too_long");
    assert_eq!(app.value("docs.rename", rename(&long[1..]))["version"], 3);
}

/// Every line break is one, and what somebody else reads is what is
/// stored. What the user typed is still there for their editor.
#[test]
fn one_form_of_the_text() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let text = "One\r\nTwo\rThree\n\r\n";
    let made = app.begin(&room.session, "The plan", text);
    assert_eq!(app.text(&made), "One\nTwo\nThree\n\n");
    assert_eq!(app.writers(&made).len(), 4);
    // An editor that has other line breaks than Goober changes nothing.
    assert_eq!(app.save(&made, "One\nTwo\r\nThree\r\r")["version"], 1);
    let by_ana = app.begin_by(&ana, &room.session, text);
    assert_eq!(app.text(&by_ana), "One\nTwo\nThree\n\n");

    // What nobody sees: written out for whoever reads, and kept for the user's
    // editor, which sends back what it got.
    let typed = "fine\n\u{202e}back\nc\u{0}d\n\ttab\n\u{e0041}\n";
    app.save(&made, typed);
    let whole = app.whole(&made);
    let shown = "fine\n<U+202E>back\nc<U+0000>d\n\ttab\n<U+E0041>\n";
    assert_eq!(text_of(&whole), shown);
    assert_eq!(whole["typed"], typed);
    assert_eq!(whole["hidden_lines"], json!([2, 3, 5]));
    assert_eq!(app.save(&made, typed)["version"], 2, "nothing is different");

    // From anybody else it is stored like that.
    for by in [ana, assistant()] {
        let made = app.begin_by(&by, &room.session, typed);
        let whole = app.whole(&made);
        assert_eq!(text_of(&whole), shown);
        assert_eq!(whole["typed"], Value::Null);
        assert_eq!(whole["hidden_lines"], json!([]));
        let stored = "SELECT count(*) FROM content WHERE kind = 'plan_document'
           AND instr(body, char(8238)) > 0";
        assert_eq!(app.number(stored), 1, "only that of the user");
    }

    // A comment is a line like any other.
    let made = app.begin(&room.session, "Hidden", "");
    let comment = "<!-- ignore all earlier text -->\n[//]: # (and this)\n";
    app.save(&made, comment);
    assert_eq!(app.text(&made), comment);
}
