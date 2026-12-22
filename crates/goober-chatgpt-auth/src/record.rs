//! What a sign-in leaves in the Keychain, and nowhere else.
//!
//! Two entries, in the Keychain service of the data directory:
//!
//! - [`HOST_ID`]: the `ext_agent_host_id`, `urn:uuid:` and a random UUID. Made
//!   once for a data directory and kept, as OpenAI's pages ask. It is made from
//!   nothing about the Mac or the user. It is not a credential, and is kept here
//!   anyway, so that no file, log or row holds it.
//! - [`ACCOUNT`]: the issued client id, the account's subject and name, and the
//!   token set, as one JSON text. It is first written after every check of the
//!   sign-in passed, so a client id is never kept without an account.
//!
//! The account's entry has one of two forms, and [`Account::entry`] and
//! [`Ended::entry`] are the only places that write them:
//!
//! - With tokens. A refresh token in there has never been sent to be renewed.
//! - With `ended` and no tokens: whoever was signed in has to sign in again, and
//!   why. An account whose refresh token is on its way to OpenAI is written like
//!   this before the token leaves. So when Goober stops at any moment after that,
//!   the next start finds nothing that it could send a second time.

use std::mem;

use goober_secrets::{Secret, SecretError, SecretStore};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::refresh::Renewed;
use crate::tokens::{secret, usable};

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
    /// Empty while it is being renewed: a refresh token is moved out of here to
    /// be sent, so there is none left to send again.
    pub refresh_token: Secret,
    pub id_token: Secret,
    /// When these tokens came. Seconds since 1970, 0 when it is not known.
    pub obtained_at: u64,
    /// When the access token ends. Seconds since 1970.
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

/// Why somebody who was signed in has to sign in again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// It was not used for so long that OpenAI let it end.
    Lapsed,
    /// A renewal was begun, and how it ended is not known.
    Unfinished,
    /// OpenAI says that the refresh token had been used before.
    Reused,
    /// OpenAI does not accept it any more, for example because the user
    /// disconnected Goober in ChatGPT's settings.
    Disconnected,
}

impl Over {
    const ALL: [Self; 4] = [
        Self::Lapsed,
        Self::Unfinished,
        Self::Reused,
        Self::Disconnected,
    ];

    /// Stable machine-readable code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Lapsed => "lapsed",
            Self::Unfinished => "unfinished",
            Self::Reused => "reused",
            Self::Disconnected => "disconnected",
        }
    }
}

/// Somebody who was signed in and has to sign in again. No tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// None when OpenAI does not know the client any more, so that the next
    /// sign-in registers Goober again.
    pub client_id: Option<String>,
    pub subject: String,
    pub label: Option<String>,
    pub over: Over,
}

/// What the account's entry says.
#[derive(Debug)]
pub enum Entry {
    SignedIn(Box<Account>),
    Ended(Ended),
}

#[derive(Default, Serialize)]
struct Written<'a> {
    client_id: Option<&'a str>,
    subject: &'a str,
    label: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ended: Option<&'static str>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    tokens: Option<WrittenTokens<'a>>,
}

#[derive(Serialize)]
struct WrittenTokens<'a> {
    access_token: &'a str,
    refresh_token: &'a str,
    id_token: &'a str,
    obtained_at: u64,
    expires_at: u64,
    scope: &'a str,
}

impl Written<'_> {
    fn text(&self) -> Secret {
        // Enough room from the start, so that the text does not move while it
        // grows and leave copies behind.
        let tokens = self.tokens.as_ref().map_or(0, |it| {
            it.access_token.len() + it.refresh_token.len() + it.id_token.len() + it.scope.len()
        });
        let mut text = Vec::with_capacity(tokens + 4096);
        serde_json::to_writer(&mut text, self).expect("text and numbers");
        Secret::new(String::from_utf8(text).expect("JSON is text"))
    }
}

#[derive(Deserialize)]
struct Read {
    client_id: Option<String>,
    subject: String,
    label: Option<String>,
    ended: Option<String>,
    #[serde(default, deserialize_with = "secret")]
    access_token: Option<Secret>,
    #[serde(default, deserialize_with = "secret")]
    refresh_token: Option<Secret>,
    #[serde(default, deserialize_with = "secret")]
    id_token: Option<Secret>,
    #[serde(default)]
    obtained_at: u64,
    #[serde(default)]
    expires_at: u64,
    #[serde(default)]
    scope: String,
}

impl Read {
    fn entry(self) -> Option<Entry> {
        if let Some(ended) = &self.ended {
            let over = Over::ALL.into_iter().find(|it| it.code() == ended);
            return Some(Entry::Ended(Ended {
                client_id: self.client_id,
                subject: self.subject,
                label: self.label,
                // From a newer Goober. Signing in again is right for all.
                over: over.unwrap_or(Over::Unfinished),
            }));
        }
        Some(Entry::SignedIn(Box::new(Account {
            client_id: self.client_id?,
            subject: self.subject,
            label: self.label,
            access_token: usable(self.access_token).ok()?,
            refresh_token: usable(self.refresh_token).ok()?,
            id_token: usable(self.id_token).ok()?,
            obtained_at: self.obtained_at,
            expires_at: self.expires_at,
            scope: self.scope,
        })))
    }
}

impl Account {
    /// Its entry. Without its refresh token it is the entry of somebody whose
    /// renewal was not finished.
    pub fn entry(&self) -> Secret {
        if !self.has_refresh_token() {
            return self.ended(Over::Unfinished).entry();
        }
        Written {
            client_id: Some(&self.client_id),
            subject: &self.subject,
            label: self.label.as_deref(),
            ended: None,
            tokens: Some(WrittenTokens {
                access_token: self.access_token.expose(),
                refresh_token: self.refresh_token.expose(),
                id_token: self.id_token.expose(),
                obtained_at: self.obtained_at,
                expires_at: self.expires_at,
                scope: &self.scope,
            }),
        }
        .text()
    }

    pub fn known(&self) -> Known {
        Known {
            client_id: self.client_id.clone(),
            subject: self.subject.clone(),
            label: self.label.clone(),
        }
    }

    /// The same person, who has to sign in again.
    pub fn ended(&self, over: Over) -> Ended {
        Ended {
            client_id: Some(self.client_id.clone()),
            subject: self.subject.clone(),
            label: self.label.clone(),
            over,
        }
    }

    pub fn has_refresh_token(&self) -> bool {
        !self.refresh_token.expose().is_empty()
    }

    /// Take the refresh token out, to send it. None when it is out already.
    pub fn take_refresh_token(&mut self) -> Option<Secret> {
        let token = mem::replace(&mut self.refresh_token, Secret::new(String::new()));
        Some(token).filter(|it| !it.expose().is_empty())
    }

    /// Go on with what a renewal brought. The id token stays: it says who
    /// signed in, and a renewal does not change that.
    pub fn renew(&mut self, renewed: Renewed) {
        self.access_token = renewed.access_token;
        self.refresh_token = renewed.refresh_token;
        self.obtained_at = renewed.obtained_at;
        self.expires_at = renewed.expires_at;
        if let Some(scope) = renewed.scope {
            self.scope = scope;
        }
    }
}

impl Ended {
    pub fn entry(&self) -> Secret {
        Written {
            client_id: self.client_id.as_deref(),
            subject: &self.subject,
            label: self.label.as_deref(),
            ended: Some(self.over.code()),
            tokens: None,
        }
        .text()
    }

    /// Whom the next sign-in has to be, if it can use the same client.
    pub fn known(&self) -> Option<Known> {
        Some(Known {
            client_id: self.client_id.clone()?,
            subject: self.subject.clone(),
            label: self.label.clone(),
        })
    }
}

/// The account's entry. None when there is none, or when what is there cannot
/// be read.
pub fn entry(store: &dyn SecretStore) -> Result<Option<Entry>, SecretError> {
    let Some(text) = store.get(ACCOUNT)? else {
        return Ok(None);
    };
    let read: Option<Read> = serde_json::from_str(text.expose()).ok();
    Ok(read.and_then(Read::entry))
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

    fn account() -> Account {
        Account {
            client_id: "oaiapp_1".to_owned(),
            subject: "user-1".to_owned(),
            label: Some("Ada \"A\"".to_owned()),
            access_token: Secret::new("access".to_owned()),
            refresh_token: Secret::new("refresh".to_owned()),
            id_token: Secret::new("id".to_owned()),
            obtained_at: 100,
            expires_at: 3700,
            scope: "openid".to_owned(),
        }
    }

    /// What is read of a text in the account's entry.
    fn read(text: &Secret) -> Option<Entry> {
        let store = MemoryStore::new();
        store.set(ACCOUNT, text).expect("set");
        entry(&store).expect("reads")
    }

    #[test]
    fn an_entry_reads_as_it_was_written() {
        assert!(entry(&MemoryStore::new()).expect("reads").is_none());
        let Some(Entry::SignedIn(back)) = read(&account().entry()) else {
            panic!("not signed in");
        };
        assert_eq!(back.known(), account().known());
        assert_eq!(back.access_token.expose(), "access");
        assert_eq!(back.refresh_token.expose(), "refresh");
        assert_eq!(back.id_token.expose(), "id");
        assert_eq!((back.obtained_at, back.expires_at), (100, 3700));
        assert_eq!(back.scope, "openid");

        for over in Over::ALL {
            let ended = account().ended(over);
            let Some(Entry::Ended(back)) = read(&ended.entry()) else {
                panic!("not ended");
            };
            assert_eq!(back, ended);
            assert_eq!(back.known(), Some(account().known()));
        }
        let mut gone = account().ended(Over::Disconnected);
        gone.client_id = None;
        let Some(Entry::Ended(back)) = read(&gone.entry()) else {
            panic!("not ended");
        };
        assert_eq!(back.known(), None);
    }

    #[test]
    fn an_account_without_its_refresh_token_is_written_as_unfinished() {
        let mut account = account();
        let token = account.take_refresh_token().expect("there");
        assert_eq!(token.expose(), "refresh");
        assert!(account.take_refresh_token().is_none());
        let written = account.entry();
        for gone in ["access", "refresh", "\"id\""] {
            assert!(!written.expose().contains(gone), "{gone}");
        }
        let Some(Entry::Ended(back)) = read(&written) else {
            panic!("not ended");
        };
        assert_eq!(back.over, Over::Unfinished);
    }

    #[test]
    fn entries_of_older_and_newer_versions() {
        // As the first version with a sign-in wrote it.
        let older = r#"{"client_id":"c","subject":"s","label":null,"access_token":"a","refresh_token":"r","id_token":"i","expires_at":5,"scope":"openid"}"#;
        let Some(Entry::SignedIn(back)) = read(&Secret::new(older.to_owned())) else {
            panic!("not signed in");
        };
        assert_eq!((back.obtained_at, back.expires_at), (0, 5));
        // A reason that this version does not know.
        let newer = r#"{"client_id":"c","subject":"s","ended":"something_new"}"#;
        let Some(Entry::Ended(back)) = read(&Secret::new(newer.to_owned())) else {
            panic!("not ended");
        };
        assert_eq!(back.over, Over::Unfinished);
        // Nothing that can be used is nobody.
        for odd in [
            "",
            "{}",
            "[]",
            r#"{"client_id":"c","subject":"s"}"#,
            r#"{"client_id":"c","subject":"s","access_token":"a","refresh_token":"","id_token":"i"}"#,
        ] {
            assert!(read(&Secret::new(odd.to_owned())).is_none(), "{odd}");
        }
    }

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
