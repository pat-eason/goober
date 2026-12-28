//! Comments that went to agents can be deleted everywhere, and whoever deletes one of
//! the two texts learns where the other one still is.

mod chat;
mod common;
mod delivery;
mod projws;
mod reading;
mod review;
mod workspace;

use chat::Talk;
use common::wait_for;
use delivery::Follower;
use projws::{Scene, files_with};
use review::{Reviews, at};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

/// A project in a worktree of its own, with an agent in a session.
struct Shop {
    scene: Scene,
    project: String,
    session: String,
    agent: String,
    folder: String,
    branch: Canary,
}

impl Shop {
    fn new() -> Self {
        Self::of(Scene::new())
    }

    fn of(mut scene: Scene) -> Self {
        let agent = reading::agent(&mut scene.app, "ana");
        scene.channel = scene.app.channel(&[&agent]);
        let (_, repository) = scene.repository("shop");
        let branch = Canary::new();
        let made = scene.project(&repository, "one", json!({"branch": branch.0}));
        let project = id(&made);
        let session = scene.app.session(&project);
        scene.app.no_limits();
        scene.app.run("events.subscribe", json!({"since_seq": 0}));
        Self {
            folder: id(&made["workspace"]),
            scene,
            project,
            session,
            agent,
            branch,
        }
    }

    fn app(&mut self) -> &mut Follower {
        &mut self.scene.app
    }

    fn say(&mut self, path: &str, quote: &str, body: &str) -> String {
        let folder = self.folder.clone();
        id(&Reviews::say(
            self.app(),
            &folder,
            at(path, 1, 1),
            quote,
            body,
        ))
    }

    fn preview(&mut self, comments: &[&str]) -> Value {
        let to = json!({
            "kind": "chat", "session_id": self.session, "agent_ids": [self.agent],
        });
        let what = json!({"kind": "comments", "ids": comments});
        let params = json!({"workspace_id": self.folder, "what": what, "to": to});
        self.app().value("review.preview", params)
    }

    /// Gives the thread and the message.
    fn send(&mut self, comments: &[&str]) -> [String; 2] {
        let shown = self.preview(comments);
        let sized = json!({"preview_id": shown["preview_id"], "cols": 80, "rows": 24});
        let sent = self.app().value("review.send", sized);
        let thread = sent["send"]["thread"]["thread_id"].as_str();
        let thread = thread.expect("a thread").to_owned();
        let message = format!("SELECT id FROM message WHERE thread_id = '{thread}'");
        let message = self.app().query(&message)[0][0].clone();
        [thread, message]
    }

    /// The same, and it is answered.
    fn ask(&mut self, comments: &[&str]) -> [String; 2] {
        self.app().replies(&["Ok."]);
        let sent = self.send(comments);
        self.app().until("burst.finished");
        let (folder, first) = (self.folder.clone(), comments[0].to_owned());
        wait_for("it is answered", || {
            let all = self.app().comments(&folder);
            let it = all.iter().find(|it| id(it) == first);
            (it.expect("is listed")["state"] == "answered").then_some(())
        });
        sent
    }

    fn has(&self, words: &[&Canary]) -> bool {
        !files_with(&self.scene.engine, words).is_empty()
    }
}

fn copies(purged: &Value) -> Vec<(String, String)> {
    let word = |it: &Value| it.as_str().expect("text").to_owned();
    let all = purged["copies"].as_array().expect("a list").iter();
    all.map(|it| (word(&it["kind"]), word(&it["id"]))).collect()
}

/// AC8. A comment that was changed, sent and deleted is in no file any more once its
/// message is deleted too, and until then the answer says where it still is.
#[test]
fn review_purge_all_copies() {
    let mut shop = Shop::new();
    let all: [Canary; 5] = std::array::from_fn(|_| Canary::new());
    let [draft, body, line, path, other] = &all;
    let first = shop.say(&path.0, &line.0, &draft.0);
    let folder = shop.folder.clone();
    let now = shop.app().comments(&folder).remove(0);
    let change = json!({"id": first, "body": body.0, "revision": now["revision"]});
    shop.app().value("review.update", change);
    assert!(!shop.has(&[draft]), "what it said before is gone at once");
    let second = shop.say("b.ts", "x", &other.0);
    let [thread, message] = shop.ask(&[&first, &second]);

    let deleted = shop.app().value("review.delete", json!({ "id": first }));
    let left = json!([{
        "session_id": shop.session, "thread_id": thread, "agent_ids": [shop.agent],
    }]);
    assert_eq!(
        (&deleted["finished"], &deleted["threads"]),
        (&json!(true), &left)
    );
    // The conversation goes on from it, and the other comment is as it was.
    let session = shop.session.clone();
    let said = shop.app().lines_in(&session, &thread).concat();
    for it in [body, line, path, other] {
        assert!(it.is_in(said.as_bytes()), "{said}");
    }
    let list = shop.app().review(&folder);
    assert_eq!(list["comments"].as_array().map(Vec::len), Some(1));

    let purge = json!({ "id": message });
    let purged = shop.app().value("message.purge", purge.clone());
    assert_eq!(purged["finished"], true);
    assert_eq!(copies(&purged), [("comment".to_owned(), second.clone())]);
    assert!(!shop.has(&[draft, body, line, path]), "it is in no file");
    assert!(shop.has(&[other]), "that is still a comment");
    let deleted = shop.app().value("review.delete", json!({ "id": second }));
    assert_eq!(deleted["threads"], json!([]), "it is nowhere else");
    assert!(!shop.has(&[other]));
    let purged = shop.app().value("message.purge", purge);
    assert_eq!(purged["copies"], json!([]));
    assert_eq!(shop.app().call("test.rebuild", json!({})), true);
}

/// With a session goes what was sent there, and the comments stay with their folder.
/// With a closed project go both.
#[test]
fn review_purge_places() {
    let mut shop = Shop::new();
    let all: [Canary; 4] = std::array::from_fn(|_| Canary::new());
    let [body, line, later, reply] = &all;
    let first = shop.say("a.ts", &line.0, &body.0);
    shop.ask(&[&first]);
    let session = json!({"id": shop.session});
    let purged = shop.app().value("session.purge", session);
    assert_eq!(purged["finished"], true);
    assert_eq!(copies(&purged), [("comment".to_owned(), first.clone())]);
    let folder = shop.folder.clone();
    let list = shop.app().review(&folder);
    assert_eq!(list["comments"][0]["body"], body.0.as_str());
    assert_eq!(list["comments"][0]["state"], "answered");
    // Nothing of the message is left, not even in what was sent.
    let left = "SELECT count(*) FROM review_send AS s JOIN content AS c
                ON c.id IN (s.rendered_content_id, s.message_content_id)";
    assert_eq!(shop.app().number(left), 0);

    let project = json!({"id": shop.project});
    let second = shop.say("a.ts", "x", &later.0);
    let open = json!([{"text": [reply.0], "open": true}]);
    shop.app().script("openai", open);
    let [_, message] = shop.send(&[&second]);
    shop.app().until_text(&reply.0);
    shop.app().value("project.close", project.clone());
    // Its agent is being told of it at this moment.
    let refused = shop.app().code("project.purge", project.clone());
    assert_eq!(refused, "session_busy");
    shop.app().more("openai", json!({"text": [" Bye."]}));
    shop.app().until("burst.finished");
    let purged = shop.app().value("project.purge", project);
    assert_eq!(purged["finished"], true, "{purged}");
    assert_eq!(shop.app().until("message.purged")["entity_id"], *message);
    let branch = shop.branch.clone();
    assert_eq!(
        files_with(&shop.scene.engine, &[body, line, later, &branch]),
        [""; 0]
    );
    // What an agent has written stays, and is counted.
    assert!(shop.has(&[reply]));
    assert_eq!(purged["kept"]["messages"], 1);
    assert_eq!(shop.app().call("test.rebuild", json!({})), true);
}

/// Neither when it goes nor when it is refused.
#[test]
fn review_chat_ids_only() {
    let scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let mut shop = Shop::of(scene);
    let all: [Canary; 3] = std::array::from_fn(|_| Canary::new());
    let [path, line, body] = &all;
    let word = &body.0;
    let comment = shop.say(&path.0, &line.0, word);
    let shown = shop.preview(&[&comment]);
    let branch = shop.branch.clone();
    let title = shown["thread"]["title"].as_str().expect("a title");
    assert_eq!(title, format!("Review of {}", branch.0));
    let text = shown["text"].as_str().expect("text");
    let named = format!("\n\nThey are on this branch:\n| {}\n\n1. ", branch.0);
    assert!(text.contains(&named), "{text}");
    for to in [
        json!({"kind": "chat", "session_id": word, "agent_ids": [word]}),
        json!({"kind": "chat", "session_id": shop.session, "agent_ids": [word]}),
        json!({"kind": "chat", "session_id": shop.session, "agent_ids": word}),
        json!({"kind": "chat", "session_id": shop.session, "agent_ids": [], "more": word}),
    ] {
        let what = json!({"kind": "comments", "ids": [comment]});
        let params = json!({"workspace_id": shop.folder, "what": what, "to": to});
        let answer = shop.app().ask("review.preview", params);
        assert!(!answer["error"].is_null(), "{answer}");
        assert!(
            !body.is_in(answer["error"].to_string().as_bytes()),
            "{answer}"
        );
    }
    shop.ask(&[&comment]);
    let events = "SELECT kind || entity_id || payload FROM events
                  WHERE entity_type IN ('review_send', 'review_comment', 'thread', 'message')";
    let events = shop.app().query(events).concat();
    assert!(events.iter().any(|it| it.starts_with("review_send.sent")));
    let log = shop.scene.engine.log();
    assert!(log.contains("review.send"), "the log was on");
    for canary in all.iter().chain([&branch]) {
        for event in &events {
            assert!(!canary.is_in(event.as_bytes()), "{event}");
        }
    }
    for canary in &all {
        assert!(!canary.is_in(log.as_bytes()), "the log has some of it");
    }
}
