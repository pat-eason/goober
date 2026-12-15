//! What goes into the log.
//!
//! An event may hold ids and metadata, never text that a person or an agent
//! wrote and no hash of it: a hash of a short text can be guessed. The types
//! here are the guard. A [`Value`] can be made from a number, an id or a
//! string literal in the source, but not from a `String`. The two ways to put
//! a run-time string into an event, [`Value::token`] and [`Value::commit`],
//! check its shape and say what they are for.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::{Map, Value as Json, json};

use crate::error::{Result, StoreError};

/// The payload format this build writes.
pub(crate) const PAYLOAD_VERSION: i64 = 1;

/// Names that only Goober gives. An outside program can ask for a tool that
/// does not exist, and what it called that tool may be anything: it would stay
/// in the log for ever. Record such a call under a fixed name.
const OWN_NAMES: [&str; 2] = ["tool", "group_id"];

/// Crockford's base 32, as used by ULIDs.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A ULID: 48 bits of time in milliseconds, then 80 random bits.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(String);

impl Id {
    /// A new id.
    ///
    /// # Panics
    ///
    /// When the operating system cannot give random bytes, as the standard
    /// library's own hash maps do.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let mut random = [0u8; 10];
        getrandom::fill(&mut random).expect("the operating system provides randomness");
        let random = random
            .iter()
            .fold(0u128, |bits, byte| (bits << 8) | u128::from(*byte));
        let time = u128::from(now_ms().unsigned_abs()) & 0xFFFF_FFFF_FFFF;
        let bits = (time << 80) | random;
        let text = (0..26)
            .rev()
            .map(|place| ALPHABET[(bits >> (place * 5)) as usize & 31] as char)
            .collect();
        Self(text)
    }

    /// Accepts exactly what [`Id::new`] produces.
    pub fn parse(text: &str) -> Result<Self> {
        let valid = text.len() == 26 && text.bytes().all(|byte| ALPHABET.contains(&byte));
        if !valid {
            return Err(StoreError::invalid("not an id"));
        }
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The id of a piece of text. A separate type, so that the id of a session
/// cannot be purged by mistake.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentId(pub(crate) Id);

impl ContentId {
    pub fn parse(text: &str) -> Result<Self> {
        Id::parse(text).map(Self)
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Display for ContentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What a piece of text is. Any name will do; these are the ones in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentKind(pub &'static str);

#[rustfmt::skip]
impl ContentKind {
    pub const MESSAGE: Self = Self("message");
    pub const RECAP: Self = Self("recap");
    pub const HANDOFF: Self = Self("handoff");
    pub const BRIEF: Self = Self("brief");
    pub const TITLE: Self = Self("title");
    pub const NAME: Self = Self("name");
    pub const HANDLE: Self = Self("handle");
    pub const PERSONA: Self = Self("persona");
    pub const PROFILE: Self = Self("profile");
    pub const PURPOSE: Self = Self("purpose");
    pub const PATH: Self = Self("path");
    /// A branch or any other git ref.
    pub const BRANCH: Self = Self("branch");
    pub const SETUP_COMMAND: Self = Self("setup_command");
    pub const COPY_LIST: Self = Self("copy_list");
    pub const COMMENT_ANCHOR: Self = Self("comment_anchor");
    pub const COMMENT_QUOTE: Self = Self("comment_quote");
    pub const COMMENT_BODY: Self = Self("comment_body");
    pub const RENDERED_SEND: Self = Self("rendered_send");
    pub const ASSISTANT_ARGS: Self = Self("assistant_args");
    pub const ASSISTANT_RESULT: Self = Self("assistant_result");
    pub const ASSISTANT_CARD: Self = Self("assistant_card");
    pub const SETTING: Self = Self("setting");
}

/// Who caused an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    User,
    Assistant,
    Mcp,
    Agent,
    Hook,
    System,
}

impl Actor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Mcp => "mcp",
            Self::Agent => "agent",
            Self::Hook => "hook",
            Self::System => "system",
        }
    }
}

/// One value in an event. See the module text for what can become one.
#[derive(Debug, Clone, PartialEq)]
pub struct Value(Inner);

#[derive(Debug, Clone, PartialEq)]
enum Inner {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Name(&'static str),
    Token(String),
    Commit(String),
    List(Vec<String>),
    Seq,
    Now,
}

impl Value {
    pub const NULL: Self = Self(Inner::Null);
    /// The sequence number of the event that carries it.
    pub const SEQ: Self = Self(Inner::Seq);
    /// The time of the event that carries it, in milliseconds.
    pub const NOW: Self = Self(Inner::Now);

    /// An identifier that a program issued: a model id, a signing identifier,
    /// another tool's session id, a colour value. **Not for anything a person
    /// typed**, not even one word of it.
    ///
    /// Refuses white space, anything over 128 bytes and anything that looks
    /// like a hash.
    pub fn token(text: &str) -> Result<Self> {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"._:/@+-#".contains(&byte);
        let hash = text.len() >= 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
        if text.is_empty() || text.len() > 128 || !text.bytes().all(allowed) || hash {
            return Err(StoreError::invalid("not a token"));
        }
        Ok(Self(Inner::Token(text.to_owned())))
    }

    /// A git commit id. Allowed only under a name that ends in `commit`, so
    /// that the id of a file's content cannot slip in.
    pub fn commit(text: &str) -> Result<Self> {
        let hex = text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if !hex || !(text.len() == 40 || text.len() == 64) {
            return Err(StoreError::invalid("not a commit id"));
        }
        Ok(Self(Inner::Commit(text.to_owned())))
    }

    pub fn real(number: f64) -> Result<Self> {
        if !number.is_finite() {
            return Err(StoreError::invalid("not a finite number"));
        }
        Ok(Self(Inner::Real(number)))
    }

    /// Several ids. Only for an event's data, not for a column.
    pub fn ids<'a>(ids: impl IntoIterator<Item = &'a Id>) -> Self {
        Self(Inner::List(ids.into_iter().map(Id::to_string).collect()))
    }

    pub fn content_ids<'a>(ids: impl IntoIterator<Item = &'a ContentId>) -> Self {
        Self::ids(ids.into_iter().map(|id| &id.0))
    }

    fn to_json(&self, name: &str) -> Result<Json> {
        Ok(match &self.0 {
            Inner::Null => Json::Null,
            Inner::Bool(value) => json!(value),
            Inner::Int(value) => json!(value),
            Inner::Real(value) => json!(value),
            Inner::Name(value) => json!(value),
            // The name is checked before any of it reaches the database, and
            // the error does not repeat the value.
            Inner::Token(_) if OWN_NAMES.contains(&name) => {
                return Err(StoreError::invalid(format!(
                    "{name} takes only a name that is written in the source"
                )));
            }
            Inner::Token(value) => json!(value),
            Inner::Commit(value) if name.ends_with("commit") => json!(value),
            Inner::Commit(_) => {
                return Err(StoreError::invalid(format!(
                    "{name} is not a place for a commit id"
                )));
            }
            Inner::List(values) => json!(values),
            Inner::Seq => json!({ "this": "seq" }),
            Inner::Now => json!({ "this": "ts" }),
        })
    }
}

impl From<&'static str> for Value {
    fn from(name: &'static str) -> Self {
        Self(Inner::Name(name))
    }
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Self(Inner::Int(number))
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self(Inner::Bool(value))
    }
}

impl From<&Id> for Value {
    fn from(id: &Id) -> Self {
        Self(Inner::Token(id.to_string()))
    }
}

impl From<&ContentId> for Value {
    fn from(id: &ContentId) -> Self {
        Self::from(&id.0)
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::NULL, Into::into)
    }
}

type Columns = Vec<(&'static str, Value)>;

/// One change to one projection table, as part of an event.
#[derive(Debug, Clone, PartialEq)]
pub struct RowChange {
    op: &'static str,
    table: &'static str,
    key: Columns,
    set: Columns,
}

impl RowChange {
    /// Add a row. Fails when the key is taken.
    pub fn insert<K, S>(table: &'static str, key: K, set: S) -> Self
    where
        K: IntoIterator<Item = (&'static str, Value)>,
        S: IntoIterator<Item = (&'static str, Value)>,
    {
        Self::new("insert", table, key, set)
    }

    /// Change the one row with this key. Fails when there is none.
    pub fn update<K, S>(table: &'static str, key: K, set: S) -> Self
    where
        K: IntoIterator<Item = (&'static str, Value)>,
        S: IntoIterator<Item = (&'static str, Value)>,
    {
        Self::new("update", table, key, set)
    }

    /// Add the row, or change it when the key exists.
    pub fn upsert<K, S>(table: &'static str, key: K, set: S) -> Self
    where
        K: IntoIterator<Item = (&'static str, Value)>,
        S: IntoIterator<Item = (&'static str, Value)>,
    {
        Self::new("upsert", table, key, set)
    }

    /// Remove every row that matches, which may be none.
    pub fn delete<K>(table: &'static str, key: K) -> Self
    where
        K: IntoIterator<Item = (&'static str, Value)>,
    {
        Self::new("delete", table, key, [])
    }

    fn new<K, S>(op: &'static str, table: &'static str, key: K, set: S) -> Self
    where
        K: IntoIterator<Item = (&'static str, Value)>,
        S: IntoIterator<Item = (&'static str, Value)>,
    {
        Self {
            op,
            table,
            key: key.into_iter().collect(),
            set: set.into_iter().collect(),
        }
    }

    fn to_json(&self) -> Result<Json> {
        let mut row = json!({ "op": self.op, "table": self.table, "key": columns(&self.key)? });
        if !self.set.is_empty() {
            row["set"] = columns(&self.set)?;
        }
        Ok(row)
    }
}

fn columns(columns: &Columns) -> Result<Json> {
    let mut map = Map::new();
    for (name, value) in columns {
        if map
            .insert((*name).to_owned(), value.to_json(name)?)
            .is_some()
        {
            return Err(StoreError::invalid(format!("{name} is set twice")));
        }
    }
    Ok(Json::Object(map))
}

/// What an event is about: an id, or the fixed name of something that exists
/// once, such as a setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityId(String);

impl EntityId {
    /// See [`Value::token`].
    pub fn token(text: &str) -> Result<Self> {
        Value::token(text)?;
        Ok(Self(text.to_owned()))
    }
}

impl From<&Id> for EntityId {
    fn from(id: &Id) -> Self {
        Self(id.to_string())
    }
}

impl From<&'static str> for EntityId {
    fn from(name: &'static str) -> Self {
        Self(name.to_owned())
    }
}

/// An event to append.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvent {
    pub(crate) actor: Actor,
    pub(crate) kind: &'static str,
    pub(crate) entity_type: &'static str,
    pub(crate) entity_id: String,
    data: Columns,
    rows: Vec<RowChange>,
}

impl NewEvent {
    pub fn new(
        actor: Actor,
        kind: &'static str,
        entity_type: &'static str,
        entity_id: impl Into<EntityId>,
    ) -> Self {
        Self {
            actor,
            kind,
            entity_type,
            entity_id: entity_id.into().0,
            data: Vec::new(),
            rows: Vec::new(),
        }
    }

    /// Metadata for whoever reads the event. It changes no table.
    pub fn data(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        self.data.push((name, value.into()));
        self
    }

    /// A row this event changes. Applied in the order given.
    pub fn row(mut self, change: RowChange) -> Self {
        self.rows.push(change);
        self
    }

    pub(crate) fn payload(&self) -> Result<String> {
        let rows: Vec<Json> = self
            .rows
            .iter()
            .map(RowChange::to_json)
            .collect::<Result<_>>()?;
        Ok(json!({ "data": columns(&self.data)?, "rows": rows }).to_string())
    }
}

/// An event read back from the log.
#[derive(Debug, Clone, PartialEq)]
pub struct EventRecord {
    pub seq: i64,
    pub id: String,
    pub ts: i64,
    pub actor: String,
    pub kind: String,
    pub entity_type: String,
    pub entity_id: String,
    /// What [`NewEvent::data`] put there.
    pub data: BTreeMap<String, Json>,
}

/// Milliseconds since 1970.
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_ulids() {
        let id = Id::new();
        assert_eq!(id.as_str().len(), 26);
        assert_eq!(Id::parse(id.as_str()).expect("parses"), id);
        assert_ne!(Id::new(), id);
        for bad in [
            "",
            "short",
            "01J0000000000000000000000o",
            "hello world, hello world, h",
        ] {
            assert!(Id::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_time_in_an_id_is_now() {
        let place = |c: char| ALPHABET.iter().position(|a| *a as char == c);
        let time = Id::new().as_str()[..10]
            .chars()
            .fold(0i64, |bits, c| bits * 32 + place(c).expect("valid") as i64);
        assert!((now_ms() - time).abs() < 10_000);
    }

    #[test]
    fn a_token_is_not_text_and_not_a_hash() {
        for good in [
            "claude-opus-5",
            "accounts/fireworks/models/x",
            "com.example.tool",
            "#1a2b3c",
            "0b8f3c1e-7a52-4c1d-9d5b-1f0e6a7b8c9d",
        ] {
            assert!(Value::token(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "two words",
            "line\nbreak",
            "caf\u{e9}",
            "da39a3ee5e6b4b0d3255bfef95601890afd80709",
            &"x".repeat(129),
        ] {
            assert!(Value::token(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_commit_goes_only_where_a_commit_belongs() {
        let commit = "da39a3ee5e6b4b0d3255bfef95601890afd80709";
        let value = Value::commit(commit).expect("a commit id");
        assert!(value.to_json("base_commit").is_ok());
        assert!(value.to_json("blob").is_err());
        assert!(Value::commit("main").is_err());
    }
}
