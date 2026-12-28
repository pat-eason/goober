//! A document stays when what was said around it is deleted, and whoever deletes
//! that is told of it.

mod chat;
mod common;
mod delivery;
mod plan_documents;
mod workspace;

use chat::Talk;
use delivery::Follower;
use plan_documents::{Write, agent, start};
use serde_json::{Value, json};
use workspace::App;

#[test]
fn purge_of_a_message_lists_its_document() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana"]);
    let session = room.session.as_str();
    let ana = agent(&room.agents[0], session, &said[1]);
    let made = app.begin_by(&ana, session, "One\n");
    let by_hand = app.begin(session, "By hand", "Mine\n");
    let row = |plan: Value| json!({"kind": "document", "id": made["id"], "session_id": plan});

    // It is listed, and stays, also when the copies go.
    let answer = json!({"id": said[1]});
    let purged = app.value("message.purge", answer);
    assert_eq!(purged["copies"], json!([row(json!(session))]));
    let purged = app.value("message.purge", json!({"id": said[1], "copies": true}));
    assert_eq!(purged["copies"], json!([row(json!(session))]));
    assert_eq!(app.text(&made), "One\n");
    // The question has nothing to do with it.
    let purged = app.value("message.purge", json!({"id": said[0]}));
    assert_eq!(purged["copies"], json!([]));

    // With the session its plan is over, and both documents are in none.
    let purged = app.value("session.purge", json!({"id": session}));
    assert_eq!(purged["copies"], json!([row(Value::Null)]));
    let none = app.titles(&room.project, &json!("none"), "active");
    assert_eq!(none, ["The plan", "By hand"]);
    assert_eq!(app.text(&by_hand), "Mine\n");

    // One that was deleted by itself is not listed.
    app.value("docs.purge", json!({"id": made["id"]}));
    let purged = app.value("session.purge", json!({"id": session}));
    assert_eq!(purged["copies"], json!([]));
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
