//! What a decision says, as it is stored.
//!
//! A version is never changed. Whoever has something else to say makes another
//! one, and what that takes over from the one before it keeps the same text and
//! the same writer: nothing here can say of an agent's words that they are the
//! user's.

use goober_protocol::decisions::DecisionWriterKind;
use goober_store::{ContentId, Id, Row, RowChange, StoreError, Value, WriteTx};
use goober_text::visible;

use super::{DECISION, DecisionError, no_decision};
use crate::services::workspace::Rows;

/// Whose words they are, with everything that is stored about that.
#[derive(Debug, Clone)]
pub(super) struct By {
    pub kind: DecisionWriterKind,
    pub agent: Option<Id>,
    pub pairing: Option<Id>,
    /// The message that has them.
    pub message: Option<Id>,
}

/// The columns of a [`By`].
type Stored = (String, Option<String>, Option<String>, Option<String>);

impl By {
    pub(super) const USER: Self = Self {
        kind: DecisionWriterKind::User,
        agent: None,
        pairing: None,
        message: None,
    };

    pub(super) fn is_user(&self) -> bool {
        self.kind == DecisionWriterKind::User
    }

    fn stored(row: &Row<'_>, at: usize) -> rusqlite::Result<Stored> {
        Ok((
            row.get(at)?,
            row.get(at + 1)?,
            row.get(at + 2)?,
            row.get(at + 3)?,
        ))
    }

    fn read((kind, agent, pairing, message): Stored) -> Result<Self, StoreError> {
        let id = |it: Option<String>| it.as_deref().map(Id::parse).transpose();
        Ok(Self {
            // The schema allows no other. A later one was not the user.
            kind: DecisionWriterKind::from_name(&kind).unwrap_or(DecisionWriterKind::Outside),
            agent: id(agent)?,
            pairing: id(pairing)?,
            message: id(message)?,
        })
    }

    fn columns(&self) -> [(&'static str, Value); 5] {
        [
            ("written_by", self.kind.as_str().into()),
            ("agent_id", self.agent.as_ref().into()),
            ("pairing_id", self.pairing.as_ref().into()),
            ("source_message_id", self.message.as_ref().into()),
            ("created_seq", Value::SEQ),
        ]
    }
}

/// A question or an answer.
#[derive(Debug, Clone)]
pub(super) struct Line {
    pub text: ContentId,
    /// None once it was deleted.
    pub body: Option<String>,
    pub by: By,
    /// Whose idea the writer says that an answer is.
    pub named: Option<Id>,
}

impl Line {
    /// A new text.
    pub(super) fn new(tx: &mut WriteTx<'_>, body: String, by: By) -> Self {
        Self {
            text: tx.text(DECISION, body.clone()),
            body: Some(body),
            by,
            named: None,
        }
    }

    /// Whether this is what was on the screen: with every character that nobody
    /// sees written out.
    pub(super) fn is_shown_as(&self, text: &str) -> bool {
        let body = self.body.as_ref();
        body.is_some_and(|body| body == text || visible(body, "") == text)
    }
}

/// Which answer the writer of the question would take, and why.
#[derive(Debug, Clone)]
pub(super) struct Opinion {
    /// From 1 on.
    pub take: u32,
    pub why: Option<ContentId>,
}

#[derive(Debug, Clone)]
pub(super) struct Version {
    pub question: Line,
    pub answers: Vec<Line>,
    pub opinion: Option<Opinion>,
}

impl Version {
    pub(super) fn read(
        db: &impl Rows,
        decision: &Id,
        revision: u32,
    ) -> Result<Self, DecisionError> {
        let of = (decision.as_str(), revision);
        let said = db.one(
            "SELECT v.question_content_id, c.body, v.written_by, v.agent_id, v.pairing_id,
               v.source_message_id, v.recommended_position, v.why_content_id
             FROM decision_version AS v LEFT JOIN content AS c ON c.id = v.question_content_id
             WHERE v.decision_id = ?1 AND v.revision = ?2",
            of,
            |row| {
                let text = (row.get::<_, String>(0)?, row.get(1)?, By::stored(row, 2)?);
                let take: Option<u32> = row.get(6)?;
                Ok((text, take, row.get::<_, Option<String>>(7)?))
            },
        )?;
        let ((text, body, by), take, why) = said.ok_or_else(no_decision)?;
        let question = Line {
            text: ContentId::parse(&text)?,
            body,
            by: By::read(by)?,
            named: None,
        };
        let why = why.as_deref().map(ContentId::parse).transpose()?;
        let answers = db.rows(
            "SELECT o.text_content_id, c.body, o.written_by, o.agent_id, o.pairing_id,
               o.source_message_id, o.named_agent_id
             FROM decision_option AS o LEFT JOIN content AS c ON c.id = o.text_content_id
             WHERE o.decision_id = ?1 AND o.revision = ?2 ORDER BY o.position",
            of,
            |row| {
                let named: Option<String> = row.get(6)?;
                Ok((
                    row.get::<_, String>(0)?,
                    row.get(1)?,
                    By::stored(row, 2)?,
                    named,
                ))
            },
        )?;
        let answers = answers.into_iter().map(|(text, body, by, named)| {
            Ok(Line {
                text: ContentId::parse(&text)?,
                body,
                by: By::read(by)?,
                named: named.as_deref().map(Id::parse).transpose()?,
            })
        });
        Ok(Self {
            question,
            answers: answers.collect::<Result<_, StoreError>>()?,
            opinion: take.map(|take| Opinion { take, why }),
        })
    }

    /// The answers that are still there, as they are stored.
    pub(super) fn bodies(&self) -> Vec<&str> {
        let answers = self.answers.iter();
        answers.filter_map(|it| it.body.as_deref()).collect()
    }

    /// Whether it has the very texts of another one, in the same order.
    pub(super) fn says_the_same(&self, other: &Self) -> bool {
        self.question.text == other.question.text
            && self.answers.len() == other.answers.len()
            && self
                .answers
                .iter()
                .zip(&other.answers)
                .all(|(a, b)| a.text == b.text)
    }

    /// The rows of a new version. The number of the last one plus one, or the
    /// store refuses it.
    pub(super) fn rows(&self, decision: &Id, revision: u32) -> Vec<RowChange> {
        let of = || {
            [
                ("decision_id", Value::from(decision)),
                ("revision", i64::from(revision).into()),
            ]
        };
        let opinion = self.opinion.as_ref();
        let take = opinion.map(|it| i64::from(it.take));
        let version = of().into_iter().chain(self.question.by.columns()).chain([
            ("question_content_id", (&self.question.text).into()),
            ("recommended_position", take.into()),
            (
                "why_content_id",
                opinion.and_then(|it| it.why.as_ref()).into(),
            ),
        ]);
        let version = RowChange::insert(
            "decision_version",
            [("id", (&Id::new()).into())],
            version.collect::<Vec<_>>(),
        );
        let answers = self.answers.iter().zip(1i64..).map(|(answer, position)| {
            let row = of().into_iter().chain(answer.by.columns()).chain([
                ("position", position.into()),
                ("text_content_id", (&answer.text).into()),
                ("named_agent_id", answer.named.as_ref().into()),
            ]);
            RowChange::insert(
                "decision_option",
                [("id", (&Id::new()).into())],
                row.collect::<Vec<_>>(),
            )
        });
        [version].into_iter().chain(answers).collect()
    }
}
