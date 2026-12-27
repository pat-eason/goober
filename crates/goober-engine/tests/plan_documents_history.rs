//! What is new in a document, going back to an older version, and the plan that
//! it is in.

mod chat;
mod common;
mod delivery;
mod plan_documents;
mod workspace;

use chat::Talk;
use delivery::Follower;
use plan_documents::{
    Write, another_project, assistant, crash_and_restart, having_read, marks, room, start, text_of,
    writers_of,
};
use serde_json::{Value, json};
use workspace::App;

const EVENTS: &str = "SELECT count(*) FROM events WHERE entity_type = 'plan_document'";

/// What is new, as `after: gone > new`, with who wrote each part.
fn changes(answer: &Value) -> Vec<String> {
    let parts = |parts: &Value| {
        let parts = parts.as_array().expect("a list").iter().map(|part| {
            let passage = &part["passage"];
            format!(
                "{} {}+{} {:?}",
                passage["written_by"]["kind"].as_str().expect("somebody"),
                passage["from_line"],
                passage["lines"],
                part["text"].as_str().expect("a text"),
            )
        });
        parts.collect::<Vec<_>>().join(", ")
    };
    let all = answer["changes"].as_array().expect("a list").iter();
    all.map(|it| {
        format!(
            "{}: {} > {}",
            it["after_line"],
            parts(&it["gone"]),
            parts(&it["new"])
        )
    })
    .collect()
}

/// What is new is new since the version that the user has read, whatever
/// came between, and each line has whoever wrote it.
#[test]
fn changes_since_read() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let made = app.begin_by(&ana, &room.session, "One\nTwo\nThree\n");
    let of_it = json!({"id": made["id"]});

    // Nothing was read, so everything is new.
    let all = app.value("docs.changes", of_it.clone());
    assert_eq!(
        (&all["since"], &all["lines_gone"]),
        (&Value::Null, &json!(0))
    );
    assert_eq!(all["lines_new"], 3);
    assert_eq!(changes(&all), [r#"0:  > agent 1+3 "One\nTwo\nThree\n""#]);
    app.read(&made, 1);
    let none = app.value("docs.changes", of_it.clone());
    assert_eq!((&none["since"], &none["changes"]), (&json!(1), &json!([])));

    // Three versions later it is compared with the one that was read, and not
    // with the one before: "Two" is gone, and what was there in between is not
    // mentioned. That the last one was on the screen changes nothing.
    app.edit_by(&ana, &made, json!([{"old": "Two", "new": "In between"}]));
    app.save(&made, "One\nIn between\nThree\nMine\n");
    app.edit_by(&ana, &made, json!([{"old": "In between", "new": "2"}]));
    let title = json!({"id": made["id"], "title": "Another name"});
    app.value("docs.rename", title);
    let seen = json!({"id": made["id"], "version": 5, "read_it": false});
    app.value("docs.seen", seen);
    let now = app.value("docs.changes", of_it.clone());
    assert_eq!(
        (&now["since"], &now["document"]["version"]),
        (&json!(1), &json!(5))
    );
    assert_eq!(now["title_before"]["text"], "The plan");
    assert_eq!(
        (&now["lines_gone"], &now["lines_new"]),
        (&json!(1), &json!(2))
    );
    assert_eq!(
        changes(&now),
        [
            r#"1: agent 2+1 "Two\n" > agent 2+1 "2\n""#,
            r#"3:  > user 4+1 "Mine\n""#,
        ]
    );
    assert!(!now.to_string().contains("In between"));

    // Reading an older one than the newest moves it on by so much.
    app.read(&made, 3);
    let now = app.value("docs.changes", of_it.clone());
    assert_eq!((&now["since"], changes(&now).len()), (&json!(3), 1));
    // A line of the user that somebody else has taken the place of is shown as
    // theirs, because they are asked first.
    let id = app.propose(&ana, &made, json!([{"old": "Mine", "new": "Ours"}]));
    assert_eq!(
        changes(&app.value("docs.changes", of_it.clone())).len(),
        1,
        "it waits"
    );
    app.value("docs.take", id);
    let now = app.value("docs.changes", of_it.clone());
    let last = changes(&now).pop().expect("a change");
    assert_eq!(last, r#"3: user 4+1 "Mine\n" > agent 4+1 "Ours\n""#);
    assert_eq!(now["changes"][1]["new"][0]["passage"]["taken"], true);

    // Taking it back is going back, and then there is nothing new.
    let back = app.restore(&made, 3);
    assert_eq!(back["version"], 7);
    let now = app.value("docs.changes", of_it.clone());
    assert_eq!((&now["since"], &now["changes"]), (&json!(3), &json!([])));
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.value("docs.changes", of_it), now);
}

/// Others read what is new like the rest, with what is hidden
/// written out and no key in it.
#[test]
fn others_read_changes_like_the_text() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    // In parts, so that nobody takes this file for a leak.
    let key = ["AK", "IA", "QWERTYUIOPASDFGH"].concat();
    let left_out = "<left out: looks like a key>";
    let made = app.begin(
        &room.session,
        &format!("Old {key}"),
        &format!("{key} a\nEnd\n"),
    );
    app.read(&made, 1);
    app.value(
        "docs.rename",
        json!({"id": made["id"], "title": format!("New {key}")}),
    );
    app.save(&made, &format!("{key} b\n<!-- not \u{202e}seen -->\nEnd\n"));
    let of_it = json!({"id": made["id"]});
    let own = app.value("docs.changes", of_it.clone());
    let expected = format!(
        "0: user 1+1 {:?} > user 1+2 {:?}",
        format!("{key} a\n"),
        format!("{key} b\n<!-- not <U+202E>seen -->\n")
    );
    assert_eq!(changes(&own), [expected], "the user typed it");
    let looks = app.pair("look", json!([room.project]));
    for by in [&ana, &assistant(), &looks] {
        let theirs = json!({"by": by, "id": made["id"]});
        let theirs = app.value("test.docs_changes", theirs);
        let expected = format!(
            "0: user 1+1 {:?} > user 1+2 {:?}",
            format!("{left_out} a\n"),
            format!("{left_out} b\n<!-- not <U+202E>seen -->\n")
        );
        assert_eq!(changes(&theirs), [expected]);
        assert!(!theirs.to_string().contains(&key), "{theirs}");
        assert_eq!(theirs["title_before"]["text"], format!("Old {left_out}"));
        assert_eq!(
            theirs["document"]["title"]["text"],
            format!("New {left_out}")
        );
    }

    // Nobody gets more this way than they may read.
    let (_dir, other, far) = another_project(&mut app);
    let elsewhere = app.pair("change", json!([other]));
    let second = app.session(&room.project);
    let hidden = app.begin(&second, "Not hers", "Text\n");
    let secret = app.begin(&far, "Far", "Text\n");
    for (by, id) in [
        (&elsewhere, &made["id"]),
        (&ana, &hidden["id"]),
        (&ana, &secret["id"]),
        (&looks, &secret["id"]),
    ] {
        let params = json!({"by": by, "id": id});
        assert_eq!(app.code("test.docs_changes", params), "document_not_found");
    }
    let params = json!({"id": room.session});
    assert_eq!(app.code("docs.changes", params), "document_not_found");
}

/// Going back is a new version with what the older one said, and nothing between
/// them is lost.
#[test]
fn going_back_loses_nothing() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let made = app.begin_by(&ana, &room.session, "One\nhi\u{200b}\n");
    let typed = "One\nhi<U+200B>\nMine \u{200b}\n";
    app.save(&made, typed);
    let title = json!({"id": made["id"], "title": "Another name"});
    app.value("docs.rename", title);
    app.edit_by(&ana, &made, json!([{"old": "One", "new": "1"}]));

    let back = app.restore(&made, 2);
    assert_eq!(
        (&back["version"], &back["title"]["text"]),
        (&json!(5), &json!("The plan"))
    );
    let whole = app.whole(&made);
    assert_eq!(whole["typed"], typed, "to the letter");
    // Each line is still by whoever wrote it, and the title is the user's now.
    assert_eq!(writers_of(&whole), ["agent 1", "agent 1", "user 2"]);
    let [now, before, .., first] = &app.history(&made)[..] else {
        panic!("there are five");
    };
    assert_eq!(
        (&now["restored_from"], &now["written_by"]["kind"]),
        (&json!(2), &json!("user"))
    );
    assert_eq!(
        (&before["restored_from"], &first["version"]),
        (&Value::Null, &json!(1))
    );
    assert!(text_of(&app.version(&made, 4)).starts_with("1\n"));
    // And back again: that is what an Undo of it is.
    app.restore(&made, 4);
    assert!(app.text(&made).starts_with("1\n"));
    assert_eq!(app.document(&made)["title"]["text"], "Another name");

    // To where it is, there is nothing to do.
    let before = app.number(EVENTS);
    assert_eq!(app.restore(&made, 6)["version"], 6);
    assert_eq!(app.restore(&made, 4)["version"], 6, "it says the same");
    let id = &made["id"];
    let back =
        |base: u32, version: u32| json!({"id": id, "base_version": base, "version": version});
    // Somebody was faster, or there is no such version.
    for base in [0, 5, 7, u32::MAX] {
        assert_eq!(app.code("docs.restore", back(base, 1)), "document_changed");
    }
    for version in [0, 7, u32::MAX] {
        let code = app.code("docs.restore", back(6, version));
        assert_eq!(code, "document_version_not_found");
    }
    app.value("docs.archive", json!({"id": id}));
    assert_eq!(app.code("docs.restore", back(6, 1)), "document_archived");
    app.value("docs.unarchive", json!({"id": id}));
    app.value("session.close", json!({"id": room.session}));
    assert_eq!(app.code("docs.restore", back(6, 1)), "session_not_open");
    assert_eq!(app.number(EVENTS), before + 2);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A mark that was gone, because the user had read further, is
/// there again when the text that it is about is.
#[test]
fn restore_brings_its_mark_back() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let (files, web) = (having_read(&ana, "files"), having_read(&ana, "web"));
    let made = app.begin_by(&ana, &room.session, "Plain\n");
    app.edit_by(&web, &made, json!([{"append": "From the web\n"}]));
    app.edit_by(&files, &made, json!([{"append": "From a file\n"}]));
    assert_eq!(marks(&app.document(&made)), ["read_files", "read_web"]);
    app.save(&made, "Mine\n");
    app.read(&made, 4);
    assert_eq!(marks(&app.document(&made)), [""; 0]);

    // Back to what somebody wrote that had read the web. The user has said that
    // they read version 4, where nothing of that was.
    let back = app.restore(&made, 2);
    assert_eq!(app.text(&made), "Plain\nFrom the web\n");
    assert_eq!(marks(&back), ["read_web"]);
    assert_eq!(marks(&app.history(&made)[0]), ["read_web"]);
    // Both, where both stood.
    assert_eq!(marks(&app.restore(&made, 3)), ["read_files", "read_web"]);
    // Neither, for a text from before either.
    app.read(&made, 6);
    assert_eq!(marks(&app.restore(&made, 1)), [""; 0]);
    // What the user has read as such brings nothing back.
    assert_eq!(marks(&app.restore(&made, 6)), [""; 0]);

    // The marks of a version are fixed, also when everything is read again.
    let own: Vec<_> = app.history(&made).iter().map(marks).collect();
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    let again: Vec<_> = app.history(&made).iter().map(marks).collect();
    assert_eq!(again, own);
}

/// A document is in one plan or in none, and moving it changes that and
/// nothing else.
#[test]
fn a_document_moves_between_plans() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let second = app.session(project);
    let (_dir, _, far) = another_project(&mut app);
    let made = app.begin_by(&having_read(&ana, "web"), session, "One\nTwo\n");
    app.save(&made, "One\nMine\n");
    let waits = app.propose(&ana, &made, json!([{"old": "Mine", "new": "Hers"}]));
    let id = &made["id"];
    let to = |from: Value, to: Value| json!({"id": id, "from_session": from, "to_session": to});
    let of = |app: &mut Follower, session: &str| {
        app.titles(project, &json!({"session": session}), "active")
    };

    let before = (app.whole(&made), app.history(&made));
    let moved = app.value("docs.move", to(json!(session), json!(second)));
    assert_eq!(moved["plan_session_id"], *second);
    let mut whole = app.whole(&made);
    assert_eq!(app.history(&made), before.1);
    whole["document"]["plan_session_id"] = json!(session);
    assert_eq!(whole, before.0, "its text, its marks and what waits");
    assert_eq!(of(&mut app, session), [""; 0]);
    assert_eq!(of(&mut app, &second), ["The plan"]);
    // The agent of the first session has it no more, and its change still waits.
    let params = json!({"by": ana, "id": id});
    assert_eq!(app.code("test.docs_get", params), "document_not_found");

    // An Undo is the way back. A late one that would take it out of yet another
    // plan is refused.
    let undo = to(json!(second), json!(session));
    assert_eq!(
        app.value("docs.move", undo.clone())["plan_session_id"],
        *session
    );
    assert_eq!(app.code("docs.move", undo), "document_moved");
    // The same again is no event, and neither is a move to where it is.
    let events = app.number(EVENTS);
    app.value("docs.move", to(json!(session), json!(session)));
    assert_eq!(app.number(EVENTS), events);
    assert_eq!(app.value("docs.take", waits)["version"], 3);

    // Into no plan, and out of there.
    let none = app.value("docs.move", to(json!(session), Value::Null));
    assert_eq!(none["plan_session_id"], Value::Null);
    assert_eq!(app.titles(project, &json!("none"), "active"), ["The plan"]);
    assert_eq!(
        app.save(&made, "Still\n")["version"],
        4,
        "it can be changed there"
    );
    let params = to(Value::Null, json!(far));
    assert_eq!(app.code("docs.move", params), "session_not_found");
    let params = to(Value::Null, json!(id));
    assert_eq!(app.code("docs.move", params), "session_not_found");
    app.value("docs.move", to(Value::Null, json!(session)));
    // Where from has to be said, and where to: no plan is null, not nothing.
    for params in [
        json!({"id": id, "to_session": second}),
        json!({"id": id, "from_session": session}),
    ] {
        assert_eq!(app.code("docs.move", params), "bad_params");
    }
    let nothing = json!({"id": room.session, "from_session": null, "to_session": null});
    assert_eq!(app.code("docs.move", nothing), "document_not_found");

    // Who else can do it, and who can't.
    let tool = app.pair("change", json!([project]));
    let looks = app.pair("look", json!([project]));
    let elsewhere = app.pair("change", json!([]));
    let params = |by: &Value, from: &str, to: &str| json!({"by": by, "to": {"id": id, "from_session": from, "to_session": to}});
    for (by, code) in [
        (&ana, "not_for_agents"),
        (&looks, "look_only"),
        (&elsewhere, "document_not_found"),
    ] {
        assert_eq!(
            app.code("test.docs_move", params(by, session, &second)),
            code
        );
    }
    app.value("test.docs_move", params(&tool, session, &second));
    app.value("test.docs_move", params(&assistant(), &second, session));

    // Out of a closed session, and not into one. In the archive too.
    app.value("docs.archive", json!({"id": id}));
    app.value("session.close", json!({"id": session}));
    let away = app.value("docs.move", to(json!(session), json!(second)));
    assert_eq!(
        (&away["plan_session_id"], &away["state"]),
        (&json!(second), &json!("archived"))
    );
    let params = to(json!(second), json!(session));
    assert_eq!(app.code("docs.move", params), "session_not_open");
    app.value("project.close", json!({"id": project}));
    let params = to(json!(second), Value::Null);
    assert_eq!(app.code("docs.move", params), "project_closed");
    assert_eq!(app.text(&made), "Still\n", "it can be read");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
