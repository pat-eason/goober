//! Agents that read files through a proxy of the user's. Nobody knows what is
//! behind one: the model may use tools, the proxy may leave them out without a
//! word, and either may refuse them. Whoever talks to the agent gets an answer in
//! each case, sees no error and pays once.

mod chat;
mod common;
mod delivery;
mod litellm;
mod workspace;

use chat::{MODEL, REPLY_COST, Talk};
use common::Engine;
use delivery::Follower;
use goober_chat::abilities::{WITH_FILES_IF_GIVEN, WITHOUT_FILES};
use litellm::{Proxied, Proxy, Reply, Seen, calls, says, start, usual};
use serde_json::{Value, json};
use workspace::{App, Canary};

/// An agent behind a proxy, in a folder that it may read.
struct Shop {
    app: Follower,
    session: String,
    agent: String,
    proxy: Proxy,
    canary: Canary,
    _dir: tempfile::TempDir,
    _engine: Engine,
}

impl Shop {
    fn new() -> Self {
        let engine = start();
        let mut app = Follower::enter(&engine);
        app.no_limits();
        app.subscribe(0);
        let proxy = Proxy::start();
        let (session, dir) = app.proxied_session();
        app.use_proxy(&proxy.address(), Some("a-key"));
        app.cheap("litellm", MODEL);
        let canary = Canary::new();
        std::fs::write(dir.path().join("notes.txt"), format!("{}\n", canary.0)).expect("writes");
        app.run("fake.reading", json!({"live": true, "call_ms": 120_000}));
        let first = |app: &mut Follower, sql: &str| app.query(sql)[0][0].clone();
        let project = first(&mut app, "SELECT id FROM project");
        let agent = first(&mut app, "SELECT id FROM agent");
        app.value(
            "project.set_agent_reading",
            json!({"id": project, "on": true}),
        );
        Self {
            app,
            session,
            agent,
            proxy,
            canary,
            _dir: dir,
            _engine: engine,
        }
    }

    /// Say this, with these answers of the proxy. Returns the line that came of
    /// it, and what the proxy saw for it.
    fn talk(&mut self, text: &str, replies: Vec<Reply>) -> (String, Vec<Seen>) {
        let before = self.proxy.seen().len();
        for reply in replies {
            self.proxy.reply(reply);
        }
        self.app.say(&self.session, text);
        self.app.until("burst.finished");
        let line = self.app.lines(&self.session).pop().expect("a line");
        (line, self.proxy.seen().split_off(before))
    }

    /// `can_read` and `why_not` of the agent.
    fn access(&mut self) -> (Value, Value) {
        let agent = json!({"id": self.agent});
        let found = self.app.value("agent.file_access", agent);
        (found["can_read"].clone(), found["why_not"].clone())
    }

    /// How many requests are in the books, and what they cost.
    fn books(&mut self) -> (i64, i64) {
        let sql = "SELECT count(*), coalesce(sum(cost_micro_usd), 0) FROM usage_event";
        let row = self.app.query(sql).remove(0);
        (
            row[0].parse().expect("a count"),
            row[1].parse().expect("a sum"),
        )
    }
}

fn says_it(text: &str) -> Reply {
    Reply::Whole(says(text, usual()))
}

fn looks() -> Reply {
    Reply::Whole(calls(&[("read_file", json!({"path": "notes.txt"}))]))
}

fn has_tools(seen: &Seen) -> bool {
    seen.body.get("tools").is_some()
}

fn is_told(seen: &Seen, text: &str) -> bool {
    let all = seen.body["messages"].as_array().expect("a list").iter();
    let mut texts = all.filter_map(|it| it["content"].as_str());
    texts.any(|it| it.contains(text))
}

/// The model uses them.
#[test]
fn a_model_behind_a_proxy_reads() {
    let mut shop = Shop::new();
    assert_eq!(shop.access(), (json!("unknown"), Value::Null));
    let (line, seen) = shop.talk("Look.", vec![looks(), says_it("There is a word.")]);
    assert_eq!(line, "agent: There is a word.");
    assert_eq!(seen.len(), 2);
    for it in &seen {
        assert!(has_tools(it) && is_told(it, WITH_FILES_IF_GIVEN));
        assert_eq!(it.key(), Some("a-key"));
    }
    // What was read comes as the result of the call.
    let last = seen[1].body["messages"].as_array().expect("a list");
    let [.., asked, given] = &last[..] else {
        panic!("{last:?}")
    };
    assert_eq!(
        (&asked["role"], &given["role"]),
        (&json!("assistant"), &json!("tool"))
    );
    assert_eq!(given["tool_call_id"], asked["tool_calls"][0]["id"]);
    let text = given["content"].as_str().expect("a text");
    assert!(text.ends_with(&format!("\n1: {}", shop.canary.0)), "{text}");
    assert_eq!(shop.books(), (2, 2 * REPLY_COST as i64));
    // It is known now. What the agent is told stays the same, because somebody
    // can change the proxy at any time.
    assert_eq!(shop.access(), (json!("yes"), Value::Null));
    let (_, seen) = shop.talk("Thanks.", vec![says_it("Sure.")]);
    assert!(has_tools(&seen[0]) && is_told(&seen[0], WITH_FILES_IF_GIVEN));
    assert!(!shop.canary.is_in(seen[0].body.to_string().as_bytes()));
}

/// Nobody knows what the first request costs, because the user enters the price of
/// the model while the reply is written. The amount of the others is not that of the
/// reply, so there is none.
#[test]
fn one_round_without_a_price() {
    let mut shop = Shop::new();
    let unpriced = "another-model";
    let models = json!({"models": [MODEL, unpriced]});
    shop.app.run("litellm.set_models", models);
    let agent = json!({"id": shop.agent, "model": unpriced});
    shop.app.value("agent.update", agent);
    let asks = calls(&[("read_file", json!({"path": "notes.txt"}))]);
    let (start, rest) = asks.split_at(asks.find("\n\n").expect("an event") + 2);
    let first = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Let me \"}}]}\n\n";
    shop.proxy.reply(looks());
    let held = Reply::Held(first.to_owned(), format!("{start}{rest}"));
    shop.proxy.reply(held);
    shop.proxy.reply(says_it("There is a word."));
    shop.app.say(&shop.session, "Look.");
    shop.app.until_text("Let me ");
    // For the third request. The two before it are on their way or back.
    shop.app.cheap("litellm", unpriced);
    shop.proxy.let_go();
    shop.app.until("burst.finished");
    let sql = "SELECT cost_basis, cost_micro_usd FROM usage_event ORDER BY seq";
    let known = REPLY_COST.to_string();
    let rows = [
        ["unknown", "null"],
        ["unknown", "null"],
        ["measured", &known],
    ];
    assert_eq!(shop.app.query(sql), rows);
    let page = shop.app.page(&shop.session);
    let reply = page["messages"].as_array().expect("a list").last();
    let cost = &reply.expect("a reply")["cost"];
    assert_eq!(*cost, json!({"micro_usd": null, "basis": "unknown"}));
    // The day has what is known, and says how many are missing.
    let today = shop.app.call("usage.today", json!({}));
    assert_eq!(today["spent_micro_usd"], REPLY_COST);
    assert_eq!(today["unpriced"], 2);
}

/// The proxy leaves them out, and nobody says so.
#[test]
fn a_proxy_that_drops_tools() {
    let mut shop = Shop::new();
    let (line, seen) = shop.talk("Look.", vec![says_it("I can't look at files here.")]);
    assert_eq!(line, "agent: I can't look at files here.");
    assert_eq!(seen.len(), 1);
    assert!(is_told(&seen[0], WITH_FILES_IF_GIVEN));
    // Nobody can tell that from a model that had no need to look.
    assert_eq!(shop.access(), (json!("unknown"), Value::Null));
    assert_eq!(shop.books(), (1, REPLY_COST as i64));
}

/// It is tried once, and then goes on without them.
#[test]
fn a_proxy_that_refuses_tools() {
    for status in [400, 404, 422] {
        let mut shop = Shop::new();
        let words = "litellm.UnsupportedParamsError: does not support parameters: ['tools']";
        let refuses = || Reply::Status(status, json!({"error": {"message": words}}).to_string());
        let (line, seen) = shop.talk("Look.", vec![refuses(), says_it("Paste it, please.")]);
        assert_eq!(line, "agent: Paste it, please.", "{status}");
        assert_eq!(seen.len(), 2);
        assert!(has_tools(&seen[0]) && !has_tools(&seen[1]));
        assert!(is_told(&seen[1], WITHOUT_FILES) && !is_told(&seen[1], "read_file"));
        assert_eq!(shop.books(), (1, REPLY_COST as i64), "{status}");
        assert_eq!(shop.access(), (json!("no"), json!("refused")));

        // It is not tried again with every message, until the user says so.
        let (_, seen) = shop.talk("And now?", vec![says_it("No.")]);
        assert_eq!(seen.len(), 1);
        assert!(!has_tools(&seen[0]) && is_told(&seen[0], WITHOUT_FILES));
        let agent = json!({"id": shop.agent});
        shop.app.value("agent.try_files_again", agent);
        assert_eq!(shop.access(), (json!("unknown"), Value::Null));
        let (line, seen) = shop.talk("Try.", vec![looks(), says_it("There it is.")]);
        assert_eq!((line.as_str(), seen.len()), ("agent: There it is.", 2));
        assert_eq!(shop.access(), (json!("yes"), Value::Null));
    }
}

/// It takes the tools and refuses what they brought. The agent answers with what
/// it has, or the message says why there is no answer.
#[test]
fn a_proxy_that_refuses_what_was_read() {
    let mut shop = Shop::new();
    let refuses = || Reply::Status(400, "{}".to_owned());
    let replies = vec![looks(), refuses(), says_it("I could not look.")];
    let (line, seen) = shop.talk("Look.", replies);
    assert_eq!((line.as_str(), seen.len()), ("agent: I could not look.", 3));
    assert_eq!(seen[2].body["tool_choice"], "none");
    let (line, seen) = shop.talk("Look.", vec![looks(), refuses(), refuses()]);
    assert_eq!(line, "agent: - (interrupted: rejected)");
    assert_eq!(seen.len(), 3);
    // What was refused costs nothing, and nothing is set aside for it any more.
    assert_eq!(shop.books().1, 3 * REPLY_COST as i64);
    let today = shop.app.call("usage.today", json!({}));
    assert_eq!(today["reserved_micro_usd"], 0);
}

/// AC21. Another proxy is another place, also when it has a model of the same
/// name. What was read for the first one is not for the second.
#[test]
fn another_address_in_the_middle() {
    let mut shop = Shop::new();
    let other = Proxy::start();
    let asks = calls(&[("read_file", json!({"path": "notes.txt"}))]);
    let (start, rest) = asks.split_at(asks.find("\n\n").expect("an event") + 2);
    let first = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Let me \"}}]}\n\n";
    shop.proxy.reply(looks());
    shop.proxy
        .reply(Reply::Held(first.to_owned(), format!("{start}{rest}")));
    shop.app.say(&shop.session, "Look.");
    shop.app.until_text("Let me ");
    shop.app.use_proxy(&other.address(), Some("another-key"));
    shop.proxy.let_go();
    shop.app.until("burst.finished");
    let line = shop.app.lines(&shop.session).pop();
    assert_eq!(
        line.as_deref(),
        Some("agent: - (interrupted: agent_changed)")
    );
    assert_eq!((shop.proxy.seen().len(), other.touched()), (2, (0, 0)));

    // Nobody knows anything of the models there, and it hears nothing of what was
    // read.
    assert_eq!(shop.access(), (json!("unknown"), Value::Null));
    other.reply(says_it("Hello."));
    shop.app.say(&shop.session, "And now?");
    shop.app.until("burst.finished");
    let seen = other.seen();
    assert_eq!(seen.len(), 1);
    assert!(has_tools(&seen[0]));
    assert!(!shop.canary.is_in(seen[0].body.to_string().as_bytes()));
}

/// The notice names the address that it goes to.
#[test]
fn the_notice_names_the_proxy() {
    let mut shop = Shop::new();
    let project = shop.app.query("SELECT id FROM project")[0][0].clone();
    let found = shop
        .app
        .value("project.agent_reading", json!({"id": project}));
    let address = shop.proxy.at.to_string();
    assert_eq!(
        found["places"],
        json!([{"provider": "litellm", "address": address}])
    );
}

/// Where a request tells the proxy to cache up to: the numbers of its messages.
fn marks(seen: &Seen) -> Vec<usize> {
    let all = seen.body["messages"].as_array().expect("a list").iter();
    let marked = all
        .enumerate()
        .filter(|(_, it)| it.to_string().contains(r#""cache_control""#));
    marked.map(|(at, _)| at).collect()
}

/// A model of Anthropic's behind a proxy caches what it is told to, and nobody else is
/// told. What a round has read is then paid for once and not again in every round.
#[test]
fn a_model_that_has_to_be_told_where_to_cache() {
    let mut shop = Shop::new();
    // The proxy says nothing about its models. It is asked once, with the same key.
    let (_, seen) = shop.talk("Look.", vec![looks(), says_it("There is a word.")]);
    assert!(seen.iter().all(|it| marks(it).is_empty()));
    let (_, seen) = shop.talk("Thanks.", vec![says_it("Sure.")]);
    assert!(marks(&seen[0]).is_empty());
    let asked = shop.proxy.asked_about();
    assert_eq!((asked.len(), asked[0].key()), (1, Some("a-key")));

    // Somebody tells it whose model that is, and the user looks at the list.
    shop.proxy.about(&json!({"data": [
        {"model_name": MODEL, "model_info": {"litellm_provider": "anthropic"}},
    ]}));
    let list = json!({"data": [{"id": MODEL}]});
    shop.proxy.models(200, &list);
    shop.app.value("litellm.list_models", json!({}));
    let (line, seen) = shop.talk("Look again.", vec![looks(), says_it("The same word.")]);
    assert_eq!(line, "agent: The same word.");
    let last = |it: &Seen| it.body["messages"].as_array().expect("a list").len() - 1;
    for it in &seen {
        assert_eq!(marks(it).last(), Some(&last(it)), "up to the end");
        assert!(marks(it).len() <= 4);
    }
    // The second finds what the first one has left.
    assert!(marks(&seen[1]).contains(&last(&seen[0])));
    assert_eq!(seen[1].body["messages"][last(&seen[1])]["role"], "tool");
    assert_eq!(shop.proxy.asked_about().len(), 2);

    // It refuses them all of a sudden. Nobody sees that, it costs nothing, and it gets
    // no more of them.
    let (requests, spent) = shop.books();
    let refusal = Reply::Status(400, "{}".to_owned());
    let (line, seen) = shop.talk("And now?", vec![refusal, says_it("Still the same.")]);
    assert_eq!(line, "agent: Still the same.");
    assert_eq!(seen.len(), 2);
    assert!(!marks(&seen[0]).is_empty() && marks(&seen[1]).is_empty());
    assert!(has_tools(&seen[1]));
    assert_eq!(shop.books(), (requests + 1, spent + REPLY_COST as i64));
    let (_, seen) = shop.talk("Good.", vec![says_it("Yes.")]);
    assert!(marks(&seen[0]).is_empty());

    // Another address is another proxy.
    shop.app.use_proxy(&shop.proxy.by_name(), Some("a-key"));
    let (_, seen) = shop.talk("Hello.", vec![says_it("Hello.")]);
    assert!(!marks(&seen[0]).is_empty());
    assert_eq!(shop.proxy.asked_about().len(), 3);
}
