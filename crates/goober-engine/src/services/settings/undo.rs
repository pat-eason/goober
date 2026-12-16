//! Taking changes back.

use goober_protocol::settings::SettingsUndone;
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use super::{Raw, SettingsError, put, values};
use crate::services::workspace::Rows;
use crate::settings_registry::{Spec, find};

/// Take back the change with this id, and say which setting it was about.
pub(super) fn one(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    id: &str,
) -> Result<&'static Spec, SettingsError> {
    let no_change =
        || SettingsError::refused("setting_change_not_found", "there is no such change");
    let id = Id::parse(id).map_err(|_| no_change())?;
    let found = tx.one(
        "SELECT h.key, h.undone_seq IS NOT NULL, h.old_value, h.old_content_id, c.body
         FROM setting_change AS h LEFT JOIN content AS c ON c.id = h.old_content_id
         WHERE h.id = ?1",
        [id.as_str()],
        |row| {
            let key: String = row.get(0)?;
            Ok((key, row.get::<_, bool>(1)?, Raw::read(row, 2)?))
        },
    )?;
    let (key, undone, old) = found.ok_or_else(no_change)?;
    // The key can also be one that only another version knows.
    let spec = find(&key).filter(|spec| spec.is_undoable());
    let spec = spec.ok_or_else(not_undoable)?;
    if undone {
        return Ok(spec);
    }
    if last_standing(tx, spec)?.as_deref() != Some(id.as_str()) {
        return Err(SettingsError::refused(
            "setting_changed_since",
            "this setting was changed again since then",
        ));
    }
    if old.content_id.is_some() && old.body.is_none() {
        return Err(SettingsError::refused(
            "setting_text_purged",
            "what this setting said before was deleted",
        ));
    }
    let was_chosen = !old.value.is_null() || old.content_id.is_some();
    let old = old.allowed(spec)?;
    if was_chosen && old.is_none() {
        return Err(not_undoable());
    }
    tx.append(
        NewEvent::new(actor, "setting.undone", "setting", spec.key)
            .data("change_id", &id)
            .row(put(spec, old.as_ref().map(|it| &it.place)))
            .row(RowChange::update(
                "setting_change",
                [("id", (&id).into())],
                [("undone_seq", Value::SEQ)],
            )),
    )?;
    Ok(spec)
}

fn not_undoable() -> SettingsError {
    SettingsError::refused("setting_not_undoable", "this change cannot be taken back")
}

/// The change that the value comes from which a setting has now.
///
/// Going by this and not by the value itself matters when the user has chosen
/// the same value again: it is their choice then, and not that of the change.
fn last_standing(db: &impl Rows, spec: &Spec) -> Result<Option<String>, StoreError> {
    db.one(
        "SELECT id FROM setting_change WHERE key = ?1 AND undone_seq IS NULL
         ORDER BY seq DESC LIMIT 1",
        [spec.key],
        |row| row.get(0),
    )
}

/// Take back what the assistant changed at once because of this message, the
/// last change first.
pub(super) fn all(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    message: &str,
) -> Result<SettingsUndone, SettingsError> {
    let message = Id::parse(message).map_err(|_| super::tool::no_message())?;
    let changes = tx.rows(
        "SELECT h.id, h.key FROM setting_change AS h JOIN events AS e ON e.seq = h.seq
         WHERE h.actor = ?1 AND h.undone_seq IS NULL
           AND json_extract(e.payload, '$.data.message_id') = ?2
         ORDER BY h.seq DESC",
        [Actor::Assistant.as_str(), message.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let mut restored = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    for (id, key) in changes {
        match one(tx, actor, &id) {
            Ok(spec) => restored.push(spec),
            // It wrote nothing.
            Err(SettingsError::Refused(_)) if kept.contains(&key) => {}
            Err(SettingsError::Refused(_)) => kept.push(key),
            Err(err) => return Err(err),
        }
    }
    Ok(SettingsUndone {
        values: values(tx, restored)?,
        kept,
    })
}
