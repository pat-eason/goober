//! Which models a ChatGPT plan has. OpenAI says so to whoever is signed in, and an app
//! that asks gets an answer in any case. Against stand-ins on this Mac.

mod chat;
mod chatgpt;
mod common;
mod delivery;
mod workspace;

use chat::Talk;
use chatgpt::{CHATGPT, Stand, TOKEN, refuses};
use common::wait_for;
use serde_json::{Value, json};
use workspace::App;

impl Stand {
    /// The user has opened the list.
    fn list(&mut self) -> Value {
        let ask = json!({"provider": CHATGPT, "ask": true});
        self.app.call("models.list", ask)
    }

    /// The ids in the list, or why there is none.
    fn ids(&mut self) -> Result<Vec<String>, String> {
        ids(&self.list())
    }

    /// The same as far as it is known, which asks nobody.
    fn known(&mut self) -> Result<Vec<String>, String> {
        let list = self.app.call("models.list", json!({"provider": CHATGPT}));
        let no = json!({"provider": CHATGPT, "ask": false});
        assert_eq!(self.app.call("models.list", no), list);
        ids(&list)
    }

    /// How many requests have gone out: for the list, and to renew the sign-in.
    fn went_out(&self) -> (usize, usize) {
        (self.openai.connections(), self.sign_in.renewals().len())
    }
}

fn ids(list: &Value) -> Result<Vec<String>, String> {
    if let Some(why) = list["missing"].as_str() {
        assert_eq!(list["models"], json!([]));
        return Err(why.to_owned());
    }
    let models = list["models"].as_array().expect("a list").iter();
    let id = |model: &Value| model["id"].as_str().expect("an id").to_owned();
    Ok(models.map(id).collect())
}

fn model(id: &str) -> Value {
    json!({"slug": id, "display_name": format!("The {id}"), "visibility": "list"})
}

/// AC3. In OpenAI's order, only those that are to be shown, and with a name each.
#[test]
fn chatgpt_models_list() {
    let mut stand = Stand::signed_in();
    let list = json!({"models": [
        model("gpt-b"),
        {"slug": "gpt-hidden", "display_name": "Not for show", "visibility": "hide"},
        {"slug": "gpt-a", "visibility": "list"},
        {"slug": "gpt-\u{200b}c", "display_name": "Looks like another", "visibility": "list"},
        {"display_name": "Without an id", "visibility": "list"},
        {"slug": "gpt-d", "display_name": "D\u{202e}", "visibility": "list", "price": 7},
    ]});
    stand.openai.models(200, list);
    let list = stand.list();
    let models = list["models"].as_array().expect("a list");
    let found: Vec<_> = models
        .iter()
        .map(|it| (it["id"].as_str(), it["name"].as_str()))
        .collect();
    let (b, a, d) = (Some("gpt-b"), Some("gpt-a"), Some("gpt-d"));
    assert_eq!(found, [(b, Some("The gpt-b")), (a, a), (d, d)]);
    for model in models {
        // OpenAI says of none that it is the usual one, and there is no price.
        assert_eq!(
            (&model["usual"], &model["rates"]),
            (&json!(false), &Value::Null)
        );
        assert_eq!(model["as_of"].as_str().map(str::len), Some(10));
    }
    assert_eq!(list.get("missing"), None);
    let asked = stand.openai.asked_for_models();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].token(), TOKEN);
    // It costs nothing, so it isn't one of the requests that count.
    assert_eq!(stand.counted(), (0, 0));

    // From memory, also when the plan has nothing left or OpenAI is gone, and never
    // for somebody else.
    stand.openai.go_away(true);
    assert_eq!(stand.ids().expect("a list").len(), 3);
    stand.sign_out();
    assert_eq!(stand.ids(), Err("chatgpt_signed_out".to_owned()));
    stand.sign_in();
    assert_eq!(stand.ids(), Err("chatgpt_failed".to_owned()));
    stand.openai.go_away(false);
    stand
        .openai
        .models(200, json!({"models": [model("gpt-z")]}));
    assert_eq!(stand.ids(), Ok(vec!["gpt-z".to_owned()]));
}

/// Nothing goes to OpenAI for an app that starts or shows a page, and no sign-in is
/// renewed for that. Only somebody who wants to see the list makes Goober ask.
#[test]
fn chatgpt_models_ask_nobody_by_themselves() {
    let mut stand = Stand::new();
    // The first token is over right away, so every request would renew it first.
    stand.sign_in.script(|it| it.expires_in = 0);
    let known = |stand: &mut Stand, why: &str| assert_eq!(stand.known(), Err(why.to_owned()));
    known(&mut stand, "plan_limits_not_set");
    stand.app.plan_limits(json!("off"), json!("off"));
    known(&mut stand, "chatgpt_signed_out");
    stand.sign_in();
    known(&mut stand, "chatgpt_not_asked");
    stand.turn(false);
    known(&mut stand, "chatgpt_off");
    stand.turn(true);
    stand
        .openai
        .models(200, json!({"models": [model("gpt-a")]}));
    known(&mut stand, "chatgpt_not_asked");
    assert_eq!(stand.went_out(), (0, 0));

    stand.sign_in.script(|it| it.expires_in = 3_600);
    let a = Ok(vec!["gpt-a".to_owned()]);
    assert_eq!(stand.ids(), a);
    assert_eq!(stand.went_out(), (1, 1));
    // From here on it is known, and only for this sign-in.
    assert_eq!(stand.known(), a);
    stand.sign_out();
    known(&mut stand, "chatgpt_signed_out");
    stand.sign_in();
    known(&mut stand, "chatgpt_not_asked");
    assert_eq!(stand.went_out(), (1, 1));
}

/// Nobody who acts for the user can make Goober ask OpenAI, and a tool outside of it is
/// not even told that somebody is signed in.
#[test]
fn no_tool_asks_for_chatgpt_models() {
    let mut stand = Stand::signed_in();
    let list = |provider: &str, ask: Option<bool>| match ask {
        Some(ask) => json!({"provider": provider, "ask": ask}),
        None => json!({ "provider": provider }),
    };
    for (who, provider, ask) in [
        ("assistant", CHATGPT, Some(true)),
        ("assistant", "openai", Some(true)),
        ("mcp", CHATGPT, Some(true)),
        ("mcp", CHATGPT, Some(false)),
        ("mcp", CHATGPT, None),
    ] {
        let asks = json!({"who": who, "list": list(provider, ask)});
        let refused = stand.app.code("test.models_for_tool", asks);
        assert_eq!(refused, "models_not_for_tools", "{who} {provider} {ask:?}");
    }
    let asks = json!({"who": "assistant", "list": list(CHATGPT, None)});
    let known = stand.app.call("test.models_for_tool", asks);
    assert_eq!(ids(&known), Err("chatgpt_not_asked".to_owned()));
    let asks = json!({"who": "mcp", "list": list("openai", None)});
    let known = stand.app.call("test.models_for_tool", asks);
    assert!(!ids(&known).expect("a list").is_empty());
    assert_eq!(stand.went_out(), (0, 0));

    // The method itself is only for the app's connection.
    let described = goober_engine::describe_protocol();
    let mut methods = described["methods"].as_array().expect("methods").iter();
    let method = methods.find(|it| it["name"] == "models.list");
    assert_eq!(method.expect("the method")["origin"], "app");
}

/// Whoever asks gets an answer, and OpenAI is only asked when there could be one.
#[test]
fn chatgpt_models_say_why_there_are_none() {
    let mut stand = Stand::new();
    // The limits come first: nothing is sent before they are chosen.
    assert_eq!(stand.ids(), Err("plan_limits_not_set".to_owned()));
    stand.app.plan_limits(json!("off"), json!("off"));
    assert_eq!(stand.ids(), Err("chatgpt_signed_out".to_owned()));
    stand.sign_in();
    stand.turn(false);
    assert_eq!(stand.ids(), Err("chatgpt_off".to_owned()));
    assert_eq!(stand.openai.connections(), 0);
    stand.turn(true);
    for (reply, why) in [
        (
            refuses(403, "subscription_sharing_user_not_eligible"),
            "chatgpt_not_eligible",
        ),
        (refuses(403, "something_new"), "chatgpt_unavailable"),
        (refuses(500, "server_error"), "chatgpt_failed"),
    ] {
        let chatgpt::Reply::Status(status, body) = reply else {
            unreachable!("a refusal");
        };
        stand.openai.models(status, body);
        assert_eq!(stand.ids(), Err(why.to_owned()));
    }
    // What isn't a list is no empty one.
    stand.openai.models(200, json!({"data": [model("gpt-a")]}));
    assert_eq!(stand.ids(), Err("chatgpt_failed".to_owned()));
    // Each of these was one request.
    assert_eq!(stand.openai.asked_for_models().len(), 4);
}

/// One that is asked for several times at once is one request.
#[test]
fn chatgpt_models_are_asked_for_once() {
    let mut stand = Stand::signed_in();
    stand
        .openai
        .models(200, json!({"models": [model("gpt-a")]}));
    stand.openai.hold_models(true);
    let of = || json!({"provider": CHATGPT, "ask": true});
    let ids = [(); 3].map(|()| stand.app.send("models.list", of()));
    wait_for("the request", || {
        (stand.openai.asked_for_models().len() == 1).then_some(())
    });
    // Nobody else waits for that.
    let other = stand.app.send("models.list", json!({"provider": "openai"}));
    let other = stand.app.answer(other);
    assert!(other["result"]["models"].is_array());
    stand.openai.hold_models(false);
    for answer in stand.app.answers(ids) {
        assert_eq!(answer["result"]["models"][0]["id"], "gpt-a", "{answer}");
    }
    assert_eq!(stand.openai.asked_for_models().len(), 1);
}
