//! Skills: instructions that somebody has written down for coding tools, which the
//! user can send along with a message.
//!
//! They are files in a few places, in the folders of a project and in the user's
//! home folder. A client never says where: it names a skill, and the engine knows
//! the places. A skill is text for the agents and nothing else, so nothing in it is
//! ever run.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::workspace::StoredText;

/// The places where skills are. Each of them is a folder in a project, and one in
/// the home folder, except for the last, which is only there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub enum SkillPlace {
    /// `.claude/skills`
    ClaudeSkills,
    /// `.claude/commands`
    ClaudeCommands,
    /// `.agents/skills`
    AgentsSkills,
    /// `.codex/skills`
    CodexSkills,
    /// `.codex/prompts`
    CodexPrompts,
}

/// Which skill. Two can have the same name, so it says whose it is and in which of
/// the places as well.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub struct SkillRef {
    /// As it is written behind the slash: `plan`, or `web:page` for a command that is
    /// in a folder.
    pub name: String,
    pub place: SkillPlace,
    /// The folder of the project that has it, by its id. Null for the user's own.
    pub folder_id: Option<String>,
}

/// Parameters of `skill.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub struct ListSkills {
    /// Left out for the user's own alone.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub project_id: Option<String>,
}

/// The answer of `skill.list`: those of the project, and then the user's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub struct SkillList {
    pub skills: Vec<SkillEntry>,
    /// Those that can't be used, such as one with a blank in its name or a link in a
    /// project.
    pub left_out: u32,
    /// There are more than `SKILL_LIMITS.listed`, or than an answer can have.
    pub truncated: bool,
}

/// What a list says of a skill. All of it comes from the file and is only shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub struct SkillEntry {
    pub skill: SkillRef,
    /// What the folder is called that has it, if the project has several.
    pub folder: Option<StoredText>,
    /// In one line, with everything written out that nobody would see.
    pub description: Option<String>,
    /// What to write behind the name.
    pub hint: Option<String>,
    /// How long its file is. One with more than `SKILL_LIMITS.bytes` is refused. What
    /// goes with a message can be longer, see `skill.measure`.
    pub bytes: u64,
}

/// Parameters of `skill.measure`: a message that isn't sent yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub struct MeasureSkill {
    /// Whose skill it can be. Left out for the user's own alone.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub project_id: Option<String>,
    /// All of the message. It has to begin with a slash and the name of the skill.
    pub text: String,
    pub skill: SkillRef,
}

/// The answer of `skill.measure`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub struct SkillSize {
    /// How long the text is that would go with this message now.
    pub bytes: u64,
    /// The skill has a place for what the user writes after its name. Without one it
    /// is as long whatever they write.
    pub filled_in: bool,
}

/// The skill that went with a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub struct MessageSkill {
    pub skill: SkillRef,
    /// How long the text is that the agents got.
    pub bytes: u64,
}

/// The answer of `message.skill`: what the agents got, to the letter. It is what the
/// file said when the message was sent, without what looked like a key, and with
/// everything written out that nobody would see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "skills.ts"))]
pub struct SkillText {
    pub skill: SkillRef,
    pub text: String,
}
