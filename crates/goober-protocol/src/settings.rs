//! The user's settings.
//!
//! Which settings there are, and what each of them may be, is a list in the
//! engine. `registry.ts` is made from it: `SETTINGS` describes every key and
//! `SettingValues` has the type of every value.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use ts_rs::TS;

/// Some settings and what they are, by key. Null is for one that nobody has
/// chosen and that has no default.
pub type SettingMap = BTreeMap<String, Value>;

// What a setting is -----------------------------------------------------------

/// Where a setting belongs. `settings.reset` takes a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub enum SettingGroup {
    /// Everything that "Back to the standard look" puts back.
    Look,
    Notify,
    Tools,
    Assistant,
    Mcp,
    Workspaces,
    Links,
    /// Where models come from, apart from keys.
    Models,
    Limits,
    Onboarding,
    /// What the app remembers about its window by itself.
    Window,
}

/// What somebody who acts for the user may do with a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub enum ToolAccess {
    /// Nothing.
    None,
    /// Change it after the user said yes to a card.
    Card,
    /// Change it at once. The user can undo it.
    RightAway,
}

/// What the name of a family begins with that Goober does not bring along.
pub const FONT_OF_MAC: &str = "mac:";

/// What a value has to be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub enum SettingType {
    /// On or off.
    Switch { default: bool },
    /// One of these names.
    Name {
        #[cfg_attr(test, ts(type = "readonly string[]"))]
        names: &'static [&'static str],
        default: &'static str,
    },
    /// A typeface: one of these names, or [`FONT_OF_MAC`] and the name of a
    /// family that is installed on this Mac. Nobody has looked whether it is.
    Font {
        #[cfg_attr(test, ts(type = "readonly string[]"))]
        names: &'static [&'static str],
        default: &'static str,
    },
    /// A whole number from `min` to `max`.
    Number { min: i64, max: i64, default: i64 },
    /// `#rrggbb`.
    Color { default: &'static str },
    /// What somebody wrote.
    Text {
        /// The most characters, as Unicode counts them.
        most: usize,
        /// Whether it can have more than one line.
        lines: bool,
        /// Whether it can be empty.
        empty: bool,
        default: Option<&'static str>,
    },
    /// A provider, a slash and the provider's own id of a model. Without a
    /// default.
    Model,
    /// A list of host names. Empty by default.
    Hosts {
        /// The most there can be.
        most: usize,
    },
    /// A list of a provider's own ids of models. Empty by default.
    Models {
        /// The most there can be.
        most: usize,
    },
    /// How the last project from each repository was begun, by the id of the
    /// repository. Empty by default.
    LastChoices {
        /// What can be open in a new one.
        #[cfg_attr(test, ts(type = "readonly string[]"))]
        opens: &'static [&'static str],
        /// The most repositories there can be.
        most: usize,
    },
    /// A list of ids of things in the workspace, each once. Empty by default.
    Ids {
        /// The most there can be.
        most: usize,
    },
    /// Where the user was: one of `screens`, or one of `things` with a slash and
    /// its id. Without a default.
    Place {
        #[cfg_attr(test, ts(type = "readonly string[]"))]
        screens: &'static [&'static str],
        #[cfg_attr(test, ts(type = "readonly string[]"))]
        things: &'static [&'static str],
    },
    /// A spending limit. Only `limits.get` and `limits.set` know its value.
    Limit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct SettingInfo {
    pub group: SettingGroup,
    #[serde(flatten)]
    pub kind: SettingType,
    pub tool_access: ToolAccess,
    /// `settings.set` refuses it. The service that it belongs to has a method
    /// of its own, for the user only.
    pub user_only: bool,
    /// Whether `settings.undo` can take a change of it back.
    pub undoable: bool,
}

// Requests --------------------------------------------------------------------

/// Parameters of `settings.get`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "settings.ts", optional_fields)
)]
pub struct GetSettings {
    /// Left out, it is all of them except the spending limits.
    pub keys: Option<Vec<String>>,
}

/// Parameters of `settings.set`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct SetSetting {
    pub key: String,
    /// What the key's type allows. Null goes back to the default.
    // Any JSON, so that a wrong type is an error with a code of its own.
    #[cfg_attr(
        test,
        ts(type = "boolean | number | string | string[] | Record<string, object> | null")
    )]
    pub value: Value,
}

/// Parameters of `settings.reset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct ResetSettings {
    pub group: SettingGroup,
}

/// Parameters of `settings.undo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct UndoSetting {
    pub change_id: String,
}

/// Parameters of `settings.undo_all`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct UndoAllSettings {
    /// The message of the user that the assistant acted on.
    pub message_id: String,
}

/// Parameters of `settings.purge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct PurgeSetting {
    pub key: String,
}

/// Parameters of `links.allow_site` and `links.remove_site`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct AllowedSite {
    /// The `hostname` that the `URL` of a link has: in small letters, without
    /// a port, a path or a wildcard. It stands for itself and for no other.
    pub host: String,
}

/// Parameters of `settings.check_palette`: the two colours of a palette of the
/// user's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct CheckPalette {
    /// The background of panels, `#rrggbb`.
    pub base: String,
    pub track: String,
}

// Answers ---------------------------------------------------------------------

/// The answer of `settings.set`, `settings.reset` and `settings.undo`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct SettingsChanged {
    /// Those that this was about, as they are now.
    #[cfg_attr(test, ts(type = "Partial<import(\"./registry.js\").SettingValues>"))]
    pub values: SettingMap,
    /// What to give `settings.undo`. Empty when everything was so already, and
    /// for an undo.
    pub change_ids: Vec<String>,
}

/// The answer of `settings.undo_all`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct SettingsUndone {
    /// Those that were put back, as they are now.
    #[cfg_attr(test, ts(type = "Partial<import(\"./registry.js\").SettingValues>"))]
    pub values: SettingMap,
    /// The keys of those that were changed again since, and stay as they are.
    pub kept: Vec<String>,
}

/// The whole palette that comes from two colours, each `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct PaletteColors {
    pub ground: String,
    pub panel: String,
    pub card: String,
    pub raised: String,
    pub edge: String,
    pub ink: String,
    pub ink_soft: String,
    pub track: String,
    /// For what waits on the user, and for nothing else.
    pub waiting: String,
}

/// Two colours of a palette that are too much alike.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct LowContrast {
    /// Fields of `PaletteColors`.
    pub front: String,
    pub back: String,
    /// Like 3.07, for 3.07 to 1. Never rounded up.
    pub ratio: f64,
    pub needed: f64,
}

/// The answer of `settings.check_palette`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "settings.ts"))]
pub struct PaletteCheck {
    pub colors: PaletteColors,
    /// Empty when everything can be read. The user may keep such a palette all
    /// the same. The assistant may not choose one.
    pub too_low: Vec<LowContrast>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_setting_says_what_it_takes() {
        let info = SettingInfo {
            group: SettingGroup::Look,
            kind: SettingType::Number {
                min: 12,
                max: 18,
                default: 14,
            },
            tool_access: ToolAccess::RightAway,
            user_only: false,
            undoable: true,
        };
        assert_eq!(
            serde_json::to_value(info).expect("serialize"),
            json!({
                "group": "look", "type": "number", "min": 12, "max": 18, "default": 14,
                "tool_access": "right_away", "user_only": false, "undoable": true,
            })
        );
    }

    /// A value of any type gets as far as the engine, which knows what to say
    /// about it. One that is left out does not: it would mean the default.
    #[test]
    fn a_value_has_to_be_there() {
        for value in [json!(1.5), json!([1]), json!(null), json!("x")] {
            let params = json!({"key": "k", "value": value});
            let params: SetSetting = serde_json::from_value(params).expect("parse");
            assert_eq!(params.value, value);
        }
        let missing = serde_json::from_value::<SetSetting>(json!({"key": "k"}));
        assert!(missing.is_err());
    }
}
