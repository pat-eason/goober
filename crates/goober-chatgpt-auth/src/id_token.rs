//! Who signed in: the checks of the id token.
//!
//! The id token says whose account the tokens are for. It is believed only when
//! all of this holds:
//!
//! - its algorithm is on [`ALGORITHMS`], which has RS256 alone (OpenAI's OpenID
//!   configuration names only that one), so `none` and HMAC never pass;
//! - it is signed by a key from OpenAI's key set, chosen by `kid`;
//! - its issuer is OpenAI's, exactly;
//! - its audience is the client id that this sign-in used, and nothing else;
//! - its `nonce` is this attempt's;
//! - it was issued no later than a minute from now and has not expired;
//! - it names a subject.
//!
//! A header with `crit` is refused, because no extension is understood.

use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use goober_secrets::Secret;
use serde::Deserialize;
use serde_json::Value;
use subtle::ConstantTimeEq;

use crate::error::IdTokenError;

/// The algorithms that are accepted.
pub const ALGORITHMS: [&str; 1] = ["RS256"];

/// How far clocks may differ, in seconds.
pub const LEEWAY: u64 = 60;

/// The longest id token that is read.
const MAX_TOKEN: usize = 16 * 1024;

/// The most keys in a key set that are looked at.
const MAX_KEYS: usize = 32;

/// What this sign-in expects.
pub(crate) struct Expected<'a> {
    pub(crate) issuer: &'a str,
    pub(crate) audience: &'a str,
    pub(crate) nonce: &'a Secret,
    /// Seconds since 1970.
    pub(crate) now: u64,
}

/// Who it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Identity {
    pub(crate) subject: String,
    pub(crate) name: Option<String>,
    pub(crate) email: Option<String>,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
    crit: Option<Value>,
}

#[derive(Deserialize)]
struct Claims {
    iss: Option<String>,
    aud: Option<Value>,
    exp: Option<u64>,
    iat: Option<u64>,
    nbf: Option<u64>,
    nonce: Option<String>,
    sub: Option<String>,
    name: Option<String>,
    email: Option<String>,
}

#[derive(Deserialize)]
struct KeySet {
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Key {
    kty: Option<String>,
    kid: Option<String>,
    #[serde(rename = "use")]
    usage: Option<String>,
    alg: Option<String>,
    n: Option<String>,
    e: Option<String>,
}

/// Seconds since 1970, now. What the times of an [`Account`](crate::Account)
/// are held against.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |it| it.as_secs())
}

/// Check `token` against the key set `keys` (JSON) and what is expected.
pub(crate) fn verify(
    token: &Secret,
    keys: &[u8],
    expected: &Expected<'_>,
) -> Result<Identity, IdTokenError> {
    use IdTokenError as E;
    let token = token.expose();
    if token.len() > MAX_TOKEN {
        return Err(E::Malformed);
    }
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(E::Malformed);
    };
    let signed = &token[..header.len() + 1 + payload.len()];
    let header: Header = decode_json(header)?;
    if !ALGORITHMS.contains(&header.alg.as_str()) {
        return Err(E::Algorithm);
    }
    if header.crit.is_some() {
        return Err(E::Malformed);
    }
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| E::Malformed)?;
    let kid = header.kid.ok_or(E::Key)?;
    let key = find_key(keys, &kid)?;
    key.verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &signature)
        .map_err(|_| E::Signature)?;

    let claims: Claims = decode_json(payload)?;
    if claims.iss.as_deref() != Some(expected.issuer) {
        return Err(E::Issuer);
    }
    let audience_fits = match &claims.aud {
        Some(Value::String(aud)) => aud == expected.audience,
        Some(Value::Array(all)) => all.len() == 1 && all[0].as_str() == Some(expected.audience),
        _ => false,
    };
    if !audience_fits {
        return Err(E::Audience);
    }
    let nonce_fits = claims.nonce.as_deref().is_some_and(|nonce| {
        bool::from(nonce.as_bytes().ct_eq(expected.nonce.expose().as_bytes()))
    });
    if !nonce_fits {
        return Err(E::Nonce);
    }
    let exp = claims.exp.ok_or(E::Expired)?;
    if exp.saturating_add(LEEWAY) <= expected.now {
        return Err(E::Expired);
    }
    let iat = claims.iat.ok_or(E::NotYet)?;
    let latest = expected.now.saturating_add(LEEWAY);
    if iat > latest || claims.nbf.is_some_and(|nbf| nbf > latest) {
        return Err(E::NotYet);
    }
    let subject = claims.sub.filter(|it| !it.is_empty() && it.len() <= 255);
    Ok(Identity {
        subject: subject.ok_or(E::Subject)?,
        name: claims.name,
        email: claims.email,
    })
}

fn decode_json<T: for<'de> Deserialize<'de>>(part: &str) -> Result<T, IdTokenError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(part)
        .map_err(|_| IdTokenError::Malformed)?;
    serde_json::from_slice(&bytes).map_err(|_| IdTokenError::Malformed)
}

/// The RSA key with this `kid` in the key set.
fn find_key(keys: &[u8], kid: &str) -> Result<RsaPublicKeyComponents<Vec<u8>>, IdTokenError> {
    let set: KeySet = serde_json::from_slice(keys).map_err(|_| IdTokenError::Key)?;
    let mut matching = set
        .keys
        .into_iter()
        .take(MAX_KEYS)
        .filter(|key| key.kid.as_deref() == Some(kid));
    let key = matching.next().ok_or(IdTokenError::Key)?;
    // Two keys with one name: which one is meant cannot be known.
    if matching.next().is_some()
        || key.kty.as_deref() != Some("RSA")
        || key.usage.as_deref().is_some_and(|it| it != "sig")
        || key
            .alg
            .as_deref()
            .is_some_and(|it| !ALGORITHMS.contains(&it))
    {
        return Err(IdTokenError::Key);
    }
    let number = |text: Option<String>| -> Result<Vec<u8>, IdTokenError> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text.ok_or(IdTokenError::Key)?)
            .map_err(|_| IdTokenError::Key)?;
        let start = bytes
            .iter()
            .position(|it| *it != 0)
            .ok_or(IdTokenError::Key)?;
        Ok(bytes[start..].to_vec())
    };
    Ok(RsaPublicKeyComponents {
        n: number(key.n)?,
        e: number(key.e)?,
    })
}

/// Signing for tests: a key pair, its key set, and tokens signed with it.
#[cfg(any(test, feature = "stub"))]
pub mod testing {
    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::rsa::KeySize;
    use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use serde_json::{Value, json};

    /// A key that a test signs with.
    pub struct Signer {
        pair: RsaKeyPair,
        pub kid: String,
    }

    impl Signer {
        pub fn new(kid: &str) -> Self {
            Self {
                pair: RsaKeyPair::generate(KeySize::Rsa2048).expect("a key"),
                kid: kid.to_owned(),
            }
        }

        /// The key set with this key in it.
        pub fn key_set(&self) -> Value {
            // RSAPublicKey in DER: a sequence of the modulus and the exponent.
            let der = self.pair.public_key().as_ref();
            let (sequence, _) = element(der, 0x30);
            let (n, rest) = element(sequence, 0x02);
            let (e, _) = element(rest, 0x02);
            let strip = |it: &[u8]| it[it.iter().position(|b| *b != 0).unwrap_or(0)..].to_vec();
            json!({"keys": [{
                "kty": "RSA",
                "use": "sig",
                "alg": "RS256",
                "kid": self.kid,
                "n": URL_SAFE_NO_PAD.encode(strip(n)),
                "e": URL_SAFE_NO_PAD.encode(strip(e)),
            }]})
        }

        /// A token with this header and these claims, signed with RS256
        /// whatever the header says.
        pub fn sign(&self, header: &Value, claims: &Value) -> String {
            let encode = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
            let signed = format!("{}.{}", encode(header), encode(claims));
            let mut signature = vec![0; self.pair.public_modulus_len()];
            self.pair
                .sign(
                    &RSA_PKCS1_SHA256,
                    &SystemRandom::new(),
                    signed.as_bytes(),
                    &mut signature,
                )
                .expect("signs");
            format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature))
        }

        /// The usual header.
        pub fn header(&self) -> Value {
            json!({"alg": "RS256", "typ": "JWT", "kid": self.kid})
        }
    }

    /// One DER element with this tag: its content and what follows it.
    fn element(der: &[u8], tag: u8) -> (&[u8], &[u8]) {
        assert_eq!(der[0], tag, "a DER element");
        let (length, start) = match der[1] {
            short if short < 0x80 => (usize::from(short), 2),
            long => {
                let count = usize::from(long & 0x7f);
                let length = der[2..2 + count]
                    .iter()
                    .fold(0, |sum, byte| (sum << 8) | usize::from(*byte));
                (length, 2 + count)
            }
        };
        (&der[start..start + length], &der[start + length..])
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::testing::Signer;
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const ISSUER: &str = "https://auth.openai.com";
    const CLIENT: &str = "oaiapp_example";

    fn nonce() -> Secret {
        Secret::new("n".repeat(43))
    }

    fn claims() -> Value {
        json!({
            "iss": ISSUER,
            "aud": CLIENT,
            "sub": "user-example",
            "nonce": "n".repeat(43),
            "iat": NOW - 5,
            "exp": NOW + 3600,
            "name": "Example Person",
            "email": "person@example.invalid",
        })
    }

    fn check(signer: &Signer, token: String) -> Result<Identity, IdTokenError> {
        let nonce = nonce();
        let expected = Expected {
            issuer: ISSUER,
            audience: CLIENT,
            nonce: &nonce,
            now: NOW,
        };
        verify(
            &Secret::new(token),
            signer.key_set().to_string().as_bytes(),
            &expected,
        )
    }

    fn with(change: impl FnOnce(&mut Value)) -> Value {
        let mut claims = claims();
        change(&mut claims);
        claims
    }

    #[test]
    fn a_good_token_names_the_account() {
        let signer = Signer::new("k1");
        let identity = check(&signer, signer.sign(&signer.header(), &claims())).expect("good");
        assert_eq!(identity.subject, "user-example");
        assert_eq!(identity.name.as_deref(), Some("Example Person"));
        let as_list = with(|it| it["aud"] = json!([CLIENT]));
        assert!(check(&signer, signer.sign(&signer.header(), &as_list)).is_ok());
    }

    #[test]
    fn chatgpt_identity_checked_wrong_issuer() {
        let signer = Signer::new("k1");
        for iss in [
            json!("https://auth.openai.com/"),
            json!("https://evil.example"),
            json!(null),
        ] {
            let token = signer.sign(&signer.header(), &with(|it| it["iss"] = iss));
            assert_eq!(check(&signer, token), Err(IdTokenError::Issuer));
        }
    }

    #[test]
    fn chatgpt_identity_checked_wrong_audience() {
        let signer = Signer::new("k1");
        for aud in [
            json!("oaiapp_other"),
            json!("dynamic_agent_client"),
            json!([CLIENT, "oaiapp_other"]),
            json!([]),
            json!(null),
        ] {
            let token = signer.sign(&signer.header(), &with(|it| it["aud"] = aud));
            assert_eq!(check(&signer, token), Err(IdTokenError::Audience));
        }
    }

    #[test]
    fn chatgpt_identity_checked_wrong_nonce() {
        let signer = Signer::new("k1");
        for nonce in [json!("m".repeat(43)), json!(""), json!(null)] {
            let token = signer.sign(&signer.header(), &with(|it| it["nonce"] = nonce));
            assert_eq!(check(&signer, token), Err(IdTokenError::Nonce));
        }
    }

    #[test]
    fn chatgpt_identity_checked_time() {
        let signer = Signer::new("k1");
        let expired = with(|it| it["exp"] = json!(NOW - LEEWAY));
        assert_eq!(
            check(&signer, signer.sign(&signer.header(), &expired)),
            Err(IdTokenError::Expired)
        );
        let no_exp = with(|it| {
            it.as_object_mut().expect("claims").remove("exp");
        });
        assert_eq!(
            check(&signer, signer.sign(&signer.header(), &no_exp)),
            Err(IdTokenError::Expired)
        );
        let future = with(|it| it["iat"] = json!(NOW + LEEWAY + 1));
        assert_eq!(
            check(&signer, signer.sign(&signer.header(), &future)),
            Err(IdTokenError::NotYet)
        );
        let not_before = with(|it| it["nbf"] = json!(NOW + 3000));
        assert_eq!(
            check(&signer, signer.sign(&signer.header(), &not_before)),
            Err(IdTokenError::NotYet)
        );
        let leeway = with(|it| it["exp"] = json!(NOW - LEEWAY + 1));
        assert!(check(&signer, signer.sign(&signer.header(), &leeway)).is_ok());
    }

    #[test]
    fn chatgpt_identity_checked_algorithm() {
        let signer = Signer::new("k1");
        for alg in ["none", "None", "HS256", "RS384", "PS256", "ES256", ""] {
            let header = json!({"alg": alg, "kid": "k1"});
            let token = signer.sign(&header, &claims());
            assert_eq!(check(&signer, token), Err(IdTokenError::Algorithm), "{alg}");
        }
        // An unsigned token in the form that `none` has.
        let encode = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let unsigned = format!("{}.{}.", encode(&json!({"alg": "none"})), encode(&claims()));
        assert_eq!(check(&signer, unsigned), Err(IdTokenError::Algorithm));
    }

    #[test]
    fn the_signature_and_the_key_count() {
        let signer = Signer::new("k1");
        let other = Signer::new("k1");
        // Signed by a key that is not in the set, under the same name.
        let token = other.sign(&other.header(), &claims());
        assert_eq!(check(&signer, token), Err(IdTokenError::Signature));
        // A claim changed after signing.
        let token = signer.sign(&signer.header(), &claims());
        let mut parts: Vec<String> = token.split('.').map(str::to_owned).collect();
        parts[1] = URL_SAFE_NO_PAD.encode(with(|it| it["sub"] = json!("someone-else")).to_string());
        assert_eq!(
            check(&signer, parts.join(".")),
            Err(IdTokenError::Signature)
        );
        // A name that is not in the set, or none.
        let token = signer.sign(&json!({"alg": "RS256", "kid": "k2"}), &claims());
        assert_eq!(check(&signer, token), Err(IdTokenError::Key));
        let token = signer.sign(&json!({"alg": "RS256"}), &claims());
        assert_eq!(check(&signer, token), Err(IdTokenError::Key));
        // Something it would have to understand.
        let token = signer.sign(
            &json!({"alg": "RS256", "kid": "k1", "crit": ["x"]}),
            &claims(),
        );
        assert_eq!(check(&signer, token), Err(IdTokenError::Malformed));
    }

    #[test]
    fn a_subject_is_needed() {
        let signer = Signer::new("k1");
        for sub in [json!(""), json!(null), json!("x".repeat(256))] {
            let token = signer.sign(&signer.header(), &with(|it| it["sub"] = sub));
            assert_eq!(check(&signer, token), Err(IdTokenError::Subject));
        }
    }

    #[test]
    fn malformed_tokens() {
        let signer = Signer::new("k1");
        for token in ["", "a.b", "a.b.c.d", "!!.!!.!!", &"a".repeat(MAX_TOKEN + 1)] {
            assert!(check(&signer, token.to_owned()).is_err(), "{token:.20}");
        }
    }
}
