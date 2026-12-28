//! Agents that answer on the user's ChatGPT plan: what they send with, what happens
//! when OpenAI says no, and that nobody else is asked in its place. Against stand-ins
//! on this Mac; nothing here reaches OpenAI.

mod chat;
mod chatgpt;
mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;

use chat::Talk;
use chatgpt::{
    CHATGPT, OpenAi, Reply, Room, Stand, TOKEN, USED_UP, created, delta, failed, refuses, says,
};
use common::wait_for;
use goober_chat::abilities::{WITH_DOCUMENTS, WITHOUT_FILES};
use goober_chat::provider::{ChatGptFault, ProviderError};
use serde_json::{Value, json};
use workspace::{App, Canary, files_with};

/// Keys that others are paid with. Each is there, and none of them may be used.
const KEYS: [&str; 3] = ["anthropic", "openai", "fireworks"];

impl Stand {
    fn with_keys() -> Self {
        let mut stand = Self::signed_in();
        for provider in KEYS {
            let key = json!({"provider": provider, "key": format!("key-of-{provider}")});
            stand.app.call("secrets.set", key);
        }
        stand
    }

    /// That no provider with a key was asked for anything, and that every agent of the
    /// room is still on the plan.
    #[track_caller]
    fn nobody_else_was_asked(&mut self, room: &Room) {
        for provider in KEYS {
            assert_eq!(self.app.requests(provider), Vec::<Value>::new());
        }
        let agents = "SELECT id, provider FROM agent";
        let agents = self.app.query(agents).into_iter();
        let on_plan = agents.filter(|row| room.agents.contains(&row[0]) && row[1] == CHATGPT);
        assert_eq!(on_plan.count(), room.agents.len());
        let others = "SELECT count(*) FROM usage_event WHERE provider <> 'chatgpt'";
        assert_eq!(self.app.number(others), 0);
    }

    fn go_on(&mut self, session: &str) {
        let burst = self.app.page(session)["burst"].clone();
        let answer = json!({"id": burst["id"], "question": burst["question"]["id"]});
        self.app.call("burst.continue", answer);
    }

    fn last_line(&mut self, session: &str) -> String {
        self.app.lines(session).pop().expect("a line")
    }
}

#[test]
fn chatgpt_answers_with_the_sign_in() {
    let mut stand = Stand::with_keys();
    let room = stand.room(&["ana"]);
    stand.openai.reply(says("Hello to you."));
    let lines = stand.talk(&room.session, "Hello.");
    assert_eq!(lines, ["user: Hello.", "agent: Hello to you."]);
    let seen = stand.openai.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].token(), TOKEN);
    let body = &seen[0].body;
    assert_eq!(
        (&body["store"], &body["stream"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(body["model"], chat::MODEL);
    stand.nobody_else_was_asked(&room);
}

/// The user has said yes to everything that agents can do in this project. An agent on
/// this plan is told that it can't look at files, and hears nothing of documents. The
/// app is told the same.
#[test]
fn chatgpt_agents_get_no_tools() {
    let mut stand = Stand::with_keys();
    let room = stand.room(&["ana"]);
    let (ana, app) = (json!({"id": room.agents[0]}), &mut stand.app);
    app.run("fake.reading", json!({"live": true, "call_ms": 120_000}));
    let project = json!({"id": room.project, "on": true});
    app.value("project.set_agent_reading", project);
    let on = json!({"id": room.agents[0], "on": true});
    app.value("agent.set_plan_documents", on);
    let title = Canary::new();
    let new = json!({"session_id": room.session, "title": title.0, "text": "One."});
    app.value("docs.create", new);

    stand.openai.reply(says("I can't."));
    stand.talk(&room.session, "Can you look?");
    assert_eq!(stand.last_line(&room.session), "agent: I can't.");
    let seen = stand.openai.seen();
    assert_eq!(seen.len(), 1);
    let body = seen[0].body.as_object().expect("an object");
    let fields: Vec<_> = body.keys().map(String::as_str).collect();
    assert_eq!(
        fields,
        ["input", "instructions", "model", "store", "stream"]
    );
    let told = body["instructions"].as_str().expect("a text");
    assert!(told.contains(WITHOUT_FILES), "{told}");
    let all = seen[0].body.to_string();
    assert!(!title.is_in(all.as_bytes()));
    for word in ["read_file", "list_files", "list_documents", WITH_DOCUMENTS] {
        assert!(!all.contains(word), "{word} in {all}");
    }
    for method in ["agent.file_access", "agent.try_files_again"] {
        let access = stand.app.value(method, ana.clone());
        let access = (&access["can_read"], &access["why_not"]);
        assert_eq!(access, (&json!("no"), &json!("route")), "{method}");
    }
}

/// AC5. One request, whatever else there would be to try.
#[test]
fn chatgpt_used_up() {
    let mut stand = Stand::with_keys();
    let room = stand.room(&["ana"]);
    let session = &room.session;
    stand.openai.reply(refuses(429, USED_UP));
    let question = stand.held(session, "Hello.");
    assert_eq!(question["code"], "plan_used_up");
    // OpenAI doesn't say when there is more.
    assert_eq!(question["plan"]["resets_at"], Value::Null, "{question}");
    assert_eq!(stand.openai.seen().len(), 1);
    let refused = "agent: - (interrupted: plan_used_up)";
    assert_eq!(stand.app.lines(session), ["user: Hello.", refused]);

    // In the middle of a reply. What was said stays.
    let half = vec![created(), delta("Half of "), failed(USED_UP)];
    stand.openai.reply(Reply::Events(half));
    stand.go_on(session);
    let waiting = stand.app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "plan_used_up");
    assert_eq!(stand.openai.seen().len(), 2);
    assert_eq!(
        stand.last_line(session),
        "agent: Half of  (interrupted: plan_used_up)"
    );

    // Nothing is remembered about it: the user's next try is one.
    stand.openai.reply(says("Again."));
    stand.go_on(session);
    stand.app.until("burst.finished");
    assert_eq!(stand.last_line(session), "agent: Again.");
    assert_eq!(stand.openai.seen().len(), 3);
    stand.nobody_else_was_asked(&room);
}

/// AC6. Each of them is told by its own code, after one request, and what it leads to
/// is a question or a reply that has ended.
#[test]
fn chatgpt_error_codes() {
    let mut stand = Stand::with_keys();
    let room = stand.room(&["ana"]);
    let session = &room.session;
    let mut told = BTreeSet::new();
    for (status, code, expected) in [
        (
            403,
            "subscription_sharing_user_not_eligible",
            "chatgpt_not_eligible",
        ),
        (
            400,
            "subscription_sharing_route_not_supported",
            "chatgpt_not_allowed",
        ),
        (403, "chatpass_v2_scope_missing", "chatgpt_not_allowed"),
        (
            400,
            "subscription_sharing_unsupported_capability",
            "chatgpt_unsupported",
        ),
        (
            503,
            "subscription_sharing_usage_unavailable",
            "chatgpt_usage_unknown",
        ),
        (
            503,
            "subscription_sharing_user_unavailable",
            "chatgpt_usage_unknown",
        ),
        (403, "something_new", "chatgpt_unavailable"),
        (404, "model_not_found", "model_not_found"),
    ] {
        let before = stand.openai.seen().len();
        stand.openai.reply(refuses(status, code));
        // What another agent on the plan would run into as well holds them all.
        if expected.starts_with("chatgpt_") {
            assert_eq!(stand.held(session, "Hello.")["code"], expected, "{code}");
            stand.stop(session);
        } else {
            stand.talk(session, "Hello.");
        }
        let line = format!("agent: - (interrupted: {expected})");
        assert_eq!(stand.last_line(session), line);
        assert_eq!(stand.openai.seen().len(), before + 1, "{code}");
        told.insert(expected);
    }
    // These have begun, and what is there stays.
    let incomplete = json!({
        "type": "response.incomplete",
        "response": {"incomplete_details": {"reason": "content_filter"}},
    });
    for (last, expected) in [
        (failed("something_new"), "chatgpt_failed"),
        (incomplete, "chatgpt_incomplete"),
    ] {
        let events = vec![created(), delta("Half"), last];
        stand.openai.reply(Reply::Events(events));
        stand.talk(session, "Hello.");
        let line = format!("agent: Half (interrupted: {expected})");
        assert_eq!(stand.last_line(session), line);
        told.insert(expected);
    }
    for fault in ChatGptFault::OF_OPENAI {
        assert!(
            told.contains(ProviderError::ChatGpt(fault).code()),
            "{fault:?}"
        );
    }
    stand.nobody_else_was_asked(&room);
}

/// AC7. A preview that OpenAI closes takes these agents with it and nobody else.
#[test]
fn chatgpt_isolated() {
    let mut stand = Stand::with_keys();
    stand.app.no_limits();
    stand.app.cheap("openai", chat::MODEL);
    let room = stand.room(&["ana", "ben@openai"]);
    let session = &room.session;
    let ben_answers = |stand: &mut Stand| {
        stand.app.replies(&["Here I am."]);
        stand.app.say(session, "@ben Hello.");
        stand.app.until("burst.finished");
        assert_eq!(stand.last_line(session), "agent: Here I am.");
    };
    // Switched off, gone, and closed to this user.
    stand.turn(false);
    assert_eq!(stand.held(session, "@ana Hello.")["code"], "chatgpt_off");
    stand.stop(session);
    assert_eq!(stand.openai.connections(), 0);
    ben_answers(&mut stand);
    stand.turn(true);
    stand.openai.go_away(true);
    let lines = stand.talk(session, "@ana Hello.");
    let gone = Some("agent: - (interrupted: interrupted)");
    assert_eq!(lines.last().map(String::as_str), gone);
    assert_eq!(stand.openai.connections(), 1, "tried once");
    ben_answers(&mut stand);
    stand.openai.go_away(false);
    let closed = "subscription_sharing_user_not_eligible";
    stand.openai.reply(refuses(403, closed));
    let question = stand.held(session, "@ana Hello.");
    assert_eq!(question["code"], "chatgpt_not_eligible");
    stand.stop(session);
    ben_answers(&mut stand);
    // And it works again for whoever is let in.
    stand.openai.reply(says("Hello."));
    let lines = stand.talk(session, "@ana Hello.");
    assert_eq!(lines.last().map(String::as_str), Some("agent: Hello."));
}

/// AC8. Without a sign-in nothing is sent at all, although there are keys, one of
/// them for OpenAI. With one, none of the keys goes along.
#[test]
fn chatgpt_never_mixed_billing() {
    let mut stand = Stand::with_keys();
    let room = stand.room(&["ana"]);
    let session = &room.session;
    let test = json!({"provider": CHATGPT, "model": chat::MODEL});
    stand.sign_out();
    assert_eq!(stand.held(session, "Hello.")["code"], "chatgpt_signed_out");
    let code = stand.app.code("provider.test", test.clone());
    assert_eq!(code, "chatgpt_signed_out");
    let draft = json!({"session": session, "purpose": "recap", "on_plan": true});
    assert_eq!(stand.app.code("test.draft", draft), "chatgpt_signed_out");
    assert_eq!(stand.openai.connections(), 0);
    assert_eq!(stand.books(), Vec::<String>::new());
    stand.nobody_else_was_asked(&room);

    // The way back is to sign in, and then the question can be answered with yes.
    stand.sign_in();
    stand.openai.reply(says("Here I am."));
    stand.go_on(session);
    stand.app.until("burst.finished");
    let tested = stand.app.call("provider.test", test);
    assert_eq!(tested["problem"], Value::Null, "{tested}");
    let seen = stand.openai.seen();
    assert_eq!(seen.len(), 2);
    for one in seen {
        assert_eq!(one.token(), TOKEN);
        let sent = format!("{}{}", one.head, one.body);
        assert!(!sent.contains("key-of-"), "{sent}");
    }
    stand.nobody_else_was_asked(&room);
    // Nor is there a key for it that somebody could enter.
    let key = json!({"provider": CHATGPT, "key": "a-key"});
    stand.app.refusal("secrets.set", key);
}

/// A sign-out ends what is running, and is told as the reason.
#[test]
fn chatgpt_sign_out_ends_a_reply() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    let half = vec![created(), delta("Half")];
    stand.openai.reply(Reply::Open(half));
    stand.app.say(&room.session, "Hello.");
    stand.app.until_text("Half");
    stand.sign_out();
    let waiting = stand.app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "chatgpt_signed_out");
    assert_eq!(
        stand.last_line(&room.session),
        "agent: Half (interrupted: chatgpt_signed_out)"
    );
    // The model had begun, so something has paid for it.
    assert_eq!(stand.books(), ["unknown"]);
    assert_eq!(stand.openai.seen().len(), 1);
}

/// Switching the plan off is about what comes next.
/// OpenAI has forgotten Goober, and somebody else signs in while a reply of the first
/// one is still being written. It ends, and nothing that was asked for in the first
/// sign-in goes out with the second.
#[test]
fn chatgpt_somebody_else_ends_a_reply() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    let other = stand.app.session(&room.project);
    let half = vec![created(), delta("Half")];
    stand.openai.reply(Reply::Open(half));
    stand.app.say(&room.session, "Hello.");
    stand.app.until_text("Half");
    let gone = json!({"error": "invalid_client"}).to_string();
    stand
        .sign_in
        .script(|it| it.token_answer = Some((401, gone)));
    stand.openai.refuse(TOKEN);
    let question = stand.held(&other, "Hello.");
    assert_eq!(question["code"], "chatgpt_sign_in_again");
    assert_eq!(
        stand.last_line(&room.session),
        "agent: Half (streaming)",
        "that is no reason to end the other one"
    );

    stand.sign_in.script(|it| {
        it.token_answer = None;
        it.subject = "user-stub-0002".to_owned();
        it.issued_client = "oaiapp_stub0002".to_owned();
        it.access_token = "token-of-somebody-else".to_owned();
        it.refresh_token = "another".to_owned();
    });
    stand.sign_in();
    let waiting = stand.app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "chatgpt_signed_out");
    assert_eq!(
        stand.last_line(&room.session),
        "agent: Half (interrupted: chatgpt_signed_out)"
    );
    let tokens = |stand: &Stand| {
        let seen = stand.openai.seen().into_iter();
        seen.map(|it| it.token().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(tokens(&stand), [TOKEN; 2]);
    // Only a yes of the user sends anything with it.
    stand.openai.reply(says("Hello to you."));
    stand.go_on(&room.session);
    stand.app.until("burst.finished");
    assert_eq!(stand.last_line(&room.session), "agent: Hello to you.");
    assert_eq!(tokens(&stand), [TOKEN, TOKEN, "token-of-somebody-else"]);
}

#[test]
fn chatgpt_switched_off_lets_a_reply_end() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    let half = vec![created(), delta("Half")];
    stand.openai.reply(Reply::Open(half));
    stand.app.say(&room.session, "Hello.");
    stand.app.until_text("Half");
    stand.turn(false);
    assert_eq!(stand.app.page(&room.session)["burst"]["state"], "running");
    stand.stop(&room.session);
    assert_eq!(stand.held(&room.session, "More?")["code"], "chatgpt_off");
    assert_eq!(stand.openai.seen().len(), 1);
}

/// OpenAI can end a token before its time. A new one is asked for once, and the
/// request counts as one.
#[test]
fn chatgpt_renews_a_refused_token() {
    let mut stand = Stand::signed_in();
    let room = stand.room(&["ana"]);
    let session = &room.session;
    stand.openai.refuse(TOKEN);
    stand.openai.reply(says("Hello to you."));
    let lines = stand.talk(session, "Hello.");
    assert_eq!(lines, ["user: Hello.", "agent: Hello to you."]);
    let tokens = |openai: &OpenAi| -> Vec<String> {
        let seen = openai.seen().into_iter();
        seen.map(|it| it.token().to_owned()).collect()
    };
    let renewed = format!("{TOKEN}-r1");
    assert_eq!(tokens(&stand.openai), [TOKEN, &renewed]);
    assert_eq!(stand.counted(), (1, 0));
    assert_eq!(stand.books(), ["unknown"]);

    // The new one isn't good either: it is over, and nothing goes on trying.
    stand.openai.refuse(&renewed);
    let question = stand.held(session, "More?");
    assert_eq!(question["code"], "chatgpt_sign_in_again");
    assert_eq!(tokens(&stand.openai).len(), 3);
    let state = stand.app.call("chatgpt.sign_in_state", json!({}));
    assert_eq!(state["phase"], "signed_out");
    let line = stand.last_line(session);
    assert_eq!(line, "agent: - (interrupted: chatgpt_sign_in_again)");
    // Refused at the door, so it doesn't count.
    assert_eq!(stand.books(), ["unknown"]);
}

/// AC16. The token is in the header of the requests and nowhere else that anybody
/// could read, and neither is what OpenAI wrote about an error.
#[test]
fn token_only_through_access() {
    let canary = Canary::new();
    let mut stand = Stand::new();
    let token = format!("token-{}", canary.0);
    stand
        .sign_in
        .script(|it| it.access_token.clone_from(&token));
    stand.sign_in();
    stand.app.plan_limits(json!("off"), json!("off"));
    let room = stand.room(&["ana"]);
    let session = &room.session;
    let mut told = Vec::new();
    stand.openai.models(200, json!({"models": []}));
    let list = json!({"provider": CHATGPT, "ask": true});
    told.push(stand.app.call("models.list", list));
    stand.openai.reply(says("Hello."));
    stand.talk(session, "Hello.");
    let error = json!({"code": format!("new {}", canary.0), "message": canary.0});
    let body = json!({"error": error});
    stand.openai.reply(Reply::Status(400, body.clone()));
    told.push(stand.held(session, "Hello."));
    stand.stop(session);
    let failed = json!({"type": "response.failed", "response": body});
    stand
        .openai
        .reply(Reply::Events(vec![created(), delta("Half"), failed]));
    stand.talk(session, "Hello.");
    let tested = json!({"provider": CHATGPT, "model": chat::MODEL});
    stand.openai.reply(Reply::Status(500, body));
    told.push(stand.app.call("provider.test", tested));
    told.push(stand.app.page(session));
    told.push(stand.app.call("chatgpt.sign_in_state", json!({})));

    assert_eq!(stand.openai.seen().len(), 4);
    assert_eq!(stand.openai.asked_for_models().len(), 1);
    for seen in stand
        .openai
        .seen()
        .iter()
        .chain(&stand.openai.asked_for_models())
    {
        assert_eq!(seen.token(), token);
        let everything = format!("{}{}", seen.head, seen.body);
        assert_eq!(everything.matches(&canary.0).count(), 1, "in one header");
    }
    for told in told {
        assert!(!canary.is_in(told.to_string().as_bytes()), "{told}");
    }
    wait_for("the log", || {
        stand.engine.log().contains("DEBUG").then_some(())
    });
    let found = files_with(&stand.engine.data_dir(), &[&canary]);
    assert_eq!(found, Vec::<String>::new());
    assert!(!canary.is_in(stand.engine.log().as_bytes()));
}
