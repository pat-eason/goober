//! Every open project with the few facts that say how its work is doing.
//!
//! The answer comes at once, from what is known. Looking at the folders goes on
//! behind it, a few at a time, and `work.changed` says when there is something new.
//! So a page with twenty projects costs nobody a wait, and asking often costs
//! nothing: a folder is looked at once in half a minute at the most, and once more
//! when a coding tool has stopped working there. What it changed last is what the
//! user wants to know then.
//!
//! GitHub is never asked for this. What is said about a pull request is what
//! somebody has read who had it on the screen.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use goober_protocol::message::ErrorBody;
use goober_protocol::work_overview::{
    GetOverview, WorkChanged, WorkChanges, WorkItem, WorkNumbers, WorkOverview,
};
use tokio::sync::Semaphore;

use super::changes::{Changes, Summary};
use super::files::{can_be_read, number};
use super::pr_status::PrStatuses;
use super::workspace::{Rows, WorkspaceError};
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::services::chat::now_ms;
use crate::subscriptions::Subscriptions;

/// Folders that are looked at, at the same time. Git runs once in each.
const AT_ONCE: usize = 2;
/// A look counts for this long.
const FRESH: Duration = Duration::from_secs(30);

/// Those that somebody can go to, and what happened last in each. An index has
/// where the last message of a session stands, so no message is read for this.
const PROJECTS: &str = "
    SELECT p.id, w.id, p.pr_status, w.state, (
      SELECT max(e.ts) FROM events AS e WHERE e.seq IN (
        p.created_seq,
        (SELECT max(s.created_seq) FROM session AS s WHERE s.project_id = p.id),
        (SELECT max(r.updated_seq) FROM coding_run AS r WHERE r.project_id = p.id),
        (SELECT max(
            (SELECT max(m.placed_seq) FROM message AS m WHERE m.session_id = s.id)
          ) FROM session AS s WHERE s.project_id = p.id)
      )) AS last_at, (
      SELECT max(r.updated_seq) FROM coding_run AS r WHERE r.project_id = p.id AND r.state
        NOT IN ('starting', 'working', 'working_background', 'needs_you', 'unknown')
      ) AS stopped
    FROM project AS p
      JOIN channel AS c ON c.id = p.channel_id
      JOIN workspace AS w ON w.project_id = p.id
    WHERE p.state = 'open' AND c.archived = 0
    ORDER BY last_at DESC, p.created_seq DESC";

struct Row {
    project: String,
    folder: String,
    pr_status_on: bool,
    /// It is where it was, so that there is something to look at.
    is_there: bool,
    last_at: i64,
    /// The last event with which a coding tool stopped working in it, or after that.
    stopped: Option<i64>,
}

/// Copies are the same service.
#[derive(Clone)]
pub struct WorkOverviews {
    database: Database,
    subscriptions: Subscriptions,
    changes: Changes,
    pull_requests: PrStatuses,
    looks: Arc<Looks<Seen>>,
}

/// What a look has come to, and when it was. The code says why there is nothing.
#[derive(Debug, Clone)]
struct Seen {
    read_at: i64,
    summary: Result<Summary, String>,
}

impl WorkOverviews {
    pub(crate) fn new(
        database: Database,
        subscriptions: Subscriptions,
        changes: Changes,
        pull_requests: PrStatuses,
    ) -> Self {
        Self {
            database,
            subscriptions,
            changes,
            pull_requests,
            looks: Arc::new(Looks::new(FRESH)),
        }
    }

    /// For tests, which cannot wait as long as a user.
    pub fn set_fresh(&self, fresh: Duration) {
        *lock(&self.looks.fresh) = fresh;
    }

    pub async fn overview(&self, params: GetOverview) -> Result<WorkOverview, WorkspaceError> {
        let rows = self.rows().await?;
        self.looks.keep(rows.iter().map(|it| &it.folder));
        let wanted = params.look_at.map(HashSet::<String>::from_iter);
        for row in rows.iter().filter(|it| it.is_there) {
            if wanted.as_ref().is_none_or(|it| it.contains(&row.project)) {
                self.look_at(row);
            }
        }
        let items = rows.into_iter().map(|row| self.item(row)).collect();
        Ok(WorkOverview { items })
    }

    async fn rows(&self) -> Result<Vec<Row>, WorkspaceError> {
        let rows = self
            .database
            .run(|store| {
                store.read(|r| {
                    r.rows(PROJECTS, [], |row| {
                        Ok(Row {
                            project: row.get(0)?,
                            folder: row.get(1)?,
                            pr_status_on: row.get(2)?,
                            is_there: can_be_read(&row.get::<_, String>(3)?),
                            last_at: row.get(4)?,
                            stopped: row.get(5)?,
                        })
                    })
                })
            })
            .await?;
        Ok(rows)
    }

    fn look_at(&self, row: &Row) {
        let (it, folder, project) = (self.clone(), row.folder.clone(), row.project.clone());
        self.looks.start(&row.folder, row.stopped, async move || {
            let read_at = now_ms();
            let summary = it.changes.summary(&folder).await;
            let summary = summary.map_err(|why| ErrorBody::from(why).code);
            let known = it.looks.seen(&folder);
            // What was known says how old it is, and that is better than nothing.
            if !(known.is_some_and(|it| it.summary.is_ok()) && will_pass(&summary)) {
                it.looks.put(&folder, Seen { read_at, summary });
            }
            let changed = serde_json::json!(WorkChanged {
                project_id: project
            });
            if let Err(err) = it.subscriptions.live("work.changed", changed) {
                tracing::warn!(%err, "could not say that a folder was looked at");
            }
        });
    }

    fn item(&self, row: Row) -> WorkItem {
        let seen = self.looks.seen(&row.folder).filter(|_| row.is_there);
        let pull_request = seen
            .as_ref()
            .filter(|_| row.pr_status_on)
            .and_then(|it| it.summary.as_ref().ok())
            .and_then(|it| {
                let branch = it.branch.as_deref()?;
                let commit = it.commit.as_deref();
                self.pull_requests.remembered(&row.folder, branch, commit)
            });
        WorkItem {
            project_id: row.project,
            folder_id: row.folder,
            last_at: row.last_at,
            changes: match seen {
                None if row.is_there => WorkChanges::NotRead,
                None => WorkChanges::Unknown {
                    code: "workspace_not_ready".to_owned(),
                },
                Some(Seen { summary, read_at }) => changes(summary, read_at),
            },
            pr_status_on: row.pr_status_on,
            pull_request,
        }
    }
}

/// Whether it says nothing about the folder, only about this look.
fn will_pass(summary: &Result<Summary, String>) -> bool {
    let codes = ["diff_timeout", "files_timeout", "interrupted"];
    matches!(summary, Err(code) if codes.contains(&code.as_str()))
}

fn changes(summary: Result<Summary, String>, read_at: i64) -> WorkChanges {
    match summary {
        Err(code) => WorkChanges::Unknown { code },
        Ok(it) => WorkChanges::Read(WorkNumbers {
            branch: it.branch,
            files: number(it.files),
            added: number(it.added),
            removed: number(it.removed),
            uncommitted: number(it.uncommitted),
            is_all: it.is_all,
            read_at,
        }),
    }
}

/// What was seen in each folder, and where somebody looks now.
struct Looks<T> {
    all: Mutex<HashMap<String, Look<T>>>,
    places: Arc<Semaphore>,
    fresh: Mutex<Duration>,
}

struct Look<T> {
    /// When somebody last began. A look that nobody has had room for yet counts.
    began: Instant,
    /// What had stopped there by then. What stops later is not in what is seen.
    stopped: Option<i64>,
    goes_on: bool,
    seen: Option<T>,
}

impl<T: Clone + Send + 'static> Looks<T> {
    fn new(fresh: Duration) -> Self {
        Self {
            all: Mutex::default(),
            places: Arc::new(Semaphore::new(AT_ONCE)),
            fresh: Mutex::new(fresh),
        }
    }

    /// Forget all others. A look that goes on in one of them ends, and is not
    /// kept.
    fn keep<'a>(&self, folders: impl Iterator<Item = &'a String>) {
        let folders: HashSet<_> = folders.collect();
        lock(&self.all).retain(|folder, _| folders.contains(folder));
    }

    /// Look at a folder, unless somebody does, or has done so a short time ago and
    /// nothing has stopped working there since.
    fn start<F, Fut>(self: &Arc<Self>, folder: &str, stopped: Option<i64>, look: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let fresh = *lock(&self.fresh);
        {
            let mut all = lock(&self.all);
            let now = Instant::now();
            let known = all.get_mut(folder);
            let is_fresh =
                |it: &Look<T>| it.stopped == stopped && now.duration_since(it.began) < fresh;
            match known {
                Some(it) if it.goes_on || is_fresh(it) => return,
                Some(it) => (it.began, it.stopped, it.goes_on) = (now, stopped, true),
                None => {
                    let began = Look {
                        began: now,
                        stopped,
                        goes_on: true,
                        seen: None,
                    };
                    all.insert(folder.to_owned(), began);
                }
            }
        }
        let going = Going {
            looks: Arc::clone(self),
            folder: folder.to_owned(),
        };
        tokio::spawn(async move {
            // It is never closed.
            let _place = going.looks.places.acquire().await;
            look().await;
        });
    }

    fn put(&self, folder: &str, seen: T) {
        if let Some(it) = lock(&self.all).get_mut(folder) {
            it.seen = Some(seen);
        }
    }

    fn seen(&self, folder: &str) -> Option<T> {
        lock(&self.all).get(folder)?.seen.clone()
    }
}

/// Says that a look has ended, also when it failed in the middle.
struct Going<T> {
    looks: Arc<Looks<T>>,
    folder: String,
}

impl<T> Drop for Going<T> {
    fn drop(&mut self) {
        if let Some(it) = lock(&self.looks.all).get_mut(&self.folder) {
            it.goes_on = false;
        }
    }
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the app can ask this service for.
pub(super) fn register(registry: &mut Registry, service: &WorkOverviews) {
    let it = service.clone();
    registry.method("work.overview", move |_: AppOrigin, params: GetOverview| {
        let it = it.clone();
        async move { it.overview(params).await.map_err(ErrorBody::from) }
    });
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Twenty folders, which is a lot of work at the same time.
    #[tokio::test]
    async fn work_overview_cost() {
        let looks = Arc::new(Looks::new(FRESH));
        let folders: Vec<_> = (0..20).map(|it| it.to_string()).collect();
        let (now, most, all) = <(Arc<AtomicUsize>, Arc<AtomicUsize>, Arc<AtomicUsize>)>::default();
        let look_at_all = || {
            for folder in &folders {
                let (it, now, most, all) = (looks.clone(), now.clone(), most.clone(), all.clone());
                let name = folder.clone();
                looks.start(folder, None, async move || {
                    let running = now.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(running, Ordering::SeqCst);
                    all.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(2)).await;
                    now.fetch_sub(1, Ordering::SeqCst);
                    it.put(&name, name.clone());
                });
            }
        };
        look_at_all();
        // Somebody asks again while they are at it.
        look_at_all();
        let until = Instant::now() + Duration::from_secs(20);
        while folders.iter().any(|it| looks.seen(it).is_none()) {
            assert!(Instant::now() < until, "some were never looked at");
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        look_at_all();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(all.load(Ordering::SeqCst), 20);
        assert_eq!(most.load(Ordering::SeqCst), 2);

        // Later they are looked at again, and what was seen stays till then.
        *lock(&looks.fresh) = Duration::ZERO;
        looks.keep(folders[..1].iter());
        assert_eq!(looks.seen("0").as_deref(), Some("0"));
        assert_eq!(looks.seen("1"), None);
        looks.start("0", None, async || {});
        assert_eq!(looks.seen("0").as_deref(), Some("0"));
    }
}
