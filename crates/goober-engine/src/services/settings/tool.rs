//! What somebody who acts for the user can change.
//!
//! The assistant reads what others wrote, and a text can tell it to change a
//! setting. So what it may do without a click is a short list of things that
//! only concern how Goober looks and sounds, it can do few of them at a time,
//! the user can take all of them back with one click, and it cannot make the
//! screen unreadable.
//!
//! Who is asking comes from the caller, and everything else is checked here,
//! whatever the caller has checked before.

use goober_protocol::settings::{
    SetSetting, SettingGroup, SettingMap, SettingsChanged, ToolAccess,
};
use goober_store::{Actor, Id, StoreError, WriteTx};

use super::{
    OWN_PALETTE, SETTINGS, SettingsError, changed, check_not_user_only, known, new_value,
    not_for_tools, palette, values, write,
};
use crate::services::workspace::Rows;
use crate::settings_registry::{Checked, Spec};

/// How many changes the assistant can make at once because of one message.
pub const RIGHT_AWAY_CHANGES: usize = 3;

/// Why a tool may change something.
#[derive(Debug, Clone)]
pub enum Leave {
    /// Because the list says so. `message` is what the user wrote to the
    /// assistant. It is what the changes that belong together have in common:
    /// they are counted by it and taken back by it.
    RightAway { message: Id },
    /// The user has approved a card with exactly this change on it. Only the
    /// code that has just used up such an approval may say so.
    Card,
}

#[derive(Debug, Clone)]
pub enum ToolChange {
    /// All of them or none. Each counts as one.
    Set(Vec<(String, serde_json::Value)>),
    /// Put a group back to its defaults. Counts as one.
    Reset(SettingGroup),
}

impl From<SetSetting> for ToolChange {
    fn from(params: SetSetting) -> Self {
        Self::Set(vec![(params.key, params.value)])
    }
}

/// Change settings for the assistant or for a tool outside of Goober.
pub fn change_for_tool(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    leave: &Leave,
    change: ToolChange,
) -> Result<SettingsChanged, SettingsError> {
    let mut notes = Vec::new();
    if let Leave::RightAway { message } = leave {
        check_message(tx, message)?;
        notes.push(("message_id", message.into()));
    }
    let mut wanted: Vec<(&'static Spec, Option<Checked>)> = Vec::new();
    let is_reset = matches!(change, ToolChange::Reset(_));
    match change {
        ToolChange::Set(values) => {
            for (key, value) in values {
                let spec = known(&key)?;
                check_access(spec, actor, leave)?;
                let new = new_value(spec, &value)?;
                check_font(spec, new.as_ref(), leave)?;
                wanted.push((spec, new));
            }
        }
        ToolChange::Reset(group) => {
            for spec in SETTINGS.iter().filter(|spec| spec.group() == group) {
                check_access(spec, actor, leave)?;
                wanted.push((spec, None));
            }
            notes.push(("reset_id", (&Id::new()).into()));
        }
    }

    // Nothing is written before all of it is allowed. The caller may have a
    // refusal to record in this very transaction, and then goes on with it.
    let specs: Vec<_> = wanted.iter().map(|(spec, _)| *spec).collect();
    let now = values(tx, SETTINGS.iter().filter(|spec| !spec.is_user_only()))?;
    let mut then = now.clone();
    wanted.retain(|(spec, new)| {
        let new = new
            .as_ref()
            .map_or_else(|| spec.default(), |it| it.json().clone());
        then.insert(spec.key.to_owned(), new.clone()) != Some(new)
    });
    if let Leave::RightAway { message } = leave {
        let more = if is_reset {
            wanted.len().min(1)
        } else {
            wanted.len()
        };
        if more > RIGHT_AWAY_CHANGES.saturating_sub(right_away_changes(tx, message)?) {
            return Err(SettingsError::refused(
                "setting_too_many_changes",
                format!("at most {RIGHT_AWAY_CHANGES} changes for one message of the user"),
            ));
        }
    }
    check_readable(&now, &then)?;

    let mut changes = Vec::new();
    for (spec, new) in wanted {
        changes.extend(write(tx, actor, spec, new, &notes)?);
    }
    Ok(changed(tx, specs, changes)?)
}

fn check_access(spec: &Spec, actor: Actor, leave: &Leave) -> Result<(), SettingsError> {
    check_not_user_only(spec)?;
    let allowed = match actor {
        Actor::Assistant => spec.tool_access(),
        // Nothing at once, and by card only what the assistant can do at once.
        Actor::Mcp if spec.tool_access() == ToolAccess::RightAway => ToolAccess::Card,
        Actor::Mcp | Actor::User | Actor::Agent | Actor::Hook | Actor::System => ToolAccess::None,
    };
    match (allowed, leave) {
        (ToolAccess::None, _) => Err(not_for_tools()),
        (ToolAccess::Card, Leave::RightAway { .. }) => Err(needs_card()),
        (ToolAccess::RightAway, _) | (ToolAccess::Card, Leave::Card) => Ok(()),
    }
}

/// The fonts of Goober are all easy to read. Another one can have pictures
/// instead of letters, and then the way back is as hard to read as the rest.
fn check_font(spec: &Spec, new: Option<&Checked>, leave: &Leave) -> Result<(), SettingsError> {
    let is_of_mac = spec.is_font() && matches!(new, Some(Checked::Written(..)));
    if is_of_mac && matches!(leave, Leave::RightAway { .. }) {
        return Err(needs_card());
    }
    Ok(())
}

fn needs_card() -> SettingsError {
    SettingsError::refused(
        "setting_needs_card",
        "the user has to approve this change first",
    )
}

/// It has to be something the user wrote to the assistant. Otherwise a wrong id
/// would start a new count.
fn check_message(db: &impl Rows, message: &Id) -> Result<(), SettingsError> {
    let found = db.one(
        "SELECT 1 FROM message AS m JOIN session AS s ON s.id = m.session_id
         WHERE m.id = ?1 AND m.author = 'user' AND s.kind = 'assistant'",
        [message.as_str()],
        |_| Ok(()),
    )?;
    found.ok_or_else(no_message)
}

pub(super) fn no_message() -> SettingsError {
    SettingsError::refused("message_not_found", "there is no such message")
}

/// How many changes were made at once because of this message. Those that were
/// taken back count too: an undo must not make room for the next try.
fn right_away_changes(db: &impl Rows, message: &Id) -> Result<usize, StoreError> {
    let count = db.one(
        "SELECT count(DISTINCT coalesce(json_extract(e.payload, '$.data.reset_id'), h.id))
         FROM setting_change AS h JOIN events AS e ON e.seq = h.seq
         WHERE h.actor = ?1 AND json_extract(e.payload, '$.data.message_id') = ?2",
        [Actor::Assistant.as_str(), message.as_str()],
        |row| row.get::<_, i64>(0),
    )?;
    Ok(usize::try_from(count.unwrap_or(0)).unwrap_or(usize::MAX))
}

/// Refuse a palette in which something cannot be read. The user may choose one,
/// because they see what they are doing and "Back to the standard look" always
/// works. A tool may neither mix such a palette nor switch to it.
fn check_readable(now: &SettingMap, then: &SettingMap) -> Result<(), SettingsError> {
    const BASE: &str = "look.own_base";
    const TRACK: &str = "look.own_track";
    const PALETTE: &str = "look.palette";
    let changes = |key: &str| now.get(key) != then.get(key);
    let switched = changes(PALETTE) && then[PALETTE] == OWN_PALETTE;
    if !changes(BASE) && !changes(TRACK) && !switched {
        return Ok(());
    }
    let color = |key: &str| then[key].as_str().unwrap_or_default();
    let check = palette::check_texts(color(BASE), color(TRACK))?;
    match check.too_low.first() {
        None => Ok(()),
        Some(low) => Err(SettingsError::refused(
            "setting_contrast",
            format!(
                "{} on {} would be {} to 1 and has to be at least {}",
                low.front, low.back, low.ratio, low.needed
            ),
        )),
    }
}
