//! What the user writes in a decision themselves.
//!
//! An answer of their own takes nothing away from what was asked: it is a new
//! version with all that the last one had, and their answer after that.
//!
//! An edit is a new version too. A client sends only text, and whose it is gets
//! looked up here: what is word for word what somebody has written for this
//! decision stays theirs, also when it was left out for a while or comes from a
//! message that asked the same again. Everything else is the user's.

use goober_protocol::decisions::{Decision, DecisionState, DecisionWriterKind};
use goober_protocol::decisions_change::{AddDecision, EditDecision};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, Id, NewEvent, RowChange, WriteTx};
use goober_tasks::decisions::{Answer, Block, Found, key, read};
use goober_tasks::limits;
use goober_text::visible;

use super::answer::{change, event, is_whole};
use super::raise::{Asks, Writer, insert, known, named};
use super::rows::{find, parse};
use super::version::{By, Line, Opinion, Version};
use super::{DecisionError, Decisions, words};
use crate::bound::{Kind, same};
use crate::connection::AppOrigin;
use crate::services::tasks::{check_project_open, open_plan};
use crate::services::workspace::{Rows, short, versioned};

/// One line that the user wrote. `field` is what the client calls it.
fn written(field: &'static str, text: &str, most: usize) -> Result<String, DecisionError> {
    short(field, text, most)?.ok_or_else(|| {
        DecisionError::refused("name_empty", format!("{field}: there has to be one"))
    })
}

/// Whether two texts are the same to a person. Each of them is on the screen with
/// every character that nobody sees written out.
fn is_alike(a: &str, b: &str) -> bool {
    let looks = |text: &str| [key(text), key(&visible(text, ""))];
    looks(a).iter().any(|a| looks(b).contains(a))
}

/// Whether this is the text that was on the screen.
fn is_shown_as(stored: &str, text: &str) -> bool {
    stored == text || visible(stored, "") == text
}

/// Whether these can be the answers to one question. There can be one more than
/// `limits::ANSWERS` when the last one is the user's own.
fn check_answers(answers: &[&str], with_own: bool) -> Result<(), DecisionError> {
    let most = match with_own {
        true => limits::ANSWERS_WITH_OWN,
        false => limits::ANSWERS,
    };
    if !(2..=most).contains(&answers.len()) {
        return Err(DecisionError::refused(
            "answer_count",
            format!("a question has 2 to {} answers", limits::ANSWERS),
        ));
    }
    for (at, answer) in answers.iter().enumerate() {
        if answers[..at].iter().any(|other| is_alike(other, answer)) {
            return Err(repeated());
        }
    }
    Ok(())
}

fn repeated() -> DecisionError {
    DecisionError::refused(
        "answer_repeated",
        "there is an answer like this already, and no two can look the same",
    )
}

/// That no other decision of the project asks this, or ever did. `but` is the one
/// that is edited.
fn check_question(
    db: &impl Rows,
    project: &str,
    question: &str,
    but: Option<&Id>,
) -> Result<(), DecisionError> {
    let Some(other) = known(db, project, question, but)? else {
        return Ok(());
    };
    let name = words::name(find(db, &other)?.number);
    Err(DecisionError::refused(
        "question_repeated",
        format!("{name} asks the same already, or did once"),
    ))
}

/// That the project has room for one more that waits. The limit for agents holds
/// the user up in nothing.
pub(super) fn check_room(db: &impl Rows, project: &str) -> Result<(), DecisionError> {
    let open = db.one(
        "SELECT count(*) FROM decision WHERE project_id = ?1 AND state = 'open'",
        [project],
        |row| row.get::<_, u32>(0),
    )?;
    if open.unwrap_or(0) as usize >= limits::OPEN_FOR_USER {
        return Err(DecisionError::refused(
            "decision_limit",
            format!(
                "{} decisions wait in this project already; answer or drop one first",
                limits::OPEN_FOR_USER
            ),
        ));
    }
    Ok(())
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
        if version.bodies().iter().any(|it| is_alike(it, &text)) {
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

/// Everything that anybody has written for one decision.
struct Written {
    /// Its versions, the newest first.
    versions: Vec<Version>,
    /// What messages said that asked the same again.
    again: Vec<Again>,
}

struct Again {
    block: Block,
    by: By,
    named: Vec<Option<Id>>,
}

impl Written {
    fn read(db: &impl Rows, decision: &Id, revision: u32) -> Result<Self, DecisionError> {
        let versions = (1..=revision).rev();
        let versions = versions.map(|revision| Version::read(db, decision, revision));
        let messages = db.rows(
            "SELECT m.id, m.session_id, m.agent_id, c.body
             FROM decision_block AS b JOIN message AS m ON m.id = b.message_id
               JOIN content AS c ON c.id = m.body_content_id
             WHERE b.decision_id = ?1 AND b.outcome = 'repeated' ORDER BY b.created_seq",
            [decision.as_str()],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )?;
        let mut again = Vec::new();
        for (message, session, agent, body) in messages {
            let Some(Found::Block(block)) = read(&body) else {
                continue;
            };
            // Whoever is named may have left since.
            let named = named(db, &session, &block)?;
            again.push(Again {
                named: named.unwrap_or_else(|| vec![None; block.answers.len()]),
                block,
                by: By {
                    kind: DecisionWriterKind::Agent,
                    agent: Some(Id::parse(&agent)?),
                    pairing: None,
                    message: Some(Id::parse(&message)?),
                },
            });
        }
        Ok(Self {
            versions: versions.collect::<Result<_, _>>()?,
            again,
        })
    }

    /// The question that the user sent, with who wrote it.
    fn question(&self, tx: &mut WriteTx<'_>, text: &str) -> Result<Line, DecisionError> {
        let text = text.trim();
        let mut stored = self.versions.iter().map(|it| &it.question);
        if let Some(line) = stored.find(|it| it.is_shown_as(text)) {
            return Ok(line.clone());
        }
        let mut again = self.again.iter();
        if let Some(it) = again.find(|it| is_shown_as(&it.block.question, text)) {
            return Ok(Line::new(tx, it.block.question.clone(), it.by.clone()));
        }
        let own = written("question", text, limits::QUESTION)?;
        Ok(Line::new(tx, own, By::USER))
    }

    /// The same for one of the answers.
    fn answer(&self, tx: &mut WriteTx<'_>, text: &str) -> Result<Line, DecisionError> {
        let text = text.trim();
        let mut stored = self.versions.iter().flat_map(|it| &it.answers);
        if let Some(line) = stored.find(|it| it.is_shown_as(text)) {
            return Ok(line.clone());
        }
        for it in &self.again {
            let mut answers = it.block.answers.iter().zip(&it.named);
            if let Some((answer, named)) = answers.find(|it| is_shown_as(&it.0.text, text)) {
                // Who names themselves says nothing by it.
                let named = named.clone();
                return Ok(Line {
                    named: named.filter(|named| it.by.agent.as_ref() != Some(named)),
                    ..Line::new(tx, answer.text.clone(), it.by.clone())
                });
            }
        }
        let own = written("answers", text, limits::ANSWER)?;
        Ok(Line::new(tx, own, By::USER))
    }

    /// What whoever asked this question would take, if they still can. With
    /// another question it is not about that one, and without its answer it says
    /// nothing.
    fn opinion(&self, question: &Line, answers: &[Line]) -> Option<Opinion> {
        self.versions.iter().find_map(|it| {
            let opinion = it.opinion.as_ref()?;
            let taken = it.answers.get(opinion.take as usize - 1)?;
            let at = answers.iter().position(|it| it.text == taken.text)?;
            (it.question.text == question.text).then(|| Opinion {
                take: u32::try_from(at + 1).unwrap_or(u32::MAX),
                why: opinion.why.clone(),
            })
        })
    }

    /// The version that the user wants. None when it says what the last one says.
    fn edited(
        &self,
        tx: &mut WriteTx<'_>,
        question: &str,
        answers: &[String],
    ) -> Result<Option<Version>, DecisionError> {
        let last = &self.versions[0];
        let question = self.question(tx, question)?;
        let answers = answers.iter().map(|it| self.answer(tx, it));
        let answers = answers.collect::<Result<Vec<_>, _>>()?;
        // The place after the four is for an answer of the user's, and only if
        // they have one there.
        let is_own = |it: Option<&Line>| it.is_some_and(|it| it.by.is_user());
        let with_own =
            is_own(last.answers.get(limits::ANSWERS)) && is_own(answers.get(limits::ANSWERS));
        let version = Version {
            opinion: self.opinion(&question, &answers),
            question,
            answers,
        };
        check_answers(&version.bodies(), with_own)?;
        Ok((!version.says_the_same(last)).then_some(version))
    }
}

impl Decisions {
    /// Give an open question other words or other answers. Whatever the user was
    /// shown before is over, and nobody is told: nothing is decided yet.
    pub async fn edit(
        &self,
        _origin: &AppOrigin,
        params: EditDecision,
    ) -> Result<Versioned<Decision>, DecisionError> {
        self.write(move |tx| {
            let id = parse(&params.decision_id)?;
            let now = find(tx, &id)?;
            check_project_open(tx, &now.project_id)?;
            same(
                Kind::Decision,
                &(params.revision, DecisionState::Open, true),
                &(now.revision, now.state, is_whole(&now)),
            )?;
            let written = Written::read(tx, &id, now.revision)?;
            let Some(version) = written.edited(tx, &params.question, &params.answers)? else {
                return versioned(tx, now);
            };
            if let Some(question) = &version.question.body {
                check_question(tx, &now.project_id, question, Some(&id))?;
            }
            let revision = now.revision + 1;
            let event = event(Actor::User, "decision.edited", &now.project_id, &id)?
                .data("revision", i64::from(revision));
            // The version first: the decision points at it.
            let rows = version.rows(&id, revision).into_iter();
            let row = change(&id, [("current_revision", i64::from(revision).into())]);
            tx.append(rows.fold(event, NewEvent::row).row(row))?;
            versioned(tx, find(tx, &id)?)
        })
        .await
    }

    /// Store a question that the user asks themselves. In a session its agents are
    /// told the answer, once there is one. Without a session nobody is.
    pub async fn add(
        &self,
        _origin: &AppOrigin,
        params: AddDecision,
    ) -> Result<Versioned<Decision>, DecisionError> {
        let question = written("question", &params.question, limits::QUESTION)?;
        let answers = params.answers.iter();
        let answers = answers.map(|it| written("answers", it, limits::ANSWER));
        let answers = answers.collect::<Result<Vec<_>, _>>()?;
        check_answers(
            &answers.iter().map(String::as_str).collect::<Vec<_>>(),
            false,
        )?;
        self.write(move |tx| {
            let project = params.project_id;
            check_project_open(tx, &project)?;
            let session = params.session_id.as_deref();
            let session = session.map(|id| open_plan(tx, &project, id)).transpose()?;
            check_question(tx, &project, &question, None)?;
            check_room(tx, &project)?;
            let nobody = vec![None; answers.len()];
            let answers = answers.into_iter().map(|text| Answer { text, by: None });
            let block = Block {
                question,
                answers: answers.collect(),
                opinion: None,
            };
            let asks = Asks {
                project,
                session,
                thread: None,
                writer: Writer::User,
            };
            let id = insert(tx, &asks, block, &nobody)?;
            versioned(tx, find(tx, &id)?)
        })
        .await
    }
}
