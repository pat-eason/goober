//! A start of a coding tool, with the steps of the real one in the same order and
//! a program that prints what it was given.

use std::process::Command;

use goober_engine::tasks::{Asks, Kickoffs, TaskError};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::ErrorBody;
use goober_store::{Actor, ContentId, ContentKind, Id, NewEvent, RowChange, Value as Stored};
use goober_store::{Store, StoreError, WriteTx};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Start {
    project: String,
    /// Null for a start without tasks.
    confirmation: Option<String>,
    brief: Option<String>,
    /// What goes wrong: `setup` or `spawn`, or the engine stops hearing of it after
    /// the run is `entered` or the program has `begun`.
    #[serde(default)]
    fails: String,
}

pub fn add_methods(context: &Context, registry: &mut Registry) {
    let (database, tasks) = (context.database.clone(), context.tasks.clone());
    registry.method("test.start", move |origin: AppOrigin, it: Start| {
        let database = database.clone();
        let kickoffs = tasks.kickoffs(&origin);
        async move {
            let project = Id::parse(&it.project).map_err(TaskError::from)?;
            let asks = match &it.confirmation {
                Some(id) => Asks::Confirmed(Id::parse(id).map_err(TaskError::from)?),
                None => Asks::Nothing,
            };
            // What the user would be shown before.
            let (of, what, brief) = (project.clone(), asks.clone(), it.brief.clone());
            let on = kickoffs.clone();
            let shown = database
                .run(move |store| store.read(|r| on.text(r, &of, &what, brief.as_deref())))
                .await?;
            if it.fails == "setup" {
                let on = kickoffs.clone();
                let job = move |store: &Store| store.write(move |tx| on.give_up(tx, &asks));
                database.run(job).await?;
                return Ok(json!({"shown": shown, "run": null}));
            }
            let (run, brief) = (Id::new(), it.brief.clone());
            let (new, on) = (run.clone(), kickoffs.clone());
            let job = move |store: &Store| {
                store.write(move |tx| {
                    enter(tx, &new, &project, brief.as_deref())?;
                    on.enter(tx, &new, &project, &asks, brief.as_deref())
                })
            };
            let text = database.run(job).await?.value;
            let program = match it.fails.as_str() {
                "entered" => return Ok(json!({"shown": shown, "run": run.as_str()})),
                "spawn" => "/there/is/no/such/program",
                _ => "/usr/bin/printf",
            };
            let got = Command::new(program).args(["%s", &text]).output();
            if it.fails == "begun" {
                return Ok(json!({"shown": shown, "run": run.as_str()}));
            }
            let (id, worked) = (run.clone(), got.is_ok());
            let job = move |store: &Store| {
                store.write(move |tx| match worked {
                    true => kickoffs.started(tx, &id),
                    false => {
                        Kickoffs::not_started(tx, &id)?;
                        take_back(tx, &id)
                    }
                })
            };
            database.run(job).await?;
            let got = got.map(|got| String::from_utf8_lossy(&got.stdout).into_owned());
            Ok::<Value, ErrorBody>(json!({
                "shown": shown, "run": worked.then_some(run.as_str()), "got": got.ok(),
            }))
        }
    });
    // For a run whose program was found to run only now.
    let (database, tasks) = (context.database.clone(), context.tasks.clone());
    registry.method("test.started", move |origin: AppOrigin, it: Started| {
        let (database, kickoffs) = (database.clone(), tasks.kickoffs(&origin));
        async move {
            let run = Id::parse(&it.run).map_err(TaskError::from)?;
            let job = move |store: &Store| store.write(move |tx| kickoffs.started(tx, &run));
            database.run(job).await?;
            Ok::<Value, ErrorBody>(json!({}))
        }
    });
    // What an engine does that finds a run without a terminal.
    crate::chat::on_store(context, registry, "test.take_back", |store, it: Started| {
        let run = Id::parse(&it.run)?;
        let back = store.write(move |tx| {
            Kickoffs::not_started(tx, &run)?;
            take_back(tx, &run)
        });
        back.map_err(|err| StoreError::Invalid(err.to_string()))?;
        Ok(json!({}))
    });
    crate::chat::on_store(context, registry, "test.purge_text", |store, it: Texts| {
        let ids: Result<Vec<_>, _> = it.ids.iter().map(|id| ContentId::parse(id)).collect();
        let _ = store.purge(Actor::User, &ids?)?;
        Ok(json!({}))
    });
    crate::chat::on_store(context, registry, "test.run_is", |store, it: RunIs| {
        let run = Id::parse(&it.run)?;
        let state = Stored::token(&it.state)?;
        let row = RowChange::update("coding_run", [("id", (&run).into())], [("state", state)]);
        let event = NewEvent::new(Actor::Hook, "test.state", "coding_run", &run).row(row);
        store.write(|tx| tx.append(event))?;
        Ok(json!({}))
    });
}

#[derive(Deserialize)]
struct Texts {
    ids: Vec<String>,
}

#[derive(Deserialize)]
struct Started {
    run: String,
}

#[derive(Deserialize)]
struct RunIs {
    run: String,
    state: String,
}

fn enter(
    tx: &mut WriteTx<'_>,
    run: &Id,
    project: &Id,
    brief: Option<&str>,
) -> Result<(), TaskError> {
    let cwd = tx.text(ContentKind::PATH, "/somewhere");
    let brief = brief.map(|brief| tx.text(ContentKind::BRIEF, brief));
    let row = RowChange::insert(
        "coding_run",
        [("id", run.into())],
        [
            ("project_id", project.into()),
            ("tool", "a-tool".into()),
            ("cwd_content_id", (&cwd).into()),
            ("brief_content_id", brief.as_ref().into()),
            ("state", "starting".into()),
            ("created_seq", Stored::SEQ),
            ("updated_seq", Stored::SEQ),
        ],
    );
    tx.append(NewEvent::new(Actor::User, "test.entered", "coding_run", run).row(row))?;
    Ok(())
}

fn take_back(tx: &mut WriteTx<'_>, run: &Id) -> Result<(), TaskError> {
    let texts = tx.query(
        "SELECT c.id FROM coding_run AS r JOIN content AS c
           ON c.id IN (r.cwd_content_id, r.brief_content_id) WHERE r.id = ?1",
        [run.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let texts: Result<Vec<_>, _> = texts.iter().map(|it| ContentId::parse(it)).collect();
    let row = RowChange::delete("coding_run", [("id", run.into())]);
    tx.append(NewEvent::new(Actor::System, "test.not_started", "coding_run", run).row(row))?;
    tx.purge(Actor::System, &texts?)?;
    Ok(())
}
