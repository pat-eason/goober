//! What the user is shown before something is sent: the text to the letter, who
//! gets it, and what a send would do.
//!
//! It is made here for the preview, and once more in the transaction in which
//! something is sent. If a single byte of it is different then, nothing is sent.

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use goober_agents::prompt::{self, FIRST_LINE, Guard};
use goober_agents::registry;
use goober_protocol::review::{
    ReviewAgents, ReviewByHand, ReviewComments, ReviewHow, ReviewNote, ReviewReason, ReviewSource,
    ReviewState, ReviewThread, ReviewWhat,
};
use goober_store::{Id, StoreError};
use serde::Serialize;

use crate::bound::{Kind, Shown, same};
use crate::services::agents::{Takes, Until, Why};
use crate::services::workspace::{Rows, WorkspaceError};

use super::rows::{self, Folder};
use super::text::{At, Text};
use super::{asking, refused};

/// The longest text that is made at all, in bytes. It is more than any tool gets, so
/// that somebody whose text is too long can see what to leave out.
const MOST: usize = 4 * prompt::BYTES;

/// What the user wants to send.
pub(super) enum What {
    Comments(BTreeSet<String>),
    Note(String),
}

impl What {
    pub(super) fn new(what: ReviewWhat) -> Result<Self, WorkspaceError> {
        let (what, is_empty) = match what {
            ReviewWhat::Comments(ReviewComments { ids }) => {
                let is_empty = ids.is_empty();
                (Self::Comments(ids.into_iter().collect()), is_empty)
            }
            ReviewWhat::Note(ReviewNote { text }) => {
                let is_empty = text.trim().is_empty();
                (Self::Note(text), is_empty)
            }
        };
        match is_empty {
            true => Err(refused("nothing_to_send", "what: there is nothing in it")),
            false => Ok(what),
        }
    }

    pub(super) fn source(&self) -> ReviewSource {
        match self {
            Self::Comments(_) => ReviewSource::Comments,
            Self::Note(_) => ReviewSource::Note,
        }
    }
}

/// Who gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) enum To {
    Run(String),
    /// A new one, from this session.
    New(Option<String>),
    Agents(ReviewAgents),
}

/// What a preview is made of.
pub(super) struct Held {
    pub(super) folder: String,
    pub(super) what: What,
    pub(super) to: To,
    /// As it is stored, such as `claude`. None when agents get it.
    pub(super) tool: Option<String>,
    pub(super) does: Does,
    pub(super) seen: Seen,
}

/// What the user could know of the run when this was shown.
#[derive(Default)]
pub(super) struct Seen {
    /// The last event before that.
    pub(super) seq: u64,
    /// The conversation that it was in, and that is meant with it.
    pub(super) conversation: Option<String>,
    /// Nothing was said in it yet.
    pub(super) is_empty: bool,
}

impl Seen {
    /// The same for every time that it is shown, and nobody can go on with a
    /// conversation who has this. It only has to be another one for another one.
    pub(super) fn mark(&self) -> Option<String> {
        self.conversation.as_ref().map(|it| {
            let mut hasher = DefaultHasher::new();
            it.hash(&mut hasher);
            format!("{:016x}", hasher.finish())
        })
    }
}

/// What a send does. The user has seen it, so it never does more than that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Does {
    pub(super) how: ReviewHow,
    pub(super) reason: Option<ReviewReason>,
    pub(super) by_hand: Option<ReviewByHand>,
}

impl Does {
    pub(super) const STARTS: Self = Self::now(ReviewHow::Starts, None);
    pub(super) const ASKS: Self = Self::now(ReviewHow::Asks, None);

    const fn now(how: ReviewHow, reason: Option<ReviewReason>) -> Self {
        Self {
            how,
            reason,
            by_hand: None,
        }
    }

    pub(super) fn of(takes: Takes) -> Self {
        let by_hand = |why| Self {
            how: ReviewHow::ByHand,
            reason: None,
            by_hand: Some(why),
        };
        match takes {
            Takes::Now => Self::now(ReviewHow::Now, None),
            Takes::Interrupted => Self::now(ReviewHow::Now, Some(ReviewReason::Interrupted)),
            Takes::Resumes => Self::now(ReviewHow::Resumes, None),
            Takes::Later(until) => Self::now(ReviewHow::Waits, why_later(until)),
            Takes::Never(Why::CannotPark) => by_hand(ReviewByHand::CannotPark),
            Takes::Never(Why::Conversation) => by_hand(ReviewByHand::ConversationUnknown),
        }
    }
}

/// None for the end of a turn, which is what everybody expects to wait for.
pub(super) fn why_later(until: Until) -> Option<ReviewReason> {
    match until {
        Until::Turn => None,
        Until::Question => Some(ReviewReason::NeedsYou),
        Until::Background => Some(ReviewReason::BackgroundWork),
        Until::Error => Some(ReviewReason::Errored),
    }
}

/// Everything that the user agrees to. Its bytes are what is compared.
#[derive(Serialize)]
struct Facts<'a> {
    folder: &'a str,
    path: Option<&'a str>,
    to: &'a To,
    tool: Option<&'a str>,
    /// With the provider and the model of everybody who answers there.
    thread: Option<&'a ReviewThread>,
    /// Each with the number of its last change.
    comments: Vec<(&'a str, u64)>,
    text: &'a str,
}

/// The same as it is at this moment.
pub(super) struct Now {
    pub(super) folder: Folder,
    pub(super) comments: Vec<(Id, u64)>,
    /// The one that begins, when agents get it.
    pub(super) thread: Option<ReviewThread>,
    /// What was written, before anything is written out for the tool.
    pub(super) raw: String,
    /// What the tool or the agents get, to the letter.
    pub(super) text: String,
    pub(super) pieces: Text,
    bytes: Vec<u8>,
}

impl Held {
    /// What stands before all of it. A message of the user's says itself who has
    /// sent it, and a tool has to be told.
    pub(super) fn first(&self) -> String {
        match self.tool {
            Some(_) => format!("{FIRST_LINE}\n\n"),
            None => String::new(),
        }
    }

    /// What its tool takes for a command, and what therefore gets written out. An
    /// agent takes nothing for one.
    pub(super) fn guard(&self) -> Result<Guard, WorkspaceError> {
        let Some(tool) = &self.tool else {
            return Ok(Guard::NONE);
        };
        let adapter = registry::named(tool);
        let adapter = adapter.ok_or_else(|| {
            refused(
                "coding_tool_unknown",
                "tool: Goober does not run a coding tool with this name yet",
            )
        })?;
        Ok(adapter.guard())
    }

    /// Look all of it up. Of the comments only those are in it that are still there,
    /// in this folder and not sent.
    pub(super) fn now(&self, db: &impl Rows) -> Result<Now, WorkspaceError> {
        let folder = rows::folder(db, &self.folder)?;
        let (pieces, comments) = match &self.what {
            What::Note(note) => (Text::of_note(note), Vec::new()),
            What::Comments(ids) => {
                let mut all = rows::list(db, &folder)?.comments;
                all.retain(|it| it.state == ReviewState::Draft && ids.contains(&it.id));
                let ids = all.iter().map(|it| Ok((Id::parse(&it.id)?, it.revision)));
                let ids = ids.collect::<Result<_, StoreError>>()?;
                let at = match self.to {
                    To::Agents(_) => At::Branch(folder.branch.as_deref()),
                    To::Run(_) | To::New(_) => At::ThisFolder,
                };
                (Text::of_comments(&all, at), ids)
            }
        };
        let thread = match &self.to {
            To::Agents(to) => Some(asking::thread(db, &folder, to)?),
            To::Run(_) | To::New(_) => None,
        };
        let too_long = || {
            refused(
                "review_too_long",
                "this is far more than anybody can get at once; leave something out",
            )
        };
        let raw = pieces.whole();
        if raw.len() > MOST {
            return Err(too_long());
        }
        let written_out = prompt::written_out(&raw, self.guard()?);
        let text = self.first() + &written_out;
        if text.len() > MOST {
            return Err(too_long());
        }
        let facts = Facts {
            folder: &self.folder,
            path: folder.path.as_deref(),
            to: &self.to,
            tool: self.tool.as_deref(),
            thread: thread.as_ref(),
            comments: comments.iter().map(|(id, at)| (id.as_str(), *at)).collect(),
            text: &text,
        };
        let bytes = serde_json::to_vec(&facts);
        let bytes = bytes.map_err(|err| StoreError::Invalid(err.to_string()))?;
        Ok(Now {
            folder,
            comments,
            thread,
            raw,
            text,
            pieces,
            bytes,
        })
    }

    /// Whether each comment that was asked for is in `now`.
    pub(super) fn has_all(&self, now: &Now) -> bool {
        match &self.what {
            What::Comments(ids) => ids.len() == now.comments.len(),
            What::Note(_) => true,
        }
    }
}

impl Now {
    pub(super) fn bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    /// Only what the user has seen.
    pub(super) fn check(&self, shown: &Shown<Held>) -> Result<(), WorkspaceError> {
        shown.check(&self.bytes)
    }

    pub(super) fn comment_ids(&self) -> Vec<Id> {
        self.comments.iter().map(|(id, _)| id.clone()).collect()
    }
}

/// The error for something that is not what the user was shown.
pub(super) fn changed() -> WorkspaceError {
    // These two are never the same.
    let changed = same(Kind::Review, &true, &false);
    changed.expect_err("true is not false")
}
