//! When agents on a Claude plan have to wait: for their turn, because the plan is
//! used up, and before anything costs money.

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;

use chat::{MODEL, PLAN, Talk};
use claude_plan::says::{credits, good, good_with, init, limit, piece, used_up};
use claude_plan::{Stand, is_there};
use common::wait_for;
use delivery::Follower;
use serde_json::{Value, json};
use workspace::App;

/// Milliseconds. Far enough away for every test, and near enough to be believed.
fn in_an_hour(stand: &mut Stand) -> i64 {
    let now = stand.app.number("SELECT max(ts) FROM events");
    let now = i64::try_from(now).expect("a time");
    // The program says whole seconds.
    (now / 1_000 + 3_600) * 1_000
}

fn last(stand: &mut Stand, session: &str) -> String {
    stand.app.lines(session).pop().expect("a message")
}

/// A reply that stays in the middle until there is a file with this name.
fn waits_for(name: &str, text: &str) -> Vec<Value> {
    good_with(text, [json!(format!("@wait {name}"))])
}

/// Those of other sessions are dropped.
fn until_finished(stand: &mut Stand, session: &str) {
    while stand.app.until("burst.finished")["data"]["session_id"] != session {}
}

/// All of what the agent has said here, once it is done.
fn until_said(stand: &mut Stand, session: &str, text: &str) {
    let whole = format!("agent: {text}");
    wait_for("the end of a reply", || {
        (last(stand, session) == whole).then_some(())
    });
}

/// The live message about this session's place in the line.
fn place(stand: &mut Stand, session: &str) -> Value {
    loop {
        let pushed = stand.app.until("burst.place");
        assert_eq!(pushed["push"], "live");
        if pushed["payload"]["session_id"] == session {
            return pushed["payload"].clone();
        }
    }
}

/// Ten want to answer. Never more than two do, and the others say that they wait.
#[test]
fn at_most_two_at_once() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let mut sessions = vec![room.session.clone()];
    sessions.extend((1..10).map(|_| stand.app.session(&room.project)));
    for _ in &sessions {
        stand.reply(waits_for("go", "Yes."));
    }
    for session in &sessions {
        stand.app.say(session, "Hello.");
    }
    let mut waiting = BTreeSet::new();
    while waiting.len() < 8 {
        let pushed = stand.app.until("burst.place")["payload"].clone();
        assert_eq!(pushed["agent_id"], *room.agents[0]);
        assert_eq!(pushed["thread_id"], Value::Null);
        waiting.insert(pushed["session_id"].as_str().expect("an id").to_owned());
        // Whoever comes later, or asks for the burst alone, is told the same.
        let burst = stand.burst(pushed["session_id"].as_str().expect("an id"));
        assert_eq!(burst["id"], pushed["burst_id"]);
        let alone = stand.app.call("burst.get", json!({"id": burst["id"]}));
        for burst in [&burst, &alone["value"]] {
            assert_eq!(
                (&burst["state"], &burst["waits_for_place"]),
                (&json!("running"), &pushed["agent_id"])
            );
        }
    }
    wait_for("two of them", || (stand.answered() == 2).then_some(()));
    assert_eq!(stand.counted(), 2);
    let writes = sessions.iter().find(|it| !waiting.contains(*it));
    let burst = stand.burst(writes.expect("one"));
    assert_eq!(burst["waits_for_place"], Value::Null);

    // One of them is stopped while it waits. It never had a turn.
    let stopped = waiting.pop_first().expect("one");
    stand.stop(&stopped);
    assert_eq!(stand.app.lines(&stopped), ["user: Hello."]);
    assert_eq!(stand.burst(&stopped)["waits_for_place"], Value::Null);
    assert_eq!((stand.answered(), stand.counted()), (2, 2));

    stand.say("go", "");
    let mut left = sessions.len() - 1;
    let mut most = 0;
    while left > 0 {
        if stand.app.push()["kind"] == "burst.finished" {
            left -= 1;
        }
        most = most.max(stand.pids().into_iter().filter(|it| is_there(*it)).count());
    }
    // One that asks how it is signed in is only there while its reply is not.
    assert!(most <= 2, "{most}");
    for session in sessions.iter().filter(|it| **it != stopped) {
        assert_eq!(stand.app.lines(session), ["user: Hello.", "agent: Yes."]);
        assert_eq!(stand.burst(session)["waits_for_place"], Value::Null);
    }
    assert_eq!((stand.answered(), stand.counted()), (9, 9));
    // Nothing of all that is in the log of events.
    assert_eq!(
        stand
            .app
            .number("SELECT count(*) FROM events WHERE kind = 'burst.place'"),
        0
    );
}

/// What is known when it is its turn counts, and not what was known when it came.
#[test]
fn who_waits_is_asked_again() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let sessions = [(); 2].map(|()| stand.app.session(&room.project));
    for session in &sessions {
        stand.reply(waits_for("go", "Yes."));
        stand.app.say(session, "Hello.");
        stand.app.until_text("Yes.");
    }
    stand.app.say(&room.session, "Hello.");
    assert_eq!(
        place(&mut stand, &room.session)["agent_id"],
        *room.agents[0]
    );
    stand.turn(false);
    stand.say("go", "");
    // It says that it does not wait any more, and then what is wrong.
    assert_eq!(place(&mut stand, &room.session)["agent_id"], Value::Null);
    assert_eq!(stand.until_held(), "plan_off");
    assert_eq!((stand.answered(), stand.counted()), (2, 2));
    // Those that had begun were not touched by it. One of them may not be done yet.
    for session in &sessions {
        until_said(&mut stand, session, "Yes.");
    }
}

/// Whatever the limits don't allow does not even get in line, and starts nothing.
#[test]
fn replies_counted_through_the_till() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    stand.app.plan_limits(json!("off"), json!(1));
    stand.reply(good("Yes."));
    stand.talk(&room.session, "Hello.");
    let starts = stand.starts();
    assert_eq!(stand.held(&room.session, "Hello."), "plan_daily_stop");
    stand.stop(&room.session);
    stand.app.plan_limits(json!(0), json!("off"));
    assert_eq!(stand.held(&room.session, "Hello."), "plan_ask_to_continue");
    assert_eq!(stand.starts(), starts);
    assert_eq!(stand.counted(), 1);
    let books = "SELECT provider, cost_basis, cost_micro_usd FROM usage_event";
    assert_eq!(stand.app.query(books), [[PLAN, "plan", "null"]]);
}

/// Nothing is left, and the program may know until when.
#[test]
fn used_up_is_typed() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana", "ben@anthropic"]);
    stand.app.no_limits();
    let soon = in_an_hour(&mut stand);
    for (said, expected) in [
        (json!(soon / 1_000), json!(soon)),
        (Value::Null, Value::Null),
        (json!("tomorrow"), Value::Null),
        (json!(5), Value::Null),
    ] {
        stand.reply(used_up(said.clone()));
        assert_eq!(stand.held(&room.session, "@ana go"), "plan_used_up");
        let end = last(&mut stand, &room.session);
        assert_eq!(end, "agent: - (interrupted: plan_used_up)");
        let question = stand.burst(&room.session)["question"].clone();
        assert_eq!(question["plan"]["resets_at"], expected, "{said}");
        let used_up = stand.state()["used_up"].clone();
        assert_eq!(used_up["credits"], "no");
        stand.stop(&room.session);
    }
    // One start for each and no key instead. It had read what it was given, so each
    // counts. Nothing was answered, so nobody is told that it can have cost something.
    assert_eq!((stand.answered(), stand.counted()), (4, 4));
    let bases = stand.app.query("SELECT cost_basis FROM usage_event");
    assert_eq!(bases, [["plan"]; 4]);
    let today = stand.app.call("usage.today", json!({}));
    assert_eq!(today["unpriced"], 0);
    assert_eq!(stand.app.requests("anthropic").len(), 0);

    // The user can always try. A whole answer says that there is more.
    stand.reply(good("Yes."));
    stand.talk(&room.session, "@ana go");
    assert_eq!(last(&mut stand, &room.session), "agent: Yes.");
    assert_eq!(stand.state()["used_up"], Value::Null);
}

/// From the moment that a reply says that usage credits pay, nothing begins until
/// the user has said yes. What is being written may end.
#[test]
fn credits_need_a_click() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let sessions = [(); 4].map(|()| stand.app.session(&room.project));
    let [first, second, third, fourth] = &sessions;
    let soon = in_an_hour(&mut stand);
    // Two write, and two wait for them.
    stand.reply(good_with(
        "One",
        [
            json!("@wait credits"),
            credits(json!(soon / 1_000)),
            piece(" and more"),
            json!("@wait go"),
        ],
    ));
    stand.app.say(first, "Hello.");
    stand.app.until_text("One");
    stand.reply(waits_for("go", "Two"));
    stand.app.say(second, "Hello.");
    stand.app.until_text("Two");
    for session in [third, fourth] {
        stand.app.say(session, "Hello.");
        place(&mut stand, session);
    }
    stand.say("credits", "");
    stand.app.until_text(" and more");
    let used_up = json!({"resets_at": soon, "credits": "asks"});
    assert_eq!(stand.state()["used_up"], used_up);
    // One that comes now does not get in line.
    assert_eq!(stand.held(&room.session, "Hello."), "plan_usage_credits");
    stand.say("go", "");
    for _ in [third, fourth] {
        assert_eq!(stand.until_held(), "plan_usage_credits");
    }
    for (session, text) in [(first, "One and more"), (second, "Two")] {
        until_said(&mut stand, session, text);
    }
    let answered = |stand: &mut Stand| (stand.answered(), stand.counted());
    assert_eq!(answered(&mut stand), (2, 2));
    let question = stand.burst(third)["question"].clone();
    assert_eq!(question["plan"]["resets_at"], soon);
    let nothing = json!({"used": null, "limit": null, "more": null, "resets_at": soon});
    assert_eq!(question["plan"], nothing);

    // Nobody can say yes where they don't see what it is about.
    let items = stand.app.value("inbox.items", json!({}))["items"].clone();
    let items = items.as_array().expect("a list");
    assert_eq!(items.len(), 3);
    for item in items {
        assert_eq!(item["kind"], "burst_asks", "it is a yes that they wait for");
        assert_eq!(item["answers"], json!([]));
        let answer = json!({"id": item["id"], "version": item["version"], "answer": "go_on"});
        assert_eq!(stand.app.code("inbox.answer", answer), "not_answered_here");
    }
    // Nor does a draft or a test go on without one.
    let draft = json!({"session": first, "purpose": "recap", "on_plan": true});
    assert_eq!(stand.app.code("test.draft", draft), "plan_usage_credits");
    let test = json!({"provider": PLAN, "model": "opus"});
    assert_eq!(stand.app.code("provider.test", test), "plan_usage_credits");
    assert_eq!(answered(&mut stand), (2, 2));

    // A yes goes on here. Another question that is open needs one of its own.
    stand.reply(good_with("Three", [credits(json!(soon / 1_000))]));
    stand.go_on(third);
    until_finished(&mut stand, third);
    assert_eq!(last(&mut stand, third), "agent: Three");
    assert_eq!(stand.burst(fourth)["state"], "waiting");
    assert_eq!(stand.burst(&room.session)["state"], "waiting");
    assert_eq!(answered(&mut stand), (3, 3));
    let used_up = json!({"resets_at": soon, "credits": "allowed"});
    assert_eq!(stand.state()["used_up"], used_up);
    stand.stop(&room.session);
    assert_eq!(answered(&mut stand), (3, 3), "a no is not a yes");
    // It is in no setting.
    let settings = stand
        .app
        .query("SELECT key FROM setting_change WHERE key LIKE '%credits%'");
    assert!(settings.is_empty());
}

/// Lets a session say that the plan is used up and that credits pay.
fn begins_with_credits(stand: &mut Stand, session: &str) {
    stand.reply(good_with("On credits", [credits(Value::Null)]));
    stand.talk(session, "Hello.");
    assert_eq!(last(stand, session), "agent: On credits");
}

/// The yes is for the session in which the user was asked, for as long as the plan
/// is used up. A reply that says nothing about credits changes nothing: it can have
/// been paid with them.
#[test]
fn a_yes_to_credits_is_for_one_session() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let there = stand.app.session(&room.project);
    begins_with_credits(&mut stand, &room.session);
    for session in [&room.session, &there] {
        assert_eq!(stand.held(session, "More?"), "plan_usage_credits");
    }
    stand.reply(good("Here"));
    stand.go_on(&room.session);
    until_finished(&mut stand, &room.session);
    assert_eq!(last(&mut stand, &room.session), "agent: Here");
    // Nobody is asked again here.
    stand.reply(good_with("Again", [credits(Value::Null)]));
    stand.talk(&room.session, "And now?");
    assert_eq!(last(&mut stand, &room.session), "agent: Again");
    // The other question is as open as before, and a session that comes later asks.
    assert_eq!(stand.burst(&there)["state"], "waiting");
    let later = stand.app.session(&room.project);
    assert_eq!(stand.held(&later, "Hello."), "plan_usage_credits");
    assert_eq!((stand.answered(), stand.counted()), (3, 3));
    stand.reply(good("There"));
    stand.go_on(&there);
    until_finished(&mut stand, &there);
    assert_eq!(last(&mut stand, &there), "agent: There");
    assert_eq!(stand.burst(&later)["state"], "waiting");

    // The engine forgets it, with all that it knew about the plan. The first reply
    // that says so begins it again.
    let mut stand = stand.after_a_crash();
    let so_far = stand.app.number("SELECT max(seq) FROM events");
    stand.app.subscribe(so_far);
    begins_with_credits(&mut stand, &room.session);
    assert_eq!(stand.held(&room.session, "And now?"), "plan_usage_credits");
}

/// The page says what the next reply is paid with, and it can be opened again or be
/// there twice. So it asks here, and what it hears is what happens in that session.
/// It asks often, and so no program is started for it.
#[test]
fn what_a_session_is_told_about_credits() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let there = stand.app.session(&room.project);
    let (here, there) = (room.session.as_str(), there.as_str());
    let nothing = json!({"used_up": null, "yes_until": null});
    let soon = in_an_hour(&mut stand);
    let told = |credits: &str, until: Value| {
        let used_up = json!({"resets_at": soon, "credits": credits});
        json!({"used_up": used_up, "yes_until": until})
    };
    let every = [Some(here), Some(there), None];
    let all = |stand: &mut Stand| every.map(|it| stand.used_up_in(it));
    assert_eq!(all(&mut stand), [(); 3].map(|()| nothing.clone()));
    assert_eq!(stand.starts(), [""; 0], "nobody has looked for a program");

    stand.reply(used_up(json!(soon / 1_000)));
    assert_eq!(stand.held(here, "Hello."), "plan_used_up");
    let no = told("no", Value::Null);
    assert_eq!(all(&mut stand), [(); 3].map(|()| no.clone()));
    stand.stop(here);
    stand.reply(good_with("On credits", [credits(json!(soon / 1_000))]));
    stand.talk(here, "Hello.");
    let asks = told("asks", Value::Null);
    assert_eq!(all(&mut stand), [(); 3].map(|()| asks.clone()));

    // A yes here is none there, and none for a session that comes later.
    assert_eq!(stand.held(here, "More?"), "plan_usage_credits");
    assert_eq!(all(&mut stand), [(); 3].map(|()| asks.clone()));
    stand.reply(good("Here"));
    stand.go_on(here);
    until_finished(&mut stand, here);
    let yes = told("allowed", json!(soon));
    assert_eq!(all(&mut stand), [yes, asks.clone(), asks.clone()]);
    // Another window hears the same.
    let mut other = Follower::enter(&stand.engine);
    let params = json!({"session_id": here});
    let same = other.call("claude_plan.used_up", params.clone());
    assert_eq!(same, stand.used_up_in(Some(here)));

    // It knows that also while the plan is turned off, and it starts nothing.
    let before = stand.starts();
    stand.turn(false);
    assert_eq!(stand.used_up_in(Some(here)), same);
    stand.turn(true);
    for _ in 0..50 {
        all(&mut stand);
    }
    assert_eq!(stand.starts(), before);
    // Nobody is told how the user is signed in, and ids are nothing but ids.
    assert_eq!(same.as_object().expect("an object").len(), 2);
    for wrong in ["", "here", "../state"] {
        let wrong = json!({"session_id": wrong});
        let code = stand.app.code("claude_plan.used_up", wrong);
        assert_eq!(code, "session_not_found");
    }

    // With everything that was said here the yes is gone.
    stand.app.value("session.purge", json!({"id": here}));
    assert_eq!(all(&mut stand), [(); 3].map(|()| asks.clone()));

    // And the engine forgets all of it when it ends.
    let mut stand = stand.after_a_crash();
    assert_eq!(all(&mut stand), [(); 3].map(|()| nothing.clone()));
}

/// A thread is a part of its session, so a yes in one of the two is for both.
#[test]
fn a_yes_to_credits_in_a_thread() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let there = stand.app.session(&room.project);
    begins_with_credits(&mut stand, &room.session);
    let said = stand.app.page(&room.session)["messages"][1]["id"].clone();
    let said = said.as_str().expect("an id");
    let thread = stand.app.fork(&room.session, None, said);
    stand.app.say_in(&room.session, &thread, "In here?");
    assert_eq!(stand.until_held(), "plan_usage_credits");
    let burst = stand.app.page_in(&room.session, &thread)["burst"].clone();
    let answer = json!({"id": burst["id"], "question": burst["question"]["id"]});
    stand.reply(good("In the thread"));
    stand.app.call("burst.continue", answer);
    stand.app.until("burst.finished");
    let end = stand.app.lines_in(&room.session, &thread).pop();
    assert_eq!(end.expect("a message"), "agent: In the thread");
    stand.reply(good("In the session"));
    stand.talk(&room.session, "And here?");
    assert_eq!(last(&mut stand, &room.session), "agent: In the session");
    assert_eq!(stand.held(&there, "And there?"), "plan_usage_credits");
    assert_eq!(stand.answered(), 3);
}

/// Once the plan has usage again the yes is gone. The next time that it is used up
/// is another one.
#[test]
fn a_yes_to_credits_is_for_one_time() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    begins_with_credits(&mut stand, &room.session);
    assert_eq!(stand.held(&room.session, "More?"), "plan_usage_credits");
    let on_the_plan = limit(json!({"status": "allowed", "isUsingOverage": false}));
    stand.reply(good_with("On the plan", [on_the_plan]));
    stand.go_on(&room.session);
    stand.app.until("burst.finished");
    assert_eq!(stand.state()["used_up"], Value::Null);
    // Nobody is asked about anything in between.
    begins_with_credits(&mut stand, &room.session);
    assert_eq!(stand.state()["used_up"]["credits"], "asks");
    assert_eq!(stand.held(&room.session, "More?"), "plan_usage_credits");
    assert_eq!(stand.answered(), 3);
}

/// A draft is part of the session that it is made in. Nobody can say yes to one: it
/// is refused until the user has said yes to a question in the same session.
#[test]
fn a_draft_needs_the_yes_of_its_session() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let there = stand.app.session(&room.project);
    let mut drafts = Vec::new();
    for session in [&room.session, &there] {
        let mut task = json!({"project_id": room.project, "title": "Feed the ducks"});
        task["session_id"] = json!(session);
        stand.app.value("tasks.add", task);
        stand.reply(good("Yes."));
        stand.talk(session, "Hello.");
        let said = stand.app.page(session)["messages"][1]["id"].clone();
        let thread = stand.app.fork(session, None, said.as_str().expect("an id"));
        stand.reply(good("Yes."));
        stand.app.say_in(session, &thread, "Beans or peas?");
        stand.app.until("burst.finished");
        let shown = json!({"shown_micro_usd": null, "shown_on_plan": true});
        let mut merge = shown.clone();
        merge["id"] = json!(thread);
        merge["kind"] = json!("recap");
        let mut check = shown;
        check["session_id"] = json!(session);
        check["thread_id"] = Value::Null;
        let mut brief = check.clone();
        brief["agent_id"] = json!(room.agents[0]);
        brief["shown_provider"] = json!(PLAN);
        brief["shown_model"] = json!(MODEL);
        // Whoever was shown the plan has not said yes to credits, see the tests of it.
        brief["shown_credits"] = json!("asks");
        drafts.push([
            ("thread.merge.draft", merge),
            ("tasks.check", check),
            ("handoff.draft", brief),
        ]);
    }
    begins_with_credits(&mut stand, &room.session);
    let test = json!({"provider": PLAN, "model": "opus"});
    let refused = |stand: &mut Stand, drafts: &[(&str, Value)]| {
        let before = (stand.answered(), stand.counted());
        for (method, params) in drafts {
            let code = stand.app.code(method, params.clone());
            assert_eq!(code, "plan_usage_credits", "{method}");
        }
        // What is in no session has no place for a yes.
        let code = stand.app.code("provider.test", test.clone());
        assert_eq!(code, "plan_usage_credits");
        assert_eq!((stand.answered(), stand.counted()), before);
    };
    refused(&mut stand, &drafts[0]);
    refused(&mut stand, &drafts[1]);

    assert_eq!(stand.held(&room.session, "More?"), "plan_usage_credits");
    stand.reply(good("Yes."));
    stand.go_on(&room.session);
    until_finished(&mut stand, &room.session);
    let before = stand.answered();
    for (method, params) in &drafts[0] {
        stand.reply(good("They like peas."));
        stand.app.value(method, params.clone());
    }
    assert_eq!(stand.answered(), before + 3);
    refused(&mut stand, &drafts[1]);
}

/// It can also say so before it has said anything else.
#[test]
fn credits_in_the_first_message() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let mut says = good("One");
    says.insert(1, credits(Value::Null));
    says[0] = init();
    stand.reply(says);
    stand.talk(&room.session, "Hello.");
    // The reply that is being written may end, and its text is kept.
    assert_eq!(last(&mut stand, &room.session), "agent: One");
    assert_eq!(stand.held(&room.session, "Hello."), "plan_usage_credits");
    // Nobody knows until when, so nobody is told.
    let question = stand.burst(&room.session)["question"].clone();
    assert_eq!(question["plan"]["resets_at"], Value::Null);
    assert_eq!((stand.answered(), stand.counted()), (1, 1));
}
