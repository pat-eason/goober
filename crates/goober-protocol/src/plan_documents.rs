//! Documents that the user and the agents write while they plan.
//!
//! A document is in the plan of one session. Goober keeps it, and it is no file
//! in a project. Whatever changes it makes a new version, and each says who wrote
//! it. `docs/PLAN-DOCUMENTS.md` says what the rules are.
//!
//! Show every text here as text: an agent can have written it. HTML in it means
//! nothing, and a comment is a line like any other.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::decisions::DecisionWriter;
use crate::tasks::PlanScope;
use crate::workspace::StoredText;

/// The most that a document can have. Clients get them as
/// `PLAN_DOCUMENT_LIMITS`.
pub struct PlanDocumentLimits;

impl PlanDocumentLimits {
    /// As UTF-8.
    pub const BYTES: usize = 64 * 1024;
    pub const LINES: usize = 4_000;
    /// In code points.
    pub const TITLE: usize = 120;
}

/// Whether a document is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub enum PlanDocumentState {
    Active,
    /// Out of the way. Nothing in it changes until it is back.
    Archived,
}

impl PlanDocumentState {
    /// As it is stored.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }

    /// None for a document that was deleted for good.
    pub fn from_name(name: &str) -> Option<Self> {
        let all = [Self::Active, Self::Archived];
        all.into_iter().find(|it| it.as_str() == name)
    }
}

/// What whoever wrote something had seen before that. Goober sets these, and
/// nothing in a text does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentMarks {
    /// Files of the project.
    pub read_files: bool,
    /// Pages of the web.
    pub read_web: bool,
    /// It comes from a connected tool. Goober doesn't know what that has seen.
    pub outside: bool,
}

/// A document as it is now, without its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocument {
    pub id: String,
    pub project_id: String,
    /// The session in whose plan it is. The user can move it. Null for none.
    pub plan_session_id: Option<String>,
    pub state: PlanDocumentState,
    /// The number of the newest version. They are counted from 1. Pass it along
    /// with a change, so that nothing is changed that nobody has read.
    pub version: u32,
    /// One line, with nothing hidden in it.
    pub title: StoredText,
    /// Who wrote the newest version.
    pub written_by: DecisionWriter,
    /// Who made the document.
    pub made_by: DecisionWriter,
    /// What stands for the document: all marks of the versions after the one that
    /// the user said they have read.
    pub marks: PlanDocumentMarks,
    /// How long its text is, as UTF-8.
    pub bytes: u32,
    /// The newest version that was on the screen. Null for none.
    pub seen: Option<u32>,
    /// The newest version that the user said they have read. Null for none.
    pub read: Option<u32>,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
    /// When the newest version was written.
    pub written_at: i64,
}

/// One version of a document, without its text. It never changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentVersion {
    pub version: u32,
    pub title: StoredText,
    /// Who changed something in it.
    pub written_by: DecisionWriter,
    /// Its own marks. What stands for the document is in [`PlanDocument::marks`].
    pub marks: PlanDocumentMarks,
    /// The older version that the user went back to with it.
    pub restored_from: Option<u32>,
    /// The user took a proposal, and this is what became of it.
    pub taken: bool,
    /// The message that it was written with, as far as Goober knows.
    pub message_id: Option<String>,
    pub bytes: u32,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
}

/// Lines that somebody wrote in one go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentPassage {
    /// Counted from 1.
    pub from_line: u32,
    pub lines: u32,
    pub written_by: DecisionWriter,
    /// The version in which they were written.
    pub written_in: u32,
    /// Somebody else wrote them, and the user took them.
    pub taken: bool,
}

/// The answer of `docs.get`: a document with the text of one version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentText {
    pub document: PlanDocument,
    /// The one that the text is of.
    pub version: PlanDocumentVersion,
    /// To be read. A character that nobody sees is written out, as `<U+202E>`.
    pub text: StoredText,
    /// The text as it was typed, for an editor. Null when it is the same as
    /// `text`, which only a text of the user's is not. Send this one back and not
    /// the other, or the user changes something that they didn't touch.
    pub typed: Option<String>,
    /// The lines in which something is written out, counted from 1.
    pub hidden_lines: Vec<u32>,
    /// Who wrote what, from the first line to the last. A line has the line break
    /// that ends it, so there are no lines in an empty text.
    pub passages: Vec<PlanDocumentPassage>,
}

/// Parameters of `docs.list`, the oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct ListPlanDocuments {
    pub project_id: String,
    pub scope: PlanScope,
    pub state: PlanDocumentState,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub after: Option<u64>,
    /// At most and by default `LIMITS.page`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub limit: Option<u32>,
}

/// Parameters of `docs.get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct GetPlanDocument {
    pub id: String,
    /// The newest one without it.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub version: Option<u32>,
}

/// Parameters of `docs.history`, the newest version first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentHistory {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub after: Option<u64>,
    /// At most and by default `LIMITS.page`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub limit: Option<u32>,
}

/// Parameters of `docs.create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct CreatePlanDocument {
    /// The open session whose plan it goes into.
    pub session_id: String,
    /// One line of at most 120 characters.
    pub title: String,
    /// It can be empty.
    pub text: String,
}

/// Parameters of `docs.save`: the whole text as the user wants it. What they left
/// as it was still has the name of whoever wrote it. A line that Goober can't
/// tell for sure is the user's.
///
/// The same text again makes no version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct SavePlanDocument {
    pub id: String,
    /// The version that the user was changing. With an older one than the newest
    /// nothing is saved, and the error is `document_changed`.
    pub base_version: u32,
    pub text: String,
}

/// Parameters of `docs.rename`. The same title again makes no version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct RenamePlanDocument {
    pub id: String,
    /// One line of at most 120 characters.
    pub title: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deleted_document_has_no_state() {
        for state in [PlanDocumentState::Active, PlanDocumentState::Archived] {
            assert_eq!(PlanDocumentState::from_name(state.as_str()), Some(state));
        }
        assert_eq!(PlanDocumentState::from_name("purged"), None);
    }

    /// Nobody says who they are or what they have seen.
    #[test]
    fn a_change_has_no_writer_and_no_marks() {
        let save = serde_json::json!({ "id": "d", "base_version": 1, "text": "" });
        assert!(serde_json::from_value::<SavePlanDocument>(save.clone()).is_ok());
        for more in ["written_by", "marks", "actor", "read_files"] {
            let mut with = save.clone();
            with[more] = serde_json::json!("user");
            assert!(
                serde_json::from_value::<SavePlanDocument>(with).is_err(),
                "{more}"
            );
        }
        // Leaving out the base is no way around it.
        let mut without = save;
        without
            .as_object_mut()
            .expect("an object")
            .remove("base_version");
        assert!(serde_json::from_value::<SavePlanDocument>(without).is_err());
    }
}
