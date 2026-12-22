//! Looking at the pull request of a folder while somebody has it on the screen.
//!
//! There is one task for each folder, however many watch it. It begins with the
//! first one and ends with the last, also when their connections just end, and
//! then a `gh` that runs for it is ended as well. What it has read stays, so
//! that whoever comes back sees something at once, and sees how old it is.
//!
//! One look is one to three runs of `gh`: which pull requests there are, the
//! checks of the open one, and which of them have to pass. Those who watch are
//! told once, when all of it is there.

use std::collections::BTreeSet;
use std::sync::Arc;

use goober_pr::{Args, Ended, Found, Problem, State, choose, read_checks, read_pull_requests};
use goober_pr::{MergeState, PullRequest, read_required};
use goober_protocol::pr_status::{PrChanged, PrFolder, PrRefreshed, WatchPr};
use goober_store::Id;

use super::run::{NotRun, Wanted, run};
use super::{
    Asked, Desk, Folder, Folders, Good, Kept, OfChecks, Pace, PrStatuses, Task, find, pace, refused,
};
use crate::connection::AppOrigin;
use crate::services::workspace::WorkspaceError;

impl Folder {
    fn new(project: Id) -> Self {
        Self {
            project,
            watchers: Default::default(),
            task: None,
            pace: Pace::default(),
            kept: None,
            sooner: Arc::default(),
        }
    }
}

impl Folders {
    /// One connection stops looking at a folder, or at all of them.
    fn leave(&mut self, connection: u64, folder: Option<&Id>) {
        for (id, known) in &mut self.all {
            if folder.is_none_or(|it| it == id) {
                known.watchers.remove(&connection);
            }
            if known.watchers.is_empty() {
                known.task = None;
            }
        }
    }
}

impl PrStatuses {
    /// Look at the pull request of a folder from now on, and tell the connection
    /// that `origin` came in on each time. Asking for it again only says whether
    /// the list of checks is on the screen now.
    pub async fn watch(&self, origin: &AppOrigin, params: WatchPr) -> Result<(), WorkspaceError> {
        let _turn = self.inner.turn.lock().await;
        let place = self.place(&params.folder_id).await?;
        if !place.is_on {
            return Err(refused(
                "pr_status_off",
                "the pull request status is turned off for this project",
            ));
        }
        self.ready(&params.folder_id).await?;
        let there_are: BTreeSet<_> = self.all_on().await?.into_iter().collect();
        self.hear_of_its_end(origin)?;
        let mut folders = self.folders();
        folders
            .all
            .retain(|id, it| it.task.is_some() || there_are.contains(id.as_str()));
        folders.last += 1;
        let number = folders.last;
        let id = place.folder;
        let folder = folders.all.entry(id.clone());
        let folder = folder.or_insert_with(|| Folder::new(place.project));
        folder
            .watchers
            .insert(origin.connection(), params.checks_shown);
        if folder.task.is_none() {
            let wanted = Wanted::new();
            let task = self.clone().follow(id, number, wanted.clone());
            folder.task = Some(Task {
                number,
                wanted,
                handle: tokio::spawn(task).abort_handle(),
            });
        }
        // It can have ended meanwhile, but then its requests have not: nobody has
        // left yet, and this goes with the others.
        Ok(())
    }

    /// Not an error when nobody watches it.
    pub async fn unwatch(&self, origin: &AppOrigin, params: PrFolder) {
        let _turn = self.inner.turn.lock().await;
        if let Ok(id) = Id::parse(&params.folder_id) {
            self.folders().leave(origin.connection(), Some(&id));
        }
    }

    /// The user wants to know now. Only for a folder that somebody watches.
    pub fn refresh(
        &self,
        _origin: &AppOrigin,
        params: PrFolder,
    ) -> Result<PrRefreshed, WorkspaceError> {
        let now = self.setup().clock.now().ran;
        let mut folders = self.folders();
        let id = Id::parse(&params.folder_id).ok();
        let folder = id.and_then(|id| folders.all.get_mut(&id));
        let folder = folder.filter(|it| it.task.is_some()).ok_or(refused(
            "pr_not_watched",
            "nobody looks at the pull request of this folder; watch it first",
        ))?;
        let wait_ms = folder.pace.click(now).err().unwrap_or(0);
        if wait_ms == 0 {
            folder.sooner.notify_one();
        }
        Ok(PrRefreshed {
            started: wait_ms == 0,
            wait_ms,
        })
    }

    /// See to it that what a connection watches ends with it.
    fn hear_of_its_end(&self, origin: &AppOrigin) -> Result<(), WorkspaceError> {
        let subscriptions = &self.inner.subscriptions;
        if !subscriptions
            .is_subscribed(origin)
            .map_err(WorkspaceError::Refused)?
        {
            return Err(refused(
                "not_subscribed",
                "changes are told to connections that follow the events; subscribe first",
            ));
        }
        let connection = origin.connection();
        if !self.folders().known.insert(connection) {
            return Ok(());
        }
        let service = self.clone();
        let done = subscriptions.at_end(origin, move || {
            let mut folders = service.folders();
            folders.known.remove(&connection);
            folders.leave(connection, None);
        });
        done.map_err(|err| {
            self.folders().known.remove(&connection);
            WorkspaceError::Refused(err)
        })
    }

    /// Look until there is nothing to look at any more. When nobody watches,
    /// this is stopped.
    async fn follow(self, id: Id, number: u64, wanted: Wanted) {
        let clock = self.setup().clock;
        let sooner = {
            let folders = self.folders();
            let Some(folder) = folders.all.get(&id) else {
                return;
            };
            Arc::clone(&folder.sooner)
        };
        loop {
            let Some(due) = self.mine(&id, number, |it| it.pace.due()) else {
                return;
            };
            tokio::select! {
                biased;
                // It may be due by now, or later than it was.
                () = sooner.notified() => continue,
                () = clock.sleep_until(due) => {}
            }
            if !self.look(&id, number, &wanted).await {
                break;
            }
            self.tell(&id);
        }
        let watchers = {
            let mut folders = self.folders();
            let is_mine = |it: &Folder| it.task.as_ref().is_some_and(|it| it.number == number);
            match folders.all.get(&id).is_some_and(is_mine) {
                true => folders.all.remove(&id).map(|it| it.watchers),
                false => None,
            }
        };
        // Whoever asks now hears why.
        self.push(&id, &watchers.unwrap_or_default().into_keys().collect());
    }

    /// Do something with what is known about a folder, while it is this task that
    /// looks at it.
    fn mine<T>(&self, id: &Id, number: u64, job: impl FnOnce(&mut Folder) -> T) -> Option<T> {
        let mut folders = self.folders();
        let folder = folders.all.get_mut(id)?;
        let is_mine = folder.task.as_ref().is_some_and(|it| it.number == number);
        is_mine.then(|| job(folder))
    }

    /// Look once. Returns false when there is nothing to look at any more.
    async fn look(&self, id: &Id, number: u64, wanted: &Wanted) -> bool {
        let clock = self.setup().clock;
        let began = self.mine(id, number, |it| {
            let is_clicked = it.pace.begin(clock.now().ran);
            let checks_shown = it.watchers.values().any(|it| *it);
            (is_clicked, checks_shown, it.kept.clone())
        });
        let Some((is_clicked, checks_shown, before)) = began else {
            return false;
        };
        let found = match self.is_on(id).await {
            Ok(Some(found)) => found,
            Ok(None) => return false,
            // The database did not say. That is in the log.
            Err(_) => return self.mine(id, number, |it| it.pace.end(false)).is_some(),
        };
        let kept = match self.asked(&found).await {
            // Nothing was asked, so nothing went wrong with it.
            Err(_) => None,
            Ok((_, asked)) => {
                let before = before.filter(|it| it.asked == asked);
                let good = before.and_then(|it| it.good);
                let how = How {
                    folder: id,
                    is_clicked,
                    checks_shown,
                    wanted,
                };
                Some(self.ask(asked, good, how).await)
            }
        };
        // Meanwhile the user can have closed the project or removed the folder.
        if !matches!(self.is_on(id).await, Ok(Some(_))) {
            return false;
        }
        let worked = kept.as_ref().is_none_or(|it| it.problem.is_none());
        let done = self.mine(id, number, |it| {
            it.pace.end(worked);
            it.kept = kept;
        });
        done.is_some()
    }

    /// The folder, if it can be looked at and may be asked about.
    async fn is_on(
        &self,
        id: &Id,
    ) -> Result<Option<crate::services::files::Found>, WorkspaceError> {
        let found = match self.place(id.as_str()).await {
            Ok(place) if place.is_on => self.ready(id.as_str()).await,
            Ok(_) => return Ok(None),
            Err(err) => Err(err),
        };
        match found {
            Ok(found) => Ok(Some(found)),
            Err(WorkspaceError::Refused(_)) => Ok(None),
            Err(err) => {
                tracing::error!(%err, "could not look up a folder");
                Err(err)
            }
        }
    }

    /// Whether a look that goes on may still ask. The project can have been closed
    /// since it began, or the folder removed.
    async fn still_on(&self, id: &Id) -> Result<(), Problem> {
        match self.is_on(id).await {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(Problem::Cancelled),
            Err(_) => Err(Problem::Failed(None)),
        }
    }

    /// Ask everything that one look needs, in one go. Which commit is the newest is
    /// in the first answer and the checks are in the second, so there is no wait
    /// between them, neither for another folder nor for the next minute.
    async fn ask(&self, asked: Asked, before: Option<Good>, how: How<'_>) -> Kept {
        let clock = self.setup().clock;
        let most = if how.checks_shown { 3 } else { 2 };
        let mut desk = self.inner.desk.lock().await;
        loop {
            let now = clock.now().ran;
            let free = desk.budget.free(now, most);
            if free <= now {
                break;
            }
            clock.sleep_until(free).await;
        }
        let args = Args::pull_requests(&asked.repo, &asked.branch);
        let answer = self.gh(&mut desk, args, how).await;
        let found = answer
            .and_then(|(ended, output)| read_pull_requests(ended, &output))
            .and_then(|all| choose(&asked.repo, all));
        let found = match found {
            Ok(found) => found,
            Err(why) => {
                return Kept {
                    asked,
                    good: before,
                    problem: Some(why),
                };
            }
        };
        let read_at = clock.now().wall;
        let checks = self
            .ask_for_checks(&mut desk, &asked, &found, before, how)
            .await;
        Kept {
            asked,
            good: Some(Good {
                found,
                read_at,
                checks,
            }),
            problem: None,
        }
    }

    /// The checks of an open pull request. They are not read again when nothing
    /// new can be expected, and what was read about another commit is not kept.
    async fn ask_for_checks(
        &self,
        desk: &mut Desk,
        asked: &Asked,
        found: &Found,
        before: Option<Good>,
        how: How<'_>,
    ) -> Option<OfChecks> {
        let is_open = |it: &&PullRequest| it.state == State::Open;
        let shown = found.shown.as_ref().filter(is_open)?;
        let before = before.and_then(|it| it.checks);
        let same =
            |it: &OfChecks| it.number == shown.number && it.head.is_some() && it.head == shown.head;
        let mut checks = before.filter(same).unwrap_or(OfChecks {
            number: shown.number,
            head: shown.head.clone(),
            asked: 0,
            failures: 0,
            good: None,
            required_asked: false,
            problem: None,
        });
        let clock = self.setup().clock;
        let now = clock.now().ran;
        if how.is_clicked || checks.due(shown.merge_state) <= now {
            checks.asked = now;
            let args = Args::checks(&asked.repo, shown.number);
            let answer = self.gh(desk, args, how).await;
            match answer.and_then(|(ended, output)| read_checks(ended, &output)) {
                Ok(read) => {
                    checks.good = Some((read, clock.now().wall));
                    checks.required_asked = false;
                    checks.failures = 0;
                    checks.problem = None;
                }
                Err(why) => {
                    checks.failures += 1;
                    checks.problem = Some(why);
                }
            }
        }
        // It only matters to somebody who sees the list, and if it does not work
        // nothing else is wrong.
        if let Some((read, _)) = &mut checks.good
            && how.checks_shown
            && !checks.required_asked
            && checks.problem.is_none()
        {
            checks.required_asked = true;
            let args = Args::required(&asked.repo, shown.number);
            let answer = self.gh(desk, args, how).await.ok();
            let required = answer.and_then(|(ended, output)| read_required(ended, &output));
            read.mark_required(required.as_ref());
        }
        Some(checks)
    }

    /// Run `gh`. It is looked for first, unless the one that was found before is
    /// still there.
    async fn gh(
        &self,
        desk: &mut Desk,
        args: Args,
        how: How<'_>,
    ) -> Result<(Ended, Vec<u8>), Problem> {
        let wanted = how.wanted;
        let super::Setup {
            places,
            limits,
            clock,
        } = self.setup();
        let work = &self.inner.work;
        // It may have been a while since the look began, or since the last answer.
        self.still_on(how.folder).await?;
        desk.budget.spend(clock.now().ran);
        // It can be replaced at any time. The new one is looked at like the first
        // one, and one that never stays the same is not started.
        for _ in 0..2 {
            let program = match &desk.program {
                Some(program) => program.clone(),
                None => {
                    let found = find::find(&places, work, limits, wanted).await?;
                    let found = desk.program.insert(found).clone();
                    // The user's shell can take its time.
                    self.still_on(how.folder).await?;
                    found
                }
            };
            match run(program, args.clone(), work.clone(), limits, wanted).await {
                Ok(done) => return Ok(done),
                Err(NotRun::Changed) => desk.program = None,
                Err(NotRun::NotWanted) => return Err(Problem::Cancelled),
                Err(NotRun::Failed) => return Err(Problem::Failed(None)),
            }
        }
        Err(Problem::NotSafe)
    }

    /// Tell those who watch a folder that there is something new.
    fn tell(&self, id: &Id) {
        let folders = self.folders();
        let watchers = folders.all.get(id).map(|it| &it.watchers);
        let watchers = watchers.into_iter().flat_map(|it| it.keys().copied());
        let watchers = watchers.collect();
        drop(folders);
        self.push(id, &watchers);
    }

    fn push(&self, id: &Id, watchers: &BTreeSet<u64>) {
        let message = PrChanged {
            folder_id: id.to_string(),
        };
        // Writing this into memory cannot fail, and it fits into any frame.
        let message = serde_json::to_value(message).unwrap_or_default();
        let subscriptions = &self.inner.subscriptions;
        let _ = subscriptions.live_to(|it| watchers.contains(&it), "pr.changed", message);
    }
}

/// How to look.
#[derive(Clone, Copy)]
struct How<'a> {
    folder: &'a Id,
    /// The user has asked for it, so nothing is taken from before.
    is_clicked: bool,
    checks_shown: bool,
    wanted: &'a Wanted,
}

impl OfChecks {
    /// When they may be read again, by what GitHub says about merging now.
    fn due(&self, merge_state: MergeState) -> u64 {
        let wait = match &self.good {
            _ if self.failures > 0 => pace::wait(self.failures),
            Some((checks, at)) if checks.are_settled(merge_state, *at) => pace::SETTLED,
            _ => 0,
        };
        self.asked + wait
    }
}
