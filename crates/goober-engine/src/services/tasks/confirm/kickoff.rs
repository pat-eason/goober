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

use goober_protocol::tasks::TaskState;
use goober_protocol::tasks_confirm::{AskedTask, KickoffStart, RunKickoff, RunTasks};
use goober_protocol::workspace::{StoredText, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use goober_tasks::envelope::{self, Part};

use super::set::Set;
use super::{refuse, void};
use crate::bound::{Kind, Previews};
use crate::connection::AppOrigin;
use crate::services::tasks::edit::{change, event};
use crate::services::tasks::rows::check_project_open;
use crate::services::tasks::{TaskError, Tasks};
use crate::services::workspace::{Rows, text, versioned};

/// Which tasks a build is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    /// Those of a confirmation.
    Confirmed(Id),
    /// None, because the user wants that. Only when there are none.
    Nothing,
}

/// What is needed to start a build. Copies are the same.
#[derive(Clone)]
pub struct Kickoffs {
    pub(super) previews: Previews,
}

impl Tasks {
    /// For whoever starts a coding tool with the tasks of a project, because the
    /// user wants that.
    pub fn kickoffs(&self, _origin: &AppOrigin) -> Kickoffs {
        Kickoffs {
            previews: self.previews.clone(),
        }
    }

    /// What a run was started with, as it was sent.
    pub async fn of_run(&self, run: String) -> Result<Versioned<RunTasks>, TaskError> {
        self.read(move |r| {
            let kickoff = sent(r, &run)?;
            let value = RunTasks {
                run_id: run,
                kickoff,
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
    /// `brief` is the background. No characters are hidden in what comes back, so
    /// writing them out again changes nothing.
    pub fn text(
        &self,
        db: &impl Rows,
        project: &Id,
        asks: &Asks,
        brief: Option<&str>,
    ) -> Result<String, TaskError> {
        check_project_open(db, project.as_str())?;
        let set = match asks {
            Asks::Confirmed(id) => {
                let (set, of) = self.confirmed(db, id)?;
                if of != *project {
                    return Err(no_confirmation());
                }
                set
            }
            Asks::Nothing => {
                let set = Set::read(db, project.as_str(), &Default::default())?;
                if !set.items.is_empty() {
                    return Err(TaskError::refused(
                        "tasks_open",
                        "there are open tasks; confirm them, or leave all of them out",
                    ));
                }
                set
            }
        };
        let brief = brief.filter(|brief| !brief.trim().is_empty());
        // Written out, a text only grows.
        let too_large = brief.is_some_and(|brief| brief.len() > envelope::BYTES);
        let items = set.envelope_items();
        let text = match too_large {
            true => None,
            false => envelope::envelope(envelope::VERSION, brief.map(Part::Text), &items),
        };
        text.filter(|text| text.len() <= envelope::BYTES)
            .ok_or_else(|| refuse("handoff_too_large"))
    }

    /// The tasks of a confirmation, if it can be used and they are what they were.
    fn confirmed(&self, db: &impl Rows, id: &Id) -> Result<(Set, Id), TaskError> {
        let row = db.one(
            "SELECT project_id, state FROM task_confirmation WHERE id = ?1",
            [id.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )?;
        let (project, state) = row.ok_or_else(no_confirmation)?;
        if state != "confirmed" {
            // As if it had never been shown here.
            self.previews.forget(id);
        }
        let shown = self
            .previews
            .look::<Set>(Kind::TaskConfirmation, id.as_str())?;
        let now = Set::read(db, &project, &shown.from.left_out)?;
        if let Err(changed) = shown.check(&now.bytes()) {
            // Also when somebody changes it back: the user has not seen that.
            self.previews.forget(id);
            return Err(changed);
        }
        Ok((now, Id::parse(&project)?))
    }

    /// Use the confirmation for this run, which is in the database already, and
    /// get the text. An error has to undo all of the transaction.
    pub fn enter(
        &self,
        tx: &mut WriteTx<'_>,
        run: &Id,
        project: &Id,
        asks: &Asks,
        brief: Option<&str>,
    ) -> Result<String, TaskError> {
        let text = self.text(tx, project, asks, brief)?;
        let confirmation = match asks {
            Asks::Confirmed(id) => Some(id),
            Asks::Nothing => None,
        };
        let mut event = NewEvent::new(Actor::User, "tasks.kickoff", "coding_run", run)
            .data("project_id", project)
            .data("confirmation_id", confirmation)
            .data("skipped", confirmation.is_none());
        if let Some(id) = confirmation {
            let set = [("state", "used".into()), ("updated_seq", Value::SEQ)];
            let row = RowChange::update("task_confirmation", [("id", id.into())], set);
            event = event.row(row);
        }
        let kickoff = RowChange::insert(
            "task_kickoff",
            [("coding_run_id", run.into())],
            [
                ("confirmation_id", confirmation.into()),
                ("skipped", confirmation.is_none().into()),
                ("template", i64::from(envelope::VERSION).into()),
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
        let Some(kickoff) = waiting(tx, run)?.filter(|it| it.used) else {
            return Ok(());
        };
        let set = [("started_seq", Value::SEQ)];
        let row = RowChange::update("task_kickoff", [("coding_run_id", run.into())], set);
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
                [("coding_run_id", run.into()), ("task_id", (&task).into())],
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
    /// if it is.
    ///
    /// Takes no [`Kickoffs`], because an engine that starts finds out about the
    /// runs of the last one, and then there is nobody who asks.
    pub fn not_started(tx: &mut WriteTx<'_>, run: &Id) -> Result<(), TaskError> {
        let Some(kickoff) = waiting(tx, run)? else {
            return Ok(());
        };
        let row = RowChange::delete("task_kickoff", [("coding_run_id", run.into())]);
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
    /// Nothing will be started with this confirmation, because something has failed
    /// before there was a run. Does nothing to one that is used or over.
    pub fn give_up(&self, tx: &mut WriteTx<'_>, asks: &Asks) -> Result<(), TaskError> {
        let Asks::Confirmed(id) = asks else {
            return Ok(());
        };
        self.previews.forget(id);
        let project = tx.one(
            "SELECT project_id FROM task_confirmation WHERE id = ?1 AND state = 'confirmed'",
            [id.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        if let Some(project) = project {
            void(tx, id, &Id::parse(&project)?, "not_started")?;
        }
        Ok(())
    }
}

fn no_confirmation() -> TaskError {
    TaskError::refused(
        "confirmation_not_found",
        "there is no such confirmation in this project",
    )
}

/// A kickoff that nobody has heard of since.
struct Waiting {
    project: Id,
    confirmation: Option<Id>,
    /// The confirmation, if there is one, was not made void since.
    used: bool,
}

fn waiting(db: &impl Rows, run: &Id) -> Result<Option<Waiting>, StoreError> {
    let found = db.one(
        "SELECT r.project_id, k.confirmation_id, coalesce(c.state, 'used') = 'used'
         FROM task_kickoff AS k
           JOIN coding_run AS r ON r.id = k.coding_run_id
           LEFT JOIN task_confirmation AS c ON c.id = k.confirmation_id
         WHERE k.coding_run_id = ?1 AND k.started_seq IS NULL",
        [run.as_str()],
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
    };
    match kickoffs.confirmed(db, id) {
        Ok(_) => Ok(true),
        Err(TaskError::Refused(_)) => Ok(false),
        Err(err) => Err(err),
    }
}

/// The last engine ended between storing a run and hearing that its program runs.
/// Whether it did is not known.
pub(super) fn nobody_knows(tx: &mut WriteTx<'_>) -> Result<(), StoreError> {
    let used = tx.rows(
        "SELECT c.id, c.project_id FROM task_kickoff AS k
           JOIN task_confirmation AS c ON c.id = k.confirmation_id
         WHERE k.started_seq IS NULL AND c.state = 'used' ORDER BY c.created_seq",
        [],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (id, project) in used {
        void(tx, &Id::parse(&id)?, &Id::parse(&project)?, "start_unknown")?;
    }
    Ok(())
}

/// Put the text together again that a run was given.
fn sent(db: &impl Rows, run: &str) -> Result<Option<RunKickoff>, TaskError> {
    let found = db.one(
        "SELECT r.project_id, r.state, r.brief_content_id, c.body, k.confirmation_id, k.skipped,
           k.template, k.started_seq IS NOT NULL, k.coding_run_id IS NOT NULL
         FROM coding_run AS r
           LEFT JOIN task_kickoff AS k ON k.coding_run_id = r.id
           LEFT JOIN content AS c ON c.id = r.brief_content_id
         WHERE r.id = ?1",
        [run],
        |row| {
            let kickoff: bool = row.get(8)?;
            let facts = match kickoff {
                false => None,
                true => Some((
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, bool>(5)?,
                    row.get::<_, u32>(6)?,
                    row.get::<_, bool>(7)?,
                )),
            };
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                text(row, 2, 3)?,
                facts,
            ))
        },
    )?;
    let (project, state, brief, facts) = found
        .ok_or_else(|| TaskError::refused("coding_run_not_found", "there is no such coding run"))?;
    let Some((confirmation, skipped, template, started)) = facts else {
        return Ok(None);
    };
    let set = match &confirmation {
        Some(id) => Set::confirmed(db, &project, id)?,
        None => Set::empty(&project),
    };
    let brief = brief.as_ref().map(|brief| match brief {
        StoredText::Text(text) => Part::Text(text),
        StoredText::Purged => Part::Purged,
    });
    // As when it was sent: one without a word is none.
    let brief = brief.filter(|brief| !matches!(brief, Part::Text(it) if it.trim().is_empty()));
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
    Ok(Some(RunKickoff {
        start: match (started, state.as_str()) {
            (true, _) => KickoffStart::Started,
            (false, "starting") => KickoffStart::Starting,
            (false, _) => KickoffStart::Unknown,
        },
        skipped,
        text: envelope::envelope(template, brief, &items),
        purged: set.is_purged() || brief == Some(Part::Purged),
        tasks,
    }))
}
