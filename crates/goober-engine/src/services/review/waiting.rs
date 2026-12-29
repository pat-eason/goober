//! Sends that wait until their run has finished what it is doing.
//!
//! **One click is one send.** The click of the user is kept with the text that it
//! was for, and whoever sends that text takes it away. It comes back only when the
//! run was busy after all, so that nothing was ended and nothing was started. After
//! anything else the user has to say it again.
//!
//! **A click ends when the run stops.** Somebody who breaks a turn off, or whose
//! program ends, has something else in mind by then. So what counts is everything
//! that the run has done since the click, and not only how it stands: the end of a
//! later turn is not what the text waited for. The text stays, with the reason, and
//! goes when the user says so. A turn that fails does not count as stopped: nobody
//! has broken it off, and the text waits for one that ends well.
//!
//! **It goes to the conversation that the user has seen.** When the run is in
//! another one, the text comes back to the user.
//!
//! **Nothing of this is stored**, so no send goes after the engine was started
//! again. Then the comments in it are drafts, and the user is told why.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use goober_protocol::agents::CodingRun;
use goober_protocol::review::{ReviewHow, ReviewReason};
use goober_store::{Id, Reader, StoreError, WriteTx};
use tokio::sync::Notify;

use crate::connection::AppOrigin;
use crate::services::agents::{Delivery, ResumeRun, Stands, Takes, elsewhere};
use crate::services::workspace::{Rows, WorkspaceError};

use super::shown::{Does, Seen, changed, why_later};
use super::{Reviews, handing, refused, sends};

/// The sends that wait.
#[derive(Default)]
pub(super) struct Waiting {
    all: Mutex<All>,
    /// Of two that decide about a send, the later one has to have the last word.
    deciding: tokio::sync::Mutex<()>,
    /// Something was missed while one was on its way.
    again: Notify,
}

#[derive(Default)]
struct All {
    /// By their ids.
    sends: HashMap<String, Waits>,
    /// How many clicks there were.
    clicks: u64,
}

/// What it takes to send one.
struct Waits {
    about: About,
    /// As it was written. What the tool gets is made of it again, and has to be
    /// what is stored.
    text: String,
    size: (u16, u16),
    /// None when it was used and nothing came of that, or when the run has stopped
    /// since then.
    click: Option<AppOrigin>,
    /// Its run did something, and nobody has looked at it for this one.
    missed: bool,
}

/// What decides whether it goes.
#[derive(Debug, Clone)]
struct About {
    run: String,
    /// The one that the user has sent it to. None as long as nobody knows its name.
    conversation: Option<String>,
    /// Those for one run go in the order of their clicks.
    number: u64,
    /// The last event that the user could know of when they clicked.
    since: u64,
    /// Why only a new click sends it.
    needs_a_word: Option<ReviewReason>,
    /// It is on its way at this moment.
    goes: bool,
}

/// One that is on its way now, with the click for it.
struct Leaves {
    click: AppOrigin,
    resume: ResumeRun,
}

/// Where a text for a run is written down as sent.
struct Letter(Id);

impl Delivery for Letter {
    fn look(&self, db: &Reader<'_>) -> Result<(), WorkspaceError> {
        sends::check(db, &self.0)
    }

    fn enter(&self, tx: &mut WriteTx<'_>, run: &Id, argument: &str) -> Result<(), WorkspaceError> {
        sends::sent(tx, &self.0, run, argument, None)
    }

    fn started(&self, tx: &mut WriteTx<'_>, _run: &Id) -> Result<(), WorkspaceError> {
        sends::started(tx, &self.0)
    }

    fn not_started(&self, tx: &mut WriteTx<'_>, _run: &Id) -> Result<(), WorkspaceError> {
        sends::not_sent(tx, &self.0)
    }
}

/// Nothing was ended and nothing was started, because the run does something. It
/// can go later, with the same click.
fn is_busy(err: &WorkspaceError) -> Option<Option<ReviewReason>> {
    match err.code() {
        "run_busy" => Some(None),
        "run_has_background_work" => Some(Some(ReviewReason::BackgroundWork)),
        "run_background_unknown" => Some(Some(ReviewReason::BackgroundUnknown)),
        "run_not_running" => Some(Some(ReviewReason::RunEnded)),
        _ => None,
    }
}

fn is_elsewhere(err: &WorkspaceError) -> bool {
    err.code() == elsewhere().code()
}

/// Why it did not go, as the user reads it.
fn why_not(err: &WorkspaceError) -> ReviewReason {
    match err.code() {
        "folder_changed" | "folder_not_found" | "folder_not_a_folder" => {
            ReviewReason::FolderChanged
        }
        _ => ReviewReason::NotTaken,
    }
}

/// What becomes of a send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Goes(Takes),
    /// With its click, and for this.
    Waits(Option<ReviewReason>),
    /// Until the user says that it goes all the same.
    Stops(ReviewReason),
    /// Its run can't get it.
    Never,
}

/// `stopped` is what has stopped the run since the click, and `needs_a_word` why the
/// click is over already.
fn next(takes: Takes, needs_a_word: Option<ReviewReason>, stopped: Option<ReviewReason>) -> Next {
    if matches!(takes, Takes::Never(_)) {
        return Next::Never;
    }
    let ended = |why| matches!(why, Some(ReviewReason::RunEnded | ReviewReason::Reopened));
    if ended(needs_a_word) || ended(stopped) {
        // It counts more than what was before that: the user can open it again, and
        // has to know that this would be ended.
        return Next::Stops(match (takes, needs_a_word) {
            (Takes::Resumes, Some(it @ (ReviewReason::NotTaken | ReviewReason::FolderChanged))) => {
                it
            }
            (Takes::Resumes, _) => ReviewReason::RunEnded,
            _ => ReviewReason::Reopened,
        });
    }
    match (needs_a_word.or(stopped), takes) {
        (Some(reason), _) => Next::Stops(reason),
        (None, Takes::Later(until)) => Next::Waits(why_later(until)),
        // Broken off, or ended, before the user has said this.
        (None, takes) => Next::Goes(takes),
    }
}

impl Waiting {
    fn all(&self) -> MutexGuard<'_, All> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn about(&self, send: &Id) -> Option<About> {
        let all = self.all();
        all.sends.get(send.as_str()).map(|it| it.about.clone())
    }

    /// The user has clicked for this one, and could know of everything up to `since`.
    fn click(&self, send: &Id, size: (u16, u16), click: AppOrigin, since: u64) {
        let mut all = self.all();
        all.clicks += 1;
        let number = all.clicks;
        if let Some(it) = all.sends.get_mut(send.as_str()) {
            (it.size, it.click) = (size, Some(click));
            it.about = About {
                number,
                since,
                needs_a_word: None,
                ..it.about.clone()
            };
        }
    }

    /// Its click is over.
    fn stop_waiting(&self, send: &Id, reason: ReviewReason) {
        if let Some(it) = self.all().sends.get_mut(send.as_str()) {
            (it.click, it.about.needs_a_word) = (None, Some(reason));
        }
    }

    /// The tool has said by now in which conversation it is.
    fn learn(&self, send: &Id, conversation: Option<String>) {
        if let Some(it) = self.all().sends.get_mut(send.as_str())
            && it.about.conversation.is_none()
        {
            it.about.conversation = conversation;
        }
    }

    /// Whether one is on its way to the same run, this one or another. The run stops
    /// and starts because of that, which says nothing about those that wait. So this
    /// one is looked at once that has arrived.
    fn comes_after(&self, send: &Id) -> bool {
        let mut all = self.all();
        let run = all.sends.get(send.as_str());
        let Some(run) = run.map(|it| it.about.run.clone()) else {
            return false;
        };
        let mut others = all.sends.values();
        let comes_after = others.any(|it| it.about.goes && it.about.run == run);
        if comes_after && let Some(it) = all.sends.get_mut(send.as_str()) {
            it.missed = true;
        }
        comes_after
    }

    /// Everything that it takes to send it, for one who does that now. None without
    /// its click, and when somebody else does it.
    fn take(&self, send: &Id, stood: Takes) -> Option<Leaves> {
        let mut all = self.all();
        let it = all.sends.get_mut(send.as_str());
        let it = it.filter(|it| !it.about.goes)?;
        let click = it.click.take()?;
        (it.about.goes, it.missed) = (true, false);
        let resume = ResumeRun {
            id: it.about.run.clone(),
            prompt: Some(it.text.clone()),
            delivery: Some(Arc::new(Letter(send.clone()))),
            stood: Some(stood),
            conversation: it.about.conversation.clone(),
            cols: it.size.0,
            rows: it.size.1,
        };
        Some(Leaves { click, resume })
    }

    /// It did not go. With its click it can go by itself later, and without one for this
    /// `reason` only when the user says so.
    fn give_back(&self, send: &Id, click: Option<AppOrigin>, reason: ReviewReason) {
        let mut all = self.all();
        if let Some(it) = all.sends.get_mut(send.as_str()) {
            it.about.goes = false;
            it.about.needs_a_word = match click {
                Some(_) => None,
                None => Some(reason),
            };
            it.click = click;
        }
        self.look_again(&all);
    }

    pub(super) fn forget(&self, send: &Id) {
        let mut all = self.all();
        all.sends.remove(send.as_str());
        self.look_again(&all);
    }

    fn look_again(&self, all: &All) {
        if all.sends.values().any(|it| it.missed && !it.about.goes) {
            self.again.notify_one();
        }
    }

    /// Nobody sends it any more, and then what comes back is called to forget that.
    /// An error when it is on its way.
    pub(super) fn stop(&self, send: &str) -> Result<impl FnOnce() + '_, WorkspaceError> {
        let mut all = self.all();
        if all.sends.get(send).is_some_and(|it| it.about.goes) {
            return Err(on_its_way());
        }
        let stopped = all.sends.remove(send);
        let key = send.to_owned();
        Ok(move || {
            if let Some(stopped) = stopped {
                self.all().sends.insert(key, stopped);
            }
        })
    }

    /// Those of these runs, and those for which something was missed. First the one
    /// that was clicked first.
    fn to_look_at(&self, runs: &HashSet<String>) -> Vec<Id> {
        let mut all = self.all();
        let mut found = Vec::new();
        for (id, it) in &mut all.sends {
            let is_touched = runs.contains(&it.about.run);
            if it.about.goes {
                it.missed |= is_touched;
            } else if is_touched || it.missed {
                it.missed = false;
                found.extend(Id::parse(id).ok().map(|id| (it.about.number, id)));
            }
        }
        found.sort_by_key(|(number, _)| *number);
        found.into_iter().map(|(_, id)| id).collect()
    }
}

fn on_its_way() -> WorkspaceError {
    refused("send_on_its_way", "this is being sent at this moment")
}

impl Reviews {
    fn waiting(&self) -> &Waiting {
        &self.inner.waiting
    }

    /// Keep the click of the user for a send that was just stored. `seen` is what
    /// they knew of the run.
    pub(super) fn keep(
        &self,
        send: &Id,
        run: String,
        text: String,
        size: (u16, u16),
        click: AppOrigin,
        seen: &Seen,
    ) {
        let about = About {
            run,
            conversation: seen.conversation.clone(),
            number: 0,
            since: seen.seq,
            needs_a_word: None,
            goes: false,
        };
        let it = Waits {
            about,
            text,
            size,
            click: None,
            missed: false,
        };
        let waiting = self.waiting();
        waiting.all().sends.insert(send.to_string(), it);
        waiting.click(send, size, click, seen.seq);
    }

    /// How it stands with the run, and what that means for this send. An error when
    /// it is in another conversation.
    async fn what_next(&self, send: &Id, about: &About) -> Result<(Next, Stands), WorkspaceError> {
        let stands = self.inner.agents.stands(&about.run).await?;
        if stands.is_elsewhere(about.conversation.as_deref()) {
            return Err(elsewhere());
        }
        self.waiting().learn(send, stands.conversation.clone());
        // It is read after that, so it knows of everything that is in it.
        let (run, since) = (about.run.clone(), about.since);
        let read = self.read(move |r| Ok(sends::stopped(r, &run, since)?));
        let stopped = read.await?;
        let next = next(stands.takes, about.needs_a_word, stopped);
        Ok((next, stands))
    }

    /// Send it now, or let it wait and say why. The user has just clicked and has
    /// seen that it `does` this: a run that has been broken off or has ended since
    /// then gets nothing by itself. An error when it can never go, or did not.
    pub(super) async fn send_or_wait(
        &self,
        send: &Id,
        does: Does,
    ) -> Result<Option<CodingRun>, WorkspaceError> {
        let leaves = {
            let _one = self.waiting().deciding.lock().await;
            let was_over = does.how == ReviewHow::Resumes;
            let Some(about) = self.waiting().about(send) else {
                return Ok(None);
            };
            if self.waiting().comes_after(send) {
                return if was_over { Err(changed()) } else { Ok(None) };
            }
            let (next, stands) = self.what_next(send, &about).await?;
            // Somebody has opened it, and nobody has agreed to end that.
            if was_over && stands.takes != Takes::Resumes {
                return Err(changed());
            }
            match next {
                Next::Goes(takes) => self.waiting().take(send, takes),
                Next::Never => return Err(changed()),
                Next::Waits(_) | Next::Stops(_) => {
                    self.stays(send, next).await?;
                    None
                }
            }
        };
        match leaves {
            Some(leaves) => self.deliver(send, leaves).await,
            None => Ok(None),
        }
    }

    /// The user wants it to go although its run did not finish by itself, or once
    /// more after it could not. While the run is at work it waits again. `read` is why
    /// it did not go, as they have read it.
    pub(super) async fn send_again(
        &self,
        send: &Id,
        read: Option<&str>,
        size: (u16, u16),
        click: AppOrigin,
    ) -> Result<Option<CodingRun>, WorkspaceError> {
        let leaves = {
            let _one = self.waiting().deciding.lock().await;
            let about = self.waiting().about(send).ok_or_else(sends::over)?;
            if about.goes {
                return Err(on_its_way());
            }
            let (now, stands) = match self.what_next(send, &about).await {
                Err(err) if is_elsewhere(&err) => {
                    self.come_back(send).await?;
                    return Err(err);
                }
                found => found?,
            };
            if now == Next::Never {
                return Err(refused(
                    "send_by_hand",
                    "Goober cannot send this to its run; copy the text and paste it there",
                ));
            }
            // Somebody has opened it again. That can be written down already, and the
            // user has clicked before they could read it.
            let opened = Next::Stops(ReviewReason::Reopened);
            if now == opened && read != Some(sends::word(ReviewReason::Reopened)) {
                self.stays(send, now).await?;
                return Ok(None);
            }
            self.waiting().click(send, size, click, stands.seq);
            let next = match self.waiting().comes_after(send) {
                true => Next::Waits(None),
                false => next(stands.takes, None, None),
            };
            match next {
                Next::Goes(takes) => self.waiting().take(send, takes),
                _ => {
                    self.stays(send, next).await?;
                    None
                }
            }
        };
        let Some(leaves) = leaves else {
            return Ok(None);
        };
        let done = self.deliver(send, leaves).await;
        if done.as_ref().is_err_and(is_elsewhere) {
            self.come_back(send).await?;
        }
        done
    }

    /// It does not go now. Say why, and for how long.
    async fn stays(&self, send: &Id, next: Next) -> Result<(), WorkspaceError> {
        let reason = match next {
            Next::Goes(_) => return Ok(()),
            Next::Waits(reason) => reason,
            Next::Stops(reason) => Some(reason),
            Next::Never => Some(ReviewReason::NotTaken),
        };
        if let (Next::Stops(_) | Next::Never, Some(reason)) = (next, reason) {
            self.waiting().stop_waiting(send, reason);
        }
        self.say_why(send, reason).await.map(drop)
    }

    async fn say_why(
        &self,
        send: &Id,
        reason: Option<ReviewReason>,
    ) -> Result<bool, WorkspaceError> {
        let id = send.clone();
        let said = self.write(move |tx| {
            sends::set_reason(tx, &id, reason)?;
            Ok(sends::waits(tx, &id)?)
        });
        Ok(said.await?.value)
    }

    /// The user has not sent it to the conversation in which its run is now. They
    /// have it again, and can look where it would go.
    async fn come_back(&self, send: &Id) -> Result<(), WorkspaceError> {
        let id = send.clone();
        let back = self.write(move |tx| match sends::waits(tx, &id)? {
            true => sends::give_back(tx, &id, ReviewReason::ConversationChanged),
            false => Ok(()),
        });
        back.await?;
        self.waiting().forget(send);
        Ok(())
    }

    /// None when it does not stand like this with the run any more. When the run is
    /// in another conversation, whoever called this decides what becomes of it.
    async fn deliver(
        &self,
        send: &Id,
        Leaves { click, resume }: Leaves,
    ) -> Result<Option<CodingRun>, WorkspaceError> {
        let (click, err) = match self.inner.agents.go_on(click, resume).await {
            Ok(run) => {
                self.waiting().forget(send);
                return Ok(Some(run.value));
            }
            Err(not_sent) => not_sent,
        };
        if is_elsewhere(&err) {
            return Err(err);
        }
        let busy = is_busy(&err);
        let why = why_not(&err);
        let reason = busy.unwrap_or(Some(why));
        // Whatever the error is, what is stored says whether it went.
        match self.say_why(send, reason).await {
            Ok(false) => self.waiting().forget(send),
            _ => self
                .waiting()
                .give_back(send, click.filter(|_| busy.is_some()), why),
        }
        match busy {
            Some(_) => Ok(None),
            None => Err(err),
        }
    }

    /// For the engine to call once. Sends what waits when its run has finished, and
    /// says so of comments whose run has done a turn since it got them, or that an
    /// agent has answered.
    pub(crate) fn start(&self) {
        tokio::spawn(self.clone().follow());
    }

    async fn follow(self) {
        let mut committed = self.inner.database.watch();
        let mut last = *committed.borrow_and_update();
        loop {
            tokio::select! {
                changed = committed.changed() => if changed.is_err() { return },
                () = self.waiting().again.notified() => {}
            }
            let now = *committed.borrow_and_update();
            match self.look(last).await {
                Ok(()) => last = now,
                Err(WorkspaceError::Store(StoreError::Closed)) => return,
                // With the next event it looks at the same ones again.
                Err(err) => tracing::error!(code = err.code(), "could not look at what waits"),
            }
        }
    }

    /// Look at everything that has happened after this event.
    async fn look(&self, last: i64) -> Result<(), WorkspaceError> {
        let is_waiting = !self.waiting().all().sends.is_empty();
        let read = move |store: &goober_store::Store| {
            store.read(|r| {
                let runs = "SELECT DISTINCT entity_id FROM events
                            WHERE seq > ?1 AND entity_type = 'coding_run'";
                let runs: Vec<String> = r.rows(runs, [last], |row| row.get(0))?;
                // An agent has answered, which is no run.
                let replies = "SELECT 1 FROM events
                               WHERE seq > ?1 AND kind = 'message.completed' LIMIT 1";
                let has_moved = !runs.is_empty() || r.one(replies, [last], |_| Ok(()))?.is_some();
                let is_news = has_moved && sends::is_news(r)?;
                let mut purged = match is_waiting {
                    true => [sends::purged(r)?, handing::gone(r)?].concat(),
                    false => Vec::new(),
                };
                purged.sort();
                purged.dedup();
                Ok::<_, WorkspaceError>((runs, is_news, purged))
            })
        };
        let (runs, is_news, purged) = self.inner.database.run(read).await?;
        if is_news || !purged.is_empty() {
            let gone = purged.clone();
            let write = self.write(move |tx| {
                for send in &gone {
                    sends::gone(tx, send)?;
                }
                sends::set_news(tx)
            });
            write.await?;
            purged.iter().for_each(|send| self.waiting().forget(send));
        }
        for send in self.waiting().to_look_at(&runs.into_iter().collect()) {
            self.look_at(send).await?;
        }
        Ok(())
    }

    /// Its run did something. A send goes by itself only when that has finished.
    async fn look_at(&self, send: Id) -> Result<(), WorkspaceError> {
        let _one = self.waiting().deciding.lock().await;
        let Some(about) = self.waiting().about(&send) else {
            return Ok(());
        };
        if self.waiting().comes_after(&send) {
            return Ok(());
        }
        let next = match self.what_next(&send, &about).await {
            Ok((next, _)) => next,
            Err(err @ WorkspaceError::Store(_)) => return Err(err),
            Err(err) if is_elsewhere(&err) => return self.come_back(&send).await,
            // The run is gone.
            Err(_) => Next::Never,
        };
        let Next::Goes(takes) = next else {
            return self.stays(&send, next).await;
        };
        // From here on the next one for this run comes after it.
        let Some(leaves) = self.waiting().take(&send, takes) else {
            return Ok(());
        };
        let service = self.clone();
        // It can take a while, and other runs go on.
        tokio::spawn(async move {
            let done = match service.deliver(&send, leaves).await {
                Err(err) if is_elsewhere(&err) => service.come_back(&send).await,
                done => done.map(drop),
            };
            if let Err(err) = done {
                tracing::warn!(%send, code = err.code(), "a send did not go");
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::services::agents::{Until, Why};

    use super::*;

    #[test]
    fn a_click_ends_when_the_run_stops() {
        use ReviewReason::{
            BackgroundWork, FolderChanged, Interrupted, NotTaken, Reopened, RunEnded,
        };
        let later = Takes::Later(Until::Turn);
        for takes in [Takes::Now, Takes::Interrupted, Takes::Resumes] {
            assert_eq!(next(takes, None, None), Next::Goes(takes));
        }
        assert_eq!(next(later, None, None), Next::Waits(None));
        let beside = Takes::Later(Until::Background);
        assert_eq!(next(beside, None, None), Next::Waits(Some(BackgroundWork)));

        // However it stands by now, and however often somebody looks.
        for takes in [Takes::Now, Takes::Interrupted, later, beside] {
            for (word, stopped) in [(None, Some(Interrupted)), (Some(Interrupted), None)] {
                assert_eq!(next(takes, word, stopped), Next::Stops(Interrupted));
            }
            for (word, stopped) in [
                (None, Some(RunEnded)),
                (Some(RunEnded), None),
                (Some(Reopened), None),
            ] {
                assert_eq!(next(takes, word, stopped), Next::Stops(Reopened));
            }
            // What the user has opened since then is not ended without saying so.
            for before in [Interrupted, NotTaken] {
                let opened = next(takes, Some(before), Some(RunEnded));
                assert_eq!(opened, Next::Stops(Reopened));
            }
        }
        for ended in [RunEnded, Reopened] {
            let now = next(Takes::Resumes, Some(ended), None);
            assert_eq!(now, Next::Stops(RunEnded));
        }
        let ended = |word| next(Takes::Resumes, Some(word), Some(RunEnded));
        assert_eq!(ended(Interrupted), Next::Stops(RunEnded));
        // It was ended for the text that did not get there.
        for why in [NotTaken, FolderChanged] {
            assert_eq!(ended(why), Next::Stops(why));
        }
        let never = Takes::Never(Why::Conversation);
        assert_eq!(next(never, Some(Interrupted), None), Next::Never);
    }
}
