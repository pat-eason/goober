//! Following the event log, and the other messages the engine sends without
//! being asked.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
#[cfg(test)]
use ts_rs::TS;

/// Parameters of `events.subscribe`. The engine first sends every event after
/// `since_seq`, then new ones as they are committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "events.ts"))]
pub struct Subscribe {
    /// The last sequence number the client has seen. 0 sends everything.
    pub since_seq: u64,
}

/// The answer to `events.subscribe`. It arrives before the first event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "events.ts"))]
pub struct Subscribed {
    /// The last event there was. The client has caught up once it has this one,
    /// which is at once when it equals `since_seq`.
    pub seq: u64,
}

/// One entry of the event log. It names what changed and never holds text that
/// a person or an agent wrote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "events.ts"))]
pub struct Event {
    pub seq: u64,
    /// Milliseconds since 1970, UTC.
    pub ts: i64,
    pub actor: String,
    /// Such as `session.created`.
    pub kind: String,
    pub entity_type: String,
    pub entity_id: String,
    /// Ids and metadata. What is in it depends on `kind`.
    #[cfg_attr(test, ts(type = "Record<string, unknown>"))]
    pub data: Map<String, Value>,
}

/// A message the engine sends without being asked. It has no `id`, which is
/// how a client tells it from the answer to a request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "push", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "events.ts"))]
pub enum Push {
    /// Sent once for each subscription and event, in the order of `seq`.
    Event(Event),
    /// Something that is not in the event log. It is sent only to clients that
    /// are subscribed when it happens and never again.
    Live {
        kind: String,
        #[cfg_attr(test, ts(type = "unknown"))]
        payload: Value,
    },
    /// The client read too slowly, and the subscription has ended. Fetch the
    /// state again and subscribe from the sequence number that comes with it.
    ResyncRequired,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn wire_shapes() {
        let event = Push::Event(Event {
            seq: 42,
            ts: 1_700_000_000_000,
            actor: "user".to_owned(),
            kind: "session.created".to_owned(),
            entity_type: "session".to_owned(),
            entity_id: "x".to_owned(),
            data: Map::new(),
        });
        let live = Push::Live {
            kind: "chat.delta".to_owned(),
            payload: json!({"text": "Hel"}),
        };
        for (push, wire) in [
            (
                event,
                json!({
                    "push": "event",
                    "seq": 42,
                    "ts": 1_700_000_000_000_i64,
                    "actor": "user",
                    "kind": "session.created",
                    "entity_type": "session",
                    "entity_id": "x",
                    "data": {},
                }),
            ),
            (
                live,
                json!({"push": "live", "kind": "chat.delta", "payload": {"text": "Hel"}}),
            ),
            (Push::ResyncRequired, json!({"push": "resync_required"})),
        ] {
            assert_eq!(serde_json::to_value(&push).expect("serialize"), wire);
            assert_eq!(serde_json::from_value::<Push>(wire).expect("parse"), push);
        }
    }

    #[test]
    fn a_sequence_number_is_not_negative() {
        for since in ["-1", "1.5", "\"1\"", "null", "18446744073709551616"] {
            let params = format!("{{\"since_seq\": {since}}}");
            assert!(
                serde_json::from_str::<Subscribe>(&params).is_err(),
                "{since}"
            );
        }
    }
}
