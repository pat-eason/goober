//! The first exchange on a connection: [`Hello`], answered by [`Reply`].

use std::fmt;

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::message::ErrorBody;

/// The version this build speaks. Both sides must match exactly.
pub const PROTOCOL_VERSION: ProtocolVersion = ProtocolVersion { major: 0, minor: 1 };

/// Largest payload of a `Hello` frame. Nobody has proved anything yet when it
/// arrives, so it gets far less room than other control frames.
pub const MAX_HELLO: usize = 4 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handshake.ts"))]
pub struct ProtocolVersion {
    pub major: u16,
    pub minor: u16,
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// Who is calling. The engine's control socket accepts the app and nothing
/// else. Anything that is not the app gets a socket of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handshake.ts"))]
pub enum ClientKind {
    App,
}

/// What a connection is for. A client opens one of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handshake.ts"))]
pub enum Channel {
    /// Requests, responses and pushed messages, as JSON.
    Control,
    /// Terminal output and credit, as bytes.
    Stream,
}

/// The per-start token from `run/token`. Prints as `[redacted]`.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Token(String);

impl Token {
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// The token itself. Never log it or put it in a message.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// The first frame on a connection, from the client.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handshake.ts"))]
pub struct Hello {
    pub protocol: ProtocolVersion,
    pub client_kind: ClientKind,
    pub channel: Channel,
    #[cfg_attr(test, ts(type = "string"))]
    pub token: Token,
    /// Only for the stream channel, and needed there: what
    /// `terminal.bind_stream` answered on the control connection that this one
    /// belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "string", optional))]
    pub binding: Option<Token>,
}

/// What a connection may do. Reserved: the app is granted everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handshake.ts"))]
pub enum Scope {
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handshake.ts"))]
pub struct Welcome {
    pub protocol: ProtocolVersion,
    pub engine_version: String,
    /// The services this engine has: the part of each method name before the
    /// dot, sorted.
    pub capabilities: Vec<String>,
    pub scopes: Vec<Scope>,
}

/// The engine's answer to [`Hello`]. After an error it closes the connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "handshake.ts"))]
pub enum Reply {
    Welcome(Welcome),
    Error(ErrorBody),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_never_prints_its_token() {
        let hello = Hello {
            protocol: PROTOCOL_VERSION,
            client_kind: ClientKind::App,
            channel: Channel::Control,
            token: Token::new("canary"),
            binding: Some(Token::new("canary")),
        };
        let printed = format!("{hello:?} {hello:#?}");
        assert!(printed.contains("[redacted]"));
        assert!(!printed.contains("canary"));
    }

    #[test]
    fn wire_shapes() {
        let hello = serde_json::json!({
            "protocol": {"major": 0, "minor": 1},
            "client_kind": "app",
            "channel": "stream",
            "token": "ab",
        });
        let parsed: Hello = serde_json::from_value(hello.clone()).expect("parse");
        assert_eq!(serde_json::to_value(parsed).expect("serialize"), hello);

        let reply = Reply::Error(ErrorBody::new("unauthorized", "no"));
        assert_eq!(
            serde_json::to_value(reply).expect("serialize"),
            serde_json::json!({"error": {"code": "unauthorized", "message": "no"}})
        );
    }

    #[test]
    fn only_the_app_is_a_client_kind() {
        for kind in ["\"mcp\"", "\"hook\"", "\"App\"", "\"\"", "null", "1"] {
            assert!(serde_json::from_str::<ClientKind>(kind).is_err(), "{kind}");
        }
    }
}
