//! Opening what is in a workspace with an editor of the user's own.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

/// The answer of `editors.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "editors.ts"))]
pub struct EditorList {
    /// Those of the ones Goober knows that are on this Mac. The first one is
    /// what is used when the user has chosen none.
    pub items: Vec<EditorInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "editors.ts"))]
pub struct EditorInfo {
    /// What the setting `tools.editor` has.
    pub id: String,
    pub name: String,
}

/// Parameters of `editors.open`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "editors.ts"))]
pub struct OpenInEditor {
    /// One of `editors.list`. It is the one whose name was on the button.
    pub editor: String,
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
    /// A file in it, from its top on. The whole folder without it.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub path: Option<String>,
    /// The user has read that this editor can run what is set up in this folder, and
    /// wants it. It holds for this editor and workspace until the engine ends.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub may_run: bool,
}
