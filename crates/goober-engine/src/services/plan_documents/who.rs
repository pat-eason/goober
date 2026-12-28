//! Who changes a document, and what is stored about that.
//!
//! There are four kinds of writer. Only the user can write over what is theirs,
//! and only a request of the app is the user: [`Who::user`] takes its
//! [`AppOrigin`], which nothing else in the engine can make. Everybody else is a
//! [`Caller`].

use goober_protocol::decisions::{DecisionWriter, DecisionWriterKind as Kind};
use goober_protocol::plan_documents::{PlanDocument, PlanDocumentMarks as Marks};
use goober_store::{Actor, Id, Value};

use super::{DocumentError, no_document};
use crate::connection::AppOrigin;
use crate::services::decisions::check_shared;
use crate::services::workspace::Rows;

/// Whoever reads or writes documents and is not the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// An agent in a conversation. It has the documents in the plan of that
    /// session and no others.
    Agent {
        agent: Id,
        session: Id,
        wrote_in: WroteIn,
        has_read: HasRead,
    },
    Assistant {
        wrote_in: Option<WroteIn>,
        has_read: HasRead,
    },
    /// A tool that the user has connected.
    Outside {
        pairing: Id,
        /// Whether it comes out of a terminal that Goober started. Then it can
        /// be a build that would write its own plan.
        from_own_terminal: bool,
    },
}

/// Where somebody was when they wrote something. Whoever deletes that is told of
/// the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WroteIn {
    Message(Id),
    /// Before there is a message.
    Burst(Id),
}

/// What was read in a conversation before something was written there. The engine
/// knows this. It never comes from what a model says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HasRead {
    pub files: bool,
    pub web: bool,
    /// A document with something in it from a connected tool. Nobody knows what
    /// that had read.
    pub outside: bool,
}

/// Who asks for a change.
#[derive(Debug, Clone)]
pub(super) struct Who(Inner);

#[derive(Debug, Clone)]
enum Inner {
    User,
    Other(Caller),
}

impl From<Caller> for Who {
    fn from(caller: Caller) -> Self {
        Self(Inner::Other(caller))
    }
}

impl Who {
    /// The only way to be the user.
    pub(super) fn user(_: &AppOrigin) -> Self {
        Self(Inner::User)
    }

    /// For tests of this service, which have no connection.
    #[cfg(test)]
    pub(super) fn user_in_a_test() -> Self {
        Self(Inner::User)
    }

    pub(super) fn is_user(&self) -> bool {
        matches!(self.0, Inner::User)
    }

    /// Whether everything that they want to change waits for the user, also what
    /// nobody but them has written. Goober doesn't know what such a tool has
    /// read, or who tells it what to do.
    pub(super) fn only_proposes(&self) -> bool {
        matches!(self.0, Inner::Other(Caller::Outside { .. }))
    }

    /// The session of an agent.
    pub(super) fn own_session(&self) -> Option<&Id> {
        match &self.0 {
            Inner::Other(Caller::Agent { session, .. }) => Some(session),
            Inner::Other(Caller::Assistant { .. } | Caller::Outside { .. }) | Inner::User => None,
        }
    }

    /// What is stored about whatever they write now.
    pub(super) fn by(&self) -> By {
        let caller = match &self.0 {
            Inner::User => return By::USER,
            Inner::Other(caller) => caller,
        };
        match caller {
            Caller::Agent {
                agent,
                wrote_in,
                has_read,
                ..
            } => By {
                kind: Kind::Agent,
                agent: Some(agent.clone()),
                pairing: None,
                wrote_in: Some(wrote_in.clone()),
                marks: has_read.marks(),
            },
            Caller::Assistant { wrote_in, has_read } => By {
                kind: Kind::Assistant,
                agent: None,
                pairing: None,
                wrote_in: wrote_in.clone(),
                marks: has_read.marks(),
            },
            Caller::Outside { pairing, .. } => By {
                kind: Kind::Outside,
                agent: None,
                pairing: Some(pairing.clone()),
                wrote_in: None,
                marks: Marks {
                    outside: true,
                    ..Marks::default()
                },
            },
        }
    }

    /// That they may change what is in this plan of this project. What somebody
    /// may not know of is answered like something that is not there.
    pub(super) fn check_may_change(
        &self,
        db: &impl Rows,
        project: &str,
        plan: Option<&str>,
    ) -> Result<(), DocumentError> {
        self.check_may_read(db, project, plan)?;
        match &self.0 {
            Inner::Other(Caller::Outside {
                from_own_terminal: true,
                ..
            }) => Err(DocumentError::refused(
                "self_affecting",
                "a program in a terminal of Goober can't change plan documents",
            )),
            Inner::Other(Caller::Outside { pairing, .. }) => {
                check_shared(db, pairing, project, true)
            }
            Inner::Other(Caller::Agent { .. } | Caller::Assistant { .. }) | Inner::User => Ok(()),
        }
    }

    /// That they may say where a document is. An agent writes documents, and what
    /// becomes of them is not for it to say.
    pub(super) fn check_may_place(
        &self,
        db: &impl Rows,
        now: &PlanDocument,
    ) -> Result<(), DocumentError> {
        self.check_may_change(db, &now.project_id, now.plan_session_id.as_deref())?;
        match self.own_session() {
            None => Ok(()),
            Some(_) => Err(DocumentError::refused(
                "not_for_agents",
                "an agent can write documents, and not put them away or move them",
            )),
        }
    }

    /// The same for reading.
    pub(super) fn check_may_read(
        &self,
        db: &impl Rows,
        project: &str,
        plan: Option<&str>,
    ) -> Result<(), DocumentError> {
        match &self.0 {
            Inner::User | Inner::Other(Caller::Assistant { .. }) => Ok(()),
            Inner::Other(Caller::Agent { session, .. }) => match plan {
                Some(plan) if plan == session.as_str() => Ok(()),
                _ => Err(no_document()),
            },
            Inner::Other(Caller::Outside { pairing, .. }) => {
                match check_shared(db, pairing, project, false) {
                    Err(err) if err.code() == "project_not_shared" => Err(no_document()),
                    checked => checked,
                }
            }
        }
    }
}

impl HasRead {
    /// This and then something more. What was read once stays read.
    #[must_use]
    pub fn and(self, more: Self) -> Self {
        Self {
            files: self.files || more.files,
            web: self.web || more.web,
            outside: self.outside || more.outside,
        }
    }

    fn marks(self) -> Marks {
        Marks {
            read_files: self.files,
            read_web: self.web,
            outside: self.outside,
        }
    }
}

/// Whoever reads a document has seen what its writers had seen.
impl From<Marks> for HasRead {
    fn from(marks: Marks) -> Self {
        Self {
            files: marks.read_files,
            web: marks.read_web,
            outside: marks.outside,
        }
    }
}

impl From<HasRead> for Marks {
    fn from(read: HasRead) -> Self {
        Self {
            read_files: read.files,
            read_web: read.web,
            outside: read.outside,
        }
    }
}

/// Whose words something is, with everything that is stored about that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct By {
    pub kind: Kind,
    pub agent: Option<Id>,
    pub pairing: Option<Id>,
    pub wrote_in: Option<WroteIn>,
    pub marks: Marks,
}

impl By {
    pub(super) const USER: Self = Self {
        kind: Kind::User,
        agent: None,
        pairing: None,
        wrote_in: None,
        marks: Marks {
            read_files: false,
            read_web: false,
            outside: false,
        },
    };

    pub(super) fn actor(&self) -> Actor {
        match self.kind {
            Kind::User => Actor::User,
            Kind::Agent => Actor::Agent,
            Kind::Assistant => Actor::Assistant,
            Kind::Outside => Actor::Mcp,
        }
    }

    pub(super) fn writer(&self) -> DecisionWriter {
        DecisionWriter {
            kind: self.kind,
            agent_id: self.agent.as_ref().map(Id::to_string),
            pairing_id: self.pairing.as_ref().map(Id::to_string),
        }
    }

    /// The same for a version and for a proposal.
    pub(super) fn columns(&self) -> [(&'static str, Value); 9] {
        let (message, burst) = match &self.wrote_in {
            Some(WroteIn::Message(message)) => (Some(message), None),
            Some(WroteIn::Burst(burst)) => (None, Some(burst)),
            None => (None, None),
        };
        [
            ("written_by", self.kind.as_str().into()),
            ("agent_id", self.agent.as_ref().into()),
            ("pairing_id", self.pairing.as_ref().into()),
            ("source_message_id", message.into()),
            ("burst_id", burst.into()),
            ("mark_read_files", self.marks.read_files.into()),
            ("mark_read_web", self.marks.read_web.into()),
            ("mark_outside", self.marks.outside.into()),
            ("created_seq", Value::SEQ),
        ]
    }
}
