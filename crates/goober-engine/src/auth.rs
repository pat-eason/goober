//! The session token, and what a `Hello` must say to be let in.

use std::io;

use goober_protocol::handshake::{Channel, ClientKind, PROTOCOL_VERSION, Token};
use goober_protocol::message::{ErrorBody, ErrorCode};
use serde::Deserialize;
use serde_json::Value;
use subtle::ConstantTimeEq;

/// A new token: 32 random bytes as 64 hexadecimal digits.
pub(crate) fn new_token() -> io::Result<Token> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    let digits = bytes.iter().map(|byte| format!("{byte:02x}"));
    Ok(Token::new(digits.collect::<String>()))
}

/// The parts of a `Hello`, loosely typed so that each can be judged in turn and
/// a client of another version still gets a useful answer.
///
/// This has no `Debug` and its parse errors are dropped, because either could
/// print what the client sent.
#[derive(Deserialize)]
struct Claims {
    token: Token,
    #[serde(default)]
    protocol: Value,
    #[serde(default)]
    client_kind: Value,
    #[serde(default)]
    channel: Value,
    #[serde(default)]
    binding: Value,
}

/// What the app wants a connection for.
#[derive(Debug, Clone)]
pub(crate) struct Purpose {
    pub(crate) channel: Channel,
    /// Not checked here: only [`Streams`](crate::services::terminal::Streams)
    /// knows which are good.
    pub(crate) binding: Option<Token>,
}

/// Judge the first frame of a connection, and say what the app wants it for.
///
/// The token comes first. Until it is right the answer is the same whatever
/// else is wrong, so a stranger learns nothing about the engine.
pub(crate) fn authenticate(hello: &[u8], token: &Token) -> Result<Purpose, ErrorBody> {
    let claims = serde_json::from_slice::<Claims>(hello)
        .ok()
        .filter(|claims| same(&claims.token, token))
        .ok_or_else(|| ErrorBody::new(ErrorCode::Unauthorized, "the token is missing or wrong"))?;

    if serde_json::from_value(claims.protocol).ok() != Some(PROTOCOL_VERSION) {
        return Err(ErrorBody::new(
            ErrorCode::ProtocolMismatch,
            format!("this engine speaks protocol {PROTOCOL_VERSION} and nothing else"),
        ));
    }
    if serde_json::from_value(claims.client_kind).ok() != Some(ClientKind::App) {
        return Err(ErrorBody::new(
            ErrorCode::ClientKindRefused,
            "this socket serves the app and nothing else",
        ));
    }
    let channel = serde_json::from_value(claims.channel).map_err(|_| {
        ErrorBody::new(
            ErrorCode::BadHello,
            "channel must be \"control\" or \"stream\"",
        )
    })?;
    Ok(Purpose {
        channel,
        binding: serde_json::from_value(claims.binding).ok(),
    })
}

/// Takes the same time wherever the first difference is. The length of a token
/// is no secret.
fn same(a: &Token, b: &Token) -> bool {
    a.expose().as_bytes().ct_eq(b.expose().as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn refusal(hello: &Value, token: &Token) -> String {
        let refused = authenticate(hello.to_string().as_bytes(), token);
        refused.expect_err("refused").code
    }

    fn hello(token: &Token) -> Value {
        json!({
            "protocol": PROTOCOL_VERSION,
            "client_kind": "app",
            "channel": "control",
            "token": token,
        })
    }

    #[test]
    fn auth_tokens_are_random_hex() {
        let (a, b) = (new_token().expect("token"), new_token().expect("token"));
        assert_eq!(a.expose().len(), 64);
        assert!(a.expose().bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(a.expose(), b.expose());
    }

    #[test]
    fn auth_right_token() {
        let token = new_token().expect("token");
        let mut hello = hello(&token);
        let purpose = authenticate(hello.to_string().as_bytes(), &token).expect("let in");
        assert_eq!(purpose.channel, Channel::Control);
        assert!(purpose.binding.is_none());

        hello["channel"] = json!("stream");
        for (said, binding) in [(json!("word"), Some("word")), (json!(1), None)] {
            hello["binding"] = said;
            let purpose = authenticate(hello.to_string().as_bytes(), &token).expect("let in");
            assert_eq!(purpose.channel, Channel::Stream);
            assert_eq!(purpose.binding.as_ref().map(Token::expose), binding);
        }
    }

    #[test]
    fn auth_wrong_tokens() {
        let token = new_token().expect("token");
        let digits = token.expose();
        let mut other_end = digits.to_owned();
        let last = other_end.pop().expect("a digit");
        other_end.push(if last == '0' { '1' } else { '0' });
        for wrong in [
            json!(""),
            json!(digits[..63]),
            json!(format!("{digits}0")),
            json!(digits.to_uppercase() + " "),
            json!(other_end),
            json!(new_token().expect("token")),
            json!(null),
            json!([digits]),
            json!(0),
        ] {
            let mut hello = hello(&token);
            hello["token"] = wrong.clone();
            assert_eq!(refusal(&hello, &token), "unauthorized", "{wrong}");
        }
    }

    /// Whatever else is wrong with it, a `Hello` without the token gets one and
    /// the same answer.
    #[test]
    fn auth_says_nothing_without_the_token() {
        let token = new_token().expect("token");
        let wrong = new_token().expect("token");
        let mut answers = vec![authenticate(hello(&wrong).to_string().as_bytes(), &token)];
        for field in ["protocol", "client_kind", "channel", "token"] {
            let mut hello = hello(&wrong);
            hello[field] = json!({"not": "right"});
            answers.push(authenticate(hello.to_string().as_bytes(), &token));
        }
        for garbage in [&b""[..], b"{", b"null", b"[]", b"\xff\xfe", b"{}"] {
            answers.push(authenticate(garbage, &token));
        }
        let first = answers[0].clone().expect_err("refused");
        for answer in answers {
            assert_eq!(answer.expect_err("refused"), first);
        }
    }

    #[test]
    fn auth_protocol_mismatch() {
        let token = new_token().expect("token");
        let version = PROTOCOL_VERSION;
        for other in [
            json!({"major": version.major, "minor": version.minor + 1}),
            json!({"major": version.major + 1, "minor": version.minor}),
            json!({"major": version.major}),
            json!("0.1"),
            json!(null),
        ] {
            let mut hello = hello(&token);
            hello["protocol"] = other.clone();
            assert_eq!(refusal(&hello, &token), "protocol_mismatch", "{other}");
        }
    }

    #[test]
    fn auth_channel_must_be_known() {
        let token = new_token().expect("token");
        let mut hello = hello(&token);
        hello["channel"] = json!("other");
        assert_eq!(refusal(&hello, &token), "bad_hello");
    }

    #[test]
    fn origin_enforced_for_every_other_client_kind() {
        let token = new_token().expect("token");
        for kind in [
            json!("mcp"),
            json!("hook"),
            json!("App"),
            json!("app "),
            json!(""),
            json!(null),
            json!(["app"]),
            json!({"app": null, "mcp": null}),
        ] {
            let mut hello = hello(&token);
            hello["client_kind"] = kind.clone();
            assert_eq!(refusal(&hello, &token), "client_kind_refused", "{kind}");
        }
        let mut missing = hello(&token);
        missing
            .as_object_mut()
            .expect("object")
            .remove("client_kind");
        assert_eq!(refusal(&missing, &token), "client_kind_refused");
    }
}
