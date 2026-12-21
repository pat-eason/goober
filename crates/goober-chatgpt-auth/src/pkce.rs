//! The values of one attempt, and the address that starts it.
//!
//! `state`, `nonce` and the PKCE verifier are 256 random bits each, made for one
//! attempt and never again. They live in memory as [`Secret`]s, and the address
//! that carries `state` and `nonce` is one too.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use goober_secrets::Secret;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::addresses::{AGENT_NAME, CALLBACK_PATH, Endpoints, REGISTER_CLIENT, RESOURCE, SCOPES};

/// Bytes of randomness in each value.
const RANDOM_BYTES: usize = 32;

/// The secrets of one attempt.
pub(crate) struct Attempt {
    pub(crate) state: Secret,
    pub(crate) nonce: Secret,
    pub(crate) verifier: Secret,
}

impl Attempt {
    pub(crate) fn new() -> Self {
        Self {
            state: random(),
            nonce: random(),
            verifier: random(),
        }
    }

    /// The S256 challenge of the verifier.
    pub(crate) fn challenge(&self) -> String {
        challenge(self.verifier.expose())
    }
}

/// 32 random bytes as base64url without padding: 43 characters.
pub(crate) fn random() -> Secret {
    let mut bytes = Zeroizing::new([0_u8; RANDOM_BYTES]);
    getrandom::fill(bytes.as_mut()).expect("the operating system provides randomness");
    Secret::new(URL_SAFE_NO_PAD.encode(bytes.as_ref()))
}

/// RFC 7636: base64url of SHA-256 of the verifier, without padding.
pub(crate) fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// The address of the callback on this port.
pub(crate) fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}{CALLBACK_PATH}")
}

/// Who signs in: a first sign-in registers Goober, a later one names the client
/// that OpenAI issued then.
pub(crate) enum Client<'a> {
    Register,
    Issued(&'a str),
}

/// The address that the browser opens.
pub(crate) fn authorize_address(
    endpoints: &Endpoints,
    attempt: &Attempt,
    client: &Client<'_>,
    host_id: &str,
    port: u16,
) -> Secret {
    let challenge = attempt.challenge();
    let redirect = redirect_uri(port);
    let scope = SCOPES.join(" ");
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query
        .append_pair("response_type", "code")
        .append_pair(
            "client_id",
            match client {
                Client::Register => REGISTER_CLIENT,
                Client::Issued(id) => id,
            },
        )
        .append_pair("redirect_uri", &redirect)
        .append_pair("scope", &scope)
        .append_pair("resource", RESOURCE)
        .append_pair("state", attempt.state.expose())
        .append_pair("nonce", attempt.nonce.expose())
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("ext_agent_host_id", host_id);
    // Only when registering, as the pages say.
    if let Client::Register = client {
        query.append_pair("agent_name_hint", AGENT_NAME);
    }
    let query = Zeroizing::new(query.finish());
    let mut address = String::with_capacity(endpoints.authorize().len() + 1 + query.len());
    address.push_str(endpoints.authorize());
    address.push('?');
    address.push_str(&query);
    Secret::new(address)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn values_are_new_each_time_and_long_enough() {
        let one = Attempt::new();
        let two = Attempt::new();
        for value in [&one.state, &one.nonce, &one.verifier] {
            assert_eq!(value.expose().len(), 43);
            assert!(
                value
                    .expose()
                    .bytes()
                    .all(|it| it.is_ascii_alphanumeric() || it == b'-' || it == b'_')
            );
        }
        assert_ne!(one.state.expose(), two.state.expose());
        assert_ne!(one.state.expose(), one.nonce.expose());
        assert_ne!(one.nonce.expose(), one.verifier.expose());
    }

    #[test]
    fn challenge_is_rfc_7636() {
        // SHA-256 of "abc" is the test vector of FIPS 180-2,
        // ba7816bf…f20015ad, here in base64url without padding.
        assert_eq!(
            challenge("abc"),
            "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0"
        );
    }

    fn query(address: &Secret) -> BTreeMap<String, String> {
        let (_, query) = address.expose().split_once('?').expect("a query");
        url::form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect()
    }

    #[test]
    fn a_first_sign_in_registers() {
        let attempt = Attempt::new();
        let address = authorize_address(
            &Endpoints::openai(),
            &attempt,
            &Client::Register,
            "urn:uuid:00000000-0000-4000-8000-000000000000",
            49152,
        );
        assert!(
            address
                .expose()
                .starts_with("https://auth.openai.com/api/accounts/authorize?")
        );
        let query = query(&address);
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["client_id"], "dynamic_agent_client");
        assert_eq!(
            query["redirect_uri"],
            "http://127.0.0.1:49152/auth/callback"
        );
        assert_eq!(
            query["scope"],
            "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"
        );
        assert_eq!(query["resource"], "https://api.openai.com/v1");
        assert_eq!(query["state"], attempt.state.expose());
        assert_eq!(query["nonce"], attempt.nonce.expose());
        assert_eq!(query["code_challenge"], attempt.challenge());
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["agent_name_hint"], "Goober");
        assert!(!query.contains_key("code_verifier"));
        assert!(!address.expose().contains(attempt.verifier.expose()));
    }

    #[test]
    fn a_later_sign_in_names_its_client() {
        let attempt = Attempt::new();
        let address = authorize_address(
            &Endpoints::openai(),
            &attempt,
            &Client::Issued("oaiapp_example"),
            "urn:uuid:00000000-0000-4000-8000-000000000000",
            50000,
        );
        let query = query(&address);
        assert_eq!(query["client_id"], "oaiapp_example");
        assert!(!query.contains_key("agent_name_hint"));
    }
}
