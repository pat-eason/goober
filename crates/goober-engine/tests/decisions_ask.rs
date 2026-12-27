//! Questions that agents write at the end of a message: what is read, what is
//! not, and what is said of it.

mod chat;
mod common;
mod decisions;
mod delivery;
mod tasks;
mod workspace;

use chat::{Talk, blocks};
use decisions::{Decide, another_project, answers, ask, asking, asking_with, room, start};
use delivery::Follower;
use goober_chat::tasks_prompt::{DECISIONS_LINE, NOT_BOTH_LINE, TASKS_LINE};
use serde_json::{Value, json};
use tasks::{Plan, line, with_list};
use workspace::{App, id};

const UNREADABLE: &str = "A question here could not be read";
const TWO_KINDS: &str = "A question and tasks in one message can't be read, so neither was added";

#[test]
fn decision_is_raised() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let reply = "Both would do.\n\nDECISION: Which\u{202e} color?\n- Red\n- Blue | by @Ben\n\
                 take: 2 | because: it is calm | and cheap";
    let decision = ask(&mut app, session, None, reply);
    let message = app.page(session)["messages"][1].clone();
    let ana = json!({"kind": "agent", "agent_id": room.agents[0], "pairing_id": null});
    let expected = json!({
        "id": decision["id"], "project_id": project, "number": 1, "state": "open", "revision": 1,
        // Written out, so that nobody decides about what they don't see.
        "question": {"text": "Which<U+202E> color?"},
        "has_hidden": true,
        "asked_by": ana,
        "answers": [
            {"position": 1, "text": {"text": "Red"}, "written_by": ana, "named_agent_id": null},
            {
                "position": 2, "text": {"text": "Blue"}, "written_by": ana,
                "named_agent_id": room.agents[1],
            },
        ],
        "opinion": {"take": 2, "why": {"text": "it is calm | and cheap"}},
        "decided": null, "plan_session_id": session, "session_id": session, "thread_id": null,
        "thread_status": null, "message_id": message["id"], "set_aside": false, "told": null,
        "later": null, "builds": [], "created_at": decision["created_at"],
    });
    assert_eq!(decision, expected);
    assert_eq!(app.decisions(project)["open"], json!([decision]));
    // Nothing of the message was taken away.
    assert_eq!(app.lines(session)[1], format!("agent: {reply}"));
    let blocks = app.call("decisions.blocks", json!({"session_id": session}));
    let reference = json!({"id": decision["id"], "number": 1, "state": "open"});
    assert_eq!(
        blocks["items"],
        json!([{
            "message_id": message["id"], "thread_id": null, "outcome": "raised",
            "says": "Decision 1 waits for your answer", "decision": reference, "other_answers": [],
        }])
    );
    assert_eq!(blocks["next"], Value::Null);
}

/// Naming somebody in a question asks nobody for a reply. What stands before it
/// still does.
#[test]
fn naming_is_not_asking() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben", "cleo"]);
    let session = room.session.as_str();
    let named = "DECISION: Does @ben do it?\n- @cleo does | by @ben\n- @ben does | by @cleo";
    let said = app.talk(session, None, "@ana go on.", &[named]);
    assert_eq!(said.len(), 2, "nobody else replied");
    assert_eq!(
        app.last_below(session).as_deref(),
        Some("Decision 1 waits for your answer")
    );

    let asks = format!(
        "@cleo, what do you think?\n\n{}",
        asking("And next?", &["@ben", "No"])
    );
    let said = app.talk(session, None, "@ana go on.", &[&asks, "Fine."]);
    assert_eq!(said.len(), 3);
    let last = app.page(session)["messages"]
        .as_array()
        .expect("a list")
        .last()
        .cloned();
    assert_eq!(last.expect("a reply")["agent_id"], *room.agents[2]);
    // One that could not be read is no question, but words like any other.
    let wrong = "DECISION: Who?\n- @cleo";
    let said = app.talk(session, None, "@ana go on.", &[wrong, "Me?"]);
    assert_eq!(said.len(), 3);
    assert_eq!(app.last_below(session).as_deref(), Some(UNREADABLE));
}

/// AC3: with one line that is not in the form there is no question, and the line
/// below the message says so. Nothing is left out, counted anew, cut or repaired.
#[test]
fn decisions_parse_hostile() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let good = asking_with("Which color?", &["Red", "Blue", "Green"], 3, "it is green");
    let list = with_list(&[&line("Paint it")]);
    let list = list.trim_start_matches("Agreed.\n\n");
    let long = |count: usize| "\u{e9}".repeat(count);
    let block = good.trim_start_matches("I can't settle this.\n\n");

    let mut wrong = Vec::new();
    // A bad line in each place, with the opinion after it.
    for bad in ["Red", "- Red | warm", "- ", "", "* Red", "- Red | by moss"] {
        for (at, _) in good
            .match_indices("\n- ")
            .chain(good.match_indices("\ntake"))
        {
            wrong.push(format!("{}\n{bad}{}", &good[..at], &good[at..]));
        }
    }
    wrong.extend([
        good.replace("Which color?", &long(201)),
        good.replace("Blue", &long(201)),
        good.replace("it is green", &long(301)),
        good.replace("Which color?", ""),
        good.replace("Blue", "Red"),
        good.replace("Blue", "  RED"),
        good.replace("Blue", "R\u{435}d"),
        asking("Which?", &[]),
        asking("Which?", &["Red"]),
        asking("Which?", &["1", "2", "3", "4", "5"]),
        good.replace("take: 3", "take: 4"),
        good.replace("take: 3", "take: 0"),
        // The user has said nothing here, and dan is nobody.
        good.replace("Blue", "Blue | by @pat"),
        good.replace("Blue", "Blue | by @dan"),
        format!("{good}\nThat is all."),
        format!("{good}\n\n{block}"),
        format!("The page has:\n> DECISION: Which?\n\n{good}"),
        format!("```\nDECISION: Which?\n```\n{good}"),
        format!("```\n{block}\n```\n{good}"),
    ]);
    for reply in &wrong {
        app.says(session, None, reply);
        assert_eq!(
            app.last_below(session).as_deref(),
            Some(UNREADABLE),
            "{reply}"
        );
    }
    let both = [
        format!("{list}\n\n{block}"),
        format!("{block}\n\n{list}"),
        format!("> {}\n\n{good}", list.replace('\n', "\n> ")),
        format!("```\n{block}\n```\n{list}"),
    ];
    for reply in &both {
        app.says(session, None, reply);
        assert_eq!(
            app.last_below(session).as_deref(),
            Some(TWO_KINDS),
            "{reply}"
        );
    }
    let said = app.below(session).len();
    assert_eq!(said, wrong.len() + both.len());

    // These ask nothing, so there is nothing to say either.
    for reply in [
        good.replace("DECISION:", " DECISION:"),
        good.replace("DECISION:", "Decision:"),
        good.replace("DECISION:", "D\u{415}CISION:"),
        format!("```\n{block}\n```"),
        format!("> {}", block.replace('\n', "\n> ")),
        format!("The page says:\n> x\n{block}"),
    ] {
        app.says(session, None, &reply);
        assert_eq!(app.below(session).len(), said, "{reply}");
    }
    // Replies that did not come to their end by themselves.
    for end in [
        json!({"stop": "max_tokens"}),
        json!({"stop": "refusal"}),
        json!({"stop": "context_window"}),
        json!({"error": {"code": "interrupted"}}),
    ] {
        let mut reply = json!({"text": [good]});
        let name = end.as_object().expect("one").keys().next().expect("a key");
        reply[name] = end[name].clone();
        app.script("openai", json!([reply]));
        app.say(session, "Go on.");
        app.until("burst.finished");
        // Nor if somebody asks for it to be read.
        let page = app.page(session);
        let last = page["messages"].as_array().expect("a list").last();
        let last = id(last.expect("the reply"));
        app.run("fake.decisions", json!({"fault": "none", "read": last}));
        assert_eq!(app.below(session).len(), said, "{end}");
    }

    // The user, also by way of the assistant, and what comes out of a thread.
    app.replies(&["Good.", "Good."]);
    app.say(session, &good);
    app.until("burst.finished");
    let sent = json!({"session": session, "text": good, "to": [room.agents[0]]});
    app.call("test.send_as_assistant", sent);
    app.until("burst.finished");
    let hello = id(&app.page(session)["messages"][0]);
    for mode in ["recap", "handoff", "full"] {
        let thread = app.fork(session, None, &hello);
        app.says(session, Some(&thread), "Nothing to do.");
        let mut how = json!({"mode": mode});
        if mode != "full" {
            how["text"] = json!(good);
        }
        app.merge(&thread, how).expect("merges");
    }
    // Every message there is, although nobody would do that.
    for message in app.query("SELECT id FROM message ORDER BY created_seq") {
        app.run(
            "fake.decisions",
            json!({"fault": "none", "read": message[0]}),
        );
    }
    assert_eq!(app.below(session).len(), said);
    assert_eq!(app.number("SELECT count(*) FROM decision"), 0);
    assert_eq!(app.open(project), [""; 0]);
    assert_eq!(app.number("SELECT count(*) FROM task"), 0);

    // The one that all of these came from is fine.
    app.says(session, None, &good);
    assert_eq!(app.open(project), ["Decision 1: Which color?"]);
}

/// AC4: whatever goes wrong with the question, the message is there.
#[test]
fn decisions_never_lose_message() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let reply = |number: usize| asking(&format!("Secret question {number}?"), &["Yes", "No"]);
    for (number, fault) in ["fail", "panic"].into_iter().enumerate() {
        app.run("fake.decisions", json!({"fault": fault}));
        let message = app.says(session, None, &reply(number));
        let stored = app.value("message.get", json!({"id": message}));
        assert_eq!(stored["body"]["text"], reply(number), "{fault}");
        assert_eq!(stored["state"], "complete");
        assert_eq!(app.open(project), [""; 0], "{fault}");
        for table in [
            "decision",
            "decision_version",
            "decision_option",
            "decision_block",
        ] {
            assert_eq!(app.number(&format!("SELECT count(*) FROM {table}")), 0);
        }
    }
    let log = engine.log();
    let lines: Vec<_> = log
        .lines()
        .filter(|it| it.contains("was not read"))
        .collect();
    assert_eq!(lines.len(), 2, "{log}");
    assert!(lines.iter().all(|it| it.contains("code")), "{lines:?}");
    assert!(!log.contains("Secret question"));
    app.run("fake.decisions", json!({"fault": "none"}));
    app.says(session, None, &reply(3));
    assert_eq!(app.open(project), ["Decision 1: Secret question 3?"]);
}

/// AC13: who wrote it is who wrote the message. Whom it names is what they say.
#[test]
fn decision_proposer_and_claim() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["sage", "margo"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let asked = asking("What next?", &["Tests", "Docs | by @margo"]);
    let decision = ask(&mut app, session, None, &asked);
    let (sage, margo) = (json!(room.agents[0]), json!(room.agents[1]));
    let is_a_claim = |decision: &Value| {
        assert_eq!(decision["asked_by"]["agent_id"], sage);
        for answer in decision["answers"].as_array().expect("a list") {
            assert_eq!(answer["written_by"]["agent_id"], sage);
        }
        assert_eq!(decision["answers"][0]["named_agent_id"], Value::Null);
        assert_eq!(decision["answers"][1]["named_agent_id"], margo);
    };
    is_a_claim(&decision);
    is_a_claim(&app.the_open_one(project));
    let item = app.in_inbox().remove(0);
    let shown = &item["detail"]["decision"];
    assert_eq!(shown["asked_by"]["agent_id"], sage);
    assert_eq!(shown["answers"][1]["written_by"]["agent_id"], sage);
    assert_eq!(shown["answers"][1]["named_agent_id"], margo);

    let decided = app.choose(&decision, 2).expect("decides");
    is_a_claim(&decided);
    // What everybody is told has the one who wrote it, and not the claim.
    let told = app.told().remove(0);
    assert!(
        told.contains("Answer written by @sage, chosen by the user:"),
        "{told}"
    );
    assert!(!told.contains("margo"), "{told}");
    let handoff = app.for_handoff(session);
    assert_eq!(handoff["decided"][0]["answer_by"]["agent_id"], sage);
    assert!(!handoff.to_string().contains(&room.agents[1]));

    // By the user: nobody can say that for them.
    for name in ["pat", "Pat", "user", "goober"] {
        let answer = format!("Ship it | by @{name}");
        let reply = asking("Do we ship it?", &[&answer, "Wait"]);
        app.says(session, None, &reply);
        assert_eq!(
            app.last_below(session).as_deref(),
            Some(UNREADABLE),
            "{name}"
        );
    }
    assert_eq!(app.open(project), [""; 0]);
}

/// AC15, the first half: nothing that the project ever asked comes back.
#[test]
fn decisions_do_not_repeat() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let first = ask(
        &mut app,
        session,
        None,
        &asking("Which color?", &["Red", "Blue"]),
    );
    // One in a thread that is let go needs no answer any more.
    let hello = id(&app.page(session)["messages"][0]);
    let thread = app.fork(session, None, &hello);
    let gone = ask(
        &mut app,
        session,
        Some(&thread),
        &asking("How big?", &["S", "L"]),
    );
    app.value("thread.discard", json!({"id": thread}));
    assert_eq!(app.decision(&id(&gone))["state"], "dropped");

    let again = |app: &mut Follower, reply: &str| {
        app.says(session, None, reply);
        let blocks = app.call("decisions.blocks", json!({"session_id": session}));
        blocks["items"]
            .as_array()
            .expect("a list")
            .last()
            .cloned()
            .expect("one")
    };
    let same = |app: &mut Follower, question: &str, of: &Value, state: &str| {
        let block = again(app, &asking(question, &["Red", "Blue"]));
        let says = format!("Same question as Decision {}", of["number"]);
        assert_eq!(
            (&block["outcome"], &block["says"]),
            (&json!("repeated"), &json!(says))
        );
        let link = json!({"id": of["id"], "number": of["number"], "state": state});
        assert_eq!(block["decision"], link);
        block["other_answers"].clone()
    };
    assert_eq!(same(&mut app, "which   COLOR?", &first, "open"), json!([]));
    assert_eq!(
        same(&mut app, "How big?", &gone, "dropped"),
        json!(["Red", "Blue"])
    );
    app.choose(&first, 1).expect("decides");
    // With a letter of another script.
    assert_eq!(
        same(&mut app, "Whi\u{441}h color?", &first, "decided"),
        json!([])
    );

    // The answers that are not there are shown and added to nothing. What of them
    // nobody sees is written out here too.
    let block = again(
        &mut app,
        &asking("Which color?", &["Gr\u{200b}een | by @ben", "Red"]),
    );
    assert_eq!(block["says"], "Same question as Decision 1");
    assert_eq!(block["other_answers"], json!(["Gr<U+200B>een"]));
    let now = app.decision(&id(&first));
    assert_eq!(answers(&now), ["Red", "Blue"]);
    assert_eq!(
        (&now["revision"], &now["decided"]["position"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(app.open(project), [""; 0]);
    assert_eq!(app.number("SELECT count(*) FROM decision"), 2);

    // Another project has its own questions and its own numbers.
    let (_dir, _project, elsewhere) = another_project(&mut app, &room.agents);
    let other = ask(
        &mut app,
        &elsewhere,
        None,
        &asking("Which color?", &["Red", "Blue"]),
    );
    assert_eq!(other["number"], 1);
}

/// AC15, the second half: agents can't flood the user, and what stops everything
/// stays before what they ask.
#[test]
fn decisions_stop_at_the_caps() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana", "ben", "cho", "dan"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    // As many replies as an agent likes, and the user says something each time.
    for at in 0..20 {
        app.says(
            session,
            None,
            &asking(&format!("Question {at}?"), &["Yes", "No"]),
        );
    }
    assert_eq!(
        app.open(project),
        ["Decision 1: Question 0?", "Decision 2: Question 1?"]
    );
    let full = "A question here was not added: 2 decisions from this agent already wait";
    assert_eq!(app.below(session)[2..], [full; 18]);
    // It is said there and nowhere else.
    assert_eq!(app.in_inbox().len(), 2);
    let messages = app.page(session)["messages"]
        .as_array()
        .expect("a list")
        .len();
    assert_eq!(messages, 40);

    for name in ["ben", "cho", "dan"] {
        for at in 0..2 {
            let reply = asking(&format!("{name} {at}?"), &["Yes", "No"]);
            app.talk(session, None, &format!("@{name} and you?"), &[&reply]);
        }
    }
    assert_eq!(app.open(project).len(), 5);
    let below = app.below(session);
    let full = "A question here was not added: 5 decisions already wait in this project";
    assert_eq!(below[below.len() - 3..], [full; 3]);

    // Without a word of the user in between, one agent gets no further than this,
    // however fast somebody answers.
    for decision in app.decisions(project)["open"]
        .as_array()
        .expect("a list")
        .clone()
    {
        app.choose(&decision, 1).expect("decides");
    }
    let mut asked = 0;
    let mut replies = Vec::new();
    for at in 0..8 {
        // One reply after the other in a burst of its own, which nobody typed.
        let reply = asking(&format!("Round {at}?"), &["Yes", "No"]);
        replies.push(reply);
    }
    app.says(session, None, "Fine.");
    for reply in &replies {
        let sent = json!({"session": session, "text": "Go on.", "to": [room.agents[0]]});
        app.replies(&[reply]);
        app.call("test.send_as_assistant", sent);
        app.until("burst.finished");
        let open = app.decisions(project)["open"]
            .as_array()
            .expect("a list")
            .clone();
        for decision in &open {
            asked += 1;
            app.choose(decision, 1).expect("decides");
        }
    }
    assert_eq!(asked, 5);
    let full = "A question here was not added: this agent has asked 5 since your last message";
    assert_eq!(app.last_below(session).as_deref(), Some(full));
    app.says(session, None, &replies[7]);
    assert_eq!(app.open(project), ["Decision 11: Round 7?"]);

    // What has stopped comes first, however many questions there are and however
    // much later it came.
    app.limits(json!(0), json!("off"));
    app.say(session, "@ben go on.");
    app.until("burst.waiting");
    let inbox = app.inbox();
    let items = inbox["items"].as_array().expect("a list").iter();
    assert_eq!(items.map(|it| &it["class"]).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(inbox["items"][1]["kind"], "decision_open");
}

/// AC11: what agents are told of it, and that nothing of the decisions is in it.
#[test]
fn decisions_prompt_line() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = room(&mut app, &["ana"]);
    let (project, session) = (room.project.as_str(), room.session.as_str());
    let last = |app: &mut Follower| app.requests("openai").pop().expect("a request");
    let system = |request: &Value| request["system"].as_array().expect("a list").clone();
    let price =
        |app: &mut Follower| app.value("project.decisions_suggest_price", json!({"id": project}));
    let none = json!({"sessions": 0, "micro_usd": 0, "on_plan": false});
    assert_eq!(price(&mut app), none);
    assert_eq!(
        app.value("project.get", json!({"id": project}))["decisions_suggest"],
        true
    );

    let decision = ask(
        &mut app,
        session,
        None,
        &asking("Which color?", &["Red", "Blue"]),
    );
    let first_seen = last(&mut app);
    let lines = system(&first_seen);
    let expected = [TASKS_LINE, DECISIONS_LINE, NOT_BOTH_LINE].map(Value::from);
    assert_eq!(lines[lines.len() - 3..], expected);

    // Whatever becomes of a decision, what was said before stays as it was.
    app.choose(&decision, 2).expect("decides");
    ask(
        &mut app,
        session,
        None,
        &asking("How big?", &["Small", "Large"]),
    );
    let seen = last(&mut app);
    assert_eq!(system(&seen), lines);
    assert!(blocks(&seen).starts_with(&blocks(&first_seen)));

    // What it costs to change that is known before: the whole conversation.
    let sql = "SELECT context_tokens FROM message WHERE author = 'agent'
               ORDER BY placed_seq DESC LIMIT 1";
    let tokens = app.number(sql);
    let all = json!({"sessions": 1, "micro_usd": tokens, "on_plan": false});
    assert_eq!(price(&mut app), all);
    let set = |app: &mut Follower, what: &str, on: bool| {
        let mut params = json!({"id": project});
        params[format!("{what}_suggest")] = json!(on);
        app.value(&format!("project.set_{what}_suggest"), params)[format!("{what}_suggest")].clone()
    };
    // While a reply with a question is being written.
    let late = asking("Too late?", &["Yes", "No"]);
    app.script(
        "openai",
        json!([{"text": ["I can't settle this."], "open": true}]),
    );
    app.say(session, "Go on.");
    app.until_text("I can't settle this.");
    assert_eq!(set(&mut app, "decisions", false), false);
    let rest = late.trim_start_matches("I can't settle this.");
    app.more("openai", json!({"text": [rest]}));
    app.until("burst.finished");
    assert_eq!(app.open(project), ["Decision 2: How big?"]);
    let said = app.below(session).len();
    app.says(session, None, &late);
    let without = system(&last(&mut app));
    assert_eq!(without[..], lines[..lines.len() - 2]);
    assert_eq!(app.open(project), ["Decision 2: How big?"]);
    // Nobody was asked for one, so there is nothing to say below the message. Only
    // that a list of tasks was not read because of it.
    assert_eq!(app.below(session).len(), said);
    let both = format!(
        "{}\n\n{}",
        with_list(&[&line("Paint it")]),
        asking("A?", &["b", "c"])
    );
    app.says(session, None, &both);
    assert_eq!(app.last_below(session).as_deref(), Some(TWO_KINDS));

    assert_eq!(set(&mut app, "tasks", false), false);
    assert_eq!(set(&mut app, "decisions", true), true);
    ask(&mut app, session, None, &late);
    let only = system(&last(&mut app));
    assert_eq!(only.last(), Some(&json!(DECISIONS_LINE)));
    assert_eq!(only[..only.len() - 1], lines[..lines.len() - 3]);

    // Nobody knows what an unknown model costs.
    let change = json!({"id": room.agents[0], "model": "unheard-of"});
    app.value("agent.update", change);
    assert_eq!(price(&mut app)["micro_usd"], Value::Null);
}
