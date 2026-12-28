//! Confirming the tasks of a build.
//!
//! A build gets the plan of one session. Before it starts the user goes through all
//! that is asked for, and says yes to exactly that:
//!
//! 1. [`Tasks::review`] shows the open tasks of the plan, and the text that the
//!    coding tool will get of them. With [`Tasks::leave_out`] one can wait for
//!    another time.
//! 2. [`Tasks::confirm`] is told which tasks the user has seen to their last line.
//!    It has to be all that are in the build. The engine cannot look at a screen,
//!    so that they were is the promise of the page.
//! 3. [`Kickoffs`] gives the text for one start, and writes down what came of it.
//!
//! At each of these steps the tasks are read again and compared with what was
//! shown, by [`bound`](crate::bound). A change of any of them, of their order or
//! of what comes after what is the end of the confirmation, and so is a task that
//! was moved into the plan or out of it. The user is shown what is different, and
//! which tasks are the same as before.
//!
//! The yes is for this session and no other. What happens in the plan of another
//! one does not end it, and it starts nothing there.
//!
//! A confirmation lives in two places. That it may be used is known to this engine
//! only, for half an hour. That it was used is in the database, and is written in
//! the transaction that begins the run. So no crash leaves one that can be used
//! again, and a start that fails uses it up.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use goober_protocol::tasks::{PlanScope, TaskState};
use goober_protocol::tasks_confirm::{
    ConfirmTasks, LeaveOutTask, NotInBuild, ReviewTasks, ReviewedTask, SinceLast, TaskConfirmation,
    TaskReview, TasksConfirmed, WhyNotInBuild,
};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use goober_tasks::envelope;

use super::rows::list;
use super::{TaskError, Tasks};
use crate::bound::{Kind, LIFE, Previews};
use crate::connection::AppOrigin;
use crate::services::workspace::{Rows, versioned};

mod kickoff;
mod set;
mod tools;

pub(in crate::services) use kickoff::start_of;
pub use kickoff::{Asks, Given, Handoff, KickoffBrief, Kickoffs, open_tasks};
pub use tools::Tools;

use set::{Plan, Set, differences};

/// What a review was made from.
struct Reviewed {
    set: Set,
    problem: Option<&'static str>,
    /// What to leave out instead, when the user changed their mind about that. Then
    /// there is another review, and this one is over.
    instead: OnceLock<BTreeSet<String>>,
}

impl Tasks {
    /// Show what a build would be asked to do now.
    pub async fn review(
        &self,
        origin: AppOrigin,
        params: ReviewTasks,
    ) -> Result<Versioned<TaskReview>, TaskError> {
        let (previews, tools) = (self.previews.clone(), self.tools.clone());
        self.write(move |tx| {
            let plan = Plan::open(tx, &params.project_id, &params.session_id)?;
            let tool = tools.find(&params.tool)?;
            end_those_that_are_over(tx, &previews, &plan.session)?;
            let last = Last::read(tx, &plan.session)?;
            let before = last.came_to_nothing.then_some(&last.set);
            let set = Set::read(tx, &plan, &tool, &BTreeSet::new())?;
            versioned(tx, show(tx, &previews, &origin, set, before, &last)?)
        })
        .await
    }

    /// "Not this time", or back into the build. The text is another one then, so
    /// there is another review.
    pub async fn leave_out(
        &self,
        origin: AppOrigin,
        params: LeaveOutTask,
    ) -> Result<Versioned<TaskReview>, TaskError> {
        let previews = self.previews.clone();
        self.write(move |tx| {
            let shown = previews.look::<Reviewed>(Kind::TaskReview, &params.review_id)?;
            let old = &shown.from;
            let plan = old.set.plan()?;
            plan.check_open(tx)?;
            let mut left_out = old.instead.get().unwrap_or(&old.set.left_out).clone();
            let is_there = old.set.items.iter().any(|it| it.id == params.task_id);
            if !is_there && !old.set.left_out.contains(&params.task_id) {
                return Err(super::no_task());
            }
            match params.leave_out {
                true => left_out.insert(params.task_id),
                false => left_out.remove(&params.task_id),
            };
            let last = Last::read(tx, &plan.session)?;
            let set = Set::read(tx, plan, &old.set.tool, &left_out)?;
            let review = show(tx, &previews, &origin, set, None, &last)?;
            // Whoever still has the old one on screen is told by this.
            let _ = old.instead.set(left_out);
            versioned(tx, review)
        })
        .await
    }

    /// The user says yes to a review, once. If anything is not what they have seen,
    /// nothing is confirmed, and the answer is a new review.
    pub async fn confirm(
        &self,
        origin: AppOrigin,
        params: ConfirmTasks,
    ) -> Result<Versioned<TasksConfirmed>, TaskError> {
        let previews = self.previews.clone();
        let done = self.write(move |tx| {
            let shown = previews.look::<Reviewed>(Kind::TaskReview, &params.review_id)?;
            let seen: BTreeSet<&str> = params.items_seen.iter().map(String::as_str).collect();
            let wanted: BTreeSet<&str> = shown.from.set.items.iter().map(|it| &*it.id).collect();
            if seen != wanted {
                return Err(TaskError::refused(
                    "tasks_not_seen",
                    "items_seen: every task of the review, and no other",
                ));
            }
            if let Some(problem) = shown.from.problem {
                return Err(refuse(problem));
            }
            // From here on this review is over, whatever comes of it.
            let shown = previews.take::<Reviewed>(&origin, Kind::TaskReview, &params.review_id)?;
            let old = &shown.from;
            let plan = old.set.plan()?;
            plan.check_open(tx)?;
            let left_out = old.instead.get().unwrap_or(&old.set.left_out);
            let now = Set::read(tx, plan, &old.set.tool, left_out)?;
            if shown.check(&now.bytes()).is_err() {
                let last = Last::read(tx, &plan.session)?;
                let review = show(tx, &previews, &origin, now, Some(&old.set), &last)?;
                let changed = TasksConfirmed::TasksChanged(Box::new(review));
                return versioned(tx, changed);
            }
            let id = Id::new();
            record(tx, &id, plan, &now)?;
            let answer = TaskConfirmation {
                confirmation_id: id.to_string(),
                project_id: plan.project.to_string(),
                session_id: plan.session.to_string(),
                tool: now.tool.id.clone(),
                tasks: super::suggest::count(now.items.len()),
                left_out: super::suggest::count(now.left_out.len()),
                expires_in_ms: life(),
            };
            // If this is not committed after all, nobody learns of the id, and no
            // row says that it was confirmed.
            previews.show_as(&origin, id, Kind::TaskConfirmation, now.bytes(), now);
            versioned(tx, TasksConfirmed::Confirmed(answer))
        });
        done.await
    }

    /// No confirmation outlives the engine that the user gave it to. For the
    /// engine to call once, before anybody can ask for anything.
    pub(crate) async fn recover(&self) -> Result<(), StoreError> {
        let job = |tx: &mut WriteTx<'_>| {
            for (id, project) in confirmed(tx, None)? {
                void(tx, &id, &project, "engine_restarted")?;
            }
            kickoff::nobody_knows(tx)
        };
        self.database.run(move |store| store.write(job)).await?;
        Ok(())
    }
}

fn life() -> u64 {
    u64::try_from(LIFE.as_millis()).unwrap_or(u64::MAX)
}

fn refuse(problem: &'static str) -> TaskError {
    let message = match problem {
        "no_tasks" => "there is nothing to confirm; start without a task list",
        "task_text_deleted" => {
            "the text of a task was deleted; write it again, drop the task or leave it out"
        }
        "too_many_tasks" => "there are more tasks than fit into one build; leave some out",
        _ => "the text is longer than a program can be given; shorten it or leave tasks out",
    };
    TaskError::refused(problem, message)
}

/// Show the tasks, which were read just now. `before` is what the user has seen of them, to
/// say what is different.
fn show(
    db: &impl Rows,
    previews: &Previews,
    origin: &AppOrigin,
    set: Set,
    before: Option<&Set>,
    last: &Last,
) -> Result<TaskReview, TaskError> {
    let (plan, tool) = (set.plan()?.clone(), set.tool.id.clone());
    let scope = PlanScope::Session(plan.session.to_string());
    let all = list(db, plan.project.as_str(), &scope)?;
    let open = all.tasks.into_iter();
    let open = open.filter(|task| task.state == TaskState::Open);
    let mut open: HashMap<String, _> = open.map(|task| (task.id.clone(), task)).collect();
    let items = set.envelope_items();
    let mut tasks = Vec::with_capacity(set.items.len());
    for (at, (item, shown)) in set.items.iter().zip(&items).enumerate() {
        let Some(task) = open.remove(&item.id) else {
            continue;
        };
        let has = |set: &Set| set.revision_of(&item.id) == Some(item.revision);
        tasks.push(ReviewedTask {
            label: envelope::label(shown, at + 1, items.len()),
            after_not_in_build: not_in_build(db, &plan, &item.after_outside)?,
            since_last: match last.set.revision_of(&item.id).or(last.left_out(&item.id)) {
                None => SinceLast::New,
                Some(revision) if revision == item.revision => SinceLast::Same,
                Some(_) => SinceLast::Changed,
            },
            seen: before.is_some_and(has),
            task,
        });
    }
    drop(items);
    let mut rest: Vec<_> = open.into_values().collect();
    rest.sort_by_key(|task| task.number);
    let (set_aside, others): (Vec<_>, Vec<_>) = rest.into_iter().partition(|it| it.set_aside);
    let problem = set.problem();
    let gone = before.map(|before| elsewhere(db, &plan, before));
    let gone = gone.transpose()?.unwrap_or_default();
    let changes = before.map(|before| differences(before, &set, |id| gone.contains(id)));
    let changes = changes.unwrap_or_default();
    let text = problem.is_none().then(|| set.text.clone());
    let bytes = set.bytes();
    let reviewed = Reviewed {
        problem,
        instead: OnceLock::new(),
        set,
    };
    let left_out = others.into_iter();
    let left_out = left_out.filter(|it| reviewed.set.left_out.contains(&it.id));
    let left_out = left_out.collect();
    let id = previews.show(origin, Kind::TaskReview, bytes, reviewed);
    Ok(TaskReview {
        review_id: id.to_string(),
        project_id: plan.project.to_string(),
        session_id: plan.session.to_string(),
        tool,
        tasks,
        left_out,
        set_aside,
        waiting: super::suggest::count(all.suggestions.len()),
        outside_scope: all.outside_scope,
        text,
        problem: problem.map(str::to_owned),
        changes,
        expires_in_ms: life(),
    })
}

/// What to say of the tasks that one in the build comes after, and that are not in
/// it. They are looked up by their ids and not in the plan, because they can be
/// anywhere in the project, and nobody may miss one that is.
fn not_in_build(
    db: &impl Rows,
    plan: &Plan,
    ids: &BTreeSet<String>,
) -> Result<Vec<NotInBuild>, TaskError> {
    let mut found = Vec::with_capacity(ids.len());
    for id in ids {
        let task = db.one(
            "SELECT number, state, plan_session_id, set_aside_seq IS NOT NULL FROM task
             WHERE id = ?1",
            [id],
            |row| {
                Ok((
                    row.get::<_, u32>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, bool>(3)?,
                ))
            },
        )?;
        let (number, state, of, set_aside) = task.ok_or_else(super::no_task)?;
        // The schema allows no other, and a later one is not done.
        let state = TaskState::from_name(&state).unwrap_or(TaskState::Open);
        if state == TaskState::Done {
            continue;
        }
        let why = match of {
            None => WhyNotInBuild::NoPlan,
            Some(of) if of != plan.session.as_str() => WhyNotInBuild::OtherPlan,
            Some(_) if state == TaskState::Asked => WhyNotInBuild::Asked,
            Some(_) if set_aside => WhyNotInBuild::SetAside,
            Some(_) => WhyNotInBuild::LeftOut,
        };
        found.push(NotInBuild {
            task_id: id.clone(),
            number,
            why,
            state,
        });
    }
    found.sort_by_key(|it| it.number);
    Ok(found)
}

/// Those of a set that are not in this plan any more, or never were.
fn elsewhere(db: &impl Rows, plan: &Plan, set: &Set) -> Result<BTreeSet<String>, StoreError> {
    let mut found = BTreeSet::new();
    for item in &set.items {
        let sql = "SELECT 1 FROM task WHERE id = ?1 AND plan_session_id IS NOT ?2";
        let of = [item.id.as_str(), plan.session.as_str()];
        if db.one(sql, of, |_| Ok(()))?.is_some() {
            found.insert(item.id.clone());
        }
    }
    Ok(found)
}

/// What the user confirmed last in the plan of a session, whatever became of it.
/// What was confirmed before there were such plans is of none of them. And one
/// without a task is no list that anybody has read: it says that the user has
/// started a build without them.
struct Last {
    set: Set,
    left_out: HashMap<String, u32>,
    /// Nothing was started with it, as far as anybody knows. So what the user has
    /// read of it need not be read again.
    came_to_nothing: bool,
}

impl Last {
    fn read(db: &impl Rows, session: &Id) -> Result<Self, TaskError> {
        let last = db.one(
            "SELECT c.id, c.state <> 'used' FROM task_confirmation AS c
             WHERE c.session_id = ?1 AND EXISTS (
               SELECT 1 FROM task_confirmation_item AS i WHERE i.confirmation_id = c.id)
             ORDER BY c.created_seq DESC LIMIT 1",
            [session.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
        )?;
        let Some((id, came_to_nothing)) = last else {
            return Ok(Self {
                set: Set::empty(),
                left_out: HashMap::new(),
                came_to_nothing: false,
            });
        };
        let left_out = db.rows(
            "SELECT task_id, revision FROM task_confirmation_left_out WHERE confirmation_id = ?1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(Self {
            set: Set::confirmed(db, &id)?,
            left_out: left_out.into_iter().collect(),
            came_to_nothing,
        })
    }

    fn left_out(&self, task: &str) -> Option<u32> {
        self.left_out.get(task).copied()
    }
}

/// Store what was confirmed. An earlier confirmation of the same plan cannot be
/// used any more. One of another plan can: it is about other tasks.
fn record(tx: &mut WriteTx<'_>, id: &Id, plan: &Plan, set: &Set) -> Result<(), TaskError> {
    for (old, project) in confirmed(tx, Some(&plan.session))? {
        void(tx, &old, &project, "replaced")?;
    }
    let mut event = NewEvent::new(Actor::User, "tasks.confirmed", "task_confirmation", id)
        .data("project_id", &plan.project)
        .data("session_id", &plan.session)
        .data("tasks", i64::try_from(set.items.len()).unwrap_or(i64::MAX))
        .row(RowChange::insert(
            "task_confirmation",
            [("id", id.into())],
            [
                ("project_id", (&plan.project).into()),
                ("session_id", (&plan.session).into()),
                ("state", "confirmed".into()),
                ("created_seq", Value::SEQ),
                ("updated_seq", Value::SEQ),
            ],
        ));
    let key = |task: &str| {
        let task = Id::parse(task)?;
        Ok::<_, StoreError>([("confirmation_id", id.into()), ("task_id", (&task).into())])
    };
    for (item, place) in set.items.iter().zip(1i64..) {
        event = event.row(RowChange::insert(
            "task_confirmation_item",
            key(&item.id)?,
            [
                ("revision", i64::from(item.revision).into()),
                ("place", place.into()),
            ],
        ));
    }
    for item in &set.items {
        for after in &item.after {
            let after = ("after_task_id", Value::from(&Id::parse(after)?));
            let key = key(&item.id)?.into_iter().chain([after]);
            event = event.row(RowChange::insert("task_confirmation_after", key, []));
        }
    }
    for (task, revision) in &set.left_out_now {
        event = event.row(RowChange::insert(
            "task_confirmation_left_out",
            key(task)?,
            [("revision", i64::from(*revision).into())],
        ));
    }
    tx.append(event)?;
    Ok(())
}

/// Those that say that they can be used, with their project: all, or of the plan
/// of one session.
fn confirmed(db: &impl Rows, session: Option<&Id>) -> Result<Vec<(Id, Id)>, StoreError> {
    let found = db.rows(
        "SELECT id, project_id FROM task_confirmation
         WHERE state = 'confirmed' AND (?1 IS NULL OR session_id = ?1) ORDER BY created_seq",
        [session.map(Id::as_str)],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let found = found.iter();
    found
        .map(|(id, project)| Ok((Id::parse(id)?, Id::parse(project)?)))
        .collect()
}

fn void(tx: &mut WriteTx<'_>, id: &Id, project: &Id, code: &'static str) -> Result<(), StoreError> {
    let set = [
        ("state", "void".into()),
        ("void_code", code.into()),
        ("updated_seq", Value::SEQ),
    ];
    tx.append(
        NewEvent::new(
            Actor::System,
            "tasks.confirmation_void",
            "task_confirmation",
            id,
        )
        .data("project_id", project)
        .data("code", code)
        .row(RowChange::update(
            "task_confirmation",
            [("id", id.into())],
            set,
        )),
    )?;
    Ok(())
}

/// Write down which confirmations took too long or were for something else.
fn end_those_that_are_over(
    tx: &mut WriteTx<'_>,
    previews: &Previews,
    session: &Id,
) -> Result<(), TaskError> {
    for (id, project) in confirmed(tx, Some(session))? {
        if !kickoff::is_still_so(tx, previews, &id)? {
            previews.forget(&id);
            void(tx, &id, &project, "over")?;
        }
    }
    Ok(())
}
