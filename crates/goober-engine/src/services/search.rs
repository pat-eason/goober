//! Finding things, and showing a little of what was found.
//!
//! The index itself is `goober-search`. [`IndexSink`](goober_search::IndexSink)
//! keeps it up to date from inside the store, so no other service has to know
//! about it. Two things are left to do here: making the index again in the
//! background when it is not as it should be, and taking the paths of files from
//! whoever lists them.
//!
//! A preview asks the other services, the same way a client does. Nothing in
//! here knows what a purged message looks like or what a session waits for.
//!
//! Nothing runs while nobody asks for anything. The check at the start is done
//! once.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use goober_protocol::chat::ListMessages;
use goober_protocol::message::ErrorBody;
use goober_protocol::search::{
    PreviewOf, SearchKind, SearchLimits, SearchPreview, SearchQuery, SearchRebuild, SearchResults,
    SearchScope, ThreadPreview,
};
use goober_protocol::workspace::{ListProjects, ListSessions, StoredText, Versioned};
use goober_search::{FilePlan, FileStep, MESSAGE_KINDS, Reason, Rebuild, SearchError};
use goober_store::{Actor, Id, StoreError};
use tokio::sync::{Mutex, Semaphore};

use super::Context;
use super::chat::Chat;
use super::workspace::{Rows, Workspace, WorkspaceError};
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

/// Searches that run at once. The store has a few more readers than that, and
/// the rest of the engine needs them.
const AT_ONCE: usize = 2;

/// How many sessions of a project, or projects of a channel, a preview has.
const LISTED: u32 = 10;

pub use goober_search::{Found, Query, Scope};

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Search {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    workspace: Workspace,
    chat: Chat,
    /// The index is being made again.
    rebuilding: AtomicBool,
    places: Semaphore,
    /// One list of files at a time: each is compared with what there is.
    files: Mutex<()>,
}

/// What became of a list of files. See [`Search::replace_files`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexedFiles {
    /// How many files of the workspace can be found now.
    pub files: usize,
    /// How many were left out: more than there is room for, or not the path of
    /// a file in the workspace.
    pub left_out: usize,
}

impl Search {
    pub(crate) fn new(database: Database, workspace: Workspace, chat: Chat) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                workspace,
                chat,
                rebuilding: AtomicBool::new(false),
                places: Semaphore::new(AT_ONCE),
                files: Mutex::new(()),
            }),
        }
    }

    /// Look something up. This is also the one for whoever acts for the user,
    /// who can say more exactly where to look.
    pub async fn find(&self, query: Query) -> Result<Found, WorkspaceError> {
        // Never closed, so this always gets a place.
        let _place = self.inner.places.acquire().await;
        let done = self.inner.database.run(move |store| {
            // Errors of two sorts: one for the client, and one of the store.
            Ok::<_, StoreError>(goober_search::search(store, &query))
        });
        done.await?.map_err(|err| match err {
            SearchError::NoSuchChannel => no_such("channel_not_found", "channel"),
            SearchError::NoSuchProject => no_such("project_not_found", "project"),
            SearchError::Store(err) => err.into(),
        })
    }

    async fn query(&self, params: SearchQuery) -> Result<SearchResults, WorkspaceError> {
        let id = |id: &str, code, what| Id::parse(id).map_err(|_| no_such(code, what));
        let scope = match &params.scope {
            None => Scope::Everything,
            Some(SearchScope::Channel(channel)) => {
                Scope::Channel(id(channel, "channel_not_found", "channel")?)
            }
            Some(SearchScope::Project(project)) => {
                Scope::Projects(vec![id(project, "project_not_found", "project")?])
            }
        };
        let limit = params.limit.unwrap_or(SearchLimits::USUAL_HITS);
        let query = Query {
            text: params.text,
            kinds: params.kinds.unwrap_or_else(|| SearchKind::ALL.to_vec()),
            scope,
            limit: limit.clamp(1, SearchLimits::HITS) as usize,
        };
        // Before and after, so that an answer from the last moments of a
        // rebuild says so too.
        let rebuilding = self.is_rebuilding();
        let Found { seq, groups } = self.find(query).await?;
        Ok(SearchResults {
            seq,
            groups,
            rebuilding: rebuilding || self.is_rebuilding(),
        })
    }

    pub fn is_rebuilding(&self) -> bool {
        self.inner.rebuilding.load(Ordering::Acquire)
    }

    /// Make the index again, in the background. False when that is being done
    /// already.
    pub fn rebuild(&self, actor: Actor, reason: Reason) -> bool {
        if self.inner.rebuilding.swap(true, Ordering::AcqRel) {
            return false;
        }
        let this = self.clone();
        tokio::spawn(async move {
            let done = this.make_again(actor, reason).await;
            this.inner.rebuilding.store(false, Ordering::Release);
            match done {
                Ok(()) => tracing::info!("the search index is made"),
                // The engine stops. The next one goes by the log and begins
                // again.
                Err(StoreError::Closed) => {}
                Err(err) => tracing::error!(%err, "could not make the search index"),
            }
        });
        true
    }

    async fn make_again(&self, actor: Actor, reason: Reason) -> Result<(), StoreError> {
        tracing::info!(reason = reason.as_str(), "making the search index again");
        let database = &self.inner.database;
        let begin = move |store: &goober_store::Store| Rebuild::begin(store, actor, reason);
        let mut rebuild = database.run(begin).await?;
        while !rebuild.is_done() {
            let step = move |store: &goober_store::Store| {
                let pause = rebuild.step(store)?;
                Ok::<_, StoreError>((rebuild, pause))
            };
            let (rest, pause) = database.run(step).await?;
            rebuild = rest;
            tokio::time::sleep(pause).await;
        }
        Ok(())
    }

    /// For the engine to call once at its start. Returns at once, and makes the
    /// index again if it is not as it should be.
    pub(crate) fn check(&self) {
        let this = self.clone();
        tokio::spawn(async move {
            match this.inner.database.run(goober_search::needed).await {
                Ok(None) | Err(StoreError::Closed) => {}
                Ok(Some(reason)) => {
                    this.rebuild(Actor::System, reason);
                }
                Err(err) => tracing::error!(%err, "could not check the search index"),
            }
        });
    }

    /// Say which files a workspace or build worktree has, so that they can be
    /// found by their paths. This replaces what was said before, and writes only
    /// what is different.
    ///
    /// `paths` start at the folder of the workspace, as git gives them, and are
    /// those that it tracks and those that it neither tracks nor ignores. Hand
    /// them over in a fixed order: of more than [`goober_search::MAX_FILES`] the
    /// first ones are kept. They go by themselves when the workspace does. One
    /// that is gone or on its way to the Trash answers `workspace_gone`.
    pub async fn replace_files(
        &self,
        workspace: Id,
        paths: Vec<String>,
    ) -> Result<IndexedFiles, WorkspaceError> {
        let _turn = self.inner.files.lock().await;
        let database = &self.inner.database;
        let mut plan = database
            .run(move |store| store.read(|r| FilePlan::new(r, &workspace, paths)))
            .await?;
        let done = IndexedFiles {
            files: plan.files,
            left_out: plan.left_out,
        };
        while !plan.is_done() {
            let step = move |store: &goober_store::Store| {
                store.write(move |tx| {
                    let step = plan.step(tx)?;
                    Ok::<_, StoreError>((plan, step))
                })
            };
            let (rest, step) = database.run(step).await?.value;
            if step == FileStep::Gone {
                return Err(WorkspaceError::refused(
                    "workspace_gone",
                    "there is no such workspace, or not any more",
                ));
            }
            plan = rest;
        }
        Ok(done)
    }

    /// What to show beside a result.
    pub async fn preview(&self, of: PreviewOf) -> Result<Versioned<SearchPreview>, WorkspaceError> {
        let Inner {
            workspace, chat, ..
        } = &*self.inner;
        let PreviewOf { kind, id } = of;
        // Each part is read by itself, the thing first. Its number is the one
        // to follow the log from, as with the pages of a list.
        let (seq, value) = match kind {
            SearchKind::Session => {
                let found = workspace.session(id.clone()).await?;
                let last = chat.messages(ListMessages {
                    session_id: id.clone(),
                    before: None,
                    limit: Some(1),
                });
                let last = last.await?;
                let usage = chat.usage_session(id).await?;
                let preview = SearchPreview::Session {
                    session: found.value,
                    burst: last.burst,
                    last_message: last.messages.into_iter().next_back(),
                    usage,
                };
                (found.seq, preview)
            }
            SearchKind::Thread => {
                let (thread, session) = self.thread(id).await?;
                let session = workspace.session(session).await?;
                let preview = SearchPreview::Thread {
                    thread,
                    session: session.value,
                };
                (session.seq, preview)
            }
            SearchKind::Message => {
                let found = chat.message(id).await?;
                let message = found.value;
                let is_found = |kind: &str| MESSAGE_KINDS.contains(&(kind, true));
                if !is_found(&message.kind) {
                    return Err(no_such("message_not_found", "message"));
                }
                let session = workspace.session(message.session_id.clone()).await?;
                let author = match message.agent_id.clone() {
                    Some(agent) => Some(workspace.agent(agent).await?.value.agent),
                    None => None,
                };
                let thread = match message.thread_id.clone() {
                    Some(thread) => Some(self.thread(thread).await?.0),
                    None => None,
                };
                let preview = SearchPreview::Message {
                    message,
                    author,
                    session: session.value,
                    thread,
                };
                (found.seq, preview)
            }
            SearchKind::Project => {
                let found = workspace.project(id.clone()).await?;
                let sessions = workspace.sessions(ListSessions {
                    project_id: Some(id),
                    after: None,
                    limit: Some(LISTED),
                });
                let sessions = sessions.await?;
                let preview = SearchPreview::Project {
                    project: found.value,
                    sessions: sessions.items,
                    more: sessions.next.is_some(),
                };
                (found.seq, preview)
            }
            SearchKind::Channel => {
                let found = workspace.channel(id.clone()).await?;
                let projects = workspace.projects(ListProjects {
                    channel_id: Some(id),
                    after: None,
                    limit: Some(LISTED),
                });
                let projects = projects.await?;
                let preview = SearchPreview::Channel {
                    channel: found.value,
                    projects: projects.items,
                    more: projects.next.is_some(),
                };
                (found.seq, preview)
            }
            SearchKind::Agent => {
                let found = workspace.agent(id).await?;
                let agent = Id::parse(&found.value.agent.id)?;
                let preview = SearchPreview::Agent {
                    agent: found.value,
                    today: chat.usage_today_of(agent).await?,
                };
                (found.seq, preview)
            }
            SearchKind::File => {
                let (path, tree) = self.file(id).await?;
                let project = workspace.project(tree.project).await?;
                let preview = SearchPreview::File {
                    name: path.rsplit('/').next().unwrap_or(&path).to_owned(),
                    path,
                    workspace_id: tree.id,
                    state: tree.state,
                    project: project.value,
                };
                (project.seq, preview)
            }
        };
        Ok(Versioned { seq, value })
    }

    /// A thread and the id of its session. There is no service for threads that
    /// could be asked.
    async fn thread(&self, id: String) -> Result<(ThreadPreview, String), WorkspaceError> {
        let found = self.inner.database.run(move |store| {
            store.read(|r| {
                r.one(
                    "SELECT h.id, h.title_content_id, t.body, h.status, h.session_id
                     FROM thread AS h
                       JOIN session AS s ON s.id = h.session_id AND s.kind = 'chat'
                       LEFT JOIN content AS t ON t.id = h.title_content_id
                     WHERE h.id = ?1",
                    [id],
                    |row| {
                        let title: Option<String> = row.get(1)?;
                        let text: Option<String> = row.get(2)?;
                        let thread = ThreadPreview {
                            id: row.get(0)?,
                            title: title.map(|_| text.map_or(StoredText::Purged, StoredText::Text)),
                            status: row.get(3)?,
                        };
                        Ok((thread, row.get(4)?))
                    },
                )
            })
        });
        let found: Result<_, StoreError> = found.await;
        found?.ok_or_else(|| no_such("thread_not_found", "thread"))
    }

    /// The path of a file and the folder it is in. A file is there as long as
    /// the index has it.
    async fn file(&self, id: String) -> Result<(String, Tree), WorkspaceError> {
        let missing = || no_such("file_not_found", "file");
        let (tree, path) = id.split_once('/').ok_or_else(missing)?;
        let (tree, path) = (tree.to_owned(), path.to_owned());
        let found = self.inner.database.run(move |store| {
            store.read(|r| {
                r.one(
                    "SELECT t.id, t.state, t.project_id FROM (
                       SELECT id, state, project_id FROM workspace
                       UNION ALL SELECT id, state, project_id FROM build_worktree) AS t
                     WHERE t.id = ?1
                       AND EXISTS (SELECT 1 FROM search_doc WHERE kind = 'file' AND ref_id = ?2)",
                    [tree, id],
                    |row| {
                        Ok(Tree {
                            id: row.get(0)?,
                            state: row.get(1)?,
                            project: row.get(2)?,
                        })
                    },
                )
            })
        });
        let found: Result<_, StoreError> = found.await;
        Ok((path, found?.ok_or_else(missing)?))
    }
}

/// A folder with files: a workspace or a build worktree.
struct Tree {
    id: String,
    state: String,
    project: String,
}

fn no_such(code: &'static str, what: &str) -> WorkspaceError {
    WorkspaceError::refused(code, format!("there is no such {what}"))
}

/// Everything the app can ask this service for. The app acts for the user.
pub(super) fn register(registry: &mut Registry, context: &Context) {
    let search = context.search.clone();
    registry.method("search.query", move |_: AppOrigin, params: SearchQuery| {
        let search = search.clone();
        async move { search.query(params).await.map_err(ErrorBody::from) }
    });
    let search = context.search.clone();
    registry.method("search.preview", move |_: AppOrigin, params: PreviewOf| {
        let search = search.clone();
        async move { search.preview(params).await.map_err(ErrorBody::from) }
    });
    let search = context.search.clone();
    registry.method(
        "search.rebuild",
        move |_: AppOrigin, _: goober_protocol::message::Empty| {
            let started = search.rebuild(Actor::User, Reason::Requested);
            async move { Ok::<_, ErrorBody>(SearchRebuild { started }) }
        },
    );
}
