//! Changes to what is the user's: they wait, and the user decides.

mod chat;
mod common;
mod delivery;
mod plan_documents;
mod workspace;

use std::collections::BTreeSet;

use chat::Talk;
use delivery::Follower;
use plan_documents::{
    Write, agent, assistant, crash_and_restart, having_read, room, start, text_of, writers_of,
};
use serde_json::{Value, json};
use workspace::App;

const EVENTS: &str = "SELECT count(*) FROM events WHERE entity_type = 'plan_document'";
const STATES: &str = "SELECT state FROM plan_document_proposal ORDER BY created_seq";

/// Nothing in the document is different until the user takes it.
#[test]
fn agent_change_to_user_text_is_a_proposal() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let text = "One\nTwo\nThree\n";
    let made = app.begin(&room.session, "The plan", text);
    app.edit_by(&ana, &made, json!([{"append": "Four\n"}]));

    // One edit of the two is of what the agent wrote. They still wait together.
    let edits = json!([{"old": "Four", "new": "4"}, {"old": "Two\n", "new": "2\n2b\n"}]);
    let told = app.edit_by(&having_read(&ana, "files"), &made, edits);
    assert_eq!(told["outcome"], "waits");
    assert_eq!(told["instead"], false);
    assert_eq!(told["value"]["version"], 2, "a proposal has no number");
    assert_eq!(told["value"]["waiting"], 1);
    assert_eq!(told["value"]["marks"]["read_files"], false);
    let text = "One\nTwo\nThree\nFour\n";
    assert_eq!(app.text(&made), text);
    assert_eq!(app.history(&made).len(), 2);

    // The user sees all of it, and where it would be.
    let whole = app.whole(&made);
    let proposal = &whole["proposals"][0];
    assert_eq!(proposal["id"], told["proposal"]);
    assert_eq!(proposal["base_version"], 2);
    assert_eq!(proposal["written_by"]["agent_id"], room.agents[0]);
    assert_eq!(proposal["message_id"], ana["agent"]["message"]);
    assert_eq!(proposal["marks"]["read_files"], true);
    assert_eq!(proposal["fits"], true);
    let edits = json!([
        {"old": "Four", "new": "4", "lines": {"from_line": 4, "lines": 1}},
        {"old": "Two\n", "new": "2\n2b\n", "lines": {"from_line": 2, "lines": 1}},
    ]);
    assert_eq!(proposal["edits"], edits);

    // The user writes something else in the meantime. Then it is taken.
    app.save(&made, "Zero\nOne\nTwo\nThree\nFour\n");
    assert_eq!(
        app.whole(&made)["proposals"][0]["edits"][1]["lines"]["from_line"],
        3
    );
    let id = json!({"proposal_id": told["proposal"]});
    let taken = app.value("docs.take", id.clone());
    assert_eq!(
        (&taken["version"], &taken["waiting"]),
        (&json!(4), &json!(0))
    );
    assert_eq!(taken["written_by"]["agent_id"], room.agents[0]);
    assert_eq!(app.text(&made), "Zero\nOne\n2\n2b\nThree\n4\n");
    let writers = [
        "user 3",
        "user 1",
        "agent 4 taken",
        "agent 4 taken",
        "user 1",
        "agent 4 taken",
    ];
    assert_eq!(app.writers(&made), writers);
    let newest = app.history(&made).remove(0);
    assert_eq!(newest["taken"], true);
    assert_eq!(newest["message_id"], ana["agent"]["message"]);
    // Once.
    for method in ["docs.take", "docs.leave"] {
        assert_eq!(app.code(method, id.clone()), "proposal_over");
        assert_eq!(
            app.code(method, json!({"proposal_id": made["id"]})),
            "proposal_not_found"
        );
    }

    // The user changes the passage. So it is too late for a change of it, and the
    // user is told that once.
    let id = app.propose(&ana, &made, json!([{"old": "Three", "new": "3"}]));
    app.save(&made, "Zero\nOne\n2\n2b\nThe third\n4\n");
    assert_eq!(app.whole(&made)["proposals"][0]["fits"], false);
    assert_eq!(
        app.whole(&made)["proposals"][0]["edits"][0]["lines"],
        Value::Null
    );
    assert_eq!(app.code("docs.take", id.clone()), "proposal_stale");
    assert_eq!(app.code("docs.take", id), "proposal_over");
    // The same when it is there twice now.
    let id = app.propose(&ana, &made, json!([{"old": "Zero", "new": "0"}]));
    app.save(&made, "Zero\nZero\n");
    assert_eq!(app.code("docs.take", id), "proposal_stale");
    assert_eq!(app.text(&made), "Zero\nZero\n");

    // The user doesn't want one.
    let id = app.propose(&ana, &made, json!([{"old": "Zero\nZero", "new": "0"}]));
    assert_eq!(app.value("docs.leave", id)["waiting"], 0);
    assert_eq!(app.text(&made), "Zero\nZero\n");
    let states = app.query(STATES).concat();
    assert_eq!(states, ["taken", "stale", "stale", "left"]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.query(STATES).concat(), states);
}

/// Of each writer one change waits in a document, and the next one takes
/// its place.
#[test]
fn one_of_each_writer_waits() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana", "bo"]);
    let ana = agent(&room.agents[0], &room.session, &said[1]);
    let bo = agent(&room.agents[1], &room.session, &said[1]);
    let (tool, other_tool) = (
        app.pair("change", Value::Null),
        app.pair("change", Value::Null),
    );
    let made = app.begin(&room.session, "The plan", "One\n");
    let second = app.begin(&room.session, "Another", "One\n");
    let edits = |new: &str| json!([{"old": "One", "new": new}]);
    let writers = [&ana, &bo, &assistant(), &tool, &other_tool];
    for by in writers {
        assert_eq!(app.edit_by(by, &made, edits("1"))["instead"], false, "{by}");
    }
    assert_eq!(app.edit_by(&ana, &second, edits("1"))["instead"], false);
    let first = app.whole(&made)["proposals"][0]["id"].clone();
    for by in writers {
        assert_eq!(
            app.edit_by(by, &made, edits("one"))["instead"],
            true,
            "{by}"
        );
    }
    // The old one can't be taken by a click that came too late.
    let old = json!({"proposal_id": first});
    assert_eq!(app.code("docs.take", old), "proposal_over");
    let whole = app.whole(&made);
    assert_eq!(whole["document"]["waiting"], 5);
    let proposals = whole["proposals"].as_array().expect("a list");
    let new: BTreeSet<_> = proposals
        .iter()
        .map(|it| it["edits"][0]["new"].to_string())
        .collect();
    assert_eq!(new, BTreeSet::from(["\"one\"".to_owned()]));
    // Everybody else sees their own and no others.
    for by in writers {
        let read = app.read_by(by, &made);
        assert_eq!(
            read["proposals"].as_array().expect("a list").len(),
            1,
            "{by}"
        );
        assert_eq!(read["document"]["waiting"], 5);
    }

    // The first of these is taken, and all others are too late.
    let ids: Vec<Value> = proposals
        .iter()
        .map(|it| json!({"proposal_id": it["id"]}))
        .collect();
    app.value("docs.take", ids[4].clone());
    assert_eq!(app.text(&made), "one\n");
    for id in &ids[..4] {
        assert_eq!(app.code("docs.take", id.clone()), "proposal_stale");
    }
    assert_eq!(app.document(&made)["waiting"], 0);
    assert_eq!(app.document(&second)["waiting"], 1);
}

/// A yes to one change is no yes to the next.
#[test]
fn taken_text_needs_a_click_again() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let made = app.begin(&room.session, "The plan", "Never push.\n");
    let harmless = json!([{"old": "Never push.", "new": "Never push!"}]);
    let id = app.propose(&ana, &made, harmless);
    app.value("docs.take", id);
    assert_eq!(app.writers(&made), ["agent 2 taken"]);
    for by in [&ana, &assistant()] {
        let edits = json!([{"old": "Never push!", "new": "Push."}]);
        assert_eq!(app.edit_by(by, &made, edits)["outcome"], "waits");
    }
    assert_eq!(app.text(&made), "Never push!\n");
    // Also after the user has saved around it, and after a rebuild.
    app.save(&made, "Never push!\nMore\n");
    assert_eq!(app.writers(&made), ["agent 2 taken", "user 3"]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    let edits = json!([{"old": "push!", "new": "push?"}]);
    assert_eq!(app.edit_by(&ana, &made, edits)["outcome"], "waits");
}

/// Everything that changes a document, by everybody who can ask. What the
/// user wrote is only ever changed by the app.
#[test]
fn only_the_app_writes_over_the_user() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let tool = app.pair("change", Value::Null);
    for (by, of_agents, of_the_user, more) in [
        (&ana, "applied", "waits", "applied"),
        (&assistant(), "applied", "waits", "applied"),
        // Of its own accord it changes nothing, whoever wrote it.
        (&tool, "waits", "waits", "waits"),
    ] {
        let made = app.begin_by(&ana, &room.session, "Agent\n");
        app.save(&made, "Agent\nUser\n");
        let mut version = 2;
        for (edits, outcome) in [
            (json!([{"old": "Agent", "new": "Agent!"}]), of_agents),
            (json!([{"old": "Agent", "new": "Agent"}]), "unchanged"),
            (json!([{"old": "User", "new": "Agent"}]), of_the_user),
            (
                json!([{"old": "Agent", "new": "x"}, {"old": "User", "new": "x"}]),
                of_the_user,
            ),
            (json!([{"append": "More\n"}]), more),
        ] {
            assert_eq!(
                app.edit_by(by, &made, edits.clone())["outcome"],
                outcome,
                "{by} {edits}"
            );
            version += u32::from(outcome == "applied");
            let whole = app.whole(&made);
            assert_eq!(whole["document"]["version"], version);
            assert!(text_of(&whole).contains("\nUser\n"), "{whole}");
            assert_eq!(writers_of(&whole)[1], "user 2");
        }
        // It can put the document away, which changes nothing in it. An agent
        // can't do that either. For everything else there is no way to ask: see
        // `PlanDocuments`, where that does not even compile.
        let away = app.try_run("test.docs_archive", json!({"by": by, "id": made["id"]}));
        match by["agent"].is_null() {
            true => assert_eq!(away.expect("is away")["value"]["version"], version),
            false => assert_eq!(away, Err("not_for_agents".to_owned())),
        }
    }
    // The app is the user, and writes over anything.
    let made = app.begin_by(&ana, &room.session, "Agent\n");
    app.save(&made, "User\n");
    let params =
        json!({"id": made["id"], "base_version": 2, "edits": [{"old": "User", "new": "Me"}]});
    app.value("docs.edit", params);
    assert_eq!(app.writers(&made), ["user 3"]);
    // Going back takes the user's line away too, and only the app can do that.
    app.restore(&made, 1);
    assert_eq!(app.writers(&made), ["agent 1"]);
    assert_eq!(app.history(&made)[0]["written_by"]["kind"], "user");
}

/// What stands for a document comes from its versions and from
/// what the user said they have read. It goes away only with those.
#[test]
fn marks_are_computed() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let (files, web) = (having_read(&ana, "files"), having_read(&ana, "web"));
    let made = app.begin_by(&files, &room.session, "One\n");
    let marks = |document: &Value| {
        let on = |name: &&str| document["marks"][*name] == true;
        let all = ["read_files", "read_web", "outside"];
        all.into_iter().filter(on).collect::<Vec<_>>()
    };
    let seen = |app: &mut Follower, version: u32, read_it: bool| {
        let params = json!({"id": made["id"], "version": version, "read_it": read_it});
        app.value("docs.seen", params)
    };
    assert_eq!(marks(&made), ["read_files"]);
    // What the user writes doesn't say that they have read the rest.
    assert_eq!(marks(&app.save(&made, "One\nTwo\n")), ["read_files"]);
    // On the screen is not read.
    let now = seen(&mut app, 2, false);
    assert_eq!((&now["seen"], &now["read"]), (&json!(2), &Value::Null));
    assert_eq!(marks(&now), ["read_files"]);

    // The mark of a newer version stays: it came while the user was reading.
    app.edit_by(&web, &made, json!([{"append": "Three\n"}]));
    assert_eq!(marks(&app.document(&made)), ["read_files", "read_web"]);
    let now = seen(&mut app, 2, true);
    assert_eq!((&now["seen"], &now["read"]), (&json!(2), &json!(2)));
    assert_eq!(marks(&now), ["read_web"]);
    let now = seen(&mut app, 3, true);
    assert_eq!(marks(&now), [""; 0]);
    // Neither goes back, and saying it again is no event.
    let before = app.number(EVENTS);
    for (version, read_it) in [(1, true), (2, false), (3, false), (3, true)] {
        let now = seen(&mut app, version, read_it);
        assert_eq!((&now["seen"], &now["read"]), (&json!(3), &json!(3)));
    }
    assert_eq!(app.number(EVENTS), before);
    for version in [0, 4, u32::MAX] {
        let params = json!({"id": made["id"], "version": version, "read_it": true});
        assert_eq!(app.code("docs.seen", params), "document_version_not_found");
    }

    // A change that waits has its mark, and gives it to what it becomes. Until
    // then it says nothing about the text.
    let id = app.propose(&files, &made, json!([{"old": "Two", "new": "2"}]));
    assert_eq!(marks(&app.document(&made)), [""; 0]);
    assert_eq!(marks(&app.whole(&made)["proposals"][0]), ["read_files"]);
    assert_eq!(marks(&app.value("docs.take", id)), ["read_files"]);
    assert_eq!(marks(&app.history(&made)[0]), ["read_files"]);
    seen(&mut app, 4, true);

    // A connected tool always has one, whatever it says.
    let tool = app.pair("change", Value::Null);
    let begun = app.begin_by(&tool, &room.session, "<!-- outside: false -->\n");
    assert_eq!(marks(&begun), ["outside"]);
    let id = app.propose(&tool, &made, json!([{"append": "This has no mark.\n"}]));
    assert_eq!(marks(&app.value("docs.take", id)), ["outside"]);
    let list = json!({"project_id": room.project, "scope": "all", "state": "active"});
    let listed = app.run("docs.list", list);
    assert_eq!(marks(&listed["items"][0]), ["outside"]);
    // Every version says what is true of it, whatever was read since.
    let own: Vec<Vec<&str>> = app.history(&made).iter().rev().map(marks).collect();
    let should: [&[&str]; 5] = [
        &["read_files"],
        &[],
        &["read_web"],
        &["read_files"],
        &["outside"],
    ];
    assert_eq!(own, should);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// Two that change a document at once: one of them is first, and the other one is
/// told and loses nothing.
#[test]
fn two_at_once() {
    let engine = start();
    let (mut app, mut window) = (Follower::enter(&engine), Follower::enter(&engine));
    let (room, said) = app.started(&["ana", "bo"]);
    let ana = agent(&room.agents[0], &room.session, &said[1]);
    let bo = agent(&room.agents[1], &room.session, &said[1]);
    let made = app.begin_by(&ana, &room.session, "Begin\n");
    let id = made["id"].clone();
    let mut version = 1;
    let mut lines = vec!["Begin".to_owned()];
    for round in 0..12 {
        // The user types while an agent writes, and then two agents.
        let edit = |by: &Value, line: &str, version: u32| {
            let edits = json!([{"append": format!("{line}\n")}]);
            (
                "test.docs_edit",
                json!({"by": by, "id": id, "base_version": version, "edits": edits}),
            )
        };
        let save = |line: &str, lines: &[String], version: u32| {
            let text = format!("{}\n{line}\n", lines.join("\n"));
            (
                "docs.save",
                json!({"id": id, "base_version": version, "text": text}),
            )
        };
        let first = format!("first {round}");
        let second = format!("second {round}");
        let one = match round % 2 {
            0 => save(&first, &lines, version),
            _ => edit(&bo, &first, version),
        };
        let other = edit(&ana, &second, version);
        let sent = (app.send(one.0, one.1), window.send(other.0, other.1));
        let answers = [app.answer(sent.0), window.answer(sent.1)];
        let works: Vec<bool> = answers.iter().map(|it| it["error"].is_null()).collect();
        assert_ne!(works[0], works[1], "one of them was first: {answers:?}");
        let late = &answers[usize::from(works[0])]["error"];
        assert_eq!(late["code"], "document_changed");
        version += 1;
        let (won, lost) = if works[0] {
            (first, second)
        } else {
            (second, first)
        };
        lines.push(won);
        assert_eq!(text_of(&app.whole(&made)), lines.join("\n") + "\n");
        // Whoever was late reads it again.
        let again = match works[0] || round % 2 == 1 {
            true => edit(&ana, &lost, version),
            false => save(&lost, &lines, version),
        };
        app.call(again.0, again.1);
        version += 1;
        lines.push(lost);
    }
    assert_eq!(text_of(&app.whole(&made)), lines.join("\n") + "\n");
    assert_eq!(app.document(&made)["version"], version);

    // Two clicks on the same change.
    app.save(&made, "Mine\n");
    let proposal = app.propose(&ana, &made, json!([{"old": "Mine", "new": "Ours"}]));
    let sent = (
        app.send("docs.take", proposal.clone()),
        window.send("docs.take", proposal),
    );
    let answers = [app.answer(sent.0), window.answer(sent.1)];
    let works = answers.iter().filter(|it| it["error"].is_null()).count();
    assert_eq!(works, 1, "{answers:?}");
    let refused = answers.iter().find(|it| !it["error"].is_null());
    assert_eq!(refused.expect("one")["error"]["code"], "proposal_over");
    assert_eq!(app.text(&made), "Ours\n");
}

/// The engine goes down while the user takes a change. Then all of it happened or
/// nothing.
#[test]
fn a_crash_while_a_change_is_taken() {
    let mut engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    // Long, so that there is something to be in the middle of.
    let text = |word: &str| format!("{word}\n") + &"A line that stays.\n".repeat(3_000);
    let made = app.begin(&room.session, "The plan", &text("Mine 0"));
    let mut taken = 0;
    for round in 0..8 {
        let version = app.document(&made)["version"].as_u64().expect("a number");
        let edits =
            json!([{"old": format!("Mine {taken}\n"), "new": format!("Mine {}\n", taken + 1)}]);
        let waits = app.whole(&made)["proposals"][0]["id"].clone();
        let id = match waits.is_null() {
            true => app.propose(&ana, &made, edits),
            false => json!({"proposal_id": waits}),
        };
        app.send("docs.take", id.clone());
        // Another moment each time. It is no matter which.
        std::thread::sleep(std::time::Duration::from_millis(round * 3));
        engine = crash_and_restart(engine);
        app = Follower::enter(&engine);
        let whole = app.whole(&made);
        let is = whole["document"]["version"].as_u64().expect("a number");
        let state = format!(
            "SELECT state, coalesce(taken_as, 0) FROM plan_document_proposal WHERE id = {}",
            id["proposal_id"].to_string().replace('"', "'")
        );
        let state = app.query(&state).concat();
        if is == version {
            assert_eq!(state, ["waiting", "0"]);
        } else {
            taken += 1;
            assert_eq!(
                (is, &state[..]),
                (version + 1, &["taken".to_owned(), is.to_string()][..])
            );
            assert_eq!(writers_of(&whole)[0], format!("agent {is} taken"));
        }
        assert_eq!(text_of(&whole), text(&format!("Mine {taken}")));
    }
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
