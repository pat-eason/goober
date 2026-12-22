//! Requests of the assistant and of outside tools in the decision inbox. No
//! service makes one yet, so these tests write them down the way one will.

mod common;
mod delivery;
mod projws;
mod workspace;

use projws::Scene;
use projws::inbox::{Decide, MINUTE, ids, later_than_before, now};
use serde_json::{Value, json};

fn request(scene: &mut Scene, from: Option<&str>, paired: bool, expires_at: i64) -> String {
    later_than_before();
    let params = json!({
        "session": null, "from": from, "paired": paired, "text": "Change the limit",
        "expires_at": expires_at,
    });
    let made = scene.app.call("test.request", params);
    made.as_str().expect("an id").to_owned()
}

fn news(scene: &mut Scene) -> Vec<Value> {
    let news = scene.app.got("inbox.news", json!({}))["news"].clone();
    news.as_array().expect("a list").clone()
}

/// AC14: they wait for ten minutes, cannot be put off, and leave a trace when
/// nobody has answered.
#[test]
fn inbox_requests_end_as_news() {
    let mut scene = Scene::new();
    let start = now();
    scene.app.at(Some(start));
    let ends = start + 10 * MINUTE;
    let editor = request(&mut scene, Some("Some \u{202e}editor\nx"), true, ends);
    let once = request(&mut scene, Some("the assistant"), false, ends + 1);
    let ours = request(&mut scene, None, true, ends + 2);
    let used = request(&mut scene, Some("Another"), true, ends);

    let inbox = scene.app.inbox();
    let all: Vec<_> = [&editor, &once, &ours, &used]
        .map(|id| format!("request {id}"))
        .into();
    assert_eq!(ids(&inbox["items"]), all);
    for (item, (from, ends)) in inbox["items"].as_array().expect("a list").iter().zip([
        (json!("Some <U+202E>editor…"), ends),
        (json!("the assistant"), ends + 1),
        (Value::Null, ends + 2),
        (json!("Another"), ends),
    ]) {
        let expected = json!({"request": {"from": from, "expires_at": ends}});
        assert_eq!(item["detail"], expected);
        assert_eq!(
            (&item["can_wait"], &item["answers"]),
            (&Value::Null, &json!([]))
        );
        assert_eq!(
            item["open"],
            json!({"place": "request", "label": "Open request"})
        );
        assert_eq!(item["class"], 3);
        let later = scene.app.later(item, Some(start + MINUTE));
        assert_eq!(later, Err("cannot_wait".to_owned()));
    }
    assert_eq!(news(&mut scene), [Value::Null; 0]);
    scene.app.call("test.request_used", json!(used));

    // To the last moment, and not one longer.
    scene.app.at(Some(ends - 1));
    assert_eq!(scene.app.waits(), all[..3]);
    let shown = scene.app.inbox()["items"][0].clone();
    scene.app.at(Some(ends));
    assert_eq!(scene.app.waits(), all[1..3]);
    let stale = Err("item_stale".to_owned());
    assert_eq!(scene.app.click(&shown, "go_on"), stale);
    assert_eq!(scene.app.later(&shown, Some(ends + MINUTE)), stale);
    let told = |news: &[Value]| -> Vec<String> {
        let title = |it: &Value| it["title"].as_str().expect("a title").to_owned();
        news.iter().map(title).collect()
    };
    let now = news(&mut scene);
    let of_editor = "The request from “Some <U+202E>editor…” ended unanswered";
    assert_eq!(told(&now), [of_editor]);
    assert_eq!(
        (&now[0]["kind"], &now[0]["at"]),
        (&json!("request_ended"), &json!(ends))
    );
    scene.app.at(Some(ends + 60 * MINUTE));
    let count = scene.app.got("inbox.count", json!({}));
    assert_eq!(count, json!({"open": 0, "stopped": 0, "later": 0}));
    // A tool cannot pass for the assistant by its name.
    let all = [
        "The request from the assistant ended unanswered",
        "The request from “the assistant” ended unanswered",
        of_editor,
    ];
    assert_eq!(told(&news(&mut scene)), all);

    // Also in the next engine, with the real time.
    let mut scene = scene.after_a_stop();
    scene.app.at(Some(ends + 60 * MINUTE));
    assert_eq!(told(&news(&mut scene)), all);
    assert_eq!(scene.app.waits(), [""; 0]);
}
