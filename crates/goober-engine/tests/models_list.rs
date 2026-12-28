//! That the models which come with the app can be picked by name, and that
//! nobody is asked for them.

mod chat;
mod common;
mod delivery;
mod workspace;

use chat::{Talk, start};
use delivery::Follower;
use goober_chat::prices::Prices;
use goober_chat::provider::ProviderId;
use serde_json::{Value, json};

fn models(app: &mut Follower, provider: &str) -> Vec<Value> {
    let list = app.call("models.list", json!({ "provider": provider }));
    list["models"].as_array().expect("a list").clone()
}

#[test]
fn models_list_has_each_model_by_name_and_one_that_is_usual() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let table = Prices::built_in();
    for provider in ProviderId::COMPANIES {
        let rows = models(&mut app, provider.as_str());
        let ids: Vec<_> = rows.iter().map(|row| row["id"].as_str()).collect();
        let known = table.models().filter(|(of, ..)| *of == provider);
        assert_eq!(ids.len(), known.count(), "{provider:?}");
        for row in &rows {
            let name = row["name"].as_str().expect("a name");
            assert!((1..=40).contains(&name.chars().count()), "{name}");
            assert!(row["as_of"].as_str().is_some_and(|day| day.len() == 10));
            let id = row["id"].as_str().expect("an id");
            let price = table.model(provider, id).price.expect("a price");
            let rate = price.rates.input.micro_usd_per_million();
            assert_eq!(row["rates"]["input"], rate, "{id}");
        }
        let usual = rows.iter().filter(|row| row["usual"] == true);
        assert_eq!(usual.count(), 1, "{provider:?}");
    }
    // A plan has no price for a model, and says so.
    let rows = models(&mut app, "claude_plan");
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| row["rates"] == Value::Null));
    assert_eq!(rows.iter().filter(|row| row["usual"] == true).count(), 1);
    // What a proxy calls its models is up to whoever runs it.
    assert_eq!(models(&mut app, "litellm"), Vec::<Value>::new());
    // What was sent is not repeated: it could be anything.
    let nobody = app.ask("models.list", json!({"provider": "sk-nobody"}));
    assert_eq!(nobody["error"]["code"], "provider_unknown");
    assert!(!nobody.to_string().contains("sk-nobody"), "{nobody}");
}

#[test]
fn models_list_shows_the_price_that_was_entered() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let before = models(&mut app, "openai");
    let id = before[0]["id"].clone();
    app.call(
        "price.set",
        json!({"provider": "openai", "model": id, "input": 7, "output": 9}),
    );
    // One that is not listed gets a price and no place in the list.
    app.call(
        "price.set",
        json!({"provider": "openai", "model": "my-own", "input": 7, "output": 9}),
    );
    let after = models(&mut app, "openai");
    assert_eq!(after.len(), before.len());
    assert_eq!(after[0]["rates"]["input"], 7);
    assert_eq!(after[0]["name"], before[0]["name"]);
    assert_eq!(after[1..], before[1..]);
}

#[test]
fn models_list_asks_nobody_and_works_before_anything_was_chosen() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    for provider in ["anthropic", "openai", "fireworks"] {
        models(&mut app, provider);
        // The stand-ins write down whatever reaches them.
        assert_eq!(app.requests(provider), Vec::<Value>::new(), "{provider}");
        // There is nobody to ask, also when somebody wants to.
        let of = |ask: bool| json!({"provider": provider, "ask": ask});
        let lists = [true, false].map(|ask| app.call("models.list", of(ask)));
        assert_eq!(lists[0], lists[1], "{provider}");
        assert_eq!(app.requests(provider), Vec::<Value>::new(), "{provider}");
    }
    let limits = app.call("limits.get", json!({}));
    assert_eq!(limits, json!({"burst_ask": null, "daily_stop": null}));
}
