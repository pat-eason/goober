//! Reading what the token endpoint answers, to a first exchange and to a
//! renewal.
//!
//! What can be a token becomes a [`Secret`] while it is read, so it is
//! overwritten whatever is wrong with the rest of the answer.

use std::fmt;

use goober_secrets::Secret;
use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, de};

use crate::error::{AuthError, shown_code};

/// Tokens that came, and what was said about them. The id token and the scope
/// are for the caller to miss: only a first exchange has to bring them.
pub(crate) struct Tokens {
    pub(crate) access_token: Secret,
    pub(crate) refresh_token: Secret,
    pub(crate) id_token: Option<Secret>,
    /// Seconds.
    pub(crate) expires_in: u64,
    pub(crate) scope: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default, deserialize_with = "secret")]
    access_token: Option<Secret>,
    #[serde(default, deserialize_with = "secret")]
    refresh_token: Option<Secret>,
    #[serde(default, deserialize_with = "secret")]
    id_token: Option<Secret>,
    token_type: Option<String>,
    expires_in: Option<u64>,
    scope: Option<String>,
}

impl Tokens {
    pub(crate) fn read(body: &[u8]) -> Result<Self, AuthError> {
        let answer: Answer = serde_json::from_slice(body).map_err(|_| AuthError::Malformed)?;
        let bearer = answer
            .token_type
            .is_some_and(|it| it.eq_ignore_ascii_case("bearer"));
        Ok(Self {
            access_token: usable(answer.access_token)?,
            refresh_token: usable(answer.refresh_token)?,
            id_token: answer.id_token,
            expires_in: answer
                .expires_in
                .filter(|_| bearer)
                .ok_or(AuthError::Malformed)?,
            scope: answer.scope,
        })
    }
}

/// A token is letters, digits and signs that can go into a header.
pub(crate) fn usable(token: Option<Secret>) -> Result<Secret, AuthError> {
    token
        .filter(|it| !it.expose().is_empty() && it.expose().bytes().all(|b| b.is_ascii_graphic()))
        .ok_or(AuthError::Malformed)
}

/// The code in an answer that refuses, checked: "unknown" when there is none.
/// It is in `error` by itself (RFC 6749) or in `error.code`, as in OpenAI's API.
pub(crate) fn error_code(body: &[u8]) -> String {
    #[derive(Deserialize)]
    struct Refusal {
        #[serde(default, deserialize_with = "code")]
        error: Option<Secret>,
    }
    let refusal: Option<Refusal> = serde_json::from_slice(body).ok();
    let code = refusal.and_then(|it| it.error);
    shown_code(code.as_ref().map_or("", Secret::expose))
}

/// A text that is overwritten when it is dropped.
pub(crate) fn secret<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Secret>, D::Error> {
    Ok(Option::<String>::deserialize(from)?.map(Secret::new))
}

/// Kept as a secret until it is checked: an answer can repeat the request.
fn code<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Secret>, D::Error> {
    struct Code;

    impl<'de> Visitor<'de> for Code {
        type Value = Option<Secret>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an error")
        }

        fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
            Ok(Some(Secret::new(text.to_owned())))
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut code = None;
            while let Some(name) = map.next_key::<String>()? {
                match name.as_str() {
                    "code" => code = map.next_value::<Option<String>>()?.map(Secret::new),
                    _ => drop(map.next_value::<IgnoredAny>()?),
                }
            }
            Ok(code)
        }
    }

    from.deserialize_any(Code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_or_refused_as_a_whole() {
        let whole = br#"{"access_token":"a","refresh_token":"r","token_type":"bearer","expires_in":3600,"more":{}}"#;
        let tokens = Tokens::read(whole).expect("read");
        assert_eq!(tokens.access_token.expose(), "a");
        assert_eq!(tokens.refresh_token.expose(), "r");
        assert_eq!(tokens.expires_in, 3600);
        assert!(tokens.id_token.is_none() && tokens.scope.is_none());
        for odd in [
            "",
            "not json",
            "[]",
            r#"{"access_token":"a","token_type":"Bearer","expires_in":1}"#,
            r#"{"access_token":"","refresh_token":"r","token_type":"Bearer","expires_in":1}"#,
            r#"{"access_token":"a","refresh_token":"r r","token_type":"Bearer","expires_in":1}"#,
            r#"{"access_token":"a","refresh_token":"r\n","token_type":"Bearer","expires_in":1}"#,
            r#"{"access_token":"a","refresh_token":7,"token_type":"Bearer","expires_in":1}"#,
            r#"{"access_token":"a","refresh_token":"r","token_type":"mac","expires_in":1}"#,
            r#"{"access_token":"a","refresh_token":"r","expires_in":1}"#,
            r#"{"access_token":"a","refresh_token":"r","token_type":"Bearer"}"#,
            r#"{"access_token":"a","refresh_token":"r","token_type":"Bearer","expires_in":-1}"#,
        ] {
            assert_eq!(
                Tokens::read(odd.as_bytes()).err(),
                Some(AuthError::Malformed),
                "{odd}"
            );
        }
    }

    #[test]
    fn a_code_is_found_in_both_places_and_checked() {
        for (body, code) in [
            (r#"{"error":"invalid_grant"}"#, "invalid_grant"),
            (
                r#"{"error":{"message":"x","code":"refresh_token_reused"}}"#,
                "refresh_token_reused",
            ),
            (r#"{"error":{"code":null}}"#, "unknown"),
            (r#"{"error":{"code":"Not Plain"}}"#, "unknown"),
            (r#"{"error":"token=abc"}"#, "unknown"),
            (r#"{"error":null}"#, "unknown"),
            (r#"{"error":[1]}"#, "unknown"),
            ("{}", "unknown"),
            ("not json", "unknown"),
            ("", "unknown"),
        ] {
            assert_eq!(error_code(body.as_bytes()), code, "{body}");
        }
    }
}
