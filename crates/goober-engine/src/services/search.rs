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

use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use goober_protocol::chat::ListMessages;
use goober_protocol::message::ErrorBody;
use goober_protocol::search::{
    PreviewOf, SearchKind, SearchLimits, SearchPreview, SearchQuery, SearchRebuild, SearchResults,
    SearchScope,
};
use goober_protocol::workspace::{ListProjects, ListSessions, Versioned};
use goober_search::{FilePlan, FileStep, MESSAGE_KINDS, Reason, Rebuild, SearchError};
use goober_store::{Actor, Id, StoreError};
use tokio::sync::{Mutex, OwnedMutexGuard, Semaphore};

use super::Context;
use super::chat::Chat;
use super::plan_documents::{PlanDocuments, for_others};
use super::threads::Threads;
use super::workspace::{Rows, Workspace, WorkspaceError};
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

/// Searches that run at once. The store has a few more readers than that, and
/// the rest of the engine needs them.
const AT_ONCE: usize = 2;

/// How often a damaged index is made again before the engine has to be started
/// anew. If it breaks each time, the drive does that, and it would go on forever.
const REPAIRS: usize = 3;

/// How many sessions of a project, or projects of a channel, a preview has.
const LISTED: u32 = 10;

pub use goober_search::{Found, Query, Scope};

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Search {
    inner: Arc<Inner>,
    /// What it says about sessions is what this one says: how one without a
    /// title began, only to the app. See [`Search::for_app`].
    pub(super) workspace: Workspace,
    /// The same for threads.
    pub(super) threads: Threads,
    documents: PlanDocuments,
    /// Who asks is the app. Nobody else gets a part of a plan document that can
    /// have a key in it.
    is_for_app: bool,
}

struct Inner {
    database: Database,
    chat: Chat,
    /// The index is being made again.
    rebuilding: AtomicBool,
    /// Held while that is done. One at a time.
    turn: Arc<Mutex<()>>,
    /// It was damaged too often.
    hopeless: AtomicBool,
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
    pub(crate) fn new(
        database: Database,
        workspace: Workspace,
        chat: Chat,
        threads: Threads,
        documents: PlanDocuments,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                chat,
                rebuilding: AtomicBool::new(false),
                turn: Arc::new(Mutex::new(())),
                hopeless: AtomicBool::new(false),
                places: Semaphore::new(AT_ONCE),
                files: Mutex::new(()),
            }),
            workspace,
            threads,
            documents,
            is_for_app: false,
        }
    }

    /// The same service, whose answers also say how a session or a thread
    /// without a title began. As in [`Workspace::for_app`], it takes a request
    /// of the app.
    fn for_app(&self, origin: &AppOrigin) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            workspace: self.workspace.for_app(origin),
            threads: self.threads.for_app(origin),
            documents: self.documents.clone(),
            is_for_app: true,
        }
    }

    /// Look something up. This is also the one for whoever acts for the user,
    /// who can say more exactly where to look.
    ///
    /// Nothing is found in a damaged index. It is being made again by then, as
    /// [`Self::is_rebuilding`] says.
    pub async fn find(&self, query: Query) -> Result<Found, WorkspaceError> {
        // Never closed, so this always gets a place.
        let _place = self.inner.places.acquire().await;
        let done = self.inner.database.run(move |store| {
            // Errors of two sorts: one for the client, and one of the store.
            Ok::<_, StoreError>(goober_search::search(store, &query))
        });
        match done.await? {
            Ok(mut found) => {
                if !self.is_for_app {
                    without_keys(&mut found);
                }
                self.with_first_words(found).await
            }
            Err(SearchError::NoSuchChannel) => Err(no_such("channel_not_found", "channel")),
            Err(SearchError::NoSuchProject) => Err(no_such("project_not_found", "project")),
            Err(SearchError::Store(StoreError::Corrupt))
                if !self.inner.hopeless.load(Ordering::Acquire) =>
            {
                // Whoever comes while it is made again must not stop that.
                if !self.is_rebuilding() {
                    let database = &self.inner.database;
                    database.run(|store| store.give_up_index()).await?;
                }
                Ok(Found {
                    seq: self.inner.database.committed().unsigned_abs(),
                    groups: Vec::new(),
                })
            }
            Err(SearchError::Store(err)) => Err(err.into()),
        }
    }

    /// The index does not know how a session began. That is read from its first
    /// message now, so nothing of it is left once that is purged.
    async fn with_first_words(&self, mut found: Found) -> Result<Found, WorkspaceError> {
        let hits = found.groups.iter_mut().flat_map(|group| &mut group.hits);
        let mut unnamed: Vec<_> = hits.filter(|hit| hit.session_title.is_none()).collect();
        let sessions = unnamed.iter().filter_map(|hit| hit.session_id.clone());
        let words = self.workspace.first_words(sessions.collect()).await?;
        for hit in &mut unnamed {
            let session = hit.session_id.as_ref();
            hit.session_first_words = session.and_then(|id| words.get(id).cloned());
        }
        Ok(found)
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
            // The user can have left it meanwhile, and that is no error.
            near: params.near.and_then(|it| Id::parse(&it).ok()),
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

    /// The index is being made again, or about to be.
    pub fn is_rebuilding(&self) -> bool {
        self.inner.rebuilding.load(Ordering::Acquire)
            || *self.inner.database.index_damaged().borrow()
    }

    /// Make the index again, in the background. False when that is being done
    /// already.
    pub fn rebuild(&self, actor: Actor, reason: Reason) -> bool {
        let Ok(turn) = Arc::clone(&self.inner.turn).try_lock_owned() else {
            return false;
        };
        let this = self.clone();
        // Here and not in the task, so that whoever asks next is told.
        this.inner.rebuilding.store(true, Ordering::Release);
        tokio::spawn(async move {
            this.take_turn(turn, actor, reason).await;
        });
        true
    }

    async fn take_turn(&self, turn: OwnedMutexGuard<()>, actor: Actor, reason: Reason) {
        self.inner.rebuilding.store(true, Ordering::Release);
        let done = self.make_again(actor, reason).await;
        if matches!(done, Err(StoreError::Corrupt)) {
            // Before the flag goes down, so that nobody takes what is there
            // for a good index.
            self.inner.database.index_damaged().send_replace(true);
        }
        self.inner.rebuilding.store(false, Ordering::Release);
        drop(turn);
        match done {
            Ok(()) => tracing::info!("the search index is made"),
            // The engine stops. The next one goes by the log and begins again.
            Err(StoreError::Closed) => {}
            Err(err) => tracing::error!(%err, "could not make the search index"),
        }
    }

    /// Wait for the index to be damaged, and make it again each time.
    async fn repair(self) {
        let mut damaged = self.inner.database.index_damaged().subscribe();
        for _ in 0..REPAIRS {
            if damaged.wait_for(|damaged| *damaged).await.is_err() {
                return;
            }
            tracing::warn!("the search index is damaged");
            // A rebuild that is under way ends as soon as it meets the damage.
            let turn = Arc::clone(&self.inner.turn).lock_owned().await;
            self.take_turn(turn, Actor::System, Reason::Damaged).await;
        }
        if damaged.wait_for(|damaged| *damaged).await.is_ok() {
            self.inner.hopeless.store(true, Ordering::Release);
            tracing::error!("the search index is damaged again and again; search is off");
        }
    }

    async fn make_again(&self, actor: Actor, reason: Reason) -> Result<(), StoreError> {
        tracing::info!(reason = reason.as_str(), "making the search index again");
        let database = &self.inner.database;
        if reason == Reason::Damaged {
            // First, so that the next time is not missed.
            database.index_damaged().send_replace(false);
        }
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
    /// index again if it is not as it should be, now or later.
    pub(crate) fn check(&self) {
        tokio::spawn(self.clone().repair());
        let this = self.clone();
        tokio::spawn(async move {
            match this.inner.database.run(goober_search::needed).await {
                Ok(None) | Err(StoreError::Closed) => {}
                Ok(Some(Reason::Damaged)) | Err(StoreError::Corrupt) => {
                    this.inner.database.index_damaged().send_replace(true);
                }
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
    ///
    /// While the index is damaged the answer is `search_index_damaged`, and nothing
    /// is changed. It is made again by itself, so say it again a little later.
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
            if step == FileStep::Damaged {
                return Err(WorkspaceError::refused(
                    "search_index_damaged",
                    "the search index is being made again; hand the files over again later",
                ));
            }
            plan = rest;
        }
        Ok(done)
    }

    /// What to show beside a result.
    pub async fn preview(&self, of: PreviewOf) -> Result<Versioned<SearchPreview>, WorkspaceError> {
        let chat = &self.inner.chat;
        let (workspace, threads) = (&self.workspace, &self.threads);
        let PreviewOf { kind, id } = of;
        // Each part is read by itself, the thing first. Its number is the one
        // to follow the log from, as with the pages of a list.
        let (seq, value) = match kind {
            SearchKind::Session => {
                let found = workspace.session(id.clone()).await?;
                let last = chat.messages(ListMessages {
                    session_id: id.clone(),
                    thread_id: None,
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
                let found = threads.thread(id.clone()).await?;
                let session = found.value.session_id.clone();
                let last = chat.messages(ListMessages {
                    session_id: session.clone(),
                    thread_id: Some(id),
                    before: None,
                    limit: Some(1),
                });
                let last = last.await?;
                let preview = SearchPreview::Thread {
                    thread: found.value,
                    session: workspace.session(session).await?.value,
                    burst: last.burst,
                    last_message: last.messages.into_iter().next_back(),
                };
                (found.seq, preview)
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
                    Some(thread) => Some(threads.thread(thread).await?.value),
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
                    with_archived: true,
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
            SearchKind::PlanDocument => {
                let found = self.documents.beginning(id, self.is_for_app).await?;
                let (document, text, more) = found.value;
                let session = match document.plan_session_id.clone() {
                    Some(session) => Some(workspace.session(session).await?.value),
                    None => None,
                };
                let preview = SearchPreview::PlanDocument {
                    document,
                    text,
                    more,
                    session,
                };
                (found.seq, preview)
            }
        };
        Ok(Versioned { seq, value })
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

/// What the user writes in a plan document can have a key in it, and only they
/// get to see that. A part of a text can begin in the middle of one, where nobody
/// would know it for a key. So there is no part, only which document it is.
fn without_keys(found: &mut Found) {
    let of_documents = found.groups.iter_mut();
    let of_documents = of_documents.filter(|it| it.kind == SearchKind::PlanDocument);
    for hit in of_documents.flat_map(|group| &mut group.hits) {
        hit.excerpt = None;
        if let Some(title) = &mut hit.title
            && let Cow::Owned(shown) = for_others(&title.text)
        {
            title.text = shown;
            title.marks.clear();
        }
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
    registry.method(
        "search.query",
        move |app: AppOrigin, params: SearchQuery| {
            let search = search.for_app(&app);
            async move { search.query(params).await.map_err(ErrorBody::from) }
        },
    );
    let search = context.search.clone();
    registry.method(
        "search.preview",
        move |app: AppOrigin, params: PreviewOf| {
            let search = search.for_app(&app);
            async move { search.preview(params).await.map_err(ErrorBody::from) }
        },
    );
    let search = context.search.clone();
    registry.method(
        "search.rebuild",
        move |_: AppOrigin, _: goober_protocol::message::Empty| {
            let started = search.rebuild(Actor::User, Reason::Requested);
            async move { Ok::<_, ErrorBody>(SearchRebuild { started }) }
        },
    );
}
