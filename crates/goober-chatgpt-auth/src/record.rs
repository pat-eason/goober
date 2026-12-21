//! What a sign-in leaves in the Keychain, and nowhere else.
//!
//! Two entries, in the Keychain service of the data directory:
//!
//! - [`HOST_ID`]: the `ext_agent_host_id`, `urn:uuid:` and a random UUID. Made
//!   once for a data directory and kept, as OpenAI's pages ask. It is made from
//!   nothing about the Mac or the user. It is not a credential, and is kept here
//!   anyway, so that no file, log or row holds it.
//! - [`ACCOUNT`]: the issued client id, the account's subject and name, and the
//!   token set, as one JSON text. It is written once, after every check of the
//!   sign-in passed, so the client id is never kept without its tokens.

use goober_secrets::{Secret, SecretError, SecretStore};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// The name of the entry with the host id.
pub const HOST_ID: &str = "chatgpt.host_id";

/// The name of the entry with the account and its tokens.
pub const ACCOUNT: &str = "chatgpt.account";

/// The longest name of an account that is shown, in characters.
pub const MAX_LABEL: usize = 64;

/// A signed-in account. The tokens are [`Secret`]s; the rest says whose they are.
pub struct Account {
    pub client_id: String,
    pub subject: String,
    /// What the app shows: the account's name, or else its email, with hidden
    /// characters written out and cut to [`MAX_LABEL`].
    pub label: Option<String>,
    pub access_token: Secret,
    pub refresh_token: Secret,
    pub id_token: Secret,
    /// Seconds since 1970.
    pub expires_at: u64,
    pub scope: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account { .. }")
    }
}

/// What is shown and compared, without tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub client_id: String,
    pub subject: String,
    pub label: Option<String>,
}

#[derive(Serialize)]
struct Written<'a> {
    client_id: &'a str,
    subject: &'a str,
    label: Option<&'a str>,
    access_token: &'a str,
    refresh_token: &'a str,
    id_token: &'a str,
    expires_at: u64,
    scope: &'a str,
}

#[derive(Deserialize)]
struct Read {
    client_id: String,
    subject: String,
    label: Option<String>,
}

impl Account {
    /// Write it to the store, replacing what was there.
    pub fn store(&self, store: &dyn SecretStore) -> Result<(), SecretError> {
        let written = Written {
            client_id: &self.client_id,
            subject: &self.subject,
            label: self.label.as_deref(),
            access_token: self.access_token.expose(),
            refresh_token: self.refresh_token.expose(),
            id_token: self.id_token.expose(),
            expires_at: self.expires_at,
            scope: &self.scope,
        };
        let text = serde_json::to_string(&written).map_err(|_| SecretError::NotText)?;
        store.set(ACCOUNT, &Secret::new(text))
    }

    pub fn known(&self) -> Known {
        Known {
            client_id: self.client_id.clone(),
            subject: self.subject.clone(),
            label: self.label.clone(),
        }
    }
}

/// The account in the store, without its tokens. None when there is none, or
/// when what is there cannot be read.
pub fn known(store: &dyn SecretStore) -> Result<Option<Known>, SecretError> {
    let Some(text) = store.get(ACCOUNT)? else {
        return Ok(None);
    };
    let read: Option<Read> = serde_json::from_str(text.expose()).ok();
    Ok(read.map(|read| Known {
        client_id: read.client_id,
        subject: read.subject,
        label: read.label,
    }))
}

/// The host id, made and stored the first time.
pub fn host_id(store: &dyn SecretStore) -> Result<Secret, SecretError> {
    if let Some(id) = store.get(HOST_ID)?
        && is_host_id(id.expose())
    {
        return Ok(id);
    }
    let id = new_host_id();
    store.set(HOST_ID, &id)?;
    Ok(id)
}

/// `urn:uuid:` and a version 4 UUID.
fn new_host_id() -> Secret {
    let mut bytes = Zeroizing::new([0_u8; 16]);
    getrandom::fill(bytes.as_mut()).expect("the operating system provides randomness");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Secret::new(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn is_host_id(text: &str) -> bool {
    let Some(uuid) = text.strip_prefix("urn:uuid:") else {
        return false;
    };
    uuid.len() == 36
        && uuid.char_indices().all(|(at, it)| match at {
            8 | 13 | 18 | 23 => it == '-',
            _ => it.is_ascii_hexdigit() && !it.is_ascii_uppercase(),
        })
}

/// The name that the app shows for an account: inert, hidden characters written
/// out, at most [`MAX_LABEL`] characters.
pub fn label(name: Option<&str>, email: Option<&str>) -> Option<String> {
    let text = [name, email]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|it| !it.is_empty())?;
    let shown = goober_text::visible(text, "");
    Some(shown.chars().take(MAX_LABEL).collect())
}

#[cfg(test)]
mod tests {
    use goober_secrets::MemoryStore;

    use super::*;

    #[test]
    fn the_host_id_is_made_once_and_kept() {
        let store = MemoryStore::new();
        let first = host_id(&store).expect("made");
        assert!(is_host_id(first.expose()), "{}", first.expose());
        let again = host_id(&store).expect("read");
        assert_eq!(first.expose(), again.expose());
        assert_ne!(new_host_id().expose(), new_host_id().expose());
        // Something else under its name is replaced.
        store
            .set(HOST_ID, &Secret::new("x".to_owned()))
            .expect("set");
        assert!(is_host_id(host_id(&store).expect("made").expose()));
    }

    #[test]
    fn labels_are_inert_and_cut() {
        assert_eq!(
            label(Some("Ada"), Some("a@example.invalid")).as_deref(),
            Some("Ada")
        );
        assert_eq!(
            label(None, Some("a@example.invalid")).as_deref(),
            Some("a@example.invalid")
        );
        assert_eq!(label(Some("  "), None), None);
        assert_eq!(
            label(Some("a\u{202E}b"), None).as_deref(),
            Some("a<U+202E>b")
        );
        assert_eq!(
            label(Some(&"x".repeat(100)), None)
                .expect("cut")
                .chars()
                .count(),
            MAX_LABEL
        );
        assert_eq!(label(Some("<b>x</b>"), None).as_deref(), Some("<b>x</b>"));
    }
}
