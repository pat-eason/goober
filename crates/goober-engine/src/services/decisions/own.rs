//! What the user writes in a decision themselves.
//!
//! An answer of their own takes nothing away from what was asked: it is a new
//! version with all that the last one had, and their answer after that.

use goober_store::{Id, RowChange, WriteTx};
use goober_tasks::decisions::key;
use goober_tasks::limits;
use goober_text::visible;

use goober_protocol::decisions::Decision;

use super::DecisionError;
use super::version::{By, Line, Version};
use crate::services::workspace::short;

/// One line that the user wrote. `field` is what the client calls it.
pub(super) fn written(
    field: &'static str,
    text: &str,
    most: usize,
) -> Result<String, DecisionError> {
    short(field, text, most)?.ok_or_else(|| {
        DecisionError::refused("name_empty", format!("{field}: there has to be one"))
    })
}

/// Whether a stored text is the same to a person as this one. It is on the
/// screen with every character that nobody sees written out.
pub(super) fn is_like(line: &Line, text: &str) -> bool {
    line.body.as_ref().is_some_and(|body| {
        let text = key(text);
        key(body) == text || key(&visible(body, "")) == text
    })
}

/// What the user takes: one of the answers that they were shown, or what they
/// wrote instead.
pub(super) enum Choice {
    Shown(u32),
    Own(String),
}

/// Where the answer is that the user took.
pub(super) struct Chosen {
    pub revision: u32,
    pub position: u32,
    /// The rows of that revision, if it is a new one.
    pub version: Vec<RowChange>,
}

impl Choice {
    pub(super) fn new(
        position: Option<u32>,
        own_text: Option<&str>,
    ) -> Result<Self, DecisionError> {
        match (position, own_text) {
            (Some(position), None) => Ok(Self::Shown(position)),
            (None, Some(text)) => Ok(Self::Own(written("own_text", text, limits::ANSWER)?)),
            _ => Err(DecisionError::refused(
                "answer_unclear",
                "choose one of the answers or write one, and not both",
            )),
        }
    }

    /// Look the answer up in `now`, or make the version that has it. The caller
    /// has made sure that `now` is what the user was shown.
    pub(super) fn settle(
        self,
        tx: &mut WriteTx<'_>,
        id: &Id,
        now: &Decision,
    ) -> Result<Chosen, DecisionError> {
        let text = match self {
            Self::Shown(position) => {
                if !now.answers.iter().any(|it| it.position == position) {
                    return Err(DecisionError::refused(
                        "answer_not_found",
                        "this decision has no such answer",
                    ));
                }
                return Ok(Chosen {
                    revision: now.revision,
                    position,
                    version: Vec::new(),
                });
            }
            Self::Own(text) => text,
        };
        let mut version = Version::read(tx, id, now.revision)?;
        if version.answers.iter().any(|it| is_like(it, &text)) {
            return Err(repeated());
        }
        // The place after what was offered is the user's. An answer that they
        // wrote there before makes room, and the version before this one has it.
        version.answers.truncate(limits::ANSWERS);
        version.answers.push(Line::new(tx, text, By::USER));
        let revision = now.revision + 1;
        Ok(Chosen {
            revision,
            position: u32::try_from(version.answers.len()).unwrap_or(u32::MAX),
            version: version.rows(id, revision),
        })
    }
}

pub(super) fn repeated() -> DecisionError {
    DecisionError::refused(
        "answer_repeated",
        "there is an answer like this already, and no two can look the same",
    )
}
