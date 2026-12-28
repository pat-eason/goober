//! The pull request of the branch in a folder, and its checks.
//!
//! GitHub is asked through the user's own `gh`, which has their sign-in. Goober
//! never sees that. It makes no request of its own, and asks for nothing that
//! changes anything.
//!
//! - `goober-pr` has the arguments, the rules for what goes into them, and
//!   everything that is made of the answers.
//! - `find` finds a `gh` that nobody but the user can have put there.
//! - `run` starts it, and says what it gets to know and how long it may take.
//! - `pace` has how often that may be, and `clock` what time it is.
//! - `watch` looks again and again while somebody has it on the screen.
//! - `switch` is the user's switch, one for each project.
//! - `words` makes the answer for the app, and the few words for the assistant.
//!
//! **One for each folder.** A project can have several repositories, and builds
//! have folders of their own. So everything here goes by a folder, and what is
//! wrong with one says nothing about another.
//!
//! **Nothing by itself.** Until the user has turned it on for a project no `gh`
//! is started for it, and without somebody who watches none is either. What was
//! read is kept in memory and nowhere else.
//!
//! **What is never told.** Titles, names, descriptions, branches and links are
//! what other people wrote. They are in the answer for the app, and in no log,
//! no event and no error.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use goober_pr::{Branch, Checks, Found, Number, Problem, Remote, Repo, remote};
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::pr_status::{
    PrFolder, PrRead, PrRefreshed, PrStatus, PrWords, SetPrStatus, WatchPr,
};
use goober_store::Id;
use goober_worktree::head::{Standing, Upstream};
use goober_worktree::{Checkout, Refused};
use tokio::sync::{Mutex as Turn, Notify};
use tokio::task::AbortHandle;

use super::changes::Changes;
use super::files;
use super::project_workspace::ProjectWorkspaces;
use super::workspace::WorkspaceError;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

mod clock;
pub(super) mod find;
mod pace;
pub(super) mod run;
mod switch;
mod watch;
mod words;

pub use clock::{Clock, Now};
pub use find::Places;
pub use run::Limits;

use find::Program;
use pace::{Budget, Pace};
use run::Wanted;

/// In the data directory. Each run of `gh` gets a new folder in it.
const FOLDERS: &str = "gh";

/// Copies are the same service.
#[derive(Clone)]
pub struct PrStatuses {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    subscriptions: Subscriptions,
    workspaces: ProjectWorkspaces,
    changes: Changes,
    /// Where `gh` runs.
    work: PathBuf,
    setup: Mutex<Setup>,
    folders: Mutex<Folders>,
    /// Held while somebody begins or ends to watch, and while the switch is
    /// turned. So whoever comes after it was turned off cannot begin.
    turn: Turn<()>,
    /// Held during all of a look, so there is one `gh` at a time, and nobody else
    /// has a turn between two questions that belong together.
    desk: Turn<Desk>,
}

/// What tests put something else in place of.
#[derive(Clone)]
struct Setup {
    places: Places,
    limits: Limits,
    clock: Clock,
}

#[derive(Default)]
struct Desk {
    /// The one that was found last.
    program: Option<Program>,
    budget: Budget,
}

#[derive(Default)]
struct Folders {
    all: HashMap<Id, Folder>,
    /// The connections that this service hears of when they end.
    known: HashSet<u64>,
    last: u64,
}

/// What is known about a folder, also while nobody watches it.
struct Folder {
    project: Id,
    /// By connection: whether the list of checks is on its screen.
    watchers: BTreeMap<u64, bool>,
    /// There as long as somebody watches.
    task: Option<Task>,
    pace: Pace,
    kept: Option<Kept>,
    /// Told when the next look is due earlier than it was.
    sooner: Arc<Notify>,
}

/// Looks again and again. Dropping it ends that, and a `gh` that runs for it.
struct Task {
    /// Tells it from a later one for the same folder.
    number: u64,
    wanted: Wanted,
    handle: AbortHandle,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.wanted.end();
        self.handle.abort();
    }
}

/// What GitHub is asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    repo: Repo,
    branch: Branch,
}

/// What the looks at a branch have come to.
#[derive(Debug, Clone)]
struct Kept {
    asked: Asked,
    /// The last one that worked.
    good: Option<Good>,
    /// Why the last one did not.
    problem: Option<Problem>,
}

#[derive(Debug, Clone)]
struct Good {
    found: Found,
    /// Milliseconds since 1970.
    read_at: i64,
    /// Of an open pull request.
    checks: Option<OfChecks>,
}

/// The same for the checks of one commit.
#[derive(Debug, Clone)]
struct OfChecks {
    number: Number,
    head: Option<String>,
    /// When they were asked for, by what the clock has run.
    asked: u64,
    failures: u32,
    good: Option<(Checks, i64)>,
    /// Whether it was asked which of the good ones are required.
    required_asked: bool,
    problem: Option<Problem>,
}

/// Why GitHub is not asked about a folder.
#[derive(Debug, Clone, Copy)]
enum NotAsked {
    /// It has no branch that could be there.
    Problem(Problem),
    /// Git or the drive did not say.
    Refused(Refused),
}

impl From<Problem> for NotAsked {
    fn from(why: Problem) -> Self {
        Self::Problem(why)
    }
}

impl From<Refused> for NotAsked {
    fn from(why: Refused) -> Self {
        Self::Refused(why)
    }
}

impl PrStatuses {
    pub(crate) fn new(
        database: Database,
        subscriptions: Subscriptions,
        workspaces: ProjectWorkspaces,
        changes: Changes,
        data_dir: &Path,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                subscriptions,
                workspaces,
                changes,
                work: data_dir.join(FOLDERS),
                setup: Mutex::new(Setup {
                    places: Places::default(),
                    limits: Limits::default(),
                    clock: Clock::real(),
                }),
                folders: Mutex::default(),
                turn: Turn::default(),
                desk: Turn::default(),
            }),
        }
    }

    /// For tests, which have a `gh` of their own.
    pub fn set_places(&self, places: Places) {
        lock(&self.inner.setup).places = places;
    }

    /// For tests, which cannot wait as long as a user.
    pub fn set_limits(&self, limits: Limits) {
        lock(&self.inner.setup).limits = limits;
    }

    /// For tests. It has to be set before anybody watches.
    pub fn set_clock(&self, clock: Clock) {
        lock(&self.inner.setup).clock = clock;
    }

    /// How many folders are watched now.
    pub fn watching(&self) -> usize {
        let folders = self.folders();
        let watched = folders.all.values().filter(|it| it.task.is_some());
        watched.count()
    }

    fn setup(&self) -> Setup {
        lock(&self.inner.setup).clone()
    }

    fn folders(&self) -> MutexGuard<'_, Folders> {
        lock(&self.inner.folders)
    }

    /// What is known about the pull request of the branch in this folder. Asks
    /// git on this Mac, and never `gh`.
    pub async fn status(
        &self,
        _origin: &AppOrigin,
        params: PrFolder,
    ) -> Result<PrStatus, WorkspaceError> {
        self.look_up(&params.folder_id).await
    }

    /// The same for the assistant, in Goober's own words. Nothing in it is from
    /// GitHub but numbers.
    pub async fn status_in_words(&self, params: PrFolder) -> Result<PrWords, WorkspaceError> {
        let status = self.look_up(&params.folder_id).await?;
        Ok(words::for_assistant(status, self.setup().clock.now().wall))
    }

    async fn look_up(&self, folder: &str) -> Result<PrStatus, WorkspaceError> {
        let place = self.place(folder).await?;
        if !place.is_on {
            return self.off(&place).await;
        }
        let found = self.ready(folder).await?;
        let (checkout, asked) = match self.asked(&found).await {
            Ok(both) => both,
            Err(why) => return Ok(words::problem(why, None)),
        };
        let folder = &place.folder;
        let Some(kept) = self.kept(folder, &asked) else {
            let asked = words::asked(folder, &asked);
            return Ok(PrStatus::NotRead { asked });
        };
        let Some(good) = kept.good else {
            let why = kept.problem.unwrap_or(Problem::Failed(None));
            return Ok(words::problem(
                why.into(),
                Some(words::asked(folder, &asked)),
            ));
        };
        let head = good.found.shown.as_ref().and_then(|it| it.head.as_deref());
        let standing = match head {
            None => None,
            Some(head) => self.standing(&checkout, head).await,
        };
        let now = self.setup().clock.now().wall;
        Ok(words::read(
            words::asked(folder, &asked),
            &asked.repo,
            good,
            kept.problem,
            standing,
            now,
        ))
    }

    /// What was read about this branch, for a list of many folders. Nobody is asked
    /// for it, not even git, so it is up to whoever asks to know the branch and the
    /// last commit. Nothing in it was written by others but the names of the
    /// repository and the branch.
    pub(super) fn remembered(
        &self,
        folder: &str,
        branch: &str,
        commit: Option<&str>,
    ) -> Option<Box<PrRead>> {
        let folder = Id::parse(folder).ok()?;
        let Kept {
            asked,
            good,
            problem,
        } = self.folders().all.get(&folder)?.kept.clone()?;
        let good = good.filter(|_| asked.branch.as_str() == branch)?;
        let head = good.found.shown.as_ref().and_then(|it| it.head.as_deref());
        // More than that only git can say.
        let is_same = head.is_some() && head == commit;
        let standing = is_same.then_some(Standing::Same);
        let now = self.setup().clock.now().wall;
        let about = words::asked(&folder, &asked);
        match words::read(about, &asked.repo, good, problem, standing, now) {
            PrStatus::Read(read) => Some(words::without_texts(read)),
            _ => None,
        }
    }

    /// What the looks at this branch have come to. Those at another branch say
    /// nothing about it, and neither does how often they failed.
    fn kept(&self, folder: &Id, asked: &Asked) -> Option<Kept> {
        let mut folders = self.folders();
        let known = folders.all.get_mut(folder)?;
        if known.kept.as_ref().is_some_and(|it| it.asked == *asked) {
            return known.kept.clone();
        }
        if known.kept.take().is_some() && known.pace.forgive() {
            known.sooner.notify_one();
        }
        None
    }

    async fn ready(&self, folder: &str) -> Result<files::Found, WorkspaceError> {
        let found = files::find_ready(&self.inner.database, folder).await;
        if matches!(found, Err(WorkspaceError::Refused(_))) {
            self.forget(folder);
        }
        found
    }

    /// Which repository and branch at GitHub belong to a folder.
    async fn asked(&self, found: &files::Found) -> Result<(Arc<Checkout>, Asked), NotAsked> {
        let checkout = self.inner.changes.checkout(found).await?;
        let git = self.inner.workspaces.git();
        let (branch, address) = match git.upstream(&checkout).await? {
            Upstream::Detached => return Err(Problem::NoBranch.into()),
            Upstream::NoRemote { .. } => return Err(Problem::NoRemote.into()),
            Upstream::At { branch, address } => (branch, address),
        };
        let repo = match remote(&address) {
            Remote::GitHub(repo) => repo,
            Remote::Refused => return Err(Problem::InputRefused.into()),
            Remote::Elsewhere => return Err(Problem::NotGitHub.into()),
        };
        let branch = Branch::new(&branch).map_err(|_| Problem::InputRefused)?;
        Ok((checkout, Asked { repo, branch }))
    }

    /// How the folder stands to a commit from GitHub. None when git does not say.
    async fn standing(&self, checkout: &Arc<Checkout>, head: &str) -> Option<Standing> {
        let git = self.inner.workspaces.git();
        git.standing(checkout, head).await.ok()
    }
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn refused(code: &'static str, message: &'static str) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

/// Everything the app can ask this service for. The app acts for the user.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, service: &PrStatuses) {
    let mut on = Methods { registry, service: service.clone() };
    on.add("pr.status", |it, origin, p: PrFolder| async move { it.status(&origin, p).await });
    on.add("pr.watch", |it, origin, p: WatchPr| async move { it.watch(&origin, p).await.map(|()| Empty {}) });
    on.add("pr.unwatch", |it, origin, p: PrFolder| async move { it.unwatch(&origin, p).await; Ok(Empty {}) });
    on.add("pr.refresh", |it, origin, p: PrFolder| async move { it.refresh(&origin, p) as Result<PrRefreshed, _> });
    on.add("project.set_pr_status", |it, origin, p: SetPrStatus| async move { it.set(&origin, p).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    service: PrStatuses,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(PrStatuses, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let service = self.service.clone();
        self.registry.method(name, move |origin, params: P| {
            let done = job(service.clone(), origin, params);
            async move { done.await.map_err(ErrorBody::from) }
        });
    }
}
