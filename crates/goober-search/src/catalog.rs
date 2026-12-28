//! What can be found, and what never can.
//!
//! Every column of the database that points at a text is in [`TEXTS`], and every
//! kind of message and session is in the lists below it. A test compares them
//! with the schema. So whoever adds a text has to say here whether it can be
//! found, and nothing gets into the index, or stays out of it, by accident.

use goober_protocol::search::SearchKind;

/// How much of a message is indexed, in code points from its start.
pub const MESSAGE_CHARS: usize = 4_096;

/// What becomes of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// It is what the thing is called.
    Title(SearchKind),
    /// It is something else that the thing is found by.
    Body(SearchKind),
    /// It is never indexed, and why.
    Never(&'static str),
}

use SearchKind::{Agent, Channel, Message, PlanDocument, Project, Session, Thread};
use Use::{Body, Never, Title};

/// Why the places of folders and repositories are left out.
const PLACE: &str = "where something is on the drive";
const REVIEW: &str = "a review of files quotes what is in them";
const ASSISTANT: &str = "what the assistant was asked and what it found";
/// Suggestions that nobody has accepted are among them, and every old version.
const TASK: &str = "a project's list shows its tasks, and they are not found elsewhere yet";

/// Answers that nobody chose are among them, and so is every old version.
const DECISION: &str = "a project's list shows its decisions, and they are not found elsewhere yet";

/// Each text column: its table, its name, and what it is used for.
#[rustfmt::skip]
pub const TEXTS: &[(&str, &str, Use)] = &[
    ("agent", "handle_content_id", Body(Agent)),
    ("agent", "name_content_id", Title(Agent)),
    ("agent", "persona_content_id", Never("instructions, which are long and alike")),
    ("assistant_action", "args_content_id", Never(ASSISTANT)),
    ("assistant_action", "connection_label_content_id", Never(ASSISTANT)),
    ("assistant_action", "result_content_id", Never(ASSISTANT)),
    ("assistant_approval", "args_content_id", Never(ASSISTANT)),
    ("assistant_approval", "card_content_id", Never(ASSISTANT)),
    ("build_worktree", "base_ref_content_id", Never(PLACE)),
    ("build_worktree", "branch_content_id", Never(PLACE)),
    ("build_worktree", "name_content_id", Never(PLACE)),
    ("build_worktree", "path_content_id", Never(PLACE)),
    ("build_worktree", "trash_content_id", Never(PLACE)),
    ("channel", "name_content_id", Title(Channel)),
    ("channel", "purpose_content_id", Body(Channel)),
    ("coding_run", "brief_content_id", Never("a run cannot be found, and its brief repeats a session")),
    ("coding_run", "cwd_content_id", Never(PLACE)),
    ("coding_run", "title_content_id", Never("whatever gets into the output of a tool can set it")),
    ("decision_option", "text_content_id", Never(DECISION)),
    ("decision_version", "question_content_id", Never(DECISION)),
    ("decision_version", "why_content_id", Never(DECISION)),
    ("mcp_attempt", "name_content_id", Never("another program chose it")),
    ("mcp_pairing", "name_content_id", Never("another program chose it")),
    ("message", "body_content_id", Body(Message)),
    ("message_read", "what_content_id", Never("it names files, and the message shows them")),
    ("plan_document_proposal", "edits_content_id", Never("changes that nobody took are among them")),
    // Of the newest version. An older one is in the history of its document.
    ("plan_document_version", "body_content_id", Body(PlanDocument)),
    ("plan_document_version", "title_content_id", Title(PlanDocument)),
    ("profile", "about_content_id", Never("the profile is a setting")),
    ("profile", "call_me_content_id", Never("the profile is a setting")),
    ("profile", "name_content_id", Never("the profile is a setting")),
    ("project", "name_content_id", Title(Project)),
    ("project", "purpose_content_id", Body(Project)),
    ("repository", "copy_content_id", Never("names ignored files")),
    ("repository", "default_base_ref_content_id", Never(PLACE)),
    ("repository", "git_common_dir_content_id", Never(PLACE)),
    ("repository", "main_path_content_id", Never(PLACE)),
    ("repository", "name_content_id", Never(PLACE)),
    ("repository", "setup_content_id", Never("a command can hold a secret")),
    ("review_comment", "anchor_content_id", Never(REVIEW)),
    ("review_comment", "body_content_id", Never(REVIEW)),
    ("review_comment", "quote_content_id", Never(REVIEW)),
    ("review_send", "brief_content_id", Never(REVIEW)),
    ("review_send", "message_content_id", Never(REVIEW)),
    ("review_send", "rendered_content_id", Never(REVIEW)),
    ("session", "profile_content_id", Never("the profile is a setting")),
    ("session", "title_content_id", Title(Session)),
    ("setting", "value_content_id", Never("the app finds its settings by itself")),
    ("setting_change", "new_content_id", Never("the app finds its settings by itself")),
    ("setting_change", "old_content_id", Never("the app finds its settings by itself")),
    ("task_version", "acceptance_content_id", Never(TASK)),
    ("task_version", "details_content_id", Never(TASK)),
    ("task_version", "title_content_id", Never(TASK)),
    ("terminal", "cwd_content_id", Never(PLACE)),
    ("terminal", "name_content_id", Never("a terminal cannot be found yet")),
    ("thread", "title_content_id", Title(Thread)),
    ("work_layout_file", "path_content_id", Never("the paths of files have an index of their own")),
    ("workspace", "base_ref_content_id", Never(PLACE)),
    ("workspace", "branch_content_id", Never(PLACE)),
    ("workspace", "name_content_id", Never(PLACE)),
    ("workspace", "path_content_id", Never(PLACE)),
    ("workspace", "trash_content_id", Never(PLACE)),
];

/// The kinds of message, and whether messages of that kind can be found. The
/// app's own notices cannot: one of them has the text of the profile for a body.
/// A message that tells of a decision has no text of its own.
pub const MESSAGE_KINDS: &[(&str, bool)] = &[
    ("assistant_card", false),
    ("assistant_tool", false),
    ("chat", true),
    ("decision", false),
    ("handoff", true),
    ("merge", true),
    ("recap", true),
    ("review", true),
    ("system", false),
];

/// The kinds of session, and whether they and what is in them can be found.
/// Nobody finds the assistant's conversation, least of all the assistant.
pub const SESSION_KINDS: &[(&str, bool)] = &[("assistant", false), ("chat", true)];

/// The names that can be found, as a list for SQL.
pub(crate) fn found(kinds: &[(&str, bool)]) -> String {
    let found = kinds.iter().filter(|(_, found)| *found);
    let found = found.map(|(name, _)| format!("'{name}'"));
    found.collect::<Vec<_>>().join(", ")
}
