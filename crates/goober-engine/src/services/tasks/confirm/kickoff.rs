//! Starting a build with what was confirmed.
//!
//! Whoever starts the coding tool calls these in this order:
//!
//! 1. [`Kickoffs::text`] for what the user is shown before. It changes nothing.
//! 2. [`Kickoffs::enter`] in the transaction that stores the run. From then on the
//!    confirmation is used. If anything is not as it was confirmed, the whole
//!    transaction fails, and there is no run.
//! 3. [`Kickoffs::started`] once the program runs, or [`Kickoffs::not_started`]
//!    when it does not.
//!
//! When something fails before the second step, such as the setup of a worktree,
//! [`Kickoffs::give_up`] ends the confirmation.
//!
//! Only the third step says of a task that it was asked for. If the engine ends
//! between the second and the third, nobody knows whether the program began. Then
//! the tasks stay open, the confirmation is void, and the run says that it is not
//! known.
//!
//! **For a run that is open already** they are the same three steps, with the send that
//! brings it the text: see `review::handing`. The second one is taken when the send is
//! stored, so nobody can start anything else with the confirmation while it waits, and
//! the third one when the program of the run goes on with it. A run can have several of
//! those, and what it was started with is the one without a send.

use std::collections::BTreeMap;

use goober_agents::prompt;
use goober_protocol::handoff::HandoffTask;
use goober_protocol::tasks::TaskState;
use goober_protocol::tasks_confirm::{
    AskedTask, KickoffStart, RunDocument, RunKickoff, RunTasks, SentKickoff,
};
use goober_protocol::workspace::{StoredText, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use goober_tasks::envelope::{self, Decision, Form, Mentions, Part};

use super::set::{Entry, Plan, Set};
use super::tools::{Tool, Tools};
use super::{record, refuse, void};
use crate::bound::{Kind, Previews, same};
use crate::connection::AppOrigin;
use crate::services::decisions::{self, as_part};
use crate::services::plan_documents;
use crate::services::tasks::edit::{change, event};
use crate::services::tasks::{TaskError, Tasks};
use crate::services::workspace::{Rows, text, versioned};

/// Which tasks a build is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    /// Those of a confirmation.
    Confirmed(Id),
    /// None, because the user wants that. Only when there are none in the plan.
    Nothing,
    /// None, and the user was shown these open ones of the plan, each with its
    /// revision, and wants to start without them. It has to be all there are, just
    /// as they were. Empty, it is a plan without any.
    Without(BTreeMap<String, u32>),
}

/// What a build would be given, for the user to look at.
pub struct Given {
    /// The same as [`Kickoffs::text`].
    pub text: String,
    /// The tasks in it, in their order.
    pub tasks: Vec<HandoffTask>,
    /// The open tasks of the plan that are left out of it.
    pub left_out: Vec<HandoffTask>,
}

/// A build that is about to start.
#[derive(Debug, Clone, Copy)]
pub struct Handoff<'a> {
    pub project: &'a Id,
    /// The session whose plan is built. A run that is started has to be stored with it.
    pub session: &'a Id,
    /// The id of the coding tool, which has to be the one that the user has
    /// confirmed the tasks for.
    pub tool: &'a str,
    pub asks: &'a Asks,
    /// The background.
    pub brief: Option<KickoffBrief<'a>>,
    /// What was decided while planning, and what was not yet.
    pub decisions: &'a [Decision<'a>],
}

/// The background of a build.
#[derive(Debug, Clone, Copy)]
pub enum KickoffBrief<'a> {
    /// A text of its own, which is stored with the run.
    Text(&'a str),
    /// A version of a plan document. The run keeps which one it was and no copy of the
    /// text, because a version never changes. That it is in the plan of the session is
    /// up to whoever asks.
    Document {
        id: &'a Id,
        version: u32,
        title: &'a str,
        text: &'a str,
    },
}

impl<'a> KickoffBrief<'a> {
    fn text(self) -> &'a str {
        match self {
            Self::Text(text) | Self::Document { text, .. } => text,
        }
    }

    fn for_envelope(self) -> envelope::Brief<'a> {
        match self {
            Self::Text(text) => envelope::Brief::Text(Part::Text(text)),
            Self::Document {
                version,
                title,
                text,
                ..
            } => envelope::Brief::Document {
                version,
                title: Part::Text(title),
                text: Part::Text(text),
            },
        }
    }

    /// The error when all of it together is too long. `whole` is how long, if that was
    /// put together at all.
    fn too_large(self, whole: Option<usize>) -> TaskError {
        match self {
            Self::Text(_) => refuse("handoff_too_large"),
            // Nothing of a document is ever cut, so it says how far off that is.
            Self::Document { text, .. } => TaskError::refused(
                "document_too_large",
                format!(
                    "the document has {} bytes, and with everything around it and written out \
                     that is {}, but a coding tool can be started with at most {}; make it \
                     shorter, or put a part of it into another one",
                    text.len(),
                    whole.map_or_else(|| "more".to_owned(), |it| it.to_string()),
                    envelope::BYTES
                ),
            ),
        }
    }
}

/// What is needed to start a build. Copies are the same.
#[derive(Clone)]
pub struct Kickoffs {
    pub(super) previews: Previews,
    pub(super) tools: Tools,
}

impl Tasks {
    /// For whoever starts a coding tool with the tasks of a project, because the
    /// user wants that.
    pub fn kickoffs(&self, _origin: &AppOrigin) -> Kickoffs {
        Kickoffs {
            previews: self.previews.clone(),
            tools: self.tools.clone(),
        }
    }

    /// How to find out about coding tools. See [`Tools::ask_by`].
    pub fn tools(&self) -> &Tools {
        &self.tools
    }

    /// What a run was started with, and what it has got since, as it was sent.
    pub async fn of_run(&self, run: String) -> Result<Versioned<RunTasks>, TaskError> {
        self.read(move |r| {
            let kickoff = sent(r, &run)?;
            let sent = sent_later(r, &run)?;
            let value = RunTasks {
                run_id: run,
                kickoff,
                sent,
            };
            versioned(r, value)
        })
        .await
    }
}

impl Kickoffs {
    /// The whole text for the coding tool, without the fixed first line. Fails
    /// when the confirmation cannot be used, or when there is too much.
    ///
    /// No characters are hidden in what comes back, so writing them out again
    /// changes nothing.
    pub fn text(&self, db: &impl Rows, handoff: &Handoff<'_>) -> Result<String, TaskError> {
        Ok(self.text_of(db, handoff)?.0)
    }

    /// The same, with the names of the tasks that are in it and of those that are
    /// not.
    pub fn given(&self, db: &impl Rows, handoff: &Handoff<'_>) -> Result<Given, TaskError> {
        let (text, _, set) = self.text_of(db, handoff)?;
        let open = open_tasks(db, handoff.project, handoff.session)?;
        let left_out = open.into_iter();
        let left_out = left_out.filter(|it| set.left_out.contains(&it.task_id));
        Ok(Given {
            text,
            tasks: set.items.iter().map(Entry::named).collect(),
            left_out: left_out.collect(),
        })
    }

    fn text_of(
        &self,
        db: &impl Rows,
        handoff: &Handoff<'_>,
    ) -> Result<(String, Form, Set), TaskError> {
        let (project, session) = (handoff.project.as_str(), handoff.session.as_str());
        let plan = &Plan::open(db, project, session)?;
        let tool = &self.tools.find(handoff.tool)?;
        let set = match handoff.asks {
            Asks::Confirmed(id) => {
                // Before anything is read: whoever has the wrong one here does not
                // take it away from those that it is for.
                check_whose(db, id, plan)?;
                self.confirmed(db, id, Some(tool))?
            }
            Asks::Nothing => {
                let set = Set::read(db, plan, tool, &Default::default())?;
                if !set.items.is_empty() {
                    return Err(TaskError::refused(
                        "tasks_open",
                        "this plan has open tasks; confirm them, or leave all of them out",
                    ));
                }
                set
            }
            Asks::Without(shown) => {
                let set = Set::read(db, plan, tool, &shown.keys().cloned().collect())?;
                let new = set.items.iter().map(|it| (it.id.clone(), it.revision));
                let mut now = set.left_out_now.clone();
                now.extend(new);
                same(Kind::TaskConfirmation, shown, &now)?;
                set
            }
        };
        let brief = handoff.brief.filter(|it| !it.text().trim().is_empty());
        // Written out, a text only grows.
        let too_large = brief.is_some_and(|it| it.text().len() > envelope::BYTES);
        let items = set.envelope_items();
        let form = Form::new(tool.mentions);
        let text = match too_large {
            true => None,
            false => {
                let brief = brief.map(KickoffBrief::for_envelope);
                envelope::envelope(form, brief, handoff.decisions, &items)
            }
        };
        drop(items);
        match text {
            Some(text) if text.len() <= envelope::BYTES => Ok((text, form, set)),
            text => {
                let whole = text.map(|it| it.len());
                Err(match brief {
                    Some(brief) => brief.too_large(whole),
                    None => refuse("handoff_too_large"),
                })
            }
        }
    }

    /// The tasks of a confirmation, if it can be used and they are what they were.
    /// Without a `tool` it is only asked whether it can be used.
    fn confirmed(&self, db: &impl Rows, id: &Id, tool: Option<&Tool>) -> Result<Set, TaskError> {
        let state = db.one(
            "SELECT state FROM task_confirmation WHERE id = ?1",
            [id.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        if state.ok_or_else(no_confirmation)? != "confirmed" {
            // As if it had never been shown here.
            self.previews.forget(id);
        }
        let shown = self
            .previews
            .look::<Set>(Kind::TaskConfirmation, id.as_str())?;
        let tool = tool.unwrap_or(&shown.from.tool);
        // The plan that was confirmed, and not one that somebody names here.
        let now = Set::read(db, shown.from.plan()?, tool, &shown.from.left_out)?;
        if let Err(changed) = shown.check(&now.bytes()) {
            // Also when somebody changes it back: the user has not seen that.
            self.previews.forget(id);
            return Err(changed);
        }
        Ok(now)
    }

    /// Use the confirmation for this run, which is in the database already, and
    /// get the text. An error has to undo all of the transaction.
    ///
    /// All that [`Self::text`] has looked at is looked at again here, because
    /// anything can have happened since. And the run has to be stored as one of the
    /// session that the handoff names, or it would be shown with the wrong plan. With a
    /// `send` it can be of another one: then that says whose plan it is, and has to be
    /// there already.
    pub fn enter(
        &self,
        tx: &mut WriteTx<'_>,
        run: &Id,
        send: Option<&Id>,
        handoff: &Handoff<'_>,
    ) -> Result<String, TaskError> {
        check_run(tx, run, send, handoff)?;
        let (text, form, set) = self.text_of(tx, handoff)?;
        let confirmation = &match handoff.asks {
            Asks::Confirmed(id) => Some(id.clone()),
            Asks::Without(shown) if !shown.is_empty() => {
                // The click that starts it is the yes to leaving them out, so it is
                // written down as one and used at once.
                let id = Id::new();
                record(tx, &id, set.plan()?, &set)?;
                Some(id)
            }
            Asks::Without(_) | Asks::Nothing => None,
        };
        let mut event = NewEvent::new(Actor::User, "tasks.kickoff", "coding_run", run)
            .data("project_id", handoff.project)
            .data("session_id", handoff.session)
            .data("send_id", send)
            .data("confirmation_id", confirmation.as_ref())
            .data("skipped", confirmation.is_none());
        if let Some(id) = confirmation {
            let set = [("state", "used".into()), ("updated_seq", Value::SEQ)];
            let row = RowChange::update("task_confirmation", [("id", id.into())], set);
            event = event.row(row);
        }
        let (document, version) = match handoff.brief {
            Some(KickoffBrief::Document { id, version, .. }) => (Some(id), Some(version)),
            Some(KickoffBrief::Text(_)) | None => (None, None),
        };
        let kickoff = RowChange::insert(
            "task_kickoff",
            [("coding_run_id", run.into()), ("send_id", send.into())],
            [
                ("document_id", document.into()),
                ("document_version", version.map(i64::from).into()),
                ("confirmation_id", confirmation.as_ref().into()),
                ("skipped", confirmation.is_none().into()),
                ("template", i64::from(form.template).into()),
                (
                    "mentions_written_out",
                    (form.mentions == Mentions::WrittenOut).into(),
                ),
                (
                    "decisions",
                    i64::try_from(handoff.decisions.len())
                        .unwrap_or(i64::MAX)
                        .into(),
                ),
                ("created_seq", Value::SEQ),
            ],
        );
        tx.append(event.row(kickoff))?;
        Ok(text)
    }

    /// The program runs. Its tasks were asked for now, in the versions that it was
    /// given. One that has another text by now, or is off the list, stays what it
    /// is. Again, or for a run without a kickoff, it does nothing.
    pub fn started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), TaskError> {
        Self::begun(tx, run, None)
    }

    /// The same, also for a run that was open already and goes on with this send.
    ///
    /// Takes no [`Kickoffs`], because a send can go long after the user has clicked.
    pub fn begun(tx: &mut WriteTx<'_>, run: &Id, send: Option<&Id>) -> Result<(), TaskError> {
        let Some(kickoff) = waiting(tx, run, send)?.filter(|it| it.used) else {
            return Ok(());
        };
        let set = [("started_seq", Value::SEQ)];
        let row = RowChange::update("task_kickoff", key(run, send), set);
        let begun = NewEvent::new(Actor::System, "tasks.asked", "coding_run", run);
        tx.append(begun.data("project_id", &kickoff.project).row(row))?;
        let Some(confirmation) = kickoff.confirmation else {
            return Ok(());
        };
        let items = tx.rows(
            "SELECT i.task_id, i.revision, t.state = 'open' AND t.current_revision = i.revision
             FROM task_confirmation_item AS i JOIN task AS t ON t.id = i.task_id
             WHERE i.confirmation_id = ?1 ORDER BY i.place",
            [confirmation.as_str()],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            },
        )?;
        for (task, revision, same) in items {
            let task = Id::parse(&task)?;
            let asked = RowChange::insert(
                "task_asked",
                [
                    ("coding_run_id", run.into()),
                    ("task_id", (&task).into()),
                    ("send_id", send.into()),
                ],
                [
                    ("revision", revision.into()),
                    ("confirmation_id", (&confirmation).into()),
                    ("created_seq", Value::SEQ),
                ],
            );
            let project = kickoff.project.as_str();
            let mut event = event(Actor::System, "task.asked", project, &task)?
                .data("coding_run_id", run)
                .row(asked);
            if same {
                let set = [
                    ("state", TaskState::Asked.as_str().into()),
                    ("set_aside_seq", Value::NULL),
                ];
                event = event.row(change(&task, set));
            }
            tx.append(event)?;
        }
        Ok(())
    }

    /// The program did not start. The tasks are what they were, and have to be
    /// confirmed again. To be called before the run is taken out of the database,
    /// if it is. For a send it is what follows when the text does not go.
    ///
    /// Takes no [`Kickoffs`], because an engine that starts finds out about the
    /// runs of the last one, and then there is nobody who asks.
    pub fn not_started(tx: &mut WriteTx<'_>, run: &Id, send: Option<&Id>) -> Result<(), TaskError> {
        let Some(kickoff) = waiting(tx, run, send)? else {
            return Ok(());
        };
        let row = RowChange::delete("task_kickoff", key(run, send));
        let event = NewEvent::new(Actor::System, "tasks.not_asked", "coding_run", run);
        tx.append(event.data("project_id", &kickoff.project).row(row))?;
        match &kickoff.confirmation {
            // It can be void already, when the engine has ended in the meantime.
            Some(id) if kickoff.used => Ok(void(tx, id, &kickoff.project, "not_started")?),
            _ => Ok(()),
        }
    }
}

impl Kickoffs {
    /// Whether something in the text of this send was deleted for good. What waits is a
    /// copy of it.
    pub fn is_purged(db: &impl Rows, send: &Id) -> Result<bool, TaskError> {
        let sent = in_sends(db, "s.id = ?1", send.as_str())?;
        Ok(sent.iter().any(|it| it.kickoff.purged))
    }

    /// Nothing will be started with the confirmation of this handoff, because
    /// something has failed before there was a run. Does nothing to one that is used
    /// or over, or that is of another plan.
    pub fn give_up(&self, tx: &mut WriteTx<'_>, handoff: &Handoff<'_>) -> Result<(), TaskError> {
        let Asks::Confirmed(id) = handoff.asks else {
            return Ok(());
        };
        let its_own = tx.one(
            "SELECT state = 'confirmed' FROM task_confirmation
             WHERE id = ?1 AND project_id = ?2 AND session_id = ?3",
            [id, handoff.project, handoff.session].map(Id::as_str),
            |row| row.get::<_, bool>(0),
        )?;
        let Some(can_be_used) = its_own else {
            return Ok(());
        };
        self.previews.forget(id);
        if can_be_used {
            void(tx, id, handoff.project, "not_started")?;
        }
        Ok(())
    }
}

/// The open tasks in the plan of a session, in their order. One whose thread was let
/// go is none of them.
pub fn open_tasks(
    db: &impl Rows,
    project: &Id,
    session: &Id,
) -> Result<Vec<HandoffTask>, TaskError> {
    let plan = &Plan::open(db, project.as_str(), session.as_str())?;
    let all = Set::of_no_tool(db, plan)?;
    Ok(all.items.iter().map(Entry::named).collect())
}

/// What is known of the start of a run: whether it was said to have begun, and the
/// state of the run.
pub(in crate::services) fn start_of(has_begun: bool, state: &str) -> KickoffStart {
    match (has_begun, state) {
        (true, _) => KickoffStart::Started,
        (false, "starting") => KickoffStart::Starting,
        (false, _) => KickoffStart::Unknown,
    }
}

/// Whether a confirmation is of this plan. One from before every session had a plan
/// is of none.
fn check_whose(db: &impl Rows, id: &Id, plan: &Plan) -> Result<(), TaskError> {
    let of = db.one(
        "SELECT project_id, session_id FROM task_confirmation WHERE id = ?1",
        [id.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    let (project, session) = of.ok_or_else(no_confirmation)?;
    if project != plan.project.as_str() {
        return Err(no_confirmation());
    }
    if session.as_deref() != Some(plan.session.as_str()) {
        return Err(TaskError::refused(
            "confirmation_other_session",
            "what was confirmed is the plan of another session; review the plan of this one",
        ));
    }
    Ok(())
}

/// Whether the run, or the send to it, is stored as what the handoff says that it is.
/// The user cannot do anything about that, so there is no refusal for it: whoever
/// starts the run has made a mistake.
fn check_run(
    db: &impl Rows,
    run: &Id,
    send: Option<&Id>,
    handoff: &Handoff<'_>,
) -> Result<(), TaskError> {
    let of = db.one(
        "SELECT r.project_id, iif(?2 IS NULL, r.session_id, s.plan_session_id)
         FROM coding_run AS r LEFT JOIN review_send AS s ON s.id = ?2 AND s.run_id = r.id
         WHERE r.id = ?1",
        (run.as_str(), send.map(Id::as_str)),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    let (project, session) = of.ok_or_else(no_run)?;
    if project != handoff.project.as_str() || session.as_deref() != Some(handoff.session.as_str()) {
        let why = "the run is not of the session whose plan it is started with";
        return Err(StoreError::Invalid(why.to_owned()).into());
    }
    Ok(())
}

fn no_run() -> TaskError {
    TaskError::refused("coding_run_not_found", "there is no such coding run")
}

fn no_confirmation() -> TaskError {
    TaskError::refused(
        "confirmation_not_found",
        "there is no such confirmation in this project",
    )
}

/// Which kickoff of a run it is: the one that it was started with, or that of a send.
fn key(run: &Id, send: Option<&Id>) -> [(&'static str, Value); 2] {
    [("coding_run_id", run.into()), ("send_id", send.into())]
}

/// A kickoff that nobody has heard of since.
struct Waiting {
    project: Id,
    confirmation: Option<Id>,
    /// The confirmation, if there is one, was not made void since.
    used: bool,
}

fn waiting(db: &impl Rows, run: &Id, send: Option<&Id>) -> Result<Option<Waiting>, StoreError> {
    let found = db.one(
        "SELECT r.project_id, k.confirmation_id, coalesce(c.state, 'used') = 'used'
         FROM task_kickoff AS k
           JOIN coding_run AS r ON r.id = k.coding_run_id
           LEFT JOIN task_confirmation AS c ON c.id = k.confirmation_id
         WHERE k.coding_run_id = ?1 AND k.send_id IS ?2 AND k.started_seq IS NULL",
        (run.as_str(), send.map(Id::as_str)),
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get(2)?,
            ))
        },
    )?;
    let found = found.map(|(project, confirmation, used)| {
        Ok(Waiting {
            project: Id::parse(&project)?,
            confirmation: confirmation.as_deref().map(Id::parse).transpose()?,
            used,
        })
    });
    found.transpose()
}

/// Whether a confirmation can still be used.
pub(super) fn is_still_so(db: &impl Rows, previews: &Previews, id: &Id) -> Result<bool, TaskError> {
    let kickoffs = Kickoffs {
        previews: previews.clone(),
        // Nobody asks about another tool here.
        tools: Tools::default(),
    };
    match kickoffs.confirmed(db, id, None) {
        Ok(_) => Ok(true),
        Err(TaskError::Refused(_)) => Ok(false),
        Err(err) => Err(err),
    }
}

/// The last engine ended between storing a run and hearing that its program runs.
/// Whether it did is not known. Of a send that waited it is: nobody has got that.
pub(super) fn nobody_knows(tx: &mut WriteTx<'_>) -> Result<(), StoreError> {
    let used = tx.rows(
        "SELECT c.id, c.project_id FROM task_kickoff AS k
           JOIN task_confirmation AS c ON c.id = k.confirmation_id
         WHERE k.started_seq IS NULL AND c.state = 'used'
           AND NOT EXISTS (SELECT 1 FROM review_send AS s
             WHERE s.id = k.send_id AND s.state = 'queued')
         ORDER BY c.created_seq",
        [],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (id, project) in used {
        void(tx, &Id::parse(&id)?, &Id::parse(&project)?, "start_unknown")?;
    }
    Ok(())
}

/// A kickoff as it is stored.
struct Entered {
    confirmation: Option<String>,
    skipped: bool,
    form: Form,
    has_begun: bool,
    decisions: u32,
    left_out: u32,
    document: Option<(String, u32)>,
}

/// What [`entered`] reads of the kickoff `k`, from the fifth column on.
macro_rules! entered {
    () => {
        "k.confirmation_id, k.skipped, k.template, k.mentions_written_out,
           k.started_seq IS NOT NULL, k.decisions,
           (SELECT count(*) FROM task_confirmation_left_out AS o
            WHERE o.confirmation_id = k.confirmation_id),
           k.document_id, k.document_version"
    };
}

/// Everything that a run was started with. The inner one is none for a run that was
/// not started by a handoff.
fn sent(db: &impl Rows, run: &str) -> Result<Option<RunKickoff>, TaskError> {
    let found = db.one(
        concat!(
            "SELECT r.state, r.brief_content_id, c.body, k.coding_run_id IS NOT NULL, ",
            entered!(),
            " FROM coding_run AS r
               LEFT JOIN task_kickoff AS k ON k.coding_run_id = r.id AND k.send_id IS NULL
               LEFT JOIN content AS c ON c.id = r.brief_content_id
             WHERE r.id = ?1"
        ),
        [run],
        |row| {
            let is_handoff: bool = row.get(3)?;
            let entered = is_handoff.then(|| entered(row)).transpose()?;
            Ok((row.get::<_, String>(0)?, text(row, 1, 2)?, entered))
        },
    )?;
    let (state, brief, kickoff) = found.ok_or_else(no_run)?;
    let Some(kickoff) = kickoff else {
        return Ok(None);
    };
    put_together(db, (run, None), &state, brief, kickoff).map(Some)
}

/// The plans that a run has got since it was started, the last one first.
fn sent_later(db: &impl Rows, run: &str) -> Result<Vec<SentKickoff>, TaskError> {
    in_sends(db, "s.run_id = ?1 AND s.state = 'sent'", run)
}

/// What is in the sends of plans for which this is so. Also in one that waits, and then
/// it says when that was stored.
fn in_sends(db: &impl Rows, which: &str, of: &str) -> Result<Vec<SentKickoff>, TaskError> {
    let sql = format!(
        "SELECT r.state, s.brief_content_id, c.body, 1, {entered}, s.id, s.plan_session_id,
           e.ts, r.id
         FROM review_send AS s
           JOIN coding_run AS r ON r.id = s.run_id
           JOIN task_kickoff AS k ON k.send_id = s.id
           JOIN events AS e ON e.seq = coalesce(s.sent_seq, s.created_seq)
           LEFT JOIN content AS c ON c.id = s.brief_content_id
         WHERE s.source = 'handoff' AND {which}
         ORDER BY coalesce(s.sent_seq, s.created_seq) DESC",
        entered = entered!(),
    );
    let found = db.rows(&sql, [of], |row| {
        let of = (row.get::<_, String>(0)?, text(row, 1, 2)?, entered(row)?);
        let send = (row.get::<_, String>(13)?, row.get(14)?, row.get(15)?);
        Ok((of, send, row.get::<_, String>(16)?))
    })?;
    let all = found.into_iter().map(|(of, send, run)| {
        let (state, brief, kickoff) = of;
        let (send_id, session_id, sent_at) = send;
        let kickoff = put_together(db, (&run, Some(&send_id)), &state, brief, kickoff)?;
        Ok(SentKickoff {
            send_id,
            session_id,
            sent_at,
            kickoff,
        })
    });
    all.collect()
}

fn entered(row: &goober_store::Row<'_>) -> rusqlite::Result<Entered> {
    let document: Option<String> = row.get(11)?;
    let version: Option<u32> = row.get(12)?;
    Ok(Entered {
        confirmation: row.get(4)?,
        skipped: row.get(5)?,
        form: Form {
            template: row.get(6)?,
            mentions: match row.get(7)? {
                true => Mentions::WrittenOut,
                false => Mentions::Harmless,
            },
        },
        has_begun: row.get(8)?,
        decisions: row.get(9)?,
        left_out: row.get(10)?,
        document: document.zip(version),
    })
}

/// Put the text together again that a run was given, at its start or with a send.
/// `brief` is the text that is stored with the one or the other, if there is one.
fn put_together(
    db: &impl Rows,
    (run, send): (&str, Option<&str>),
    state: &str,
    brief: Option<StoredText>,
    kickoff: Entered,
) -> Result<RunKickoff, TaskError> {
    let set = match &kickoff.confirmation {
        Some(id) => Set::confirmed(db, id)?,
        None => Set::empty(),
    };
    let document = match &kickoff.document {
        Some((id, version)) => {
            let (title, text) = plan_documents::given(db, id, *version)?;
            Some((id, *version, title, text))
        }
        None => None,
    };
    let brief = match &document {
        Some((_, version, title, text)) => Some(envelope::Brief::Document {
            version: *version,
            title: as_part(title),
            text: as_part(text),
        }),
        None => {
            let brief = brief.as_ref().map(as_part);
            // As when it was sent: one without a word is none.
            let is_none = |it: &Part<'_>| matches!(it, Part::Text(it) if it.trim().is_empty());
            let brief = brief.filter(|brief| !is_none(brief));
            brief.map(envelope::Brief::Text)
        }
    };
    let decided = decisions::sent(db, run, send, kickoff.decisions)?;
    let mut tasks = Vec::with_capacity(set.items.len());
    for item in &set.items {
        let state = db.one("SELECT state FROM task WHERE id = ?1", [&item.id], |row| {
            row.get::<_, String>(0)
        })?;
        let [title, details, done_when] = item.shown();
        tasks.push(AskedTask {
            task_id: item.id.clone(),
            number: item.number,
            revision: item.revision,
            title: title.unwrap_or(StoredText::Purged),
            details,
            done_when,
            state: state
                .and_then(|state| TaskState::from_name(&state))
                .unwrap_or(TaskState::Dropped),
        });
    }
    let items = set.envelope_items();
    // When it is not known how the decisions stood in it, it would not be what was
    // sent, and nothing may say that it is.
    let text = decided.as_ref().and_then(|decided| {
        let text = envelope::envelope(kickoff.form, brief, &decided.for_envelope(), &items)?;
        Some(format!("{}\n\n{text}", prompt::FIRST_LINE))
    });
    let is_brief_gone = match brief {
        Some(envelope::Brief::Text(text)) => text == Part::Purged,
        Some(envelope::Brief::Document { title, text, .. }) => {
            title == Part::Purged || text == Part::Purged
        }
        None => false,
    };
    let purged = set.is_purged() || is_brief_gone || decided.is_some_and(|it| it.is_purged());
    Ok(RunKickoff {
        start: start_of(kickoff.has_begun, state),
        skipped: kickoff.skipped,
        left_out: kickoff.left_out,
        text,
        document: document.map(|(id, version, title, _)| RunDocument {
            id: id.clone(),
            version,
            title,
        }),
        decisions: kickoff.decisions,
        purged,
        tasks,
    })
}

#[cfg(test)]
mod tests {
    use goober_agents::registry;

    use super::*;

    /// What was sent is put together again from what is stored, and this is not. If it
    /// ever has to be another line, store with each start which one it was.
    #[test]
    fn the_first_line_never_changes() {
        let line = "The user sent the text below from Goober.";
        assert_eq!(prompt::FIRST_LINE, line);
    }

    /// Whoever starts the program writes out what the tool takes for something to do.
    /// When the text for the tool is put together all of that has been done already,
    /// so what is shown again later is what was sent.
    #[test]
    fn nothing_is_written_out_after_the_envelope() {
        let every = "a\n!b\n/c\n@d $e\n#f\n-g\n&h ~i `j` \\k\n%l";
        for adapter in registry::ALL {
            let guard = adapter.guard();
            let mentions = match guard.anywhere.contains(&'@') {
                true => Mentions::WrittenOut,
                false => Mentions::Harmless,
            };
            let brief = Some(envelope::Brief::Text(Part::Text(every)));
            let text = envelope::envelope(Form::new(mentions), brief, &[], &[]);
            let text = text.expect("a template");
            assert_eq!(prompt::written_out(&text, guard), text);
        }
    }
}
