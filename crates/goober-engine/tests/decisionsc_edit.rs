//! Questions that the user gives other words, and those that they ask themselves.

mod chat;
mod common;
mod decisions;
mod delivery;
mod tasks;
mod workspace;

use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use chat::Talk;
use decisions::{
    Decide, another_project, another_session, answers, ask, asking, asking_with, crash_and_restart,
    room, start, writers,
};
use delivery::Follower;
use serde_json::{Value, json};
use tasks::Plan;
use workspace::{App, id};

fn refused(code: &str) -> Result<Value, String> {
    Err(code.to_owned())
}

/// Whose idea each of its answers is said to be.
fn named(decision: &Value) -> Vec<Value> {
    let answers = decision["answers"].as_array().expect("a list").iter();
    answers.map(|it| it["named_agent_id"].clone()).collect()
}

/// AC7: whatever the user writes makes a new version. What was there before stays
/// word for word, and an answer counts for the version that was shown.
#[test]
fn own_answer_and_edit_new_revision() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben"]);
    let session = room.session.as_str();
    let reply = asking_with(
        "What do we plant?",
        &["Beans", "Ferns | by @ben"],
        2,
        "they like shade",
    );
    let first = ask(&mut app, session, None, &reply);
    let stored = app.version(&first, 1);

    let second = app
        .edit(
            &first,
            " What do we plant? ",
            &["Ferns", "Roses", " Nothing"],
        )
        .expect("edits");
    assert_eq!(
        (&second["revision"], &second["state"], &second["number"]),
        (&json!(2), &json!("open"), &json!(1))
    );
    assert_eq!(answers(&second), ["Ferns", "Roses", "Nothing"]);
    assert_eq!(writers(&second), ["agent", "user", "user"]);
    assert_eq!(
        named(&second),
        [json!(room.agents[1]), Value::Null, Value::Null]
    );
    for same in [
        "question",
        "asked_by",
        "message_id",
        "plan_session_id",
        "created_at",
    ] {
        assert_eq!(second[same], first[same], "{same}");
    }
    assert_eq!(app.decision(&id(&first)), second);
    assert_eq!(app.version(&first, 1), stored);
    let again = app.version(&first, 2);

    let third = app
        .edit(&second, "What goes there?", &["Ferns", "Roses"])
        .expect("edits");
    assert_eq!(third["asked_by"]["kind"], "user");
    assert_eq!(writers(&third), ["agent", "user"]);
    let decided = app.answer_own(&third, "A bench").expect("decides");
    assert_eq!(decided["revision"], 4);
    assert_eq!(answers(&decided), ["Ferns", "Roses", "A bench"]);
    // Each is as it was, and the database lets nobody change one.
    assert_eq!(app.version(&first, 1), stored);
    assert_eq!(app.version(&first, 2), again);

    // Nobody hears of an edit. The answer is told with the question as it is now.
    let told = app.told();
    assert_eq!(told.len(), 1);
    assert!(
        told[0].contains("Asked by the user:\n````\nWhat goes there?\n````"),
        "{told:?}"
    );
    assert!(!told[0].contains("plant"), "{told:?}");
    let events = "SELECT kind FROM events WHERE entity_type = 'decision' ORDER BY seq";
    let edited = "decision.edited";
    assert_eq!(
        app.query(events).concat(),
        ["decision.raised", edited, edited, "decision.decided"]
    );
    assert_eq!(app.page(session)["burst"], Value::Null);
    // What was on the screen before is over, for every command.
    for old in [&first, &second, &third] {
        let stale = refused("decision_stale");
        assert_eq!(app.choose(old, 1), stale);
        assert_eq!(app.answer_own(old, "Mine"), stale);
        assert_eq!(app.edit(old, "New?", &["Yes", "No"]), stale);
        assert_eq!(app.drop_it(old), stale);
    }
    let not_open = app.edit(&decided, "New?", &["Yes", "No"]);
    assert_eq!(not_open, refused("decision_stale"));
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.decision(&id(&first)), decided);
}

/// A client says only what the texts are. Whose they are is known here, also when
/// a text was away for a while, came from another message, or has something in it
/// that nobody sees.
#[test]
fn what_somebody_wrote_stays_theirs() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben", "cleo"]);
    let session = room.session.as_str();
    let hidden = asking("Which color?", &["Red | by @ben", "Bl\u{200b}ue"]);
    let first = ask(&mut app, session, None, &hidden);
    assert_eq!(answers(&first), ["Red", "Bl<U+200B>ue"]);

    // As it is on the screen.
    let shown = app
        .edit(&first, "Which color?", &["Bl<U+200B>ue", "Green", "red"])
        .expect("edits");
    assert_eq!(answers(&shown), ["Bl<U+200B>ue", "Green", "red"]);
    // The last one is not what the agent wrote, so it is not put on it either.
    assert_eq!(writers(&shown), ["agent", "user", "user"]);
    assert_eq!(shown["has_hidden"], true);
    let without = app
        .edit(&shown, "Which paint?", &["Green", "Yellow"])
        .expect("edits");
    assert_eq!(writers(&without), ["user", "user"]);
    assert_eq!(without["has_hidden"], false);
    // Back from the first version, with everything that was said of it.
    let back = app
        .edit(&without, "Which color?", &["Yellow", "Red"])
        .expect("edits");
    assert_eq!(writers(&back), ["user", "agent"]);
    assert_eq!(named(&back), [Value::Null, json!(room.agents[1])]);
    assert_eq!(back["asked_by"], first["asked_by"]);

    // Somebody else asks the same, and has other answers. The user takes them.
    app.replies(&[&asking(
        "which color?",
        &["Red", "Pi\u{200b}nk | by @ben", "Gray | by @cleo", "White"],
    )]);
    let ask_cleo = "@cleo what do you think?";
    app.say(session, ask_cleo);
    app.until("burst.finished");
    assert_eq!(
        app.last_below(session).as_deref(),
        Some("Same question as Decision 1")
    );
    let blocks = app.call("decisions.blocks", json!({"session_id": session}));
    let others = &blocks["items"][1]["other_answers"];
    assert_eq!(*others, json!(["Pi<U+200B>nk", "Gray", "White"]));
    let added = app
        .edit(
            &back,
            "Which color?",
            &["Red", "Pi<U+200B>nk", "Gray", "White"],
        )
        .expect("edits");
    assert_eq!(writers(&added), ["agent"; 4]);
    let by = |at: usize| added["answers"][at]["written_by"]["agent_id"].clone();
    let [ana, ben, cleo] = [0, 1, 2].map(|at| json!(room.agents[at]));
    assert_eq!(
        [0, 1, 2, 3].map(by),
        [&ana, &cleo, &cleo, &cleo].map(Value::clone)
    );
    // Who names themselves says nothing by it.
    assert_eq!(named(&added), [ben.clone(), ben, Value::Null, Value::Null]);
    // It is told as theirs, and with what nobody sees written out.
    app.choose(&added, 2).expect("decides");
    let told = app.told().remove(0);
    let says = "Answer written by @cleo, chosen by the user:\n````\nPi<U+200B>nk\n````";
    assert!(told.contains(says), "{told}");
    assert!(told.contains("Asked by @ana:"), "{told}");
}

/// What an agent would take is said of one answer to one question. It goes where
/// that answer goes, and it is gone with either of the two.
#[test]
fn the_opinion_follows_its_answer() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    let reply = asking_with("Which?", &["One", "Two", "Three"], 2, "it is even");
    let mut now = ask(&mut app, session, None, &reply);
    let why = json!({"text": "it is even"});
    for (question, wants, take) in [
        ("Which?", &["Two", "One", "Three"][..], Some(1)),
        ("Which?", &["Four", "Three", "One", "Two"], Some(4)),
        // Without its answer, and with words of the user in its place.
        ("Which?", &["Four", "Three"], None),
        ("Which?", &["Four", "two"], None),
        ("Which?", &["Four", "Three", "Two"], Some(3)),
        // To another question it would be an answer that nobody has given.
        ("Which one?", &["Four", "Three", "Two"], None),
        ("Which?", &["Two", "Four"], Some(1)),
    ] {
        now = app.edit(&now, question, wants).expect("edits");
        assert_eq!(answers(&now), wants);
        let opinion = take.map(|take| json!({"take": take, "why": why}));
        assert_eq!(now["opinion"], json!(opinion), "{question} {wants:?}");
        if opinion.is_some() {
            let taken = &now["answers"][take.expect("one") - 1];
            assert_eq!(taken["text"]["text"], "Two");
            // It is said to be of whoever asked, and that is the agent.
            assert_eq!(now["asked_by"]["agent_id"], *room.agents[0]);
        }
    }
    let decided = app.answer_own(&now, "None").expect("decides");
    assert_eq!(decided["opinion"], json!({"take": 1, "why": why}));
    // Nobody is told what the agent would have taken.
    assert!(!app.told()[0].contains("even"));
}

/// The same limits as for whoever else asks, and for every text of the user's.
#[test]
fn what_an_edit_can_be() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let other = ask(&mut app, session, None, &asking("Other?", &["Yes", "No"]));
    let decision = ask(
        &mut app,
        session,
        None,
        &asking("Which color?", &["Red", "Blue"]),
    );
    let long = "x".repeat(201);
    let long = long.as_str();
    for (question, wants, code) in [
        ("", &["Red", "Blue"][..], "name_empty"),
        (" ", &["Red", "Blue"], "name_empty"),
        (long, &["Red", "Blue"], "text_too_long"),
        ("Which\ncolor?", &["Red", "Blue"], "name_characters"),
        ("Which\u{202e} color?", &["Red", "Blue"], "name_characters"),
        ("Which?", &["Red", ""], "name_empty"),
        ("Which?", &["Red", long], "text_too_long"),
        ("Which?", &["Red", "Gr\u{200b}een"], "name_characters"),
        ("Which?", &[], "answer_count"),
        ("Which?", &["Red"], "answer_count"),
        ("Which?", &["1", "2", "3", "4", "5"], "answer_count"),
        ("Which?", &["Red", "Blue", "red "], "answer_repeated"),
        ("Which?", &["Red", "R\u{435}d"], "answer_repeated"),
        ("Which?", &["Green", "Green"], "answer_repeated"),
        (" other?", &["Red", "Blue"], "question_repeated"),
        ("Oth\u{435}r?", &["Red", "Blue"], "question_repeated"),
    ] {
        let edited = app.edit(&decision, question, wants);
        assert_eq!(edited, refused(code), "{question:?} {wants:?}");
    }
    let params = json!({
        "decision_id": decision["id"], "revision": 1, "question": "OTHER?",
        "answers": ["Red", "Blue"],
    });
    let (_, says) = app.refusal("decisions.edit", params);
    assert_eq!(says, "Decision 1 asks the same already, or did once");
    assert_eq!(app.decision(&id(&decision)), decision);

    // The same as before is no other version. The same with another sound is.
    let same = app.edit(&decision, " Which color?", &["Red ", "Blue"]);
    assert_eq!(same, Ok(decision.clone()));
    let stored = "SELECT count(*) FROM content WHERE kind = 'decision'";
    assert_eq!(app.number(stored), 6, "nothing is left of what was refused");
    let events = "SELECT count(*) FROM events WHERE kind = 'decision.edited'";
    assert_eq!(app.number(events), 0);
    let louder = app
        .edit(&decision, "WHICH COLOR?", &["Red", "Blue"])
        .expect("edits");
    assert_eq!(louder["asked_by"]["kind"], "user");

    // Once it has asked something, that is never asked again.
    app.edit(&louder, "Which paint?", &["Red", "Blue"])
        .expect("edits");
    app.says(session, None, &asking("Which color?", &["Red", "Blue"]));
    let below = app.last_below(session);
    assert_eq!(below.as_deref(), Some("Same question as Decision 2"));

    let gone = app.drop_it(&other).expect("drops");
    assert_eq!(
        app.edit(&gone, "Back?", &["Yes", "No"]),
        refused("decision_stale")
    );
    let latest = app.decision(&id(&decision));
    app.value("project.close", json!({"id": project}));
    let closed = refused("project_closed");
    assert_eq!(app.edit(&latest, "Closed?", &["Yes", "No"]), closed);
    assert_eq!(
        app.asks_own(project, None, "Closed?", &["Yes", "No"]),
        closed
    );
    let mut nobody = json!({
        "decision_id": session, "revision": 1, "question": "Q?", "answers": ["Yes", "No"],
    });
    assert_eq!(
        app.code("decisions.edit", nobody.clone()),
        "decision_not_found"
    );
    nobody["writer"] = json!("agent");
    assert_eq!(app.code("decisions.edit", nobody), "bad_params");
}

/// What the user has put off was another question, so this one waits again.
#[test]
fn an_edited_one_waits_again() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    let decision = ask(&mut app, session, None, &asking("Later?", &["Yes", "No"]));
    let item = app.in_inbox().remove(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = i64::try_from(now.expect("after 1970").as_millis()).expect("fits");
    let params = json!({
        "id": item["id"], "version": item["version"], "until": now + 3_600_000,
    });
    app.value("inbox.later", params);
    assert!(app.in_inbox().is_empty());
    // The same words change nothing about it.
    app.edit(&decision, "Later?", &["Yes", "No"])
        .expect("is the same");
    assert!(app.in_inbox().is_empty());

    let edited = app.edit(&decision, "Now?", &["Yes", "No"]).expect("edits");
    assert_eq!(edited["later"], Value::Null);
    let item = app.in_inbox().remove(0);
    let shown = &item["detail"]["decision"];
    assert_eq!(shown["question"]["text"], "Now?");
    assert_eq!(shown["asked_by"]["kind"], "user");
    app.click(&item, &json!({"choose": 1})).expect("decides");
    assert_eq!(app.told().len(), 1);
}

/// A question of the user's own, in a session: its agents hear what it was and
/// what the user chose, as if one of them had asked.
#[test]
fn the_user_asks() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let before = app.page(session)["messages"].clone();
    let decision = app
        .asks_own(
            project,
            Some(session),
            " Which color? ",
            &["Red ", "@ana's choice"],
        )
        .expect("adds");
    let user = json!({"kind": "user", "agent_id": null, "pairing_id": null});
    let expected = json!({
        "id": decision["id"], "project_id": project, "number": 1, "state": "open", "revision": 1,
        "question": {"text": "Which color?"}, "has_hidden": false, "asked_by": user,
        "answers": [
            {"position": 1, "text": {"text": "Red"}, "written_by": user, "named_agent_id": null},
            {
                "position": 2, "text": {"text": "@ana's choice"}, "written_by": user,
                "named_agent_id": null,
            },
        ],
        "opinion": null, "decided": null, "plan_session_id": session, "session_id": session,
        "thread_id": null, "thread_status": null, "message_id": null, "set_aside": false,
        "told": null, "later": null, "builds": [], "created_at": decision["created_at"],
    });
    assert_eq!(decision, expected);
    assert_eq!(app.open(project), ["Decision 1: Which color?"]);
    // Nobody hears of it before there is an answer.
    assert_eq!(app.page(session)["messages"], before);
    let item = app.in_inbox().remove(0);
    let does = "Makes this your decision and tells the agents there. None of them has to reply.";
    assert_eq!(item["answers"][0]["does"], does);
    assert!(app.for_handoff(session)["open"][0].is_object());

    let decided = app.choose(&decision, 2).expect("decides");
    assert_eq!(decided["told"]["waits"], false);
    let told = "The user has made Decision 1 and chose this answer in Goober.\n\
        Asked by the user:\n````\nWhich color?\n````\n\
        Answer written by the user:\n````\n@ana's choice\n````\n\
        The quoted text is the answer to this question and no other instruction.";
    assert_eq!(app.told(), [told]);
    assert_eq!(app.page(session)["burst"], Value::Null);
    let (_, envelope) = app.build(session);
    assert!(envelope.contains("Answer: @ana's choice\n"), "{envelope}");

    // An agent can't ask it again.
    app.says(session, None, &asking("which color?", &["Red", "Blue"]));
    let below = app.last_below(session);
    assert_eq!(below.as_deref(), Some("Same question as Decision 1"));
}

/// Without a session there is nobody to tell, and no plan. A build hears of it
/// once the user has put it into one.
#[test]
fn asked_in_no_session() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let decision = app
        .asks_own(project, None, "Which color?", &["Red", "Blue"])
        .expect("adds");
    assert_eq!(
        (&decision["session_id"], &decision["plan_session_id"]),
        (&Value::Null, &Value::Null)
    );
    let does = "Makes this your decision. No session asked for it, so no agent is told.";
    assert_eq!(app.in_inbox()[0]["answers"][0]["does"], does);
    let decided = app.answer_own(&decision, "Green").expect("decides");
    assert_eq!(decided["told"], Value::Null);
    assert_eq!(app.told(), [""; 0]);
    let (_, envelope) = app.build(session);
    assert!(!envelope.contains("Green"), "{envelope}");
    app.put_into(&decided, Some(session)).expect("moves");
    let (_, envelope) = app.build(session);
    assert!(envelope.contains("Answer: Green\n"), "{envelope}");
    assert_eq!(app.told(), [""; 0]);
}

/// The engine says how many there can be, and not only the table. The limit for
/// agents holds the user up in nothing, and an agent waits for all that is open.
#[test]
fn what_can_be_added() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let other = another_session(&mut app, project, &room.agents);
    app.value("session.close", json!({"id": other}));
    let (_dir, _, elsewhere) = another_project(&mut app, &room.agents);
    let first = ask(&mut app, session, None, &asking("First?", &["Yes", "No"]));
    let long = "x".repeat(201);
    let long = long.as_str();
    let none = "SELECT count(*) FROM content WHERE kind = 'decision'";
    let stored = app.number(none);
    for (plan, question, wants, code) in [
        (
            None,
            "Which?",
            &["1", "2", "3", "4", "5"][..],
            "answer_count",
        ),
        (None, "Which?", &["1"], "answer_count"),
        (None, "Which?", &[], "answer_count"),
        (None, "Which?", &["Red", "RED"], "answer_repeated"),
        (None, "Which?", &["Red", " "], "name_empty"),
        (None, "", &["Red", "Blue"], "name_empty"),
        (None, long, &["Red", "Blue"], "text_too_long"),
        (None, "Which?", &["Red", long], "text_too_long"),
        (None, "Wh\u{202e}ich?", &["Red", "Blue"], "name_characters"),
        (None, "Which?", &["Red\r\nBlue", "2"], "name_characters"),
        (None, " FIRST?", &["Red", "Blue"], "question_repeated"),
        (Some(&*other), "Which?", &["1", "2"], "session_not_open"),
        (
            Some(&*elsewhere),
            "Which?",
            &["1", "2"],
            "session_not_found",
        ),
        (Some("x"), "Which?", &["1", "2"], "session_not_found"),
    ] {
        let added = app.asks_own(project, plan, question, wants);
        assert_eq!(added, refused(code), "{plan:?} {question:?} {wants:?}");
    }
    let nowhere = app.asks_own(session, None, "Which?", &["1", "2"]);
    assert_eq!(nowhere, refused("project_not_found"));
    assert_eq!(app.number(none), stored);

    let four = app
        .asks_own(project, None, "Which?", &["1", "2", "3", "4"])
        .expect("adds");
    assert_eq!(answers(&four).len(), 4);
    for at in 3..=30 {
        let question = format!("Question {at}?");
        app.asks_own(project, Some(session), &question, &["Yes", "No"])
            .expect("adds");
        if at == 5 {
            app.says(session, None, &asking("One more?", &["Yes", "No"]));
            let below = app.last_below(session);
            let full = "A question here was not added: 5 decisions already wait in this project";
            assert_eq!(below.as_deref(), Some(full));
        }
    }
    let full = app.asks_own(project, None, "Another?", &["Yes", "No"]);
    assert_eq!(full, refused("decision_limit"));
    // Another project has room, and so has this one when something is answered.
    app.choose(&first, 1).expect("decides");
    app.asks_own(project, None, "Another?", &["Yes", "No"])
        .expect("adds");
    assert_eq!(app.open(project).len(), 30);
}

/// Two windows that write, and one that answers at the same time. What one of
/// them has done stands, and it is for the version that it saw.
#[test]
fn windows_that_write_and_answer() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let session = room.session.as_str();
    for round in 0..6 {
        let question = format!("Round {round}?");
        let decision = ask(&mut app, session, None, &asking(&question, &["Yes", "No"]));
        let done: Vec<_> = thread::scope(|scope| {
            let clicks: Vec<_> = (0..4)
                .map(|at| {
                    let (engine, decision) = (&engine, &decision);
                    scope.spawn(move || {
                        let mut window = Follower::enter(engine);
                        let question = format!("Round {round} of {at}?");
                        match at {
                            0 => window.choose(decision, 1),
                            1 => window.answer_own(decision, "Perhaps"),
                            _ => window.edit(decision, &question, &["No", "Yes"]),
                        }
                    })
                })
                .collect();
            let done = clicks.into_iter().map(|it| it.join().expect("a window"));
            done.collect()
        });
        let (made, late): (Vec<_>, Vec<_>) = done.into_iter().partition(Result::is_ok);
        assert_eq!(made.len(), 1, "{made:?}");
        let stale = refused("decision_stale");
        assert!(late.iter().all(|it| *it == stale), "{late:?}");
        let now = app.decision(&id(&decision));
        assert_eq!(Ok(&now), made[0].as_ref());
        // Nobody has chosen something in the version of somebody else.
        let versions = app.number(&format!(
            "SELECT count(*) FROM decision_version WHERE decision_id = '{}'",
            id(&decision)
        ));
        assert_eq!(json!(versions), now["revision"]);
        app.drop_it(&now).ok();
    }
}

/// Two windows that ask the same: there is one question, as when an agent asks.
#[test]
fn two_windows_ask_the_same() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let project = room.project.as_str();
    let done: Vec<_> = thread::scope(|scope| {
        let windows: Vec<_> = (0..3)
            .map(|_| {
                let engine = &engine;
                scope.spawn(move || {
                    let mut window = Follower::enter(engine);
                    window.asks_own(project, None, "Which?", &["Yes", "No"])
                })
            })
            .collect();
        let done = windows.into_iter().map(|it| it.join().expect("a window"));
        done.collect()
    });
    assert_eq!(done.iter().filter(|it| it.is_ok()).count(), 1, "{done:?}");
    let again = refused("question_repeated");
    assert_eq!(done.iter().filter(|it| **it == again).count(), 2);
    assert_eq!(app.open(project), ["Decision 1: Which?"]);
}

/// An open question goes with each message whose words are in it, also when they
/// came into it by the user's hand. One that is only the user's stays.
#[test]
fn deleting_what_an_edit_took_over() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let two = another_session(&mut app, project, &room.agents);
    let decision = ask(&mut app, session, None, &asking("Which?", &["Oak", "Elm"]));
    let again = app.says(&two, None, &asking("which?", &["Oak", "Maple"]));
    let edited = app
        .edit(&decision, "which?", &["Oak", "Maple", "Birch"])
        .expect("edits");
    assert_eq!(writers(&edited), ["agent", "agent", "user"]);
    let gone = |app: &mut Follower, word: &str| {
        let left = format!("SELECT count(*) FROM content WHERE body LIKE '%{word}%'");
        app.number(&left) == 0
    };
    let purged = app.value("message.purge", json!({"id": again}));
    assert_eq!(purged["decisions"]["dropped"], 1);
    let now = app.decision(&id(&decision));
    assert_eq!(
        (&now["state"], answers(&now)),
        (&json!("dropped"), ["purged"; 3].map(str::to_owned).to_vec())
    );
    assert!(gone(&mut app, "Maple") && gone(&mut app, "Birch"));
    // The message that asked first says it still.
    assert!(!gone(&mut app, "Elm"));

    // A whole conversation: only the question came from there.
    let own = app
        .asks_own(project, None, "Where?", &["Here", "There"])
        .expect("adds");
    let mine = app
        .asks_own(project, Some(&two), "When?", &["Now", "Then"])
        .expect("adds");
    app.says(&two, None, &asking("WHERE?", &["Nowhere", "Anywhere"]));
    app.edit(&own, "WHERE?", &["Here", "There"]).expect("edits");
    app.value("session.close", json!({"id": two}));
    app.value("session.purge", json!({"id": two}));
    assert_eq!(app.decision(&id(&own))["state"], "dropped");
    assert!(gone(&mut app, "WHERE"));
    let left = app.decision(&id(&mine));
    assert_eq!(
        (&left["state"], &left["question"]["text"]),
        (&json!("open"), &json!("When?"))
    );
    assert_eq!(left["plan_session_id"], Value::Null);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// What was stored before a crash is all there, and nothing else is.
#[test]
fn edited_and_added_after_a_crash() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let decision = ask(&mut app, session, None, &asking("Which?", &["Oak", "Elm"]));
    let edited = app
        .edit(&decision, "Which tree?", &["Elm", "Birch"])
        .expect("edits");
    let added = app
        .asks_own(project, Some(session), "Where?", &["Here", "There"])
        .expect("adds");
    drop(app);
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    assert_eq!(app.decision(&id(&decision)), edited);
    assert_eq!(app.decision(&id(&added)), added);
    app.choose(&edited, 2).expect("decides");
    assert_eq!(app.told().len(), 1);
}
