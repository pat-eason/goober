//! What the tests of the decision inbox share: another time, requests that no
//! service makes yet, and how to read and answer it the way an app does.

use std::time::Duration;

use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::{Empty, ErrorBody};
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value as V};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::common::wait_for;
use crate::delivery::Follower;
use crate::workspace::on_store;

pub const MINUTE: i64 = 60_000;
pub const DAY: i64 = 24 * 60 * MINUTE;

#[derive(Deserialize)]
struct Time {
    /// None for the real one.
    time: Option<i64>,
}

/// Something that the assistant or an outside tool asks for.
#[derive(Deserialize)]
struct Request {
    session: Option<String>,
    /// What the tool calls itself. None for the assistant.
    from: Option<String>,
    /// Whether it has a pairing, or was let in for once.
    paired: bool,
    text: String,
    expires_at: i64,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    let inbox = context.inbox.clone();
    registry.method("test.inbox_time", move |_: AppOrigin, it: Time| {
        inbox.set_time(it.time);
        async { Ok::<_, ErrorBody>(Empty {}) }
    });
    on_store(context, registry, "test.request", request);
    // Whoever wants to write something waits meanwhile. Reading goes on.
    on_store(
        context,
        registry,
        "test.busy",
        |store, milliseconds: Value| {
            let time = Duration::from_millis(milliseconds.as_u64().expect("a number"));
            store.write(move |_| {
                std::thread::sleep(time);
                Ok::<_, StoreError>(())
            })?;
            Ok(Value::Null)
        },
    );
    on_store(
        context,
        registry,
        "test.request_used",
        |store, id: Value| {
            store.write(move |tx| {
                let id = Id::parse(id.as_str().expect("an id"))?;
                let set = [("state", "used".into()), ("used_seq", V::SEQ)];
                let row = RowChange::update("assistant_approval", [("id", (&id).into())], set);
                let event = NewEvent::new(Actor::User, "test.used", "assistant_approval", &id);
                tx.append(event.row(row))
            })?;
            Ok(Value::Null)
        },
    );
}

fn request(store: &Store, it: Request) -> Result<Value, StoreError> {
    let made = store.write(move |tx| {
        let (action, approval, pairing) = (Id::new(), Id::new(), Id::new());
        let session = it.session.as_deref().map(Id::parse).transpose()?;
        let args = tx.text(ContentKind::ASSISTANT_ARGS, it.text.clone());
        let card = tx.text(ContentKind::ASSISTANT_CARD, it.text);
        let name = it.from.map(|name| tx.text(ContentKind::NAME, name));
        let mut event = NewEvent::new(Actor::System, "test.asked", "assistant_action", &action);
        let mut set = vec![
            ("tool", "limits_set".into()),
            ("group_id", "settings".into()),
            ("tier", "card".into()),
            ("args_content_id", (&args).into()),
            ("state", "proposed".into()),
            ("created_seq", V::SEQ),
        ];
        set.extend(session.as_ref().map(|it| ("session_id", it.into())));
        let who = if name.is_some() { "mcp" } else { "assistant" };
        set.push(("principal", who.into()));
        if let Some(name) = &name {
            if it.paired {
                let row = [
                    ("team_id", "TEAM".into()),
                    ("signing_identifier", (&pairing).into()),
                    ("name_content_id", name.into()),
                    ("tier", "change".into()),
                    ("project_scope", "all".into()),
                    ("state", "active".into()),
                    ("created_seq", V::SEQ),
                ];
                let key = [("id", (&pairing).into())];
                event = event.row(RowChange::insert("mcp_pairing", key, row));
                set.push(("pairing_id", (&pairing).into()));
            } else {
                set.push(("connection_label_content_id", name.into()));
            }
        }
        let key = [("id", (&action).into())];
        event = event.row(RowChange::insert("assistant_action", key, set));
        event = event.row(RowChange::insert(
            "assistant_approval",
            [("id", (&approval).into())],
            [
                ("action_id", (&action).into()),
                ("args_content_id", (&args).into()),
                ("card_content_id", (&card).into()),
                ("state", "open".into()),
                ("expires_at", it.expires_at.into()),
            ],
        ));
        tx.append(event)?;
        Ok::<_, StoreError>(approval.to_string())
    })?;
    Ok(json!(made.value))
}

pub fn now() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    i64::try_from(now.expect("after 1970").as_millis()).expect("fits")
}

/// Until the next millisecond. What is written from then on is later than all
/// that was written before. Of two things in the same one, nobody could say here
/// which is first: they are in the order of their ids.
pub fn later_than_before() {
    let before = now();
    while now() <= before {
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// What the app does with the inbox.
pub trait Decide {
    fn asked(&mut self, method: &str, params: Value) -> Value;

    fn got(&mut self, method: &str, params: Value) -> Value {
        let mut answer = self.asked(method, params);
        assert!(answer["error"].is_null(), "{method}: {answer}");
        answer["result"]["value"].take()
    }

    /// All of it. Whatever is asked for, the counts have to be those of the
    /// lists.
    fn inbox(&mut self) -> Value {
        let inbox = self.got("inbox.items", json!({}));
        checked(&inbox);
        inbox
    }

    /// Those that are not put off, as `kind about`.
    fn waits(&mut self) -> Vec<String> {
        ids(&self.inbox()["items"])
    }

    fn put_off(&mut self) -> Vec<String> {
        ids(&self.inbox()["later"])
    }

    /// The only one of this kind.
    fn one(&mut self, kind: &str) -> Value {
        one_of(&self.inbox(), kind)
    }

    /// Wait until there is one of this kind.
    fn until_one(&mut self, kind: &str) -> Value {
        wait_for(kind, || some_of(&self.inbox(), kind).pop())
    }

    /// Wait until there is none of this kind any more.
    fn until_none(&mut self, kind: &str) {
        wait_for(&format!("no {kind}"), || {
            some_of(&self.inbox(), kind).is_empty().then_some(())
        });
    }

    /// Click on an answer of an item as it was shown. The new list, or the code.
    fn click(&mut self, item: &Value, answer: &str) -> Result<Value, String> {
        let params = json!({"id": item["id"], "version": item["version"], "answer": answer});
        self.changed("inbox.answer", params)
    }

    fn later(&mut self, item: &Value, until: Option<i64>) -> Result<Value, String> {
        let params = json!({"id": item["id"], "version": item["version"], "until": until});
        self.changed("inbox.later", params)
    }

    fn unlater(&mut self, item: &Value) -> Result<Value, String> {
        let params = json!({"id": item["id"], "version": item["version"]});
        self.changed("inbox.unlater", params)
    }

    fn changed(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let mut answer = self.asked(method, params);
        if let Some(code) = answer["error"]["code"].as_str() {
            return Err(code.to_owned());
        }
        let list = answer["result"]["value"].take();
        checked(&list);
        Ok(list)
    }

    fn at(&mut self, time: Option<i64>) {
        let answer = self.asked("test.inbox_time", json!({ "time": time }));
        assert!(answer["error"].is_null(), "{answer}");
    }
}

impl Decide for Follower {
    fn asked(&mut self, method: &str, params: Value) -> Value {
        self.ask(method, params)
    }
}

/// Things that hold for every list.
pub fn checked(inbox: &Value) {
    let list = |name: &str| inbox[name].as_array().expect("a list").clone();
    let (items, later) = (list("items"), list("later"));
    let count = &inbox["count"];
    assert_eq!(count["open"], items.len(), "{inbox}");
    assert_eq!(count["later"], later.len(), "{inbox}");
    let first = items.iter().filter(|it| it["class"] == 1).count();
    assert_eq!(count["stopped"], first, "{inbox}");
    assert!(items.iter().all(|it| it["later"].is_null()), "{inbox}");
    assert!(later.iter().all(|it| it["later"].is_object()), "{inbox}");
    for part in [items, later] {
        let place = |it: &Value| (it["class"].as_i64(), it["since"].as_i64());
        assert!(part.is_sorted_by_key(place), "{part:?}");
    }
}

pub fn ids(items: &Value) -> Vec<String> {
    let items = items.as_array().expect("a list").iter();
    let id = |it: &Value| it["id"].as_str().expect("an id").replace(':', " ");
    items.map(id).collect()
}

fn some_of(inbox: &Value, kind: &str) -> Vec<Value> {
    let items = inbox["items"].as_array().expect("a list").iter();
    items.filter(|it| it["kind"] == kind).cloned().collect()
}

pub fn one_of(inbox: &Value, kind: &str) -> Value {
    let mut found = some_of(inbox, kind);
    assert_eq!(found.len(), 1, "{kind}: {inbox}");
    found.remove(0)
}
