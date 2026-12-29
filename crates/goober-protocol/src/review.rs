//! Comments on the lines of a file, and sending them to a coding tool.
//!
//! What a line says comes from a file, and a file can be from anybody. Show it as
//! plain text, with the characters of `HIDDEN_CHARACTERS` written out.

use std::fmt;

use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;

use crate::agents::CodingRun;
use crate::changes::CompareWith;

/// The most there can be of something here.
pub struct ReviewLimits;

impl ReviewLimits {
    /// Characters in one comment.
    pub const BODY: usize = 10_000;
    /// Lines that one comment is about.
    pub const LINES: u32 = 200;
    /// Characters of each of these lines that are kept.
    pub const LINE: usize = 1_000;
    /// Comments of one folder that are not done.
    pub const COMMENTS: usize = 500;
    /// Bytes that all of these take in an answer. Those that are done get as many
    /// once more, and so do the sends: together they fit into one message. One
    /// comment always does, whatever is in it.
    pub const LIST: usize = 1_300_000;
    /// Characters in the id that a client gives a comment.
    pub const CLIENT_ID: usize = 64;
}

// Comments --------------------------------------------------------------------

/// The lines that a comment is about, as they were when it was written.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewPlace {
    /// The file, from the top of the folder on.
    pub path: String,
    /// What it is called in the commit, if that is something else.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub old_path: Option<String>,
    pub side: ReviewSide,
    /// What the file was compared with. Of a line that was removed it says which
    /// commit has that line. Left out, somebody was looking at the whole file.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub compare: Option<CompareWith>,
    /// Counted from 1, as in `files.diff`.
    pub start_line: u32,
    /// The last one of them, so it can be the same.
    pub end_line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewSide {
    /// Lines that the file has.
    New,
    /// Lines that were removed. They have the numbers that they had.
    Old,
}

/// A comment of the user's on some lines of a file.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewComment {
    pub id: String,
    /// What the client called it when it stored it.
    pub client_id: Option<String>,
    pub state: ReviewState,
    pub place: ReviewPlace,
    /// What the lines said when the comment was written, without the line break at
    /// the end. Null for a file that may contain secrets: what it says is not kept.
    pub quote: Option<String>,
    pub body: String,
    /// How it stands with these lines now. A comment never moves to other lines.
    pub lines: ReviewLines,
    /// The last send that it was in. Null for one that was never sent.
    pub send_id: Option<String>,
    /// Another number with each change to it. `review.update` wants it.
    pub revision: u64,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
    pub changed_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewState {
    Draft,
    /// It is in a send that has not gone yet.
    Queued,
    Sent,
    /// Whoever got it has finished a turn since then. That says nothing about
    /// whether it was done.
    Answered,
    /// The user has said so. Nobody else does.
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewLines {
    /// They say the same in the same place.
    Current,
    /// Something else is there now.
    Changed,
    FileMissing,
    /// Nobody could look at the file in time, or nothing was kept to compare with.
    Unknown,
}

/// Parameters of `review.add`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct AddReviewComment {
    /// The workspace, or a worktree that a build has for itself.
    pub workspace_id: String,
    /// Letters, digits and dashes. A comment that is added again with the same one
    /// is not stored again, and the answer is the one that is there.
    pub client_id: String,
    pub place: ReviewPlace,
    /// What was on screen in these lines, with `\n` between them. Left out for a
    /// file that may contain secrets, and not kept for one in any case.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub quote: Option<String>,
    pub body: String,
}

/// Parameters of `review.update`. Only a draft can be changed: what somebody has
/// got stays as they have it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct UpdateReviewComment {
    pub id: String,
    pub body: String,
    /// The one that the client has seen. With another one nothing is changed.
    pub revision: u64,
    /// The user still writes, and this only makes sure that nothing gets lost. What
    /// the comment said before is deleted for good once this is false.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<bool>"))]
    pub writing: bool,
}

/// Parameters of `review.mark_done`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct MarkReviewDone {
    pub id: String,
    /// False takes it back.
    pub done: bool,
}

/// Parameters of `review.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ListReview {
    pub workspace_id: String,
}

/// The answer of `review.list`: everything about one folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewList {
    /// By their files, and in each of these by their lines.
    pub comments: Vec<ReviewComment>,
    /// The sends that these comments name, and notes that wait. The last one comes
    /// first.
    pub sends: Vec<ReviewSend>,
}

/// The answer of `review.delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewPurge {
    /// Like `TextPurge.finished`.
    pub finished: bool,
    /// Like `TextPurge.blocked_by`.
    pub blocked_by: Option<String>,
    /// The threads that still have it, in the message that they began with. Other
    /// comments can be in there too, and agents have answered it. It goes when that
    /// message is deleted.
    pub threads: Vec<ReviewInThread>,
}

// Sending ---------------------------------------------------------------------

/// A text that was sent, or that waits for that.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewSend {
    pub id: String,
    pub workspace_id: String,
    pub source: ReviewSource,
    pub state: ReviewSendState,
    pub via: ReviewVia,
    /// The run that gets it. Null for a new one that has not started.
    pub run_id: Option<String>,
    /// Why it still waits, or why it did not go. Null when there is nothing to say
    /// but that the run is at work. For one that was sent it is `run_ended` when the
    /// program ended and never said that it had begun with it.
    #[cfg_attr(test, ts(as = "Option<ReviewReason>"))]
    pub reason: Option<String>,
    /// What the user has written, for a note that waits or that did not go. Null for
    /// all others.
    pub note: Option<String>,
    /// Where agents have it, when it went to some. Null for all others.
    pub thread: Option<ReviewInThread>,
    /// The session whose plan it is, for a handoff. Null for all others.
    pub plan_session_id: Option<String>,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
    pub sent_at: Option<i64>,
}

/// The thread of a session that began with a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewInThread {
    pub session_id: String,
    pub thread_id: String,
    /// Who was asked, in this order.
    pub agent_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewSource {
    Comments,
    /// Text of the user's own.
    Note,
    /// The plan of a session, for a run that was open already. See `handoff.confirm`.
    Handoff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewSendState {
    Queued,
    Sent,
    /// The user has taken it back before it went.
    Cancelled,
    /// It did not go, and its comments are drafts again.
    ReturnedToDraft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewVia {
    /// As the one argument that a coding tool starts with.
    Argv,
    /// As a message in a session.
    Chat,
    /// The user has copied it and takes it there.
    Copied,
}

/// Why a send waits longer than until the end of a turn, or did not go. A later
/// engine can have others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewReason {
    /// The run asks the user something.
    NeedsYou,
    /// Its turn was broken off, so what it was doing is not finished.
    Interrupted,
    /// Its turn has ended with an error.
    Errored,
    /// Its turn is over, and something that it has started goes on.
    BackgroundWork,
    /// It did not say whether something goes on beside it.
    BackgroundUnknown,
    /// Its program has ended.
    RunEnded,
    /// Its program has ended, and somebody has opened it again.
    Reopened,
    /// It could not be parked or could not go on. Nobody knows more.
    NotTaken,
    /// The folder that it works in was moved or replaced, so nothing was started there.
    FolderChanged,
    /// The engine was started again, and that ends every yes.
    EngineRestarted,
    /// The run is in another conversation than the one that it was sent to.
    ConversationChanged,
    /// Something in it was deleted for good while it waited. Only for a plan: comments
    /// are gone themselves then.
    ContentPurged,
}

/// Parameters of `review.preview`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct PreviewReview {
    pub workspace_id: String,
    pub what: ReviewWhat,
    pub to: ReviewTarget,
}

/// What is sent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewWhat {
    Comments(ReviewComments),
    /// Text of the user's own, as it is.
    Note(ReviewNote),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewComments {
    /// All of this folder. In the text they are in the order of `review.list`.
    pub ids: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewNote {
    pub text: String,
}

/// Who gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewTarget {
    /// A run that there is. It has to work in this folder.
    Run(ReviewRun),
    /// A new one, which works in this folder.
    NewRun(ReviewNewRun),
    /// Agents who take part in a session of the same project.
    Chat(ReviewAgents),
    /// Whatever this engine does not know.
    #[serde(other)]
    #[cfg_attr(test, ts(skip))]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewRun {
    pub run_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts", optional_fields))]
pub struct ReviewNewRun {
    /// Such as `codex`. Left out, it is the project's own, or else the one in the
    /// settings.
    #[serde(default)]
    pub tool: Option<String>,
    /// The session that it is started from.
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewAgents {
    pub session_id: String,
    /// They answer in this order. Nobody who is only named in the text is asked.
    pub agent_ids: Vec<String>,
}

/// The answer of `review.preview`. Nothing was sent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewPreview {
    /// For `review.send` or `review.copied`, once.
    pub preview_id: String,
    pub expires_in_ms: u64,
    /// All of what is sent, to the letter.
    pub text: String,
    /// The same in pieces, so that each comment can be found in it. Put together
    /// they are `text`.
    pub parts: Vec<ReviewPart>,
    /// In bytes for a coding tool, and in characters for agents.
    pub size: u32,
    pub limit: u32,
    pub how: ReviewHow,
    /// Why it would wait longer than until the end of a turn.
    #[cfg_attr(test, ts(as = "Option<ReviewReason>"))]
    pub reason: Option<String>,
    /// Why `how` is `by_hand`. Null when it is something else.
    pub by_hand: Option<ReviewByHand>,
    /// Such as `claude`. Null when agents get it.
    pub tool: Option<String>,
    pub run_id: Option<String>,
    /// Another text when the run is in another conversation. It says nothing else.
    /// Null for a new run, for agents, and while nobody knows which one it is.
    pub conversation: Option<String>,
    /// The thread that begins with it, when agents get it. Null for a coding tool.
    pub thread: Option<ReviewThread>,
    /// Nothing was said in that conversation yet, so it begins with the text. False for
    /// a new run, and when nobody can say.
    pub begins: bool,
    /// The comments whose lines are left out of the text, because their files may
    /// contain secrets.
    pub without_quote: Vec<String>,
    /// Where a key seems to be in the text. A help and no promise: it can be none, and
    /// there can be others. It is sent all the same.
    pub keys: Vec<ReviewKey>,
}

/// A line that looks like it has a key in it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewKey {
    /// `file` for a line that is quoted, and `user` for what the user has written.
    pub from: ReviewPartFrom,
    /// The file that the comment is on. Null in a text of the user's own.
    pub path: Option<String>,
    pub side: ReviewSide,
    /// In the file, and for what is written in a comment the last line that it is
    /// about. In a text of the user's own the line of that.
    pub line: u32,
}

/// A thread that a send would begin.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewThread {
    pub session_id: String,
    /// What it will be called. The name of a branch is in it.
    pub title: String,
    /// Who answers there. If one of them has another provider or model by then,
    /// nothing is sent.
    pub agents: Vec<ReviewAgent>,
}

/// An agent, and who gets everything that it is asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewAgent {
    pub id: String,
    pub provider: String,
    pub model: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewPart {
    pub from: ReviewPartFrom,
    /// The comment that it is about. Null for what is not about one.
    pub comment_id: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewPartFrom {
    /// Goober says where something is, and what is quoted.
    Goober,
    /// Lines of a file.
    File,
    User,
}

/// What `review.send` would do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewHow {
    /// The run has nothing to do. Its program is ended, and its conversation goes
    /// on with the text.
    Now,
    /// The run is at work. The same happens when its turn is over.
    Waits,
    /// The program of the run has ended, and its conversation goes on.
    Resumes,
    Starts,
    /// A thread begins with it in a session, and agents answer there.
    Asks,
    /// Goober cannot send it. The user can copy the text and paste it.
    ByHand,
}

/// Why only the user can take a text to a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub enum ReviewByHand {
    /// The tool does not say what still goes on beside it, so it cannot be ended
    /// for this. Once its program has ended, its conversation can go on.
    CannotPark,
    /// Nobody is certain which conversation the run was in.
    ConversationUnknown,
}

/// Parameters of `review.send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct SendReview {
    pub preview_id: String,
    /// Of the terminal of a coding tool. For agents it says nothing.
    pub cols: u16,
    pub rows: u16,
}

/// Parameters of `review.send_now`: a send that waits, although nothing says that
/// its run has finished what it was doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct SendReviewNow {
    pub id: String,
    /// Its `reason`, as the user has read it. When its run was opened again since
    /// then, nothing is ended and nothing is sent.
    #[cfg_attr(test, ts(as = "Option<ReviewReason>"))]
    pub reason: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

/// Parameters of `review.copied`: the user has taken the text of this preview, and
/// brings it to the tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewCopied {
    pub preview_id: String,
}

/// The answer of `review.send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "review.ts"))]
pub struct ReviewSent {
    pub send: ReviewSend,
    /// The run that has it. Null while it waits.
    pub run: Option<CodingRun>,
}

// Whoever prints one of these prints no text of anybody's -----------------------

macro_rules! prints_without_text {
    ($($name:ident),*) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )*};
}
prints_without_text!(
    ReviewPlace,
    ReviewComment,
    AddReviewComment,
    UpdateReviewComment,
    PreviewReview,
    ReviewWhat,
    ReviewNote,
    ReviewKey,
    ReviewPreview,
    ReviewThread,
    ReviewPart,
    ReviewSend
);

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn printing_shows_nothing_that_somebody_wrote() {
        let place = json!({"path": "canary", "side": "new", "start_line": 1, "end_line": 1});
        let add = json!({"workspace_id": "w", "client_id": "c", "place": place,
            "quote": "canary", "body": "canary"});
        let add: AddReviewComment = serde_json::from_value(add).expect("reads");
        let update = json!({"id": "x", "body": "canary", "revision": 3});
        let update: UpdateReviewComment = serde_json::from_value(update).expect("reads");
        let note = json!({"workspace_id": "w", "what": {"kind": "note", "text": "canary"},
            "to": {"kind": "new_run"}});
        let note: PreviewReview = serde_json::from_value(note).expect("reads");
        for printed in [
            format!("{add:?}"),
            format!("{:?}", add.place),
            format!("{update:?}"),
            format!("{note:?}"),
            format!("{:?}", note.what),
        ] {
            assert!(!printed.contains("canary"), "{printed}");
        }
    }

    /// Whoever sends says which preview, and nothing about what it says or who
    /// gets it.
    #[test]
    fn a_send_has_nothing_of_its_own() {
        let send = |value| serde_json::from_value::<SendReview>(value);
        let good = json!({"preview_id": "x", "cols": 80, "rows": 24});
        assert!(send(good.clone()).is_ok());
        for more in ["text", "what", "to", "run_id", "tool", "comment_ids"] {
            let mut bad = good.clone();
            bad[more] = "x".into();
            assert!(send(bad).is_err(), "{more}");
        }
    }

    #[test]
    fn somebody_else_to_send_to_is_no_mistake_in_the_form() {
        let to = |value| serde_json::from_value::<ReviewTarget>(value);
        let later = to(json!({"kind": "somebody", "id": "x"}));
        assert_eq!(later.expect("is one"), ReviewTarget::Unknown);
        assert!(to(json!({"kind": "run"})).is_err());
        assert!(to(json!({"kind": "run", "run_id": "x", "text": "x"})).is_err());
    }
}
