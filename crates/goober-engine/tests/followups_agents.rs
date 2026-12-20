//! Adding an agent to a session that has begun. It reads everything said so far,
//! and when that goes to a provider that has had none of it, the answer says so
//! before the agent can answer.

mod chat;
mod common;
mod delivery;
mod workspace;

use std::process::Command;

use common::{Engine, hello, play_the_engine, temp_dir};
use delivery::Follower;
use goober_engine::{AppOrigin, Context, Registry, describe_protocol};
use goober_protocol::message::ErrorBody;
use goober_store::{Actor, Id, NewEvent, RowChange, Value as Stored};
use serde::Deserialize;
use serde_json::{Value, json};

use chat::{Talk, blocks};
use workspace::{App, id};

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn followups_engine() {
    play_the_engine(|context, registry| {
        chat::add_methods(context, registry);
        add_methods(context, registry);
    });
}

fn start() -> Engine {
    let command = Command::new(std::env::current_exe().expect("this binary"));
    Engine::played_by("followups_engine", temp_dir(), command)
}

#[derive(Deserialize)]
struct Nothing {}

/// The assistant's own conversation, as it will be one day: a session without
/// a project, of the kind `assistant`.
fn add_methods(context: &Context, registry: &mut Registry) {
    let database = context.database.clone();
    registry.method("test.assistant_session", move |_: AppOrigin, _: Nothing| {
        let database = database.clone();
        async move {
            let id = Id::new();
            let row = RowChange::insert(
                "session",
                [("id", (&id).into())],
                [
                    ("kind", "assistant".into()),
                    ("state", "open".into()),
                    ("created_seq", Stored::SEQ),
                    ("updated_seq", Stored::SEQ),
                ],
            );
            let event = NewEvent::new(Actor::System, "test.added", "session", &id).row(row);
            let done = database
                .run(move |store| store.write(move |tx| tx.append(event)))
                .await;
            done.map_err(|err| ErrorBody::new(err.code(), err.to_string()))?;
            Ok::<_, ErrorBody>(json!(id.as_str()))
        }
    });
}

fn add(session: &str, agent: &str) -> Value {
    json!({"session_id": session, "agent_id": agent})
}

#[test]
fn add_agent() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    // Ana and Ben on one provider, Cleo and Eve on another, Dot on a third.
    let room = app.room(&[
        "ana",
        "ben",
        "cleo@fireworks",
        "eve@fireworks",
        "dot@anthropic",
    ]);
    let [ana, ben, cleo, eve, dot] = room.agents.clone().try_into().expect("five");
    app.no_limits();
    app.subscribe(0);
    let made = json!({"project_id": room.project, "agents": [ana]});
    let session = id(&app.value("session.create", made));

    // Nothing has gone to any provider yet, so nobody new reads anything.
    let added = app.value("session.add_agent", add(&session, &ben));
    assert_eq!(added["session"]["agents"], json!([ana, ben]));
    assert_eq!(added["session"]["lead"], json!(ana));
    assert_eq!(added["provider_changed"], Value::Null);
    let event = app.until("session.agent_added");
    assert_eq!(event["entity_id"], json!(session));
    assert_eq!(event["data"]["agent_id"], json!(ben));
    assert_eq!(event["data"]["provider_changed"], false);

    // Once, and only an agent that can take part, in a session of the chat.
    assert_eq!(
        app.code("session.add_agent", add(&session, &ben)),
        "agent_in_session"
    );
    assert_eq!(
        app.code("session.add_agent", add(&session, &ana)),
        "agent_in_session"
    );
    app.value("agent.archive", json!({"id": dot}));
    assert_eq!(
        app.code("session.add_agent", add(&session, &dot)),
        "agent_archived"
    );
    assert_eq!(
        app.code("session.add_agent", add(&session, "x")),
        "agent_not_found"
    );
    assert_eq!(
        app.code("session.add_agent", add(&session, &session)),
        "agent_not_found"
    );
    assert_eq!(
        app.code("session.add_agent", add("x", &cleo)),
        "session_not_found"
    );
    let assistant = app.call("test.assistant_session", json!({}));
    let assistant = assistant.as_str().expect("an id");
    let refused = app.code("session.add_agent", add(assistant, &cleo));
    assert_eq!(refused, "session_not_found");
    let members = format!("SELECT count(*) FROM session_agent WHERE session_id = '{assistant}'");
    assert_eq!(app.number(&members), 0);

    // Ana answers through the first provider.
    app.talk(&session, None, "Hello.", &["Hello to you."]);

    // Cleo's provider has had nothing of this, and the answer says so.
    let added = app.value("session.add_agent", add(&session, &cleo));
    assert_eq!(added["session"]["agents"], json!([ana, ben, cleo]));
    assert_eq!(
        added["provider_changed"],
        json!({"provider": "fireworks", "before": ["openai"]})
    );
    let event = app.until("session.agent_added");
    assert_eq!(event["data"]["provider_changed"], true);
    // The event names what changed and holds no word of anybody's.
    let keys: Vec<_> = event["data"]
        .as_object()
        .expect("an object")
        .keys()
        .collect();
    assert_eq!(keys, ["agent_id", "project_id", "provider_changed"]);

    // Asked, Cleo reads what was said before Cleo was there.
    app.script("fireworks", json!([{"text": ["I read it all."]}]));
    app.say(&session, "@cleo What do you think?");
    app.until("burst.finished");
    let asked = app.requests("fireworks");
    assert_eq!(asked.len(), 1);
    let seen = blocks(&asked[0]);
    assert_eq!(seen[0], "user: [@user]: Hello.");
    assert_eq!(seen[1], "user: [@ana]: Hello to you.");
    assert!(
        seen.last()
            .expect("a block")
            .ends_with("@cleo What do you think?")
    );

    // Eve's provider has read it all by now.
    let added = app.value("session.add_agent", add(&session, &eve));
    assert_eq!(added["provider_changed"], Value::Null);

    // Not while agents answer: one of them could ask the new one before the
    // user was told who reads along.
    let other = app.session(&room.project);
    let made = json!({"project_id": room.project, "agents": [ana]});
    let quiet = id(&app.value("session.create", made));
    app.talk(&quiet, None, "One.", &["Two."]);
    app.script("openai", json!([{"text": ["Let me ask "], "open": true}]));
    app.say(&quiet, "Go on.");
    app.until_text("Let me ask ");
    assert_eq!(
        app.code("session.add_agent", add(&quiet, &cleo)),
        "session_busy"
    );
    app.more("openai", json!({"text": ["nobody."]}));
    app.until("burst.finished");
    let added = app.value("session.add_agent", add(&quiet, &cleo));
    assert_eq!(added["provider_changed"]["provider"], "fireworks");

    // Not in a closed session.
    app.value("session.close", json!({"id": other}));
    assert_eq!(
        app.code("session.add_agent", add(&other, &cleo)),
        "session_closed"
    );

    // A session has as many agents as it can have.
    let full = app.value(
        "session.create",
        json!({"project_id": room.project, "agents": [ana]}),
    );
    let full = id(&full);
    for at in 1..16 {
        let agent = app.agent(&format!("extra{at}"));
        app.value("session.add_agent", add(&full, &agent));
    }
    let one_more = app.agent("extra16");
    assert_eq!(
        app.code("session.add_agent", add(&full, &one_more)),
        "too_many_agents"
    );
    let agents = app.value("session.get", json!({"id": full}))["agents"].clone();
    assert_eq!(agents.as_array().expect("a list").len(), 16);

    assert_eq!(app.call("test.rebuild", json!({})), true);
    let after = app.value("session.get", json!({"id": session}))["agents"].clone();
    assert_eq!(after, json!([ana, ben, cleo, eve]));
}

#[test]
fn followups_origin() {
    // Only the app's own connection can call it, which the type of the command
    // says as well: it takes an `AppOrigin`.
    let described = describe_protocol();
    let methods = described["methods"].as_array().expect("methods");
    let found = methods.iter().find(|it| it["name"] == "session.add_agent");
    assert_eq!(found.expect("listed")["origin"], "app");

    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "cleo@fireworks"]);
    let made = json!({"project_id": room.project, "agents": [room.agents[0]]});
    let session = id(&app.value("session.create", made));
    let request = json!({"id": 1, "method": "session.add_agent",
        "params": add(&session, &room.agents[1])});
    for kind in ["mcp", "hook"] {
        let mut client = engine.connect();
        let mut hello = hello(&engine.token());
        hello["client_kind"] = json!(kind);
        client.send(&hello);
        client.send(&request);
        let reply = client.receive().expect("a reply");
        assert_eq!(reply["error"]["code"], "client_kind_refused", "{kind}");
    }
    // Not on the connection for terminal output either.
    let mut control = engine.enter();
    let mut stream = engine.enter_stream(&mut control);
    stream.send(&request);
    assert_eq!(stream.receive(), None);

    let agents = app.value("session.get", json!({"id": session}))["agents"].clone();
    assert_eq!(agents, json!([room.agents[0]]));
}
