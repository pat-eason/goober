//! Handoff: from the plan of a session to a coding tool at work.
//!
//! 1. [`Handoffs::preview`] shows everything that a build starts with: the text
//!    for the tool to the letter, the tool, the folder, the branch, the tasks and
//!    the decisions.
//! 2. [`Handoffs::confirm`] starts exactly that, once.
//!
//! What was shown is kept by [`Previews`], and is read again in the transaction
//! that starts the build. If a single byte is different, nothing starts and the
//! answer says what has changed. What cannot be read in a transaction, such as the
//! branch and the version of the tool, is looked at right before it.
//!
//! **Who can do this.** Only somebody with an [`AppOrigin`], which the app's own
//! connection has. No agent, no text and no outside tool leads here. And
//! `handoff.confirm` takes nothing but the id of a preview, so nobody can put
//! something else into a build that was agreed to.
//!
//! **What it does to the project.** Nothing. The coding tool is started in the
//! project's folder and that is all: no commit, no push, and no other branch.
//!
//! **What is written down.** The run, the tasks and the decisions in one
//! transaction. That a task was asked for is written down once the program runs. If
//! the engine ends in between, the record says that nobody knows.
//!
//! Before all of that, an agent can write a proposal of the text: see [`draft`]. It
//! is no part of a build until somebody passes it to the preview.
//!
//! **A tool that is open already.** The same text can go to a run that is open in the
//! folder, when the user has seen that one and says so: see [`open`]. Everything above
//! holds for that too. The way there is the one of the comments on a change.
//!
//! - [`facts`] is what a build starts with, and what the bytes are.
//! - [`build`] checks them in that transaction, and writes down what was started.
//! - [`written_out`] says which characters are not sent as they were written.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use goober_agents::prompt;
use goober_protocol::agents::CodingRun;
use goober_protocol::handoff::{
    BriefDocument, BriefSource, ChangedHandoff, DraftHandoff, HandoffConfirmed, HandoffFolder,
    HandoffNote, HandoffPart, HandoffPlacement, HandoffPreview, HandoffPreviewed, HandoffTasks,
    HandoffTool, OpenTasks, PreviewHandoff, PriceHandoffDraft, RunningBuild, StartHandoff,
    StartedBuild, StopHandoffDraft,
};
use goober_protocol::message::ErrorBody;
use goober_protocol::tasks::PlanScope;
use goober_protocol::workspace::{ById, StoredText, Versioned};
use goober_store::Id;
use goober_tasks::envelope::{self, Mentions};
use goober_text::visible;
use goober_worktree::head::Upstream;

use crate::bound::{Kind, LIFE, Previews, Shown, is_changed, same};
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

use super::agents::{Agents, StartRun, mentions_are_read, not_ready};
use super::changes::Changes;
use super::chat::Chat;
use super::decisions;
use super::files::find_ready;
use super::plan_documents::for_build;
use super::project_workspace::ProjectWorkspaces;
use super::review::Reviews;
use super::tasks::{Asks, KickoffBrief, Tasks, open_tasks, outside};
use super::terminal::check_size;
use super::threads::{self, check_open};
use super::workspace::{Rows, WorkspaceError, versioned};
use build::{Build, Found, Held, LastEngine, changed, lock};
use draft::Drafts;
use facts::{Brief, Outside, ToolFact, Wanted, folder_of};
use written_out::written_out;

mod build;
mod draft;
mod facts;
mod open;
mod written_out;

/// The longest text that a build starts with, in bytes: what can be in the envelope,
/// after the fixed line and an empty one.
const LONGEST: usize = prompt::FIRST_LINE.len() + 2 + envelope::BYTES;

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Handoffs {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    previews: Previews,
    agents: Agents,
    tasks: Tasks,
    changes: Changes,
    workspaces: ProjectWorkspaces,
    chat: Chat,
    subscriptions: Subscriptions,
    reviews: Reviews,
    drafts: Drafts,
}

impl Handoffs {
    #[expect(clippy::too_many_arguments, reason = "each is another service")]
    pub(crate) fn new(
        database: Database,
        previews: Previews,
        agents: Agents,
        tasks: Tasks,
        changes: Changes,
        workspaces: ProjectWorkspaces,
        chat: Chat,
        subscriptions: Subscriptions,
        reviews: Reviews,
    ) -> Self {
        // Before anything can look for the runs of the last engine.
        agents.set_recovery(Arc::new(LastEngine));
        Self {
            inner: Arc::new(Inner {
                database,
                previews,
                agents,
                tasks,
                changes,
                workspaces,
                chat,
                subscriptions,
                reviews,
                drafts: Drafts::default(),
            }),
        }
    }

    /// Say what is known of the coding tools, so that a text can be written for
    /// each. For the engine to call once, before it serves anybody.
    pub(crate) fn serve(&self) {
        self.inner.tasks.tools().ask_by(|tool| {
            Some(match mentions_are_read(tool)? {
                true => Mentions::WrittenOut,
                false => Mentions::Harmless,
            })
        });
    }

    async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&goober_store::Reader<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<T, WorkspaceError> {
        self.inner.database.run(move |store| store.read(job)).await
    }

    // Showing -----------------------------------------------------------------

    /// Show what a build would start with. Changes nothing.
    pub async fn preview(
        &self,
        origin: AppOrigin,
        params: PreviewHandoff,
    ) -> Result<Versioned<HandoffPreviewed>, WorkspaceError> {
        let brief = match params.brief_source {
            None => None,
            Some(BriefSource::Text(brief)) => {
                // One line break is one line break, whoever has typed it. What is
                // stored is what is sent.
                let text = brief.text.replace("\r\n", "\n");
                let is_blank = text.trim().is_empty();
                (!is_blank).then_some(AskedBrief::Text(text))
            }
            Some(BriefSource::Document(it)) => Some(AskedBrief::Document(it)),
            Some(BriefSource::Unknown) => {
                return Err(refused(
                    "brief_source_unknown",
                    "brief_source: this engine does not know where such a brief comes from",
                ));
            }
        };
        if params.placement != HandoffPlacement::Project {
            return Err(refused(
                "placement_not_available",
                "placement: this engine starts builds in the project's own folder only",
            ));
        }
        let leave_out: BTreeSet<_> = params.leave_out_decisions.into_iter().collect();

        // What only needs the database comes first, before a shell is started for
        // nothing.
        let asked = Asked {
            session: params.session_id,
            thread: params.thread_id,
            repository: params.repository_id,
            tool: params.tool,
            tasks: params.tasks,
            brief,
            leave_out,
            placement: params.placement,
        };
        let first = self.read(move |r| match asked.look_up(r)? {
            Ok(wanted) => {
                let project = wanted.project.as_str();
                let folder = folder_of(r, project, wanted.repository.as_deref())?;
                if folder.state != "ready" {
                    return Err(not_ready(&folder.state));
                }
                let StoredText::Text(path) = folder.path else {
                    return Err(not_ready("forgotten"));
                };
                Ok(Ok((wanted, folder.id, folder.name, path)))
            }
            Err(open) => {
                let open = HandoffPreviewed::TasksOpen(OpenTasks { open });
                Ok(Err(versioned(r, open)?))
            }
        });
        let (wanted, folder, name, path) = match first.await? {
            Ok(found) => found,
            Err(open) => return Ok(open),
        };
        let project = wanted.project.to_string();
        let asked = wanted.tool.clone();
        let agents = &self.inner.agents;
        let before = agents.before(project.clone(), asked, path.clone()).await?;
        let branch = self.branch(&folder).await?;
        let running = agents.at_work(project.clone(), path.clone()).await?;
        let (reviews, tool) = (&self.inner.reviews, before.tool.name);
        let open = reviews.open_in(&project, &path, tool, running.as_ref());
        let open = open.await?;

        let kickoffs = self.inner.tasks.kickoffs(&origin);
        let previews = self.inner.previews.clone();
        self.read(move |r| {
            let guard = before.tool.guard();
            let tool = ToolFact::of(&before.tool);
            let outside_of_it = Outside {
                tool: tool.clone(),
                guard,
                branch: branch.as_deref(),
            };
            check_open(r, &wanted.place())?;
            let read = facts::read(r, &wanted, &kickoffs, outside_of_it)?;
            let (facts, document) = (read.facts, read.document);
            // Something has changed while the tool was looked for.
            same(Kind::Handoff, &facts.tool, &tool)?;
            let there = facts.folder.as_ref();
            same(Kind::Handoff, &there.map(|it| &it.id), &Some(&folder))?;
            if facts.brief_source.is_none() && wanted.brief.is_some() {
                return Err(changed(&[HandoffPart::Document]));
            }
            let decisions = facts.decisions.clone();
            let decisions = decisions.ok_or_else(|| changed(&[HandoffPart::Decisions]))?;
            let tasks = facts.tasks.clone().zip(facts.text.clone());
            let (tasks, text) = tasks.ok_or_else(|| changed(&[HandoffPart::Tasks]))?;

            let session = wanted.session.to_string();
            let scope = PlanScope::Session(session.clone());
            let brief = wanted.brief(document.as_ref());
            let written_out = written_out(&text, &typed(brief), guard);
            let mut expires_in = LIFE;
            if let Asks::Confirmed(id) = &wanted.asks {
                expires_in = expires_in.min(previews.time_left(id).unwrap_or_default());
            }
            let bytes = facts.bytes()?;
            let preview = HandoffPreview {
                preview_id: String::new(),
                expires_in_ms: u64::try_from(expires_in.as_millis()).unwrap_or(u64::MAX),
                project_id: wanted.project.to_string(),
                session_id: session,
                thread_id: wanted.thread.as_ref().map(Id::to_string),
                size: number(text.len()),
                limit: number(LONGEST),
                written_out,
                text,
                document: document.map(|it| it.changes),
                tool: HandoffTool {
                    id: tool.name,
                    title: before.tool.title().to_owned(),
                    version: tool.version,
                },
                folder: HandoffFolder {
                    id: folder,
                    repository_id: there.and_then(|it| it.repository.clone()),
                    name,
                    path,
                    branch: branch.map(|it| visible(&it, "").into_owned()),
                },
                placement: wanted.placement,
                separate: None,
                running: running.map(waits_for),
                open: open.as_ref().map(open::shown),
                tasks: tasks.tasks,
                tasks_left_out: tasks.left_out,
                outside_scope: outside(r, wanted.project.as_str(), &scope)?,
                decisions: decisions.told,
                decisions_left_out: decisions.left_out,
                notes: notes(&before.tool, before.reports),
            };
            let held = Held {
                wanted,
                facts,
                open,
            };
            let id = previews.show(&origin, Kind::Handoff, bytes, held);
            let preview = HandoffPreview {
                preview_id: id.to_string(),
                ..preview
            };
            versioned(r, HandoffPreviewed::Preview(Box::new(preview)))
        })
        .await
    }

    /// The branch that is checked out in a folder of a project. None without git,
    /// and when no branch is.
    async fn branch(&self, folder: &str) -> Result<Option<String>, WorkspaceError> {
        let found = find_ready(&self.inner.database, folder).await?;
        let checkout = match self.inner.changes.checkout(&found).await {
            Err(why) if why.code == "diff_unavailable" => return Ok(None),
            found => found?,
        };
        let git = self.inner.workspaces.git();
        Ok(match git.upstream(&checkout).await? {
            Upstream::Detached => None,
            Upstream::NoRemote { branch } | Upstream::At { branch, .. } => Some(branch),
        })
    }

    // Starting ----------------------------------------------------------------

    /// Start what was shown, or nothing. Takes the origin over and goes on to its
    /// end when the client is gone, like every start of a coding tool.
    pub async fn confirm(
        &self,
        origin: AppOrigin,
        params: StartHandoff,
    ) -> Result<Versioned<HandoffConfirmed>, WorkspaceError> {
        // That is a mistake of the screen's, and costs the user nothing.
        check_size(params.cols, params.rows)?;
        let previews = &self.inner.previews;
        // Once, whatever comes of it.
        let shown: Shown<Held> = previews.take(&origin, Kind::Handoff, &params.preview_id)?;
        let shown = Arc::new(shown);
        let kickoffs = self.inner.tasks.kickoffs(&origin);
        let folder = shown.from.facts.folder.as_ref();
        let folder = folder.and_then(|it| match &it.path {
            StoredText::Text(path) => Some((it.id.clone(), path.clone())),
            StoredText::Purged => None,
        });
        let Some((folder, path)) = folder else {
            return self.nothing(vec![HandoffPart::Folder]).await;
        };

        // The start looks at all of this again. But it ends at the first thing that
        // is wrong, and the user should hear of everything.
        let branch = match self.branch(&folder).await {
            Ok(branch) => branch,
            Err(err) if folder_is_gone(&err) => {
                return self.nothing(vec![HandoffPart::Folder]).await;
            }
            Err(err) => return Err(err),
        };
        let (then, with) = (Arc::clone(&shown), kickoffs.clone());
        let parts = self.read(move |r| {
            let Held { wanted, facts, .. } = &*then.from;
            let outside = Outside {
                tool: facts.tool.clone(),
                // It belongs to the tool. If that is another one now, this is not
                // what stops the build.
                guard: prompt::Guard::NONE,
                branch: branch.as_deref(),
            };
            let now = facts::read(r, wanted, &with, outside)?;
            Ok(facts.differences(&now.facts))
        });
        let parts = parts.await?;
        if !parts.is_empty() {
            return self.nothing(parts).await;
        }
        if let Some(to) = &params.send_to {
            let size = (params.cols, params.rows);
            return self.send(origin, shown, kickoffs, to, path, size).await;
        }

        let found = Arc::new(Mutex::new(Found::default()));
        let Held { wanted, facts, .. } = &*shown.from;
        let project = wanted.project.to_string();
        let start = StartRun {
            project: project.clone(),
            session: Some(wanted.session.to_string()),
            brief: match &wanted.brief {
                Some(Brief::Text(text)) => Some(text.clone()),
                // The run says which one it was. There is no second copy of it.
                Some(Brief::Document { .. }) | None => None,
            },
            tool: Some(facts.tool.name.clone()),
            folder: Some(path.clone()),
            errand: Some(Box::new(Build {
                shown: Arc::clone(&shown),
                kickoffs,
                service: self.clone(),
                branch: Mutex::default(),
                found: Arc::clone(&found),
            })),
            cols: params.cols,
            rows: params.rows,
        };
        match self.inner.agents.start(origin, start).await {
            Ok(run) => {
                let decisions_since = std::mem::take(&mut lock(&found).decisions_since);
                let started = StartedBuild {
                    run: run.value,
                    decisions_since,
                };
                Ok(Versioned {
                    seq: run.seq,
                    value: HandoffConfirmed::Started(Box::new(started)),
                })
            }
            Err(err) if is_changed(&err) => {
                let what = std::mem::take(&mut lock(&found).changed);
                self.changed(&err, what).await
            }
            Err(err) if folder_is_gone(&err) => self.nothing(vec![HandoffPart::Folder]).await,
            Err(err) if err.code() == "workspace_has_run" => {
                // It can have ended just now. Then the sentence of the refusal is
                // all there is to say.
                let running = self.inner.agents.at_work(project, path).await?;
                self.in_the_way(running.ok_or(err)?).await
            }
            Err(err) => Err(err),
        }
    }

    /// Nothing was started, because this one is at work in the folder.
    async fn in_the_way(
        &self,
        run: CodingRun,
    ) -> Result<Versioned<HandoffConfirmed>, WorkspaceError> {
        let answer = HandoffConfirmed::BuildInProgress(Box::new(waits_for(run)));
        self.read(move |r| versioned(r, answer)).await
    }

    /// Nothing was started, for these.
    async fn nothing(
        &self,
        what: Vec<HandoffPart>,
    ) -> Result<Versioned<HandoffConfirmed>, WorkspaceError> {
        self.changed(&changed(&what), what).await
    }

    async fn changed(
        &self,
        err: &WorkspaceError,
        what: Vec<HandoffPart>,
    ) -> Result<Versioned<HandoffConfirmed>, WorkspaceError> {
        let code = err.code().to_owned();
        let answer = HandoffConfirmed::Changed(ChangedHandoff { code, what });
        self.read(move |r| versioned(r, answer)).await
    }
}

/// What the user has asked to be shown.
struct Asked {
    session: String,
    thread: Option<String>,
    repository: Option<String>,
    tool: Option<String>,
    tasks: HandoffTasks,
    brief: Option<AskedBrief>,
    leave_out: BTreeSet<String>,
    placement: HandoffPlacement,
}

enum AskedBrief {
    Text(String),
    Document(BriefDocument),
}

/// What somebody wrote themselves of the brief, for [`written_out`].
fn typed(brief: Option<KickoffBrief<'_>>) -> Vec<&str> {
    match brief {
        Some(KickoffBrief::Text(text)) => vec![text],
        Some(KickoffBrief::Document { title, text, .. }) => vec![title, text],
        None => Vec::new(),
    }
}

/// The version of a document that is shown now: the newest one, or none if the user
/// was looking at another.
fn document_of(
    db: &impl Rows,
    session: &Id,
    asked: &BriefDocument,
) -> Result<Brief, WorkspaceError> {
    let now = for_build(db, session, &asked.id)?;
    if asked.version.is_some_and(|it| it != now.version) {
        return Err(refused(
            "document_changed",
            "nothing is shown: there is a newer version of this document, so read it again",
        ));
    }
    Ok(Brief::Document {
        id: Id::parse(&asked.id)?,
        version: now.version,
    })
}

type Open = Vec<goober_protocol::handoff::HandoffTask>;

impl Asked {
    /// Find all of it. The inner error is that there are open tasks which the user
    /// has said nothing about.
    fn look_up(self, db: &impl Rows) -> Result<Result<Wanted, Open>, WorkspaceError> {
        let session = Id::parse(&self.session).map_err(|_| no_session())?;
        let project = db.one(
            "SELECT project_id FROM session WHERE id = ?1 AND kind = 'chat'",
            [session.as_str()],
            |row| row.get::<_, Option<String>>(0),
        )?;
        let project = Id::parse(&project.flatten().ok_or_else(no_session)?)?;
        // Also says whether both are open.
        let open = open_tasks(db, &project, &session)?;
        let thread = self.thread.as_deref().map(threads::parse).transpose()?;
        let has_tasks = matches!(self.tasks, HandoffTasks::Confirmed(_));
        let asks = match self.tasks {
            HandoffTasks::Confirmed(it) => {
                Asks::Confirmed(Id::parse(&it.confirmation_id).map_err(|_| {
                    refused("confirmation_not_found", "there is no such confirmation")
                })?)
            }
            HandoffTasks::None if open.is_empty() => Asks::Without(BTreeMap::new()),
            HandoffTasks::None => return Ok(Err(open)),
            HandoffTasks::WithoutOpen(it) => {
                let said: BTreeSet<_> = it.task_ids.iter().map(String::as_str).collect();
                let is: BTreeSet<_> = open.iter().map(|it| it.task_id.as_str()).collect();
                same(Kind::TaskConfirmation, &said, &is)?;
                let revision = open.iter().map(|it| (it.task_id.clone(), it.revision));
                Asks::Without(revision.collect())
            }
        };
        if self.brief.is_none() && !has_tasks {
            return Err(refused(
                "handoff_empty",
                "there is nothing to build yet; write what you want, or confirm the tasks",
            ));
        }
        let brief = match self.brief {
            Some(AskedBrief::Text(text)) => Some(Brief::Text(text)),
            Some(AskedBrief::Document(it)) => Some(document_of(db, &session, &it)?),
            None => None,
        };
        let decisions = decisions::given(db, &session)?;
        let wanted = Wanted {
            project,
            session,
            thread,
            repository: self.repository,
            tool: self.tool,
            brief,
            asks,
            decisions,
            leave_out: self.leave_out,
            placement: self.placement,
        };
        check_open(db, &wanted.place())?;
        Ok(Ok(wanted))
    }
}

/// Another build cannot go anywhere else yet.
fn waits_for(run: CodingRun) -> RunningBuild {
    RunningBuild {
        run,
        placements: Vec::new(),
    }
}

fn notes(tool: &super::agents::Found, reports: bool) -> Vec<HandoffNote> {
    if reports {
        return Vec::new();
    }
    let title = tool.title();
    vec![HandoffNote {
        code: "hooks_not_trusted".to_owned(),
        message: format!(
            "Reporting from {title} isn't on yet, so Goober will only know that it's running; \
             trust Goober's hooks in {title} to see what it does"
        ),
    }]
}

/// Whether an error says that the folder of a build is not where it was, or not in
/// a state to work in. It was when the user was shown it.
fn folder_is_gone(err: &WorkspaceError) -> bool {
    [
        "folder_changed",
        "folder_not_found",
        "folder_not_in_project",
        "workspace_not_found",
        "workspace_not_ready",
    ]
    .contains(&err.code())
}

fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn refused(code: &'static str, message: &'static str) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

fn no_session() -> WorkspaceError {
    refused("session_not_found", "there is no such session")
}

/// Everything the app can ask this service for.
pub(super) fn register(registry: &mut Registry, service: &Handoffs) {
    let it = service.clone();
    registry.method(
        "handoff.draft_price",
        move |_: AppOrigin, params: PriceHandoffDraft| {
            let it = it.clone();
            async move { it.draft_price(params).await.map_err(ErrorBody::from) }
        },
    );
    let it = service.clone();
    registry.method(
        "handoff.draft",
        move |origin: AppOrigin, params: DraftHandoff| {
            let it = it.clone();
            async move { it.draft(&origin, params).await.map_err(ErrorBody::from) }
        },
    );
    let it = service.clone();
    registry.method(
        "handoff.draft_stop",
        move |origin: AppOrigin, params: StopHandoffDraft| {
            let it = it.clone();
            async move { Ok::<_, ErrorBody>(it.draft_stop(&origin, &params)) }
        },
    );
    let it = service.clone();
    registry.method(
        "handoff.preview",
        move |origin: AppOrigin, params: PreviewHandoff| {
            let it = it.clone();
            async move { it.preview(origin, params).await.map_err(ErrorBody::from) }
        },
    );
    let it = service.clone();
    registry.method("handoff.sends", move |_: AppOrigin, params: ById| {
        let it = it.clone();
        async move { it.sends(params.id).await.map_err(ErrorBody::from) }
    });
    let it = service.clone();
    registry.method(
        "handoff.confirm",
        move |origin: AppOrigin, params: StartHandoff| {
            let it = it.clone();
            async move { it.confirm(origin, params).await.map_err(ErrorBody::from) }
        },
    );
}

/// What the compiler must refuse. Both take an origin, which only a request of the
/// app has. This compiles:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::handoff::Handoffs;
/// use goober_protocol::handoff::{PreviewHandoff, StartHandoff};
///
/// async fn show(it: &Handoffs, origin: AppOrigin, params: PreviewHandoff) {
///     let _ = it.preview(origin, params).await;
/// }
/// async fn start(it: &Handoffs, origin: AppOrigin, params: StartHandoff) {
///     let _ = it.confirm(origin, params).await;
/// }
/// ```
///
/// and these, for somebody without one, do not:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::handoff::Handoffs;
/// use goober_protocol::handoff::PreviewHandoff;
///
/// async fn show(it: &Handoffs, params: PreviewHandoff) {
///     let _ = it.preview(params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::handoff::Handoffs;
/// use goober_protocol::handoff::StartHandoff;
///
/// async fn start(it: &Handoffs, params: StartHandoff) {
///     let _ = it.confirm(params).await;
/// }
/// ```
#[cfg(doctest)]
pub mod handoff_origin {}
