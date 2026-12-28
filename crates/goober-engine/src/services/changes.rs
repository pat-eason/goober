//! What has changed in a workspace, and what is different in one of its files.
//!
//! `goober-worktree` asks git, and says there what is done so that nothing runs
//! that a repository names. Here is what the engine adds:
//!
//! - A workspace has one `git status` and one `git diff` at a time. Whoever asks
//!   what has changed while git looks waits, and then gets one answer together
//!   with all others who wait. So it does not matter how often a client asks.
//! - Nothing here takes the lock of a repository. While git hangs in one
//!   workspace, others can be made and removed.
//! - Nothing here changes a workspace. Names and texts go to the connection that
//!   asked, and to no log and no event. The search index gets to know the paths
//!   of the files that git does not ignore, and nothing of what is in them.

use std::collections::HashMap;
use std::mem;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use goober_files::may_hold_secrets;
use goober_protocol::changes::{
    ChangeKind, ChangeList, ChangedFile, CompareWith, DiffHunk, DiffPart, DiffPartKind, DiffSide,
    DiffSideKind, DiffState, FileDiff, GetDiff, HiddenFromGit, LineCount, ListChanges,
};
use goober_protocol::files::FileMark;
use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::search::AddFiles;
use goober_store::Id;
use goober_text::alike::composed;
use goober_worktree::changes::{Changed, Changes as Found, Compare, Hidden, Kind};
use goober_worktree::diff::{Diff, Hunk, Part, PartKind, Side, SideKind, State, Wanted};
use goober_worktree::git::TOO_SLOW;
use goober_worktree::{Base, Checkout, Mark, Refused};
use tokio::sync::{Mutex as Turn, Notify, Semaphore, SemaphorePermit};
use tokio::time::timeout;

use super::files::{
    self, ANSWER, IgnoreProvider, Ignored, Marks, SurelyIgnored, SurelyListed, find_ready, fit,
    json_size, number,
};
use super::project_workspace::ProjectWorkspaces;
use super::search::Search;
use super::workspace::WorkspaceError;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

/// Workspaces that git looks at, at the same time.
const AT_ONCE: usize = 8;

/// So long the search index knows the files of a workspace well enough. Somebody
/// who opens the search several times in a row does not wait for git each time.
const STILL_NEW: Duration = Duration::from_secs(10);

const NO_REPOSITORY: Refused = Refused::new(
    "repository_removed",
    "the repository of this workspace was removed from Goober; add it again to see what has \
     changed",
);
const SLOW_DRIVE: Refused = Refused::new(
    "files_timeout",
    "the drive took too long; it may be one on a network that is gone",
);
const INTERRUPTED: Refused = Refused::new(
    "interrupted",
    "the engine was stopped, or failed, in the middle of this",
);

/// The queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Changes {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    workspaces: ProjectWorkspaces,
    search: Search,
    /// For git.
    places: Semaphore,
    /// For looking at a folder before git does. One on a drive that never
    /// answers keeps its place, so that such a drive costs a few threads and no
    /// more.
    folders: Arc<Semaphore>,
    /// Only of workspaces that something goes on in.
    turns: Mutex<HashMap<Id, Weak<Turns>>>,
    /// When git was asked last for the files of a workspace, for the search index.
    added: Mutex<HashMap<Id, Instant>>,
}

/// What goes on in one workspace.
#[derive(Default)]
struct Turns {
    /// Held by whoever runs `git status`.
    status: Turn<Option<Last>>,
    /// Held by whoever runs `git diff`.
    diff: Turn<()>,
    paths: Mutex<Paths>,
    /// Told when they are all handed over.
    handed_over: Notify,
}

/// The last answer, for those who asked before git began.
struct Last {
    began: Instant,
    compare: Compare,
    answer: Result<Arc<Found>, Refused>,
}

/// The files that the search index has yet to hear of.
#[derive(Default)]
struct Paths {
    next: Option<Vec<String>>,
    /// Somebody hands them over.
    is_busy: bool,
}

/// What has changed in a folder, in numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Summary {
    pub(super) branch: Option<String>,
    pub(super) commit: Option<String>,
    pub(super) files: usize,
    pub(super) added: usize,
    pub(super) removed: usize,
    pub(super) uncommitted: usize,
    /// Nothing is missing in any of these.
    pub(super) is_all: bool,
}

impl Summary {
    /// What git was told not to look at is not in it: nobody knows whether that
    /// has changed.
    fn of(found: &Found) -> Self {
        let shown = found.files.iter().filter(|it| it.hidden.is_none());
        let hidden = found.files.iter().filter(|it| it.hidden.is_some()).count();
        let mut sum = Self {
            branch: found.branch.clone(),
            commit: found.commit.clone(),
            files: 0,
            added: 0,
            removed: 0,
            uncommitted: found.uncommitted,
            is_all: found.complete,
        };
        for file in shown {
            sum.files += 1;
            let (added, removed) = file.lines.unwrap_or_default();
            sum.added += added;
            sum.removed += removed;
            sum.is_all &= file.lines.is_some() || file.binary;
        }
        sum.files = sum.files.max(found.count.saturating_sub(hidden));
        sum
    }
}

impl Changes {
    pub(crate) fn new(database: Database, workspaces: ProjectWorkspaces, search: Search) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                workspaces,
                search,
                places: Semaphore::new(AT_ONCE),
                folders: Arc::new(Semaphore::new(AT_ONCE)),
                turns: Mutex::default(),
                added: Mutex::default(),
            }),
        }
    }

    /// Which files are not as in a commit.
    pub async fn list(&self, params: ListChanges) -> Result<ChangeList, WorkspaceError> {
        let found = self.find(&params.workspace_id).await?;
        let has_base = found.base.is_some();
        let answer = self.seen(&found, compare(params.compare), true).await?;
        Ok(list(&answer, has_base))
    }

    /// The same in a few numbers, for a list of many folders. They are those that
    /// whoever opens the changes of this folder gets to see first.
    pub(super) async fn summary(&self, folder: &str) -> Result<Summary, WorkspaceError> {
        let found = self.find(folder).await?;
        let compare = match found.base {
            Some(_) => Compare::SinceBase,
            None => Compare::Uncommitted,
        };
        // It is asked for again and again. The search index gets the files when
        // somebody looks at them.
        Ok(Summary::of(&*self.seen(&found, compare, false).await?))
    }

    /// Read which files there are in a folder, so that they can be found by their
    /// paths. Answers when that is so.
    async fn add_files(&self, params: AddFiles) -> Result<(), WorkspaceError> {
        let found = self.find(&params.workspace_id).await?;
        let began = Instant::now();
        {
            let mut added = lock(&self.inner.added);
            added.retain(|_, at| at.elapsed() < STILL_NEW);
            if added.contains_key(&found.id) {
                return Ok(());
            }
        }
        let compare = match found.base {
            Some(_) => Compare::SinceBase,
            None => Compare::Uncommitted,
        };
        self.seen(&found, compare, true).await?;
        let turns = self.turns(&found.id);
        loop {
            let mut handed_over = pin!(turns.handed_over.notified());
            // Before it is looked at, so that the end is not missed.
            handed_over.as_mut().enable();
            if !lock(&turns.paths).is_busy {
                break;
            }
            handed_over.await;
        }
        lock(&self.inner.added).insert(found.id, began);
        Ok(())
    }

    async fn seen(
        &self,
        found: &files::Found,
        compare: Compare,
        for_search: bool,
    ) -> Result<Arc<Found>, Refused> {
        let asked = Instant::now();
        let turns = self.turns(&found.id);
        let mut last = turns.status.lock().await;
        let answer = match &*last {
            // Git began after this was asked, so it has seen everything that
            // whoever asks could know of.
            Some(last) if last.began > asked && last.compare == compare => last.answer.clone(),
            _ => {
                let began = Instant::now();
                let search = for_search.then_some(&turns);
                let answer = self.look(search, found, compare).await;
                *last = Some(Last {
                    began,
                    compare,
                    answer: answer.clone(),
                });
                answer
            }
        };
        drop(last);
        answer
    }

    async fn look(
        &self,
        for_search: Option<&Arc<Turns>>,
        found: &files::Found,
        compare: Compare,
    ) -> Result<Arc<Found>, Refused> {
        let checkout = self.checkout(found).await?;
        let base = base(found);
        let _place = self.place().await?;
        let git = self.inner.workspaces.git();
        let mut changes = git.changes(checkout, compare, base.as_ref()).await?;
        if let (Some(paths), Some(turns)) = (changes.paths.take(), for_search) {
            self.hand_over(turns, &found.id, paths);
        }
        Ok(Arc::new(changes))
    }

    /// What is different in one file.
    pub async fn diff(&self, params: GetDiff) -> Result<FileDiff, WorkspaceError> {
        let found = self.find(&params.workspace_id).await?;
        let turns = self.turns(&found.id);
        let _turn = turns.diff.lock().await;
        let checkout = self.checkout(&found).await?;
        let secrets_hint = hint(&params.path, params.old_path.as_deref());
        let wanted = Wanted {
            path: params.path,
            old_path: params.old_path,
            as_text: params.as_text,
            show_anyway: params.show_anyway,
            all_lines: params.all_lines,
        };
        let base = base(&found);
        let _place = self.place().await?;
        let git = self.inner.workspaces.git();
        let compare = compare(params.compare);
        let diff = git.diff(checkout, compare, base.as_ref(), wanted).await?;
        let mut diff = file_diff(diff, secrets_hint);
        if json_size(&diff) > ANSWER {
            diff.state = DiffState::TooLarge;
            diff.hunks.clear();
        }
        Ok(diff)
    }

    async fn find(&self, id: &str) -> Result<files::Found, WorkspaceError> {
        find_ready(&self.inner.database, id).await
    }

    /// The right to run git.
    async fn place(&self) -> Result<SemaphorePermit<'_>, Refused> {
        self.inner.places.acquire().await.map_err(|_| INTERRUPTED)
    }

    /// Look at the folder of a workspace and find the repository that belongs to
    /// it.
    pub(super) async fn checkout(&self, found: &files::Found) -> Result<Arc<Checkout>, Refused> {
        let repository = found.repository.clone();
        if found.base.is_some() && repository.is_none() {
            return Err(NO_REPOSITORY);
        }
        let patience = self.inner.workspaces.limits().folder;
        let place = Arc::clone(&self.inner.folders).acquire_owned();
        let place = timeout(patience, place).await.map_err(|_| SLOW_DRIVE)?;
        let place = place.map_err(|_| INTERRUPTED)?;
        let path = PathBuf::from(&found.path);
        let looking = tokio::task::spawn_blocking(move || {
            let _place = place;
            open(&path, repository.as_deref())
        });
        let checkout = timeout(patience, looking).await.map_err(|_| SLOW_DRIVE)?;
        Ok(Arc::new(checkout.map_err(|_| INTERRUPTED)??))
    }

    fn turns(&self, workspace: &Id) -> Arc<Turns> {
        let mut all = lock(&self.inner.turns);
        if let Some(turns) = all.get(workspace).and_then(Weak::upgrade) {
            return turns;
        }
        all.retain(|_, turns| turns.strong_count() > 0);
        let turns = Arc::default();
        all.insert(workspace.clone(), Arc::downgrade(&turns));
        turns
    }

    /// Tell the search index which files there are. Nobody waits for it.
    fn hand_over(&self, turns: &Arc<Turns>, workspace: &Id, paths: Vec<String>) {
        {
            let mut waiting = lock(&turns.paths);
            waiting.next = Some(paths);
            if mem::replace(&mut waiting.is_busy, true) {
                return;
            }
        }
        let (search, turns, workspace) =
            (self.inner.search.clone(), turns.clone(), workspace.clone());
        tokio::spawn(async move {
            loop {
                let next = {
                    let mut waiting = lock(&turns.paths);
                    let next = waiting.next.take();
                    waiting.is_busy = next.is_some();
                    next
                };
                let Some(paths) = next else {
                    turns.handed_over.notify_waiters();
                    return;
                };
                // The workspace went meanwhile, or the index is being made again.
                // Then the next list tells it.
                if let Err(err) = search.replace_files(workspace.clone(), paths).await {
                    tracing::debug!(why = err.code(), "the search index did not take files");
                }
            }
        });
    }
}

fn open(path: &Path, repository: Option<&Path>) -> Result<Checkout, Refused> {
    match repository {
        Some(repository) => Checkout::of_worktree(repository, path),
        None => Checkout::of_folder(path),
    }
}

fn base(found: &files::Found) -> Option<Base> {
    let (name, commit) = found.base.clone()?;
    Some(Base {
        // Without a name there is nothing that could have moved.
        name: name.unwrap_or_else(|| commit.clone()),
        commit,
    })
}

impl IgnoreProvider for Changes {
    fn ignored(&self, workspace: &Id, paths: Vec<String>) -> Ignored<'_> {
        let workspace = workspace.to_string();
        Box::pin(async move {
            let found = self.find(&workspace).await?;
            let Some(checkout) = in_a_repository(self.checkout(&found).await)? else {
                return Ok(vec![false; paths.len()]);
            };
            let _place = self.place().await?;
            let git = self.inner.workspaces.git();
            Ok(git.ignored(&checkout, &paths).await?)
        })
    }

    fn surely_ignored(&self, workspace: &Id, mut paths: Vec<String>) -> SurelyIgnored<'_> {
        let workspace = workspace.to_string();
        Box::pin(async move {
            let found = self.find(&workspace).await?;
            let Some(checkout) = in_a_repository(self.checkout(&found).await)? else {
                return Ok(None);
            };
            // Git compares letter by letter, so a rule with an accent does not
            // fit a name that has it apart. It is asked about both.
            let count = paths.len();
            let mut also = Vec::new();
            for index in 0..count {
                let composed = composed(&paths[index]);
                if composed != paths[index] {
                    also.push(index);
                    paths.push(composed);
                }
            }
            let _place = self.place().await?;
            let git = self.inner.workspaces.git();
            let mut ignored = git.surely_ignored(&checkout, &paths).await?;
            let composed = ignored.split_off(count);
            for (index, is_ignored) in also.into_iter().zip(composed) {
                ignored[index] |= is_ignored;
            }
            Ok(Some(ignored))
        })
    }

    fn surely_listed(&self, workspace: &Id, path: String) -> SurelyListed<'_> {
        let workspace = workspace.to_string();
        Box::pin(async move {
            let found = self.find(&workspace).await?;
            let Some(checkout) = in_a_repository(self.checkout(&found).await)? else {
                return Ok(None);
            };
            let _place = self.place().await?;
            let git = self.inner.workspaces.git();
            let listed = git.surely_listed(&checkout, &path).await?;
            // As above. Most repositories have no such name, and then git is not
            // started for them.
            let is_apart = |path: &String| composed(path) != *path;
            let (apart, mut listed): (Vec<_>, Vec<_>) = listed.into_iter().partition(is_apart);
            let asked: Vec<_> = apart.iter().map(|path| composed(path)).collect();
            let ignored = git.surely_ignored(&checkout, &asked).await?;
            let apart = apart.into_iter().zip(ignored);
            listed.extend(apart.filter(|it| !it.1).map(|it| it.0));
            Ok(Some(listed))
        })
    }

    fn marks(&self, workspace: &Id, folder: String, names: Vec<String>) -> Marks<'_> {
        let workspace = workspace.to_string();
        Box::pin(async move {
            let found = self.find(&workspace).await?;
            let Some(checkout) = in_a_repository(self.checkout(&found).await)? else {
                return Ok(None);
            };
            let turns = self.turns(&found.id);
            // Somebody waits for these names, and can do without the marks.
            let patience = self.inner.workspaces.limits().git.marks;
            let turn = timeout(patience, turns.status.lock()).await;
            let _turn = turn.map_err(|_| TOO_SLOW)?;
            let _place = self.place().await?;
            let git = self.inner.workspaces.git();
            let marks = git.marks(&checkout, &folder).await?;
            let mark = |name: &String| marks.of(name).map(mark);
            Ok(Some(names.iter().map(mark).collect()))
        })
    }
}

/// None for a folder that is in no repository, which is nothing unusual.
fn in_a_repository(
    found: Result<Arc<Checkout>, Refused>,
) -> Result<Option<Arc<Checkout>>, Refused> {
    match found {
        Err(why) if why.code == "diff_unavailable" => Ok(None),
        found => found.map(Some),
    }
}

fn mark(of: Mark) -> FileMark {
    match of {
        Mark::Changed => FileMark::Changed,
        Mark::Added => FileMark::Added,
        Mark::Untracked => FileMark::Untracked,
        Mark::Ignored => FileMark::Ignored,
    }
}

fn compare(with: CompareWith) -> Compare {
    match with {
        CompareWith::SinceBase => Compare::SinceBase,
        CompareWith::Uncommitted => Compare::Uncommitted,
    }
}

/// A file that was called `.env` still holds what it did.
fn hint(path: &str, old_path: Option<&str>) -> bool {
    may_hold_secrets(path) || old_path.is_some_and(may_hold_secrets)
}

fn list(found: &Found, has_base: bool) -> ChangeList {
    let files = found.files.iter().map(changed_file);
    let (files, all_fit) = fit(files, ANSWER);
    ChangeList {
        compared_with: found.compared_with.clone(),
        has_base,
        files,
        count: number(found.count),
        unnamed: number(found.unnamed),
        absent: number(found.absent),
        complete: found.complete && all_fit,
        untracked_unknown: found.untracked_unknown,
        filters_off: found.filters_off,
    }
}

fn changed_file(file: &Changed) -> ChangedFile {
    ChangedFile {
        path: file.path.clone(),
        old_path: file.old_path.clone(),
        kind: match file.kind {
            Kind::Added => ChangeKind::Added,
            Kind::Modified => ChangeKind::Modified,
            Kind::Deleted => ChangeKind::Deleted,
            Kind::Renamed => ChangeKind::Renamed,
            Kind::TypeChanged => ChangeKind::TypeChanged,
            Kind::Conflicted => ChangeKind::Conflicted,
            Kind::Nested => ChangeKind::Nested,
            Kind::StagedOnly => ChangeKind::StagedOnly,
            Kind::Hidden => ChangeKind::Hidden,
        },
        untracked: file.untracked,
        staged_differs: file.staged_differs,
        hidden: file.hidden.map(|by| match by {
            Hidden::AssumeUnchanged => HiddenFromGit::AssumeUnchanged,
            Hidden::SkipWorktree => HiddenFromGit::SkipWorktree,
        }),
        lines: file.lines.map(line_count),
        binary: file.binary,
        secrets_hint: hint(&file.path, file.old_path.as_deref()),
    }
}

fn line_count((added, removed): (usize, usize)) -> LineCount {
    LineCount {
        added: number(added),
        removed: number(removed),
    }
}

fn file_diff(diff: Diff, secrets_hint: bool) -> FileDiff {
    FileDiff {
        compared_with: diff.compared_with,
        state: match diff.state {
            State::Ok => DiffState::Ok,
            State::Same => DiffState::Same,
            State::Large => DiffState::Large,
            State::TooLarge => DiffState::TooLarge,
            State::Binary => DiffState::Binary,
            State::MarkedBinary => DiffState::MarkedBinary,
            State::NotUtf8 => DiffState::NotUtf8,
            State::Nested => DiffState::Nested,
            State::NotDownloaded => DiffState::NotDownloaded,
        },
        old: diff.old.map(side),
        new: diff.new.map(side),
        hunks: diff.hunks.into_iter().map(hunk).collect(),
        lines: diff.lines.map(line_count),
        secrets_hint,
        filters_off: diff.filters_off,
        content_id: diff.content_id,
    }
}

fn side(side: Side) -> DiffSide {
    DiffSide {
        kind: match side.kind {
            SideKind::File => DiffSideKind::File,
            SideKind::Executable => DiffSideKind::Executable,
            SideKind::Link => DiffSideKind::Link,
            SideKind::Repository => DiffSideKind::Repository,
        },
        size: side.size,
    }
}

fn hunk(hunk: Hunk) -> DiffHunk {
    let part = |part: Part| DiffPart {
        kind: match part.kind {
            PartKind::Context => DiffPartKind::Context,
            PartKind::Added => DiffPartKind::Added,
            PartKind::Removed => DiffPartKind::Removed,
        },
        text: part.text,
    };
    DiffHunk {
        old_start: number(hunk.old_start),
        old_lines: number(hunk.old_lines),
        new_start: number(hunk.new_start),
        new_lines: number(hunk.new_lines),
        section: hunk.section,
        parts: hunk.parts.into_iter().map(part).collect(),
    }
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everything the app can ask this service for. None of it changes a file.
pub(super) fn register(registry: &mut Registry, changes: &Changes) {
    let it = changes.clone();
    registry.method("search.add_files", move |_: AppOrigin, params: AddFiles| {
        let it = it.clone();
        async move {
            let done = it.add_files(params).await;
            done.map(|()| Empty {}).map_err(ErrorBody::from)
        }
    });
    let it = changes.clone();
    registry.method(
        "workspace.changes",
        move |_: AppOrigin, params: ListChanges| {
            let it = it.clone();
            async move { it.list(params).await.map_err(ErrorBody::from) }
        },
    );
    let it = changes.clone();
    registry.method("files.diff", move |_: AppOrigin, params: GetDiff| {
        let it = it.clone();
        async move { it.diff(params).await.map_err(ErrorBody::from) }
    });
}

#[cfg(test)]
mod tests {
    use goober_protocol::frame::MAX_CONTROL;

    use super::*;

    /// Names can be so long that a list has no room in one message.
    #[test]
    fn a_list_that_does_not_fit_says_so() {
        let of = |count: usize| {
            let file = |number| Changed {
                path: format!("{number:04}/{}", "long".repeat(250)),
                old_path: None,
                kind: Kind::Added,
                untracked: true,
                staged_differs: false,
                hidden: None,
                lines: None,
                binary: false,
            };
            let found = Found {
                files: (0..count).map(file).collect(),
                count,
                complete: true,
                ..Found::default()
            };
            list(&found, true)
        };
        let all = of(10);
        assert_eq!((all.files.len(), all.complete), (10, true));
        let some = of(5_000);
        assert!((1..5_000).contains(&some.files.len()), "{}", some.count);
        assert_eq!((some.count, some.complete), (5_000, false));
        assert!(json_size(&some) < MAX_CONTROL);
    }
}
