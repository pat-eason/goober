//! What a LiteLLM proxy costs, and what it says about that and about itself.

mod chat;
mod common;
mod delivery;
mod litellm;
mod workspace;

use chat::{FULL_REPLY, MODEL, REPLY_COST, Talk};
use delivery::Follower;
use litellm::{Proxied, Proxy, Reply, says, start, usual};
use serde_json::{Value, json};
use workspace::App;

fn books(app: &mut Follower) -> Vec<Vec<String>> {
    app.query(
        "SELECT cost_micro_usd, cost_basis, input_tokens, output_tokens
         FROM usage_event ORDER BY seq",
    )
}

#[test]
fn litellm_price_unknown() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.subscribe(0);
    let proxy = Proxy::start();
    let (session, _dir) = app.proxied_session();
    app.use_proxy(&proxy.address(), Some("a-key"));
    let test = json!({"provider": "litellm", "model": MODEL});
    let price = app.call("price.get", test.clone());
    assert_eq!(
        (&price["rates"], &price["entered"]),
        (&Value::Null, &json!(false))
    );

    // Nothing goes out before both limits are chosen, not even a question that
    // costs nothing.
    for method in ["provider.test", "litellm.list_models"] {
        let params = if method == "provider.test" {
            test.clone()
        } else {
            json!({})
        };
        assert_eq!(app.code(method, params), "limits_not_set");
    }
    // With either limit on it is refused, and nothing is sent.
    for (burst, day) in [
        (json!(1_000_000), json!("off")),
        (json!("off"), json!(1_000_000)),
    ] {
        app.limits(burst, day);
        assert_eq!(app.question_after(&session, "Hello."), "price_unknown");
        app.stop(&session);
        assert_eq!(app.code("provider.test", test.clone()), "price_unknown");
    }
    assert_eq!(proxy.touched(), (0, 0));
    assert!(books(&mut app).is_empty());

    // Without a limit it goes out, and nobody says it was free.
    app.no_limits();
    proxy.say("Hi.");
    proxy.reply(Reply::Whole(says(
        "Free!",
        json!({"prompt_tokens": 0, "completion_tokens": 0, "cost": 0}),
    )));
    for text in ["One", "Two"] {
        app.say(&session, text);
        app.until("burst.finished");
    }
    assert_eq!(
        books(&mut app),
        [
            ["null", "unknown", "100", "10"],
            ["null", "unknown", "0", "0"]
        ]
    );
    let today = app.call("usage.today", json!({}));
    assert_eq!(
        (&today["spent_micro_usd"], &today["unpriced"]),
        (&json!(0), &json!(2))
    );

    // With a price the limit holds: one request fits, and the next one not.
    app.cheap("litellm", MODEL);
    app.limits(json!("off"), json!(2 * FULL_REPLY));
    proxy.say("Hi.");
    app.say(&session, "Three");
    app.until("burst.finished");
    let row = [REPLY_COST.to_string().as_str(), "measured", "100", "10"].map(str::to_owned);
    assert_eq!(books(&mut app).last().expect("a row"), &row);
    let sent = proxy.seen().len();
    app.limits(json!("off"), json!(REPLY_COST + 100));
    assert_eq!(app.question_after(&session, "Four"), "daily_stop");
    app.stop(&session);
    assert_eq!(proxy.seen().len(), sent);
}

/// What agents may use is what the user has chosen, and not what there is.
#[test]
fn only_chosen_models_are_asked() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    app.subscribe(0);
    let proxy = Proxy::start();
    let (session, _dir) = app.proxied_session();
    app.use_proxy(&proxy.address(), None);
    app.call(
        "litellm.set_models",
        json!({"models": ["another", "third"]}),
    );
    let test = json!({"provider": "litellm", "model": MODEL});
    assert_eq!(app.question_after(&session, "Hello."), "model_not_chosen");
    app.stop(&session);
    assert_eq!(app.code("provider.test", test), "model_not_chosen");
    assert_eq!(proxy.touched(), (0, 0));

    let many: Vec<_> = (0..201).map(|n| format!("m{n}")).collect();
    for (bad, expected) in [
        (json!(["a", "a"]), "setting_out_of_range"),
        (json!(many), "setting_out_of_range"),
        (json!(["a", "sk-something-secret"]), "model_invalid"),
        (json!(["two words"]), "model_invalid"),
        (json!(["hidden\u{202e}"]), "model_invalid"),
    ] {
        let code = app.code("litellm.set_models", json!({ "models": bad }));
        assert_eq!(code, expected, "{bad}");
    }
    let value = app.value("settings.get", json!({"keys": ["litellm.models"]}));
    assert_eq!(value["litellm.models"], json!(["another", "third"]));
    // Moving on to another address leaves the list and the prices alone.
    app.cheap("litellm", "another");
    app.call(
        "litellm.set",
        json!({"address": proxy.by_name(), "no_key": true}),
    );
    let value = app.value("settings.get", json!({"keys": ["litellm.models"]}));
    assert_eq!(value["litellm.models"], json!(["another", "third"]));
    let price = app.call(
        "price.get",
        json!({"provider": "litellm", "model": "another"}),
    );
    assert_eq!(price["entered"], true);
}

/// Numbers that no request can reach do not use up the limit of the day, for
/// the proxy or for anybody else.
#[test]
fn provider_hostile_answer_in_the_books() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.limits(json!("off"), json!(100_000));
    app.subscribe(0);
    let proxy = Proxy::start();
    let (session, _dir) = app.proxied_session();
    app.use_proxy(&proxy.address(), Some("a-key"));
    app.cheap("litellm", MODEL);
    let huge = 1_000_000_000_000_000_000_u64;
    for usage in [
        json!({"prompt_tokens": huge, "completion_tokens": huge}),
        json!({"prompt_tokens": 100, "completion_tokens": huge}),
        json!({"prompt_tokens": -1, "completion_tokens": "many"}),
        json!(null),
    ] {
        proxy.reply(Reply::Whole(says("Hi.", usage.clone())));
        app.say(&session, "Hello.");
        app.until("burst.finished");
        let row = books(&mut app).pop().expect("a row");
        assert_eq!(row[1..], ["estimated", "null", "null"], "{usage}");
        // What was set aside for it: a full reply and the prompt.
        let cost: u64 = row[0].parse().expect("an amount");
        assert!((FULL_REPLY..3 * FULL_REPLY).contains(&cost), "{cost}");
    }
    // Others go on as if nothing had happened.
    app.replies(&["Hello to you."]);
    app.say(&room.session, "Hello.");
    app.until("burst.finished");
    assert_eq!(app.lines(&room.session)[1], "agent: Hello to you.");
}

#[test]
fn litellm_untrusted_response() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.no_limits();
    app.subscribe(0);
    let proxy = Proxy::start();
    app.use_proxy(&proxy.address(), Some("a-key"));
    let mut data = vec![json!({"id": "coder-large"}), json!({"id": "coder-large"})];
    for bad in [
        "<img src=x onerror=alert(1)>",
        "esc\u{1b}[31m",
        "rtl\u{202e}gpj",
        "zero\u{200b}width",
        "two words",
        "openai/*",
        "sk-looks-like-a-key",
        "",
    ] {
        data.push(json!({ "id": bad }));
    }
    data.push(json!({"id": "team/writer-small"}));
    proxy.models(200, &json!({"object": "list", "data": data}));
    let listed = app.call("litellm.list_models", json!({}));
    assert_eq!(
        listed,
        json!({
            "address": proxy.address(), "models": ["coder-large", "team/writer-small"],
            "left_out": 8, "problem": null,
        })
    );
    // None of them is in use by being listed.
    let chosen = app.value("settings.get", json!({"keys": ["litellm.models"]}));
    assert_eq!(chosen["litellm.models"], json!([MODEL]));

    // Trouble has a code, and none of the proxy's words.
    for (status, code) in [(401, "auth"), (500, "provider_failed"), (302, "redirected")] {
        proxy.models(status, &json!({"error": {"message": "<b>hello</b>"}}));
        let listed = app.call("litellm.list_models", json!({}));
        assert_eq!(listed["problem"]["code"], code);
        assert!(!listed.to_string().contains("hello"), "{listed}");
    }
    proxy.models(200, &json!("<html>"));
    let listed = app.call("litellm.list_models", json!({}));
    assert_eq!(listed["problem"]["code"], "bad_response");

    // A reply is kept as it is, for the app to show as text.
    let (session, _dir) = app.proxied_session();
    let text = "<script>alert(1)</script> \u{1b}[31mred\u{202e}";
    proxy.reply(Reply::Whole(says(text, usual())));
    app.say(&session, "Hello.");
    app.until("burst.finished");
    assert_eq!(app.lines(&session)[1], format!("agent: {text}"));
}
