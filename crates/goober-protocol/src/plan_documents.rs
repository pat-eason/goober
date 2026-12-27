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
    /// In use in one project at once.
    pub const DOCUMENTS: usize = 20;
    /// Of a project, made by anybody but the user, with those in the archive.
    pub const BY_OTHERS: usize = 10;
    /// In one call of `docs.edit`.
    pub const EDITS: usize = 20;
    /// All texts of one such call together, as UTF-8.
    pub const EDITS_BYTES: usize = 24 * 1024;
}

/// Parameters of `agent.set_plan_documents`: whether this agent can read and
/// write the plan documents of a session while it replies there. It is off for a
/// new agent. From then on it counts for every reply that is not finished, also
/// for one that is being written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct SetAgentPlanDocuments {
    pub id: String,
    pub on: bool,
}

/// A plan document that an agent has written in for a reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct ReplyDocument {
    pub id: String,
    /// The one that it has now. Purged when the document is.
    pub title: StoredText,
    /// The last version that the reply made. Null when all that it wanted to
    /// change waits for the user, or did.
    pub version: Option<u32>,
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
    /// It comes from a connected tool, or from an agent that had read what one
    /// wrote. Goober doesn't know what such a tool has seen.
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
    /// How many changes wait for the user. They are in [`PlanDocumentText`].
    pub waiting: u32,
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
    /// The changes that wait for the user, the oldest first. They are changes of
    /// the newest version, whichever version the text is of.
    pub proposals: Vec<PlanDocumentProposal>,
}

/// A change that somebody else than the user wants, which waits because it touches
/// what is the user's. A connected tool can only propose. Nothing in the document
/// is different until the user takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentProposal {
    pub id: String,
    /// The version that its writer had read.
    pub base_version: u32,
    pub written_by: DecisionWriter,
    /// The version that it becomes has these.
    pub marks: PlanDocumentMarks,
    /// The message that it was written with, as far as Goober knows.
    pub message_id: Option<String>,
    pub edits: Vec<PlanDocumentProposedEdit>,
    /// Whether it can still be taken. The text can have changed since, so that a
    /// passage isn't there any more.
    pub fits: bool,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
}

/// One of the edits of a proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentProposedEdit {
    /// What it replaces. Null for text at the end of the document.
    pub old: Option<String>,
    /// Empty when the passage goes away.
    pub new: String,
    /// The lines of the newest version that it is in. Null for text at the end,
    /// and when the proposal doesn't fit any more.
    pub lines: Option<PlanDocumentLines>,
}

/// The answer of `docs.changes`: what is different in the newest version from the
/// one that the user said they have read, line by line.
///
/// It compares two texts to show something, and says nothing about who wrote what
/// that isn't stored with the lines. A line break at the very end is no
/// difference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentChanges {
    pub document: PlanDocument,
    /// The version that it is compared with. Null when the user hasn't read any.
    /// Then the whole text is new.
    pub since: Option<u32>,
    /// The title of that version, if it has another one now.
    pub title_before: Option<StoredText>,
    /// How many lines of that version aren't there any more, and how many are
    /// there that it didn't have. A line that was changed is one of each.
    pub lines_gone: u32,
    pub lines_new: u32,
    /// From the beginning of the text to its end. Everything in between is as it
    /// was.
    pub changes: Vec<PlanDocumentChange>,
}

/// A place where two versions differ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentChange {
    /// The line of the newest text that it comes after. 0 for its beginning.
    pub after_line: u32,
    /// The lines that aren't there any more, with who wrote them. Their numbers
    /// are those of the older text.
    pub gone: Vec<PlanDocumentPart>,
    /// The lines that are there now and were not.
    pub new: Vec<PlanDocumentPart>,
}

/// Lines with what they say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentPart {
    pub passage: PlanDocumentPassage,
    /// With the line breaks. A character that nobody sees is written out, as in
    /// [`PlanDocumentText::text`].
    pub text: String,
}

/// Lines beside each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentLines {
    /// Counted from 1.
    pub from_line: u32,
    pub lines: u32,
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
/// Each save is a version with the whole text, and is kept. So an editor saves
/// when the user pauses or leaves, and not with each key. The same text again
/// makes no version.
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

/// Parameters of `docs.edit`: all of the edits or none of them. Every `old` is
/// looked up in the text of the base version, and none may reach into another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct EditPlanDocument {
    pub id: String,
    /// The version that was read. With an older one than the newest nothing is
    /// changed, and the error is `document_changed`.
    pub base_version: u32,
    pub edits: Vec<PlanDocumentEdit>,
}

/// One change of a text. `old` has to be there exactly once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub enum PlanDocumentEdit {
    Replace(ReplaceInPlanDocument),
    Append(AppendToPlanDocument),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct ReplaceInPlanDocument {
    pub old: String,
    /// Empty to take the passage out.
    pub new: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct AppendToPlanDocument {
    /// It begins on a line of its own, at the end.
    pub append: String,
}

/// Parameters of `docs.take` and `docs.leave`.
///
/// Taking applies the edits to the text as it is now, as a version of whoever
/// wrote them. When they don't fit any more nothing is changed, the proposal is
/// over, and the error is `proposal_stale`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct PlanDocumentProposalId {
    pub proposal_id: String,
}

/// Parameters of `docs.restore`: the text and the title of an older version again,
/// as a new one. Nothing is deleted, so there is a way back from this too. If
/// both are as they are now, there is no new version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct RestorePlanDocument {
    pub id: String,
    /// The one to go back to.
    pub version: u32,
    /// The newest one that was on the screen. If there is a newer one by now,
    /// nothing is changed, and the error is `document_changed`.
    pub base_version: u32,
}

/// Parameters of `docs.move`: the plan of another session, or none. Nothing else
/// about the document changes. The same call the other way round takes it back.
///
/// Neither end can be left out, so that nothing moves by an omission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct MovePlanDocument {
    pub id: String,
    /// The plan that the user has seen it in. Null for none. If it is in another
    /// one by now, the error is `document_moved`.
    #[serde(deserialize_with = "Option::deserialize")]
    pub from_session: Option<String>,
    /// An open session of the same project. Null for none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub to_session: Option<String>,
}

/// Parameters of `docs.seen`. What was seen and read never becomes less.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "plan_documents.ts"))]
pub struct SeenPlanDocument {
    pub id: String,
    /// The one that was on the screen. A newer one that came in the meantime is
    /// still new.
    pub version: u32,
    /// The user said that they have read it. Only then do the marks go away that
    /// it and those before it have.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub read_it: bool,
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

    #[test]
    fn an_edit_is_one_of_two() {
        let read = |it: serde_json::Value| serde_json::from_value::<PlanDocumentEdit>(it).ok();
        let old = read(serde_json::json!({ "old": "a", "new": "" }));
        assert!(matches!(old, Some(PlanDocumentEdit::Replace(_))));
        let end = read(serde_json::json!({ "append": "a" }));
        assert!(matches!(end, Some(PlanDocumentEdit::Append(_))));
        for neither in [
            serde_json::json!({ "old": "a" }),
            serde_json::json!({ "new": "a" }),
            serde_json::json!({ "old": "a", "new": "b", "append": "c" }),
            serde_json::json!({ "append": "a", "at": 1 }),
            serde_json::json!({}),
        ] {
            assert_eq!(read(neither.clone()), None, "{neither}");
        }
    }

    #[test]
    fn a_move_says_where_from_and_where_to() {
        let read = |it: serde_json::Value| serde_json::from_value::<MovePlanDocument>(it).is_ok();
        assert!(read(
            serde_json::json!({ "id": "d", "from_session": null, "to_session": "s" })
        ));
        for less in [
            serde_json::json!({ "id": "d", "from_session": "s" }),
            serde_json::json!({ "id": "d", "to_session": null }),
        ] {
            assert!(!read(less.clone()), "{less}");
        }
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
