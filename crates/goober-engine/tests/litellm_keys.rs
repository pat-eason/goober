//! The key of a LiteLLM proxy and its address, and that neither they nor a
//! conversation end up where the user did not send them.

mod chat;
mod common;
mod delivery;
mod litellm;
mod workspace;

use std::collections::BTreeSet;

use chat::{MODEL, Talk};
use common::is_of_litellm;
use delivery::Follower;
use goober_engine::describe_protocol;
use litellm::{Proxied, Proxy, Reply, says, start, usual};
use serde_json::{Value, json};
use workspace::{App, Canary, files_with};

const NOTHING: (usize, usize) = (0, 0);

/// Asks the proxy for something in every way there is.
fn ask_in_every_way(app: &mut Follower, session: &str) -> [String; 4] {
    let model = json!({"provider": "litellm", "model": MODEL});
    let draft = json!({"session": session, "purpose": "recap"});
    let asked = app.question_after(session, "Hello.");
    app.stop(session);
    [
        asked,
        app.code("provider.test", model),
        app.code("litellm.list_models", json!({})),
        app.code("test.draft", draft),
    ]
}

#[test]
fn litellm_key_bound_in_till() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    app.subscribe(0);
    let (a, b) = (Proxy::start(), Proxy::start());
    let (session, _dir) = app.proxied_session();
    app.cheap("litellm", MODEL);

    // Before there is any address.
    let nowhere = app.call("litellm.get", json!({}));
    assert_eq!(nowhere, json!({"place": null, "key": null}));
    assert_eq!(ask_in_every_way(&mut app, &session), ["no_address"; 4]);

    app.use_proxy(&a.address(), Some("key-for-a"));
    a.say("From A.");
    app.say(&session, "One");
    app.until("burst.finished");
    let seen = a.seen();
    assert_eq!((seen.len(), seen[0].key()), (1, Some("key-for-a")));

    // An address without a word about the key is not taken.
    let only = |proxy: &Proxy| json!({"address": proxy.address()});
    assert_eq!(app.code("litellm.set", only(&b)), "key_undecided");
    let both = json!({"address": b.address(), "key": "x", "no_key": true});
    assert_eq!(app.code("litellm.set", both), "key_undecided");
    let here = app.call("litellm.get", json!({}));
    assert_eq!(here["place"]["address"], a.address());
    assert_eq!(b.touched(), NOTHING);

    // And if the address were there all the same, the till would send nothing:
    // it has no key for this one, and knows of one for another.
    app.call(
        "test.own",
        json!({"key": "litellm.address", "value": b.address()}),
    );
    let missing = app.call("litellm.get", json!({}));
    assert_eq!(missing["key"], "missing");
    assert_eq!(ask_in_every_way(&mut app, &session), ["no_key"; 4]);
    for undecided in [json!("undecided"), Value::Null] {
        app.call(
            "test.own",
            json!({"key": "litellm.auth", "value": undecided}),
        );
        assert_eq!(ask_in_every_way(&mut app, &session), ["no_key"; 4]);
    }
    assert_eq!(b.touched(), NOTHING);

    // Once there is a key for it, that one goes there and no other.
    app.use_proxy(&a.address(), Some("key-for-a"));
    let before = a.touched();
    app.use_proxy(&b.address(), Some("key-for-b"));
    b.say("From B.");
    app.say(&session, "Two");
    app.until("burst.finished");
    assert_eq!(b.seen()[0].key(), Some("key-for-b"));
    assert_eq!(a.touched(), before, "A heard of it");

    // Back to A: its key is gone.
    assert_eq!(app.code("litellm.set", only(&a)), "key_undecided");
    app.call(
        "test.own",
        json!({"key": "litellm.address", "value": a.address()}),
    );
    assert_eq!(app.call("litellm.get", json!({}))["key"], "missing");
    assert_eq!(ask_in_every_way(&mut app, &session), ["no_key"; 4]);
    assert_eq!(a.touched(), before);

    // The same port under another name is another address.
    app.use_proxy(&a.address(), Some("key-for-a"));
    app.call(
        "test.own",
        json!({"key": "litellm.address", "value": a.by_name()}),
    );
    assert_eq!(ask_in_every_way(&mut app, &session), ["no_key"; 4]);
    assert_eq!(a.touched(), before);

    // "It needs no key" is about one address too, and sends none along.
    app.use_proxy(&a.address(), None);
    assert_eq!(app.call("litellm.get", json!({}))["key"], "not_needed");
    a.say("Without.");
    app.say(&session, "Three");
    app.until("burst.finished");
    let seen = a.seen();
    assert_eq!(seen.last().expect("a request").key(), None);
    assert_eq!(app.code("litellm.set", only(&b)), "key_undecided");

    // Removed: nothing is sent, and the key is gone for good.
    app.use_proxy(&a.address(), Some("key-for-a"));
    let (before_a, before_b) = (a.touched(), b.touched());
    let removed = app.call("litellm.remove", json!({}));
    assert_eq!(removed, json!({"place": null, "key": null}));
    assert_eq!(ask_in_every_way(&mut app, &session), ["no_address"; 4]);
    for (key, value) in [
        ("litellm.address", json!(a.address())),
        ("litellm.auth", json!("kept")),
    ] {
        app.call("test.own", json!({"key": key, "value": value}));
    }
    assert_eq!(app.call("litellm.get", json!({}))["key"], "missing");
    assert_eq!((a.touched(), b.touched()), (before_a, before_b));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A request is for the address that was there when it was made.
#[test]
fn a_change_does_not_move_a_request() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    app.subscribe(0);
    let (a, b) = (Proxy::start(), Proxy::start());
    let (session, _dir) = app.proxied_session();
    app.use_proxy(&a.address(), Some("key-for-a"));
    let start = "data: {\"choices\":[{\"delta\":{\"content\":\"Still \"}}]}\n\n";
    a.reply(Reply::Held(start.to_owned(), says("here.", usual())));
    app.say(&session, "Hello.");
    app.until_text("Still ");

    app.use_proxy(&b.address(), Some("key-for-b"));
    assert_eq!(b.touched(), NOTHING);
    a.let_go();
    app.until("burst.finished");
    assert_eq!(app.lines(&session)[1], "agent: Still here.");
    assert_eq!((a.seen().len(), b.touched()), (1, NOTHING));

    // The next one goes to B, with B's key.
    app.say(&session, "And now?");
    app.until("burst.finished");
    assert_eq!(a.seen().len(), 1);
    assert_eq!(b.seen()[0].key(), Some("key-for-b"));
}

/// The same for a question that waits: the answer sends a new request, which is
/// for the address of then.
#[test]
fn a_waiting_question_uses_what_is_there_now() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    app.subscribe(0);
    let (a, b) = (Proxy::start(), Proxy::start());
    let (session, _dir) = app.proxied_session();
    app.use_proxy(&a.address(), Some("key-for-a"));
    app.call("litellm.set_models", json!({"models": ["another"]}));
    assert_eq!(app.question_after(&session, "Hello."), "model_not_chosen");
    app.use_proxy(&b.address(), Some("key-for-b"));
    let burst = app.page(&session)["burst"].clone();
    let go_on = json!({"id": burst["id"], "question": burst["question"]["id"]});
    app.call("burst.continue", go_on);
    app.until("burst.finished");
    assert_eq!(a.touched(), NOTHING);
    assert_eq!(b.seen()[0].key(), Some("key-for-b"));
}

/// `secrets.*` know a key by its provider, and this one belongs to an address.
#[test]
fn secrets_do_not_know_the_key_of_a_proxy() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.use_proxy("http://localhost:4000", Some("key-for-a"));
    let of_proxy = json!({"provider": "litellm"});
    let set = json!({"provider": "litellm", "key": "another"});
    assert_eq!(app.code("secrets.set", set), "key_has_an_address");
    for method in ["secrets.exists", "secrets.delete"] {
        assert_eq!(app.code(method, of_proxy.clone()), "key_has_an_address");
    }
    assert_eq!(app.call("litellm.get", json!({}))["key"], "kept");
}

#[test]
fn litellm_address_is_checked_by_the_engine() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    for (address, code) in [
        ("http://example.test", "address_not_encrypted"),
        ("http://10.0.0.7:4000", "address_not_encrypted"),
        ("http://0.0.0.0:4000", "address_unspecified"),
        ("file:///etc/hosts", "address_scheme"),
        ("localhost:4000", "address_scheme"),
        ("https://robin:hunter2@example.test", "address_credentials"),
        ("http://2130706433:4000", "address_invalid"),
        ("", "address_invalid"),
    ] {
        let check = app.refusal("litellm.check", json!({ "address": address }));
        assert_eq!(check.0, code, "{address}");
        let set = json!({"address": address, "key": "key-for-a"});
        assert_eq!(app.refusal("litellm.set", set), check);
        assert!(check.1.starts_with("address: "), "{check:?}");
        assert!(!check.1.contains("hunter2"));
    }
    assert_eq!(
        app.call("litellm.get", json!({})),
        json!({"place": null, "key": null})
    );
    for (address, place) in [
        (
            "HTTP://localhost:4000/v1/",
            json!({
                "address": "http://localhost:4000", "short": "localhost:4000",
                "on_this_mac": true, "encrypted": false,
            }),
        ),
        (
            "https://models.example.test",
            json!({
                "address": "https://models.example.test", "short": "models.example.test",
                "on_this_mac": false, "encrypted": true,
            }),
        ),
    ] {
        let checked = app.call("litellm.check", json!({ "address": address }));
        assert_eq!(checked, place);
        let set = app.call("litellm.set", json!({"address": address, "no_key": true}));
        assert_eq!(set["place"], place);
    }
    // What is in the database is asked again. Another version may have had
    // other rules.
    let bad = json!({"key": "litellm.address", "value": "http://example.test"});
    app.call("test.own", bad);
    assert_eq!(app.call("litellm.get", json!({}))["place"], Value::Null);
    // This engine is for tests, and goes to no address elsewhere.
    app.no_limits();
    app.use_proxy("https://models.example.test", Some("key-for-a"));
    let nowhere = app.code("litellm.list_models", json!({}));
    assert_eq!(nowhere, "provider_unavailable");
}

/// The assistant and tools outside of Goober have no way to any of it. Nor does
/// trying cost the user a key.
#[test]
fn litellm_user_only() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    let (a, b) = (Proxy::start(), Proxy::start());
    a.models(200, &json!({"data": []}));
    app.use_proxy(&a.address(), Some("key-for-a"));
    let before = app.value("settings.get", json!({}));
    for who in ["assistant", "mcp"] {
        for (verb, params) in [
            ("set", json!({"address": b.address(), "key": "theirs"})),
            ("set", json!({"address": a.address(), "key": "theirs"})),
            ("set", json!({"address": a.address(), "no_key": true})),
            ("set_models", json!({"models": ["theirs"]})),
            ("remove", json!({})),
        ] {
            let code = app.code(&format!("test.{who}_{verb}"), params);
            assert_eq!(code, "setting_user_only", "{who} {verb}");
        }
    }
    for (key, value) in [
        ("litellm.address", json!(b.address())),
        ("litellm.auth", json!("not_needed")),
        ("litellm.models", json!(["theirs"])),
    ] {
        let set = json!({"key": key, "value": value});
        assert_eq!(app.code("settings.set", set), "setting_user_only");
    }
    assert_eq!(app.value("settings.get", json!({})), before);
    // The key is still the user's.
    app.call("litellm.list_models", json!({}));
    assert_eq!(a.seen()[0].key(), Some("key-for-a"));
    assert_eq!(b.touched(), NOTHING);
}

/// Calls every method about LiteLLM, and looks for the key and the address in
/// everything that the engine writes and says.
#[test]
fn litellm_key_is_written_nowhere() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    app.subscribe(0);
    let (key, typed) = (Canary::new(), Canary::new());
    let proxy = Proxy::start();
    // It sends back all that it gets.
    let echo = json!({"error": {
        "message": format!("bad key {}", key.0), "type": key.0, "param": key.0, "code": key.0,
    }});
    proxy.models(401, &echo);
    for _ in 0..2 {
        proxy.reply(Reply::Status(400, echo.to_string()));
        proxy.reply(Reply::Whole(format!("data: {echo}\n\n")));
    }
    let (session, _dir) = app.proxied_session();
    app.use_proxy(&proxy.address(), Some(&key.0));

    let mut answers = Vec::new();
    let mut called = BTreeSet::new();
    let mut ask = |app: &mut Follower, method: &str, params: Value| {
        called.insert(method.to_owned());
        answers.push(app.ask(method, params).to_string());
    };
    for address in [
        proxy.address(),
        format!("https://{0}:{0}@example.test", typed.0),
        format!("http://{}.test", typed.0),
        typed.0.clone(),
    ] {
        ask(&mut app, "litellm.check", json!({"address": address}));
        for set in [
            json!({"address": address, "key": key.0}),
            json!({"address": address, "key": format!("{} ", key.0)}),
            json!({"address": address, "key": [key.0]}),
            json!({"address": address, "no_key": key.0}),
            json!({"address": address, "key": key.0, "no_key": true}),
            json!({"address": address, key.0.as_str(): key.0}),
        ] {
            ask(&mut app, "litellm.set", set);
        }
    }
    ask(&mut app, "litellm.get", json!({}));
    ask(&mut app, "litellm.list_models", json!({}));
    ask(
        &mut app,
        "litellm.set_models",
        json!({"models": [format!("sk-{}", key.0)]}),
    );
    ask(&mut app, "litellm.set_models", json!({"models": key.0}));
    ask(&mut app, "litellm.set_models", json!({"models": [MODEL]}));
    for text in ["One", "Two"] {
        app.say(&session, text);
        app.until("burst.finished");
    }
    ask(&mut app, "message.list", json!({"session_id": session}));
    let model = json!({"provider": "litellm", "model": MODEL});
    ask(&mut app, "provider.test", model);
    // The key was sent, or there would be nothing to find.
    assert!(proxy.seen().iter().any(|it| it.key() == Some(&key.0)));
    ask(&mut app, "litellm.remove", json!({}));

    called.retain(|method| is_of_litellm(method));
    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| it["name"].as_str().expect("a name").to_owned());
    assert_eq!(called, all.filter(|it| is_of_litellm(it)).collect());

    for answer in answers {
        assert!(!key.is_in(answer.as_bytes()), "{answer}");
        assert!(!typed.is_in(answer.as_bytes()), "{answer}");
        assert!(!answer.contains("\"internal\""), "{answer}");
    }
    for event in app.query("SELECT kind || entity_id || payload FROM events") {
        assert!(!key.is_in(event[0].as_bytes()), "{event:?}");
        assert!(!event[0].contains("127.0.0.1"), "{event:?}");
    }
    let log = engine.log();
    assert!(
        log.contains("DEBUG") && log.contains("litellm.set"),
        "{log}"
    );
    // The HTTP client names what it connects to when somebody turns on its
    // smallest messages, as this test does. The log that people have does not.
    let usual = log
        .lines()
        .filter(|line| !line.contains("DEBUG") && !line.contains("TRACE"));
    let usual: String = usual.collect();
    assert!(usual.contains("INFO"), "{log}");
    assert!(!usual.contains("127.0.0.1"), "{usual}");
    let dir = engine.data_dir();
    let dir = dir.parent().expect("a parent");
    assert_eq!(files_with(dir, &[&key, &typed]), [""; 0]);
}
