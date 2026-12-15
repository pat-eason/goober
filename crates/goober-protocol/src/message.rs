//! What travels on a control connection after the handshake.

use std::{error, fmt};

use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "message.ts"))]
pub struct Request {
    /// Chosen by the client and repeated in the response.
    pub id: u64,
    /// `service.verb`.
    pub method: String,
    #[serde(default)]
    #[cfg_attr(test, ts(type = "unknown", optional))]
    pub params: Value,
}

/// `{id, result}` or `{id, error}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "message.ts"))]
pub struct Response {
    pub id: u64,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "message.ts"))]
pub enum Outcome {
    Result(#[cfg_attr(test, ts(type = "unknown"))] Value),
    Error(ErrorBody),
}

/// An error as the client sees it. Services add codes of their own, so `code`
/// is an open set. The ones every client must know are in [`ErrorCode`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "message.ts"))]
pub struct ErrorBody {
    /// Stable, for programs.
    pub code: String,
    /// For people. Never holds a secret or a value the client sent.
    pub message: String,
}

impl ErrorBody {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ErrorBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl error::Error for ErrorBody {}

/// Codes that come from the protocol itself, before or beside any service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "message.ts"))]
pub enum ErrorCode {
    /// Handshake: the token is missing or wrong.
    Unauthorized,
    /// Handshake: the client speaks another protocol version.
    ProtocolMismatch,
    /// Handshake: this socket does not serve that kind of client.
    ClientKindRefused,
    /// Handshake: the token was right and the rest was not a `Hello`.
    BadHello,
    UnknownMethod,
    BadParams,
    /// The result does not fit in one frame.
    ResponseTooLarge,
    /// A fault in the engine. Its log says more.
    Internal,
}

impl From<ErrorCode> for String {
    fn from(code: ErrorCode) -> Self {
        let code = match code {
            ErrorCode::Unauthorized => "unauthorized",
            ErrorCode::ProtocolMismatch => "protocol_mismatch",
            ErrorCode::ClientKindRefused => "client_kind_refused",
            ErrorCode::BadHello => "bad_hello",
            ErrorCode::UnknownMethod => "unknown_method",
            ErrorCode::BadParams => "bad_params",
            ErrorCode::ResponseTooLarge => "response_too_large",
            ErrorCode::Internal => "internal",
        };
        code.to_owned()
    }
}

/// Parameters of a subscription. The engine first replays every event of the
/// topic after `since_seq`, then sends new ones as they happen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "message.ts"))]
pub struct Subscribe {
    pub topic: String,
    /// The last sequence number the client has seen. 0 replays everything.
    pub since_seq: u64,
}

/// A message the engine sends without being asked. It has no `id`, which is
/// how a client tells it from a [`Response`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "push", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "message.ts"))]
pub enum Push {
    /// An entry of the event log. Replayed by `since_seq`.
    Event {
        topic: String,
        seq: u64,
        kind: String,
        #[cfg_attr(test, ts(type = "unknown"))]
        payload: Value,
    },
    /// Something that is not in the event log and is never replayed.
    Live {
        topic: String,
        kind: String,
        #[cfg_attr(test, ts(type = "unknown"))]
        payload: Value,
    },
    /// The client read too slowly and messages were dropped. It must fetch the
    /// topic's state again and subscribe from the sequence number it gets.
    ResyncRequired { topic: String },
}

/// For methods without parameters or without a result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "message.ts"))]
pub struct Empty {}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::json;

    use super::*;

    fn assert_wire<T: Serialize + DeserializeOwned + PartialEq + fmt::Debug>(it: T, wire: Value) {
        assert_eq!(serde_json::to_value(&it).expect("serialize"), wire);
        assert_eq!(serde_json::from_value::<T>(wire).expect("parse"), it);
    }

    #[test]
    fn wire_shapes() {
        assert_wire(
            Request {
                id: 1,
                method: "engine.ping".to_owned(),
                params: json!({}),
            },
            json!({"id": 1, "method": "engine.ping", "params": {}}),
        );
        let response = |outcome| Response { id: 1, outcome };
        assert_wire(
            response(Outcome::Result(json!([1]))),
            json!({"id": 1, "result": [1]}),
        );
        assert_wire(
            response(Outcome::Error(ErrorBody::new(ErrorCode::BadParams, "no"))),
            json!({"id": 1, "error": {"code": "bad_params", "message": "no"}}),
        );
        assert_wire(
            Subscribe {
                topic: "workspace".to_owned(),
                since_seq: 41,
            },
            json!({"topic": "workspace", "since_seq": 41}),
        );
        assert_wire(
            Push::Event {
                topic: "workspace".to_owned(),
                seq: 42,
                kind: "session.created".to_owned(),
                payload: json!({"id": "x"}),
            },
            json!({
                "push": "event",
                "topic": "workspace",
                "seq": 42,
                "kind": "session.created",
                "payload": {"id": "x"},
            }),
        );
        assert_wire(
            Push::ResyncRequired {
                topic: "workspace".to_owned(),
            },
            json!({"push": "resync_required", "topic": "workspace"}),
        );
    }

    #[test]
    fn params_may_be_left_out() {
        let request: Request = serde_json::from_str(r#"{"id":1,"method":"m"}"#).expect("parse");
        assert_eq!(request.params, Value::Null);
    }

    #[test]
    fn codes_match_their_wire_names() {
        for code in [
            ErrorCode::Unauthorized,
            ErrorCode::ProtocolMismatch,
            ErrorCode::ClientKindRefused,
            ErrorCode::BadHello,
            ErrorCode::UnknownMethod,
            ErrorCode::BadParams,
            ErrorCode::ResponseTooLarge,
            ErrorCode::Internal,
        ] {
            let wire = serde_json::to_value(code).expect("serialize");
            assert_eq!(wire, String::from(code));
        }
    }
}
