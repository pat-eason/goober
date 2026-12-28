//! A brief that an agent writes: who writes it, from what, and what it may cost.

mod chat;
mod common;
mod delivery;
mod drafts;
mod projws;
mod reading;
mod workspace;

use chat::{MODEL, REPLY_COST, Room, Talk, blocks, start};
use delivery::Follower;
use drafts::{ASKED, ask, click, draft, from, last_request, look, look_for, offer};
use reading::{Desk, answers, asks_after, read, says, tools};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

const BRIEF: &str = "Goal\nThe beans get water when nobody is there.";

/// Everything that the agent has seen before, and one block of Goober's after it. So
/// the provider reads the conversation from its cache.
#[test]
fn handoff_draft_prefix() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana", "ben"]);
    let thread = app.fork(&room.session, None, &said[1]);
    let mut asked_for = Vec::new();
    for line in [None, Some(&*thread)] {
        app.talk(&room.session, line, "@ana beans or peas?", &["Beans."]);
        let reply = last_request(&mut app);
        draft(&mut app, &from(&room.session, line), BRIEF);
        let request = last_request(&mut app);
        for same in ["system", "model"] {
            assert_eq!(request[same], reply[same]);
        }
        let (before, seen) = (blocks(&reply), blocks(&request));
        assert_eq!(seen[..before.len()], before);
        // Its own reply, and then what is asked of it.
        assert_eq!(seen[before.len()], "assistant: Beans.");
        assert_eq!(seen.len(), before.len() + 2);
        // Cached up to the end of the conversation, and not with the instruction.
        let marks = request["breakpoints"].as_array().expect("a list");
        assert!(marks.contains(&json!(before.len())), "{marks:?}");
        assert!(!marks.contains(&json!(before.len() + 1)), "{marks:?}");
        asked_for.push(seen[before.len() + 1].clone());
    }
    assert!(asked_for[0].starts_with(ASKED), "{asked_for:?}");
    assert_eq!(asked_for[0], asked_for[1], "whatever was said");
}

/// The one that is named, or the lead. It is not the one that spoke last.
#[test]
fn handoff_draft_by_whom() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, _) = app.started(&["ana", "ben"]);
    let here = from(&room.session, None);
    app.talk(&room.session, None, "@ben and you?", &["Peas."]);
    let [ana, ben] = [0, 1].map(|at| json!(room.agents[at]));

    let named = |app: &mut Follower, agent: &Value| {
        let shown = look_for(app, &here, agent.clone());
        shown["offer"]["agent_id"].clone()
    };
    assert_eq!(named(&mut app, &Value::Null), ana);
    assert_eq!(named(&mut app, &ben), ben);
    assert_eq!(named(&mut app, &ana), ana);
    // Nobody that it could be is somebody that nobody has named.
    for nobody in [json!("ben"), json!(room.session)] {
        assert_eq!(named(&mut app, &nobody), ana);
    }

    let shown = look_for(&mut app, &here, ben.clone())["offer"].clone();
    app.replies(&[BRIEF]);
    let done = app.value("handoff.draft", click(&here, &shown));
    assert_eq!((&done["agent_id"], &done["text"]), (&ben, &json!(BRIEF)));
    let system = last_request(&mut app)["system"].to_string();
    assert!(system.contains("You are @ben"), "{system}");

    // Once Ben is gone, a click on what Ben would have written is not for Ana.
    let sent = app.requests("openai").len();
    app.call("agent.archive", json!({"id": ben}));
    assert_eq!(
        app.code("handoff.draft", click(&here, &shown)),
        "nobody_to_answer"
    );
    assert_eq!(named(&mut app, &ben), ana);
    app.call("agent.archive", json!({"id": ana}));
    assert_eq!(look(&mut app, &here)["offer"], Value::Null);
    let unknown = json!({"agent_id": "ana", "micro_usd": shown["micro_usd"]});
    assert_eq!(
        app.code("handoff.draft", click(&here, &unknown)),
        "agent_not_found"
    );
    assert_eq!(app.requests("openai").len(), sent);
}

/// What the user is shown is the most that it can cost, and what it did cost is in
/// the answer and in the books.
#[test]
fn handoff_draft_costs() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let here = from(&room.session, None);
    let sent = app.requests("openai").len();
    let shown = offer(&mut app, &here);
    assert_eq!(
        (&shown["messages"], &shown["left_out"]),
        (&json!(2), &json!(0))
    );
    assert_eq!(app.requests("openai").len(), sent, "looking is free");

    let spent = |app: &mut Follower| {
        let today = app.run("usage.today", json!({}));
        today["spent_micro_usd"].as_u64().expect("a number")
    };
    let before = spent(&mut app);
    app.replies(&[BRIEF]);
    let done = app.value("handoff.draft", click(&here, &shown));
    let expected = json!({
        "outcome": "draft", "agent_id": room.agents[0], "text": BRIEF,
        "taken_off": null, "messages": 2, "made_from": said, "left_out": 0,
        "marks": {"read_files": false, "read_web": false, "outside": false},
        "cost": {"micro_usd": REPLY_COST, "basis": "measured"},
    });
    for (what, is) in [
        ("on_plan", json!(false)),
        ("credits", json!("no")),
        ("provider", json!("openai")),
        ("model", json!(MODEL)),
    ] {
        assert_eq!(shown[what], is);
    }
    assert_eq!(done, expected);
    assert_eq!(spent(&mut app), before + REPLY_COST);
    let books = app.query(
        "SELECT json_extract(payload, '$.data.purpose'),
                json_extract(payload, '$.data.reserve_micro_usd')
         FROM events WHERE kind = 'call.started' ORDER BY seq DESC LIMIT 1",
    );
    assert_eq!(books[0], ["brief", &shown["micro_usd"].to_string()]);
    let purposes = app.query("SELECT purpose FROM usage_event ORDER BY seq");
    assert_eq!(purposes.concat(), ["reply", "brief"]);

    // It is no part of the conversation, so the next one costs what this one did.
    assert_eq!(offer(&mut app, &here), shown);

    // A model that nobody knows the price of: the user is told that.
    let model = json!({"id": room.agents[0], "model": "no-such-model"});
    app.run("agent.update", model);
    let shown = offer(&mut app, &here);
    assert_eq!(shown["micro_usd"], Value::Null);
    let done = draft(&mut app, &here, BRIEF);
    let unknown = json!({"micro_usd": null, "basis": "unknown"});
    assert_eq!(done["cost"], unknown);
    // And with a limit on, nothing of that kind is sent.
    app.limits(json!("off"), json!(1_000_000));
    assert_eq!(
        app.code("handoff.draft", click(&here, &shown)),
        "price_unknown"
    );
}

/// The agent gets another model between the look and the click. The whole conversation
/// would go to somebody whom the user was not shown, so nothing is sent, also when that
/// one is cheaper. The new offer says who it is.
#[test]
fn handoff_draft_goes_to_who_was_shown() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, _) = app.started(&["ana"]);
    let here = from(&room.session, None);
    let key = json!({"provider": "anthropic", "key": "fake-key"});
    app.run("secrets.set", key);
    let free = json!({"input": 0, "output": 0, "cache_read": 0, "cache_write": 0});
    let sent = |app: &mut Follower| ["openai", "anthropic"].map(|it| app.requests(it).len());
    let before = sent(&mut app);
    let first = offer(&mut app, &here);
    let mut shown = vec![first.clone()];
    for (provider, model) in [("anthropic", MODEL), ("openai", "a-cheaper-one")] {
        let mut price = free.clone();
        price["provider"] = json!(provider);
        price["model"] = json!(model);
        app.run("price.set", price);
        let to = json!({"id": room.agents[0], "provider": provider, "model": model});
        app.run("agent.update", to);
        let now = offer(&mut app, &here);
        assert_eq!(
            (&now["provider"], &now["model"], &now["micro_usd"]),
            (&json!(provider), &json!(model), &json!(0))
        );
        for old in &shown {
            assert_eq!(
                app.code("handoff.draft", click(&here, old)),
                "price_changed",
                "{old}"
            );
        }
        shown.push(now);
    }
    assert_eq!(sent(&mut app), before);
    // Both have to be said, and there is no default for them.
    for missing in ["shown_provider", "shown_model"] {
        let mut click = click(&here, &shown[2]);
        click.as_object_mut().expect("an object").remove(missing);
        assert_eq!(app.code("handoff.draft", click), "bad_params");
    }
    assert_eq!(sent(&mut app), before);

    let done = draft(&mut app, &here, BRIEF);
    assert_eq!(done["cost"]["micro_usd"], 0);
    assert_eq!(sent(&mut app), [before[0] + 1, before[1]]);
}

/// It is held back like everything else that costs money, and then nothing is sent.
#[test]
fn handoff_draft_limits() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let here = from(&room.session, None);
    let refused =
        |app: &mut Follower, shown: &Value| app.code("handoff.draft", click(&here, shown));
    // Nobody has chosen any limits.
    let any = json!({"agent_id": room.agents[0], "micro_usd": 1_000_000});
    assert_eq!(refused(&mut app, &any), "limits_not_set");
    assert_eq!(app.requests("openai").len(), 0);

    app.no_limits();
    app.run("events.subscribe", json!({"since_seq": 0}));
    app.talk(&room.session, None, "Beans or peas?", &["Beans."]);
    let shown = offer(&mut app, &here);
    let most = shown["micro_usd"].as_u64().expect("a number");
    // One millionth too much for the day.
    app.limits(json!("off"), json!(REPLY_COST + most - 1));
    assert_eq!(refused(&mut app, &shown), "daily_stop");
    app.limits(json!("off"), json!(REPLY_COST + most));

    // More than the user has seen, or something that nobody has seen.
    for less in [json!(0), json!(most - 1), Value::Null] {
        let shown = json!({"agent_id": shown["agent_id"], "micro_usd": less});
        assert_eq!(refused(&mut app, &shown), "price_changed");
    }
    let dear = json!({
        "provider": "openai", "model": MODEL, "input": 2_000_000, "output": 2_000_000,
        "cache_read": 2_000_000, "cache_write": 2_000_000,
    });
    app.no_limits();
    app.run("price.set", dear);
    assert_eq!(refused(&mut app, &shown), "price_changed");
    assert_eq!(app.requests("openai").len(), 1, "in all of this");

    // The amount that a burst may cost is not about this.
    app.cheap("openai", MODEL);
    app.limits(json!(1), json!(REPLY_COST + most));
    draft(&mut app, &here, BRIEF);
    assert_eq!(app.requests("openai").len(), 2);
}

/// There is nothing to write a brief from, so nobody is asked to make one up.
#[test]
fn handoff_draft_of_nothing() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    let here = from(&room.session, None);
    let click = click(
        &here,
        &json!({"agent_id": room.agents[0], "micro_usd": 1_000_000}),
    );
    let is_nothing = |app: &mut Follower| {
        assert_eq!(look(app, &here), json!({"offer": null, "running": null}));
        assert_eq!(app.code("handoff.draft", click.clone()), "nothing_said");
    };
    is_nothing(&mut app);
    // Goober has said something, which nobody else has.
    app.value("profile.update", json!({"about": "I like beans."}));
    is_nothing(&mut app);

    app.run("events.subscribe", json!({"since_seq": 0}));
    let said = app.talk(&room.session, None, "Beans?", &["Beans."]);
    let [question, _about_the_user, answer] = &said[..] else {
        panic!("{said:?}");
    };
    assert_eq!(offer(&mut app, &here)["messages"], 2);
    app.value("message.purge", json!({"id": question}));
    assert_eq!(offer(&mut app, &here)["messages"], 1);
    app.value("message.purge", json!({"id": answer}));
    is_nothing(&mut app);
    assert_eq!(app.requests("openai").len(), 1);
}

/// A handoff that begins in a thread has a brief from that thread, with what was
/// said before it.
#[test]
fn handoff_draft_of_a_thread() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let thread = app.fork(session, None, &said[1]);
    app.talk(session, Some(&thread), "Peas in here.", &["Peas."]);
    app.talk(session, None, "Beans out here.", &["Beans."]);
    let there = from(session, Some(&thread));
    assert_eq!(offer(&mut app, &there)["messages"], 4);
    draft(&mut app, &there, BRIEF);
    let seen = blocks(&last_request(&mut app)).concat();
    assert!(seen.contains("Hello to you.") && seen.contains("Peas in here."));
    assert!(!seen.contains("Beans out here."), "{seen}");
    draft(&mut app, &from(session, None), BRIEF);
    let seen = blocks(&last_request(&mut app)).concat();
    assert!(seen.contains("Beans out here.") && !seen.contains("Peas in here."));

    // Where no build can start, nobody pays for the brief of one.
    let sent = app.requests("openai").len();
    let shown = offer(&mut app, &there);
    let refused = |app: &mut Follower, from: &Value| {
        let mut looked = from.clone();
        looked["agent_id"] = Value::Null;
        let code = app.code("handoff.draft_price", looked);
        assert_eq!(app.code("handoff.draft", click(from, &shown)), code);
        code
    };
    app.value("thread.park", json!({"id": thread}));
    assert_eq!(refused(&mut app, &there), "thread_parked");
    app.value("thread.reopen", json!({"id": thread}));
    app.merge(&thread, json!({"mode": "full"})).expect("merges");
    assert_eq!(refused(&mut app, &there), "thread_closed");
    // What came of it is in the main line now.
    assert_eq!(offer(&mut app, &from(session, None))["messages"], 5);

    let other = app.session(&room.project);
    let elsewhere = from(&other, Some(&thread));
    assert_eq!(refused(&mut app, &elsewhere), "thread_not_found");
    for wrong in ["", "x", &room.project] {
        assert_eq!(refused(&mut app, &from(wrong, None)), "session_not_found");
    }
    app.value("session.close", json!({"id": session}));
    assert_eq!(refused(&mut app, &from(session, None)), "session_not_open");
    app.value("session.reopen", json!({"id": session}));
    app.value("project.close", json!({"id": room.project}));
    assert_eq!(refused(&mut app, &from(session, None)), "project_closed");
    assert_eq!(app.requests("openai").len(), sent);
}

/// The tasks and the questions come below the brief, from the plan. An agent that
/// lists them all the same, in the form in which it always does that, has said
/// nothing that a tool could take for a second plan. The user is told of it: they
/// can't see what isn't there, and it can be what must not be done.
#[test]
fn handoff_draft_has_no_list() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, _) = app.started(&["ana"]);
    let here = from(&room.session, None);
    let tasks = "TASKS:\n- Plant beans | In the shade | done when: they grow";
    // It has the form of a list, and no line in it is a task.
    let warning = "TASKS:\n- Never touch the billing code";
    let question = "DECISION: Which beans?\n- Red\n- White";
    for (written, left, taken_off) in [
        (format!("{BRIEF}\n\n{tasks}"), BRIEF, json!("tasks")),
        (format!("{BRIEF}\n\n{warning}"), BRIEF, json!("tasks")),
        (format!("{BRIEF}\n\n{question}\n"), BRIEF, json!("question")),
        (format!("\n\n{BRIEF}\n\n"), BRIEF, Value::Null),
        // This is what the brief is about, and no list of the agent's.
        (
            format!("{BRIEF}\nTASKS: is a word"),
            "{BRIEF}\nTASKS: is a word",
            Value::Null,
        ),
        (
            format!("{tasks}\n\n{BRIEF}"),
            "{tasks}\n\n{BRIEF}",
            Value::Null,
        ),
    ] {
        let left = left.replace("{BRIEF}", BRIEF).replace("{tasks}", tasks);
        let done = draft(&mut app, &here, &written);
        assert_eq!(
            (&done["text"], &done["taken_off"]),
            (&json!(left), &taken_off)
        );
    }
    // Then there is no brief at all.
    for (nothing, why) in [
        (tasks, "only_tasks"),
        (question, "only_question"),
        ("", "empty"),
        (" \n\t", "empty"),
    ] {
        app.replies(&[nothing]);
        let done = ask(&mut app, &here);
        assert_eq!(
            (&done["outcome"], &done["why"]),
            (&json!("unfinished"), &json!(why))
        );
        assert_eq!(done["cost"]["micro_usd"], REPLY_COST, "it was paid for");
    }
    // Nothing of it went into the plan.
    for table in ["task", "decision"] {
        assert_eq!(app.number(&format!("SELECT count(*) FROM {table}")), 0);
    }
}

/// An agent has read a file for its answer. The brief is made from the answer and not
/// from the file, whoever writes it can't look anything up, and it says that it can
/// repeat what was read.
#[test]
fn handoff_draft_after_reading() {
    let mut desk = Desk::new(&["sage"]);
    let here = from(&desk.session, None);
    let [inside, quoted] = [(); 2].map(|()| Canary::new());
    let path = "src/pond.txt";
    desk.write(path, &format!("one\n{}\n", inside.0));
    desk.talk("Hello.", json!([says("Hello.")]));
    let before = draft(desk.app(), &here, BRIEF);
    assert_eq!(before["marks"]["read_files"], false);

    let look = asks_after("Let me look.", &[read(path)]);
    let answer = says(&format!("There is {} in it.", quoted.0));
    desk.talk("What is in it?", json!([look, answer]));
    let seen = answers(&desk.requests().pop().expect("a request")).concat();
    assert!(inside.is_in(seen[0].as_bytes()), "it was read: {seen:?}");

    // All that was said is there, and nothing was left out of that.
    let shown = offer(desk.app(), &here);
    let done = draft(desk.app(), &here, BRIEF);
    for counts in [&shown, &done] {
        assert_eq!(
            (&counts["messages"], &counts["left_out"]),
            (&json!(4), &json!(0))
        );
    }
    let marks = json!({"read_files": true, "read_web": false, "outside": false});
    assert_eq!(done["marks"], marks);
    let request = last_request(desk.app());
    assert!(tools(&request).is_empty() && answers(&request).is_empty());
    let whole = request.to_string();
    assert!(quoted.is_in(whole.as_bytes()), "{whole}");
    assert!(!inside.is_in(whole.as_bytes()), "{whole}");
    assert!(!whole.contains("Let me look."), "{whole}");
}

/// What comes back from a thread is one message, whatever is in it.
#[test]
fn handoff_draft_counts_what_came_back() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (Room { session, .. }, said) = app.started(&["ana"]);
    for mode in ["recap", "full"] {
        let thread = app.fork(&session, None, &said[1]);
        app.talk(&session, Some(&thread), "Peas?", &["Peas."]);
        let how = json!({"mode": mode, "text": "They want peas."});
        let how = if mode == "recap" {
            how
        } else {
            json!({"mode": mode})
        };
        app.merge(&thread, how).expect("merges");
    }
    let page = app.page(&session);
    let shown = page["messages"].as_array().expect("a list");
    assert_eq!(shown.iter().map(id).collect::<Vec<_>>()[..2], said);
    let offer = offer(&mut app, &from(&session, None));
    assert_eq!(offer["messages"], json!(shown.len()));
    assert_eq!(offer["messages"], 4);
}
