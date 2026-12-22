//! A service that starts coding runs for something, and writes down what it is
//! told as events.

use std::path::Path;
use std::sync::Arc;

use goober_engine::agents::{Entered, Errand, StartRun};
use goober_engine::workspace::WorkspaceError;
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::ErrorBody;
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, Value as Stored, WriteTx};
use serde::Deserialize;

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct TestErrand {
    text: Option<String>,
    /// Which of the three goes wrong.
    fails: String,
    /// The engine dies instead.
    dies: bool,
}

#[derive(Deserialize)]
struct StartFor {
    project: String,
    brief: Option<String>,
    cols: u16,
    errand: TestErrand,
}

impl TestErrand {
    fn told(
        &self,
        tx: &mut WriteTx<'_>,
        kind: &'static str,
        run: &Id,
    ) -> Result<(), WorkspaceError> {
        // The run has to be there each time, or this cannot refer to it.
        let there = tx.query(
            "SELECT 1 FROM coding_run WHERE id = ?1",
            [run.as_str()],
            |_| Ok(()),
        )?;
        assert_eq!(there.len(), 1);
        tx.append(NewEvent::new(Actor::System, kind, "coding_run", run))?;
        if kind.ends_with(&self.fails) && !self.fails.is_empty() {
            if self.dies {
                let this = nix::unistd::Pid::this();
                let _ = nix::sys::signal::kill(this, nix::sys::signal::Signal::SIGKILL);
            }
            let refused = ErrorBody::new("errand_refused", "the test wants it so");
            return Err(WorkspaceError::Refused(refused));
        }
        Ok(())
    }
}

impl Errand for TestErrand {
    fn enter(
        &self,
        tx: &mut WriteTx<'_>,
        run: &Entered<'_>,
    ) -> Result<Option<String>, WorkspaceError> {
        assert!(run.folder.starts_with('/') && run.tool.name == "claude");
        self.told(tx, "errand.entered", run.run)?;
        Ok(self.text.clone())
    }

    fn started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError> {
        self.told(tx, "errand.started", run)
    }

    fn not_started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError> {
        self.told(tx, "errand.not_started", run)
    }
}

/// With this in its home folder, the engine tells its own service of the runs that
/// the last one has left, and not the one here.
pub const OWN_RECOVERY: &str = "own-recovery";

pub fn add_methods(context: &Context, registry: &mut Registry) {
    let home = std::env::var_os("HOME").unwrap_or_default();
    if !Path::new(&home).join(OWN_RECOVERY).exists() {
        context.agents.set_recovery(Arc::new(TestErrand::default()));
    }
    let agents = context.agents.clone();
    registry.method("test.start_for", move |origin: AppOrigin, it: StartFor| {
        let agents = agents.clone();
        async move {
            let run = StartRun {
                project: it.project,
                session: None,
                brief: it.brief,
                errand: Some(Box::new(it.errand)),
                tool: None,
                folder: None,
                cols: it.cols,
                rows: 24,
            };
            agents.start(origin, run).await.map_err(ErrorBody::from)
        }
    });
    // What an engine leaves that dies after it has entered a run, and before it
    // has entered its terminal.
    crate::workspace::on_store(context, registry, "test.entered_run", |store, it: Enter| {
        let id = store.write(move |tx| {
            let (id, project) = (Id::new(), Id::parse(&it.project)?);
            let cwd = tx.text(ContentKind::PATH, "/somewhere");
            let row = RowChange::insert(
                "coding_run",
                [("id", (&id).into())],
                [
                    ("project_id", (&project).into()),
                    ("tool", "claude".into()),
                    ("cwd_content_id", (&cwd).into()),
                    ("state", "starting".into()),
                    ("created_seq", Stored::SEQ),
                    ("updated_seq", Stored::SEQ),
                ],
            );
            let kind = "coding_run.starting";
            tx.append(NewEvent::new(Actor::User, kind, "coding_run", &id).row(row))?;
            Ok::<_, goober_store::StoreError>(id.to_string())
        })?;
        Ok(serde_json::json!(id.value))
    });
}

#[derive(Deserialize)]
struct Enter {
    project: String,
}
