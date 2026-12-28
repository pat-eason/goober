//! Agents on a Claude plan in the same place as agents with a key, which can look at
//! files, write plan documents and ask in the middle of a reply. Nothing of that is
//! for a plan yet, and neither kind answers for the other.

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod litellm;
mod workspace;

use std::fs;

use chat::{MODEL, PLAN, Room, Talk};
use claude_plan::Stand;
use claude_plan::says::{credits, good, good_with, piece};
use common::wait_for;
use delivery::Follower;
use goober_chat::abilities::{WITH_DOCUMENTS, WITHOUT_FILES};
use litellm::{Proxied, Proxy, Reply, calls, says, usual};
use serde_json::{Value, json};
use workspace::{App, Canary, files_with};

/// Enough for a request, and not for one that brings [`FILE`] along.
const LIMIT: u64 = 17_000;
const FILE: &str = "large.txt";

/// The user has said yes to everything that agents can do in this project.
fn allow_all(stand: &mut Stand, room: &Room) {
    let app = &mut stand.app;
    app.run("fake.reading", json!({"live": true, "call_ms": 120_000}));
    app.value(
        "project.set_agent_reading",
        json!({"id": room.project, "on": true}),
    );
    for agent in &room.agents {
        app.value("agent.set_plan_documents", json!({"id": agent, "on": true}));
    }
}

fn last(app: &mut Follower, session: &str) -> String {
    app.lines(session).pop().expect("a message")
}

/// The question that is open here.
fn question(stand: &mut Stand, session: &str) -> Value {
    stand.burst(session)["question"].clone()
}

/// How often this session has a yes to usage credits, seen from outside.
fn state(stand: &mut Stand) -> Value {
    stand.state()["used_up"]["credits"].clone()
}

/// Both switches are on. The agent with a key gets the tools, what they are for and
/// the list of documents. The one on the plan is told that it can't look at
/// anything, and hears nothing of documents, because it could not open one.
#[test]
fn an_agent_on_a_plan_gets_no_tools() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana", "ben@openai"]);
    let session = &room.session;
    stand.app.no_limits();
    allow_all(&mut stand, &room);
    let (title, text) = (Canary::new(), Canary::new());
    let new = json!({"session_id": session, "title": title.0, "text": text.0});
    stand.app.value("docs.create", new);

    stand.app.replies(&["I can."]);
    stand.talk(session, "@ben can you?");
    let by_key = stand.app.requests("openai").remove(0);
    let tools = by_key["tools"].as_array().expect("a list");
    assert_eq!(tools.len(), 7, "{tools:?}");
    let by_key = by_key.to_string();
    assert!(title.is_in(by_key.as_bytes()) && !by_key.contains(WITHOUT_FILES));

    stand.reply(good("I can't."));
    stand.talk(session, "@ana can you?");
    assert_eq!(last(&mut stand.app, session), "agent: I can't.");
    let system = fs::read_to_string(stand.says("system")).expect("is there");
    assert!(system.contains(WITHOUT_FILES), "{system}");
    let all = ["system", "inputs", "args"].map(|it| fs::read_to_string(stand.says(it)));
    for given in all {
        let given = given.expect("is there");
        assert!(!title.is_in(given.as_bytes()) && !text.is_in(given.as_bytes()));
        let of_tools = ["read_file", "list_files", "list_documents", WITH_DOCUMENTS];
        for word in of_tools {
            assert!(!given.contains(word), "{word} in {given}");
        }
    }

    // The app is told the same: this agent can't, and nothing that is read goes there.
    let ana = json!({"id": room.agents[0]});
    let access = stand.app.value("agent.file_access", ana.clone());
    assert_eq!(
        (&access["can_read"], &access["why_not"]),
        (&json!("no"), &json!("route"))
    );
    let again = stand.app.value("agent.try_files_again", ana);
    assert_eq!(again["can_read"], "no", "it is no matter of trying");
    let project = json!({"id": room.project});
    let reading = stand.app.value("project.agent_reading", project);
    let places = reading["places"].as_array().expect("a list");
    assert_eq!(places.len(), 1);
    assert_eq!(places[0]["provider"], "openai");
}

/// How an agent that is paid by the token is answered for.
enum Pays {
    Key,
    Proxy(Proxy),
}

impl Pays {
    /// This agent has a key until it is moved to a proxy.
    fn by_proxy(app: &mut Follower, agent: &str) -> Self {
        let proxy = Proxy::start();
        app.use_proxy(&proxy.address(), Some("a-key"));
        app.cheap("litellm", MODEL);
        let moved = json!({"id": agent, "provider": "litellm", "model": MODEL});
        app.value("agent.update", moved);
        Self::Proxy(proxy)
    }

    /// It looks at the file, and then says this.
    fn looks_and_says(&self, app: &mut Follower, text: &str) {
        let (tool, file) = ("read_file", json!({"path": FILE}));
        match self {
            Self::Key => {
                let look = json!({"asks": [{"tool": tool, "arguments": file}]});
                app.script("openai", json!([look, {"text": [text]}]));
            }
            Self::Proxy(proxy) => {
                proxy.reply(Reply::Whole(calls(&[(tool, file)])));
                proxy.reply(Reply::Whole(says(text, usual())));
            }
        }
    }
}

/// One is asked whether credits may pay, before anything is sent, and the other
/// whether its reply may go on, in the middle of it. A yes to one of the two is none
/// to the other, in the same burst and in the same session.
#[test]
fn a_yes_to_credits_and_a_yes_in_a_reply() {
    for by_proxy in [false, true] {
        let mut stand = Stand::new();
        let room = stand.room(&["ana", "ben@openai"]);
        let there = stand.app.session(&room.project);
        let ben = match by_proxy {
            false => Pays::Key,
            true => Pays::by_proxy(&mut stand.app, &room.agents[1]),
        };
        allow_all(&mut stand, &room);
        // Not yet too long to be read at once.
        let line = format!("{}\n", "0123456789".repeat(20));
        fs::write(room.dir.path().join(FILE), line.repeat(75)).expect("writes");
        stand.app.limits(json!(LIMIT), json!("off"));
        let here = &room.session;

        // The plan is used up, and credits pay from now on.
        stand.reply(good_with("On credits", [credits(Value::Null)]));
        stand.talk(here, "@ana hello");
        assert_eq!(state(&mut stand), "asks");

        // The question of the plan comes first here, and is about no reply.
        ben.looks_and_says(&mut stand.app, "A lot of numbers.");
        assert_eq!(stand.held(here, "@ana @ben look"), "plan_usage_credits");
        assert_eq!(question(&mut stand, here)["reply"], Value::Null);
        stand.reply(good("I can't look."));
        stand.go_on(here);
        // The yes to that lets nobody else spend anything.
        assert_eq!(stand.until_held(), "ask_to_continue");
        assert_eq!(last_but_one(&mut stand, here), "agent: I can't look.");
        let asked = question(&mut stand, here);
        assert_eq!(asked["reply"]["files"], 1, "{asked}");
        assert_eq!(asked["plan"], Value::Null);
        assert_eq!(stand.burst(here)["state"], "waiting");
        stand.go_on(here);
        stand.app.until("burst.finished");
        assert_eq!(last(&mut stand.app, here), "agent: A lot of numbers.");

        // In the other session it is the other way around.
        ben.looks_and_says(&mut stand.app, "The same numbers.");
        assert_eq!(stand.held(&there, "@ben @ana look"), "ask_to_continue");
        assert_eq!(question(&mut stand, &there)["reply"]["files"], 1);
        let before = stand.answered();
        stand.go_on(&there);
        assert_eq!(stand.until_held(), "plan_usage_credits");
        assert_eq!(last(&mut stand.app, &there), "agent: The same numbers.");
        assert_eq!(stand.answered(), before, "nothing was sent to the plan");
        stand.stop(&there);
        // The session that has said yes still has it.
        stand.reply(good("Here I am."));
        stand.talk(here, "@ana hello");
        assert_eq!(last(&mut stand.app, here), "agent: Here I am.");
    }
}

/// The message before the one that is being written.
fn last_but_one(stand: &mut Stand, session: &str) -> String {
    let lines = stand.app.lines(session);
    lines[lines.len() - 2].clone()
}

/// While the program has the conversation, or a reply waits for its turn to be given
/// it, nothing of it can be deleted. Afterwards nothing is left of it, also not with
/// the program or in memory: a yes to usage credits goes with what it was said to.
#[test]
fn a_purge_of_what_a_plan_has_seen() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana", "ben@openai"]);
    stand.app.no_limits();
    allow_all(&mut stand, &room);
    let here = &room.session;
    let [there, third] = [(); 2].map(|()| stand.app.session(&room.project));
    let (said, answer, file) = (Canary::new(), Canary::new(), Canary::new());

    // Another agent looks at a file and writes a document, with what is known of that.
    let name = format!("{}.txt", file.0);
    fs::write(room.dir.path().join(&name), "Ducks.\n").expect("writes");
    let read = json!({"tool": "read_file", "arguments": {"path": name}});
    let write = json!({"title": "Ducks", "text": "All of them.\n"});
    let write = json!({"tool": "create_document", "arguments": write});
    let replies = json!([{"asks": [read]}, {"asks": [write]}, {"text": ["Done."]}]);
    stand.app.script("openai", replies);
    stand.talk(here, &format!("@ben {}", said.0));

    // Two are written, and one waits for its turn.
    let mut asked = Vec::new();
    for session in [here, &there] {
        let more = [piece(" more"), json!("@wait go")];
        stand.reply(good_with(&answer.0, more));
        asked.push(stand.app.say(session, &format!("@ana {}", said.0)));
        stand.app.until_text(" more");
    }
    asked.push(stand.app.say(&third, &format!("@ana {}", said.0)));
    wait_for("the line", || {
        let agent = stand.burst(&third)["waits_for_place"].clone();
        (agent == *room.agents[0]).then_some(())
    });
    assert_eq!(stand.own("texts").len(), 0, "the program has read them");
    for (session, message) in [here, &there, &third].into_iter().zip(&asked) {
        for (method, id) in [("session.purge", session), ("message.purge", message)] {
            assert_eq!(stand.app.code(method, json!({"id": id})), "session_busy");
        }
    }

    // One that is stopped before its turn was never given to anybody.
    stand.stop(&third);
    let purge = |stand: &mut Stand, session: &str| {
        let purged = json!({"id": session});
        assert_eq!(stand.app.value("session.purge", purged)["finished"], true);
    };
    purge(&mut stand, &third);
    stand.say("go", "");
    for session in [here, &there] {
        wait_for("the end of a reply", || {
            (stand.burst(session) == Value::Null).then_some(())
        });
    }
    assert_eq!(stand.answered(), 2);
    let data = stand.engine.data_dir();
    assert!(!files_with(&data, &[&said, &answer, &file]).is_empty());
    purge(&mut stand, here);
    purge(&mut stand, &there);
    stand.wait_for_the_end_of_all();
    assert_eq!(files_with(&data, &[&said, &answer, &file]), [""; 0]);
    let left = stand.own("texts");
    assert!(left.is_empty(), "{left:?}");

    // A yes in two sessions.
    stand.reply(good_with("On credits", [credits(Value::Null)]));
    stand.talk(here, "@ana hello");
    for session in [here, &there] {
        assert_eq!(stand.held(session, "@ana more?"), "plan_usage_credits");
        stand.reply(good("More."));
        stand.go_on(session);
        stand.app.until("burst.finished");
    }
    // One message is not all of what the user has seen when they said it.
    let first = stand.app.page(here)["messages"][0]["id"].clone();
    stand.app.value("message.purge", json!({"id": first}));
    stand.reply(good("Still here."));
    stand.talk(here, "@ana and now?");
    assert_eq!(last(&mut stand.app, here), "agent: Still here.");
    purge(&mut stand, here);
    let before = stand.answered();
    assert_eq!(stand.held(here, "@ana and now?"), "plan_usage_credits");
    assert_eq!(stand.answered(), before);
    stand.reply(good("There."));
    stand.talk(&there, "@ana and here?");
    assert_eq!(last(&mut stand.app, &there), "agent: There.");
    assert_eq!(
        stand.app.requests(PLAN),
        [Value::Null; 0],
        "all by the program"
    );
}
