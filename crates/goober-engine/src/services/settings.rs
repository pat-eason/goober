//! The user's settings: reading, changing, taking back and deleting them.
//!
//! What there is to set is in [`SETTINGS`]. Who may set it is decided here, in
//! the transaction of the change, and there are three ways in:
//!
//! - [`Settings::set`] and [`Settings::reset`] are for the user.
//! - [`change_for_tool`] is for the assistant and for tools outside of Goober,
//!   and gives them only what the list says. See [`tool`].
//! - [`set_own`] is for the service that a `user_only` setting belongs to.
//!
//! Each change is an event and a row in `setting_change`. The changes of one
//! setting that were not taken back are a stack: the last of them made the
//! value that is there now, and only that one can be taken back. An undo takes
//! the change off and is not a change itself, so there is nothing to undo about
//! it. Setting the value again is the way forward.
//!
//! What the user wrote is content, and only its id is in an event or a change.
//! A text that was replaced is kept, because an undo needs it, until
//! [`Settings::purge`] deletes it.

use goober_protocol::message::ErrorBody;
use goober_protocol::settings::{
    AllowedSite, CheckPalette, GetSettings, PaletteCheck, PurgeSetting, ResetSettings, SetSetting,
    SettingMap, SettingsChanged, SettingsUndone, UndoAllSettings, UndoSetting,
};
use goober_protocol::workspace::{TextPurge, Versioned};
use goober_store::{
    Actor, Committed, ContentId, ContentKind, Id, NewEvent, Reader, RowChange, StoreError, Value,
    WriteTx,
};
use rusqlite::types::ValueRef;
use serde_json::Value as Json;

use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::settings_registry::{ALLOWED_SITES, Checked, Spec, find};

use super::workspace::{Rows, WorkspaceError, purge_outcome, versioned};

mod links;
mod palette;
mod tool;
mod undo;

pub use crate::settings_registry::{OWN_PALETTE, SETTINGS};
pub use tool::{Leave, RIGHT_AWAY_CHANGES, ToolChange, change_for_tool};

/// Why a command was not carried out.
pub type SettingsError = WorkspaceError;

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Settings {
    database: Database,
}

impl Settings {
    pub(crate) fn new(database: Database) -> Self {
        Self { database }
    }

    pub async fn get(&self, params: GetSettings) -> Result<Versioned<SettingMap>, SettingsError> {
        self.read(move |r| {
            let values = match params.keys {
                Some(keys) => {
                    let specs = keys.iter().map(|key| readable(key));
                    values(r, specs.collect::<Result<Vec<_>, _>>()?)?
                }
                None => values(r, SETTINGS.iter().filter(|spec| !spec.is_elsewhere()))?,
            };
            versioned(r, values)
        })
        .await
    }

    pub async fn set(
        &self,
        actor: Actor,
        params: SetSetting,
    ) -> Result<Versioned<SettingsChanged>, SettingsError> {
        let done = self.write(move |tx| {
            let spec = known(&params.key)?;
            check_not_user_only(spec)?;
            check_user(actor)?;
            let change = write(tx, actor, spec, new_value(spec, &params.value)?, &[])?;
            let changed = changed(tx, [spec], change)?;
            versioned(tx, changed)
        });
        Ok(done.await?.value)
    }

    /// Put every setting of a group back to its default, except those that are
    /// `user_only`.
    pub async fn reset(
        &self,
        actor: Actor,
        params: ResetSettings,
    ) -> Result<Versioned<SettingsChanged>, SettingsError> {
        let done = self.write(move |tx| {
            check_user(actor)?;
            let specs = || {
                let all = SETTINGS.iter();
                all.filter(move |it| it.group() == params.group && !it.is_user_only())
            };
            let mut changes = Vec::new();
            for spec in specs() {
                changes.extend(write(tx, actor, spec, None, &[])?);
            }
            let changed = changed(tx, specs(), changes)?;
            versioned(tx, changed)
        });
        Ok(done.await?.value)
    }

    /// Take back one change. Doing it again changes nothing.
    pub async fn undo(
        &self,
        actor: Actor,
        params: UndoSetting,
    ) -> Result<Versioned<SettingsChanged>, SettingsError> {
        let done = self.write(move |tx| {
            check_user(actor)?;
            let spec = undo::one(tx, actor, &params.change_id)?;
            let changed = changed(tx, [spec], None)?;
            versioned(tx, changed)
        });
        Ok(done.await?.value)
    }

    /// Take back everything that the assistant changed at once because of one
    /// message of the user. What was changed again since stays.
    pub async fn undo_all(
        &self,
        actor: Actor,
        params: UndoAllSettings,
    ) -> Result<Versioned<SettingsUndone>, SettingsError> {
        let done = self.write(move |tx| {
            check_user(actor)?;
            let undone = undo::all(tx, actor, &params.message_id)?;
            versioned(tx, undone)
        });
        Ok(done.await?.value)
    }

    /// Delete for good what a setting says and ever said. It goes back to its
    /// default. Of a setting that is `user_only` only the earlier texts go: the
    /// one in use is for that setting's own method to change. Doing it again is
    /// fine, and tells whether an earlier purge has finished by now.
    pub async fn purge(
        &self,
        actor: Actor,
        params: PurgeSetting,
    ) -> Result<Versioned<TextPurge>, SettingsError> {
        let done = self.write(move |tx| {
            check_user(actor)?;
            purge(tx, actor, known(&params.key)?)?;
            versioned(tx, ())
        });
        let done = done.await?;
        Ok(Versioned {
            seq: done.value.seq,
            value: purge_outcome(done.purge),
        })
    }

    /// What a palette of the user's own would look like, and whether it can be
    /// read. Changes nothing.
    pub async fn check_palette(&self, params: CheckPalette) -> Result<PaletteCheck, SettingsError> {
        palette::check_texts(&params.base, &params.track)
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Reader<'_>) -> Result<T, SettingsError> + Send + 'static,
    ) -> Result<T, SettingsError> {
        self.database.run(move |store| store.read(job)).await
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, SettingsError> + Send + 'static,
    ) -> Result<Committed<T>, SettingsError> {
        self.database.run(move |store| store.write(job)).await
    }
}

/// Everything the app can ask this service for. The app acts for the user.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, settings: &Settings) {
    const USER: Actor = Actor::User;
    let mut on = Methods { registry, settings };
    on.add("settings.get", |it, p: GetSettings| async move { it.get(p).await });
    on.add("settings.set", |it, p: SetSetting| async move { it.set(USER, p).await });
    on.add("settings.reset", |it, p: ResetSettings| async move { it.reset(USER, p).await });
    on.add("settings.undo", |it, p: UndoSetting| async move { it.undo(USER, p).await });
    on.add("settings.undo_all", |it, p: UndoAllSettings| async move { it.undo_all(USER, p).await });
    on.add("settings.purge", |it, p: PurgeSetting| async move { it.purge(USER, p).await });
    on.add("settings.check_palette", |it, p: CheckPalette| async move { it.check_palette(p).await });
    on.add("links.allow_site", |it, p: AllowedSite| async move { it.allow_site(USER, p).await });
    on.add("links.remove_site", |it, p: AllowedSite| async move { it.remove_site(USER, p).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    settings: &'a Settings,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Settings, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, SettingsError>> + Send + 'static,
    {
        let settings = self.settings.clone();
        self.registry
            .method(name, move |_origin: AppOrigin, params: P| {
                let done = job(settings.clone(), params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

// For other services ----------------------------------------------------------

/// What a setting is now, for a service that goes by it. Null when nobody has
/// chosen and there is no default.
///
/// # Panics
///
/// When there is no such setting, or it is a spending limit. That is a mistake
/// in the engine, and the first test of that service runs into it.
pub fn current(db: &impl Rows, key: &'static str) -> Result<Json, StoreError> {
    let spec = find(key).filter(|spec| !spec.is_elsewhere());
    value(db, spec.expect("a setting of this service"))
}

/// Everything that a tool may know: all but what is `user_only`.
pub fn seen_by_tools(db: &impl Rows) -> Result<SettingMap, StoreError> {
    values(db, SETTINGS.iter().filter(|spec| !spec.is_user_only()))
}

/// Change a setting that is `user_only`, for the one method that does so. It
/// has to take an [`AppOrigin`] and to do whatever else belongs to the change.
/// Returns the id of the change, or None when it was so already.
///
/// # Panics
///
/// Like [`current`], and when the setting is not `user_only`.
pub fn set_own(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    key: &'static str,
    value: &Json,
) -> Result<Option<Id>, SettingsError> {
    let spec = find(key).filter(|spec| spec.is_user_only() && !spec.is_elsewhere());
    let spec = spec.expect("a user_only setting of this service");
    check_owner(actor)?;
    write(tx, actor, spec, new_value(spec, value)?, &[])
}

/// What [`set_own`] asks about the actor, for a method that does something else
/// before it.
pub fn check_owner(actor: Actor) -> Result<(), SettingsError> {
    if actor != Actor::User {
        return Err(user_only());
    }
    Ok(())
}

// Who may ----------------------------------------------------------------------

fn known(key: &str) -> Result<&'static Spec, SettingsError> {
    // The key is not repeated: a client may have sent anything in its place.
    find(key).ok_or_else(|| SettingsError::refused("setting_unknown", "there is no such setting"))
}

fn readable(key: &str) -> Result<&'static Spec, SettingsError> {
    let spec = known(key)?;
    if spec.is_elsewhere() {
        return Err(SettingsError::refused(
            "setting_elsewhere",
            "the spending limits are read with limits.get",
        ));
    }
    Ok(spec)
}

fn check_not_user_only(spec: &Spec) -> Result<(), SettingsError> {
    if spec.is_user_only() {
        return Err(user_only());
    }
    Ok(())
}

fn user_only() -> SettingsError {
    SettingsError::refused(
        "setting_user_only",
        "only the user can change this setting, in its own place",
    )
}

/// Whoever acts for the user has [`change_for_tool`] and nothing else.
fn check_user(actor: Actor) -> Result<(), SettingsError> {
    if actor != Actor::User {
        return Err(not_for_tools());
    }
    Ok(())
}

fn not_for_tools() -> SettingsError {
    SettingsError::refused("setting_not_for_tools", "only the user can do this")
}

// Reading ----------------------------------------------------------------------

/// A value that is in the database and that its setting allows.
struct Stored {
    json: Json,
    place: Place,
}

/// Which of the two columns a value is in.
enum Place {
    Value(Value),
    Text(ContentId),
}

/// The columns `value` and `value_content_id`.
fn columns(stored: Option<&Place>) -> (Value, Value) {
    match stored {
        None => (Value::NULL, Value::NULL),
        Some(Place::Value(value)) => (value.clone(), Value::NULL),
        Some(Place::Text(id)) => (Value::NULL, id.into()),
    }
}

/// What a row of the database says about a setting.
struct Raw {
    value: Json,
    content_id: Option<String>,
    body: Option<String>,
}

impl Raw {
    /// From three columns: a value, the id of a text, and that text.
    fn read(row: &goober_store::Row<'_>, first: usize) -> rusqlite::Result<Self> {
        let value = match row.get_ref(first)? {
            ValueRef::Integer(number) => number.into(),
            ValueRef::Text(text) => String::from_utf8_lossy(text).into(),
            // Nothing writes these.
            ValueRef::Null | ValueRef::Real(_) | ValueRef::Blob(_) => Json::Null,
        };
        Ok(Self {
            value,
            content_id: row.get(first + 1)?,
            body: row.get(first + 2)?,
        })
    }

    /// None when its setting does not allow it, because another version of
    /// Goober wrote it, and when the text is gone.
    fn allowed(self, spec: &Spec) -> Result<Option<Stored>, StoreError> {
        if spec.is_written() != self.body.is_some() {
            return Ok(None);
        }
        let json = spec.read(self.value, self.body.unwrap_or_default());
        let Ok(checked) = spec.check(&json) else {
            return Ok(None);
        };
        let place = match (checked, self.content_id) {
            (Checked::Plain(_, value), _) => Place::Value(value),
            (Checked::Written(..), Some(id)) => Place::Text(ContentId::parse(&id)?),
            (Checked::Written(..), None) => return Ok(None),
        };
        Ok(Some(Stored { json, place }))
    }
}

/// What was chosen, if anything was.
fn chosen(db: &impl Rows, spec: &Spec) -> Result<Option<Stored>, StoreError> {
    let found = db.one(
        "SELECT s.value, s.value_content_id, c.body FROM setting AS s
           LEFT JOIN content AS c ON c.id = s.value_content_id
         WHERE s.key = ?1",
        [spec.key],
        |row| Raw::read(row, 0),
    )?;
    found.map_or(Ok(None), |raw| raw.allowed(spec))
}

fn value(db: &impl Rows, spec: &Spec) -> Result<Json, StoreError> {
    let chosen = chosen(db, spec)?;
    Ok(chosen.map_or_else(|| spec.default(), |it| it.json))
}

fn values(
    db: &impl Rows,
    specs: impl IntoIterator<Item = &'static Spec>,
) -> Result<SettingMap, StoreError> {
    let specs = specs.into_iter();
    specs
        .map(|spec| Ok((spec.key.to_owned(), value(db, spec)?)))
        .collect()
}

fn changed(
    db: &impl Rows,
    specs: impl IntoIterator<Item = &'static Spec>,
    changes: impl IntoIterator<Item = Id>,
) -> Result<SettingsChanged, StoreError> {
    Ok(SettingsChanged {
        values: values(db, specs)?,
        change_ids: changes.into_iter().map(|id| id.to_string()).collect(),
    })
}

// Writing ----------------------------------------------------------------------

/// What a client wants a setting to be. None for the default.
fn new_value(spec: &Spec, value: &Json) -> Result<Option<Checked>, SettingsError> {
    if value.is_null() {
        return Ok(None);
    }
    spec.check(value).map(Some)
}

/// Make a setting what it should be. Whether it may be changed has been
/// decided. Nothing is written when it is so already, whether somebody chose
/// that or not.
fn write(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    spec: &'static Spec,
    new: Option<Checked>,
    notes: &[(&'static str, Value)],
) -> Result<Option<Id>, SettingsError> {
    let old = chosen(tx, spec)?;
    let default = spec.default();
    let is = old.as_ref().map_or(&default, |it| &it.json);
    let should = new.as_ref().map_or(&default, Checked::json);
    if is == should {
        return Ok(None);
    }
    let new = new.map(|new| match new {
        Checked::Plain(_, value) => Place::Value(value),
        Checked::Written(_, text) => Place::Text(tx.text(ContentKind::SETTING, text)),
    });
    let (old_value, old_content) = columns(old.as_ref().map(|it| &it.place));
    let (new_value, new_content) = columns(new.as_ref());
    let id = Id::new();
    let mut event = NewEvent::new(actor, "setting.changed", "setting", spec.key)
        .data("change_id", &id)
        .row(put(spec, new.as_ref()))
        .row(RowChange::insert(
            "setting_change",
            [("id", (&id).into())],
            [
                ("key", spec.key.into()),
                ("old_value", old_value),
                ("old_content_id", old_content),
                ("new_value", new_value),
                ("new_content_id", new_content),
                ("actor", actor.as_str().into()),
                ("seq", Value::SEQ),
            ],
        ));
    for (name, value) in notes {
        event = event.data(name, value.clone());
    }
    tx.append(event)?;
    Ok(Some(id))
}

/// The row of a setting. There is none for one that nobody has chosen, so that
/// it follows the default if that ever changes.
fn put(spec: &'static Spec, place: Option<&Place>) -> RowChange {
    let key = [("key", spec.key.into())];
    if place.is_none() {
        return RowChange::delete("setting", key);
    }
    let (value, content) = columns(place);
    let set = [
        ("value", value),
        ("value_content_id", content),
        ("updated_seq", Value::SEQ),
    ];
    RowChange::upsert("setting", key, set)
}

fn purge(tx: &mut WriteTx<'_>, actor: Actor, spec: &'static Spec) -> Result<(), SettingsError> {
    if !spec.is_written() {
        return Err(SettingsError::refused(
            "setting_not_text",
            "there is nothing in this setting that somebody wrote",
        ));
    }
    // Every text it ever had is in one of its changes.
    let texts = tx.rows(
        "SELECT c.id FROM content AS c WHERE c.id IN (
           SELECT old_content_id FROM setting_change WHERE key = ?1
           UNION SELECT new_content_id FROM setting_change WHERE key = ?1
           UNION SELECT value_content_id FROM setting WHERE key = ?1)
         AND (NOT ?2 OR c.id NOT IN (
           SELECT value_content_id FROM setting
           WHERE key = ?1 AND value_content_id IS NOT NULL))",
        (spec.key, spec.is_user_only()),
        |row| row.get::<_, String>(0),
    )?;
    let texts = texts.iter().map(|id| ContentId::parse(id));
    let texts = texts.collect::<Result<Vec<_>, _>>()?;
    if !texts.is_empty() {
        let mut event = NewEvent::new(actor, "setting.purged", "setting", spec.key);
        if !spec.is_user_only() {
            event = event.row(put(spec, None));
        }
        tx.append(event)?;
    }
    tx.purge(actor, &texts)?;
    Ok(())
}
