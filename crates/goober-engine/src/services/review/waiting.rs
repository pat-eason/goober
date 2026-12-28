//! Sends that wait until their run has finished what it is doing.
//!
//! **One click is one send.** The click of the user is kept with the text that it
//! was for, and whoever sends that text takes it away. It comes back only when the
//! run was busy after all, so that nothing was ended and nothing was started. After
//! anything else the user has to say it again.
//!
//! **Nothing of this is stored**, so no send goes after the engine was started
//! again. Then the comments in it are drafts, and the user is told why.
//!
//! A run that was broken off, that asks something or whose program has ended did
//! not finish. For these a send stays here and says why.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use goober_protocol::agents::CodingRun;
use goober_protocol::review::{ReviewHow, ReviewReason};
use goober_store::{Id, StoreError, WriteTx};
use tokio::sync::Notify;

use crate::connection::AppOrigin;
use crate::services::agents::{Delivery, ResumeRun, Takes};
use crate::services::workspace::{Rows, WorkspaceError};

use super::shown::{Does, changed, why_later};
use super::{Reviews, refused, sends};

/// The sends that wait, by their ids.
#[derive(Default)]
pub(super) struct Waiting {
    all: Mutex<HashMap<String, Waits>>,
    /// Of two that decide about a send, the later one has to have the last word.
    deciding: tokio::sync::Mutex<()>,
    /// Something was missed while it was on its way.
    again: Notify,
}

/// What it takes to send one.
struct Waits {
    run: String,
    /// As it was written. What the tool gets is made of it again, and has to be
    /// what is stored.
    text: String,
    size: (u16, u16),
    /// The click for it. None when it was used and nothing came of that.
    click: Option<AppOrigin>,
    /// It is on its way at this moment.
    goes: bool,
    /// Its run did something while it was.
    missed: bool,
}

/// Where a text for a run is written down as sent.
struct Letter(Id);

impl Delivery for Letter {
    fn enter(&self, tx: &mut WriteTx<'_>, run: &Id, argument: &str) -> Result<(), WorkspaceError> {
        sends::sent(tx, &self.0, run, argument, None)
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

impl Waiting {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Waits>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run_of(&self, send: &Id) -> Option<String> {
        self.all().get(send.as_str()).map(|it| it.run.clone())
    }

    /// Everything that it takes to send it, for one who does that now.
    fn take(&self, send: &Id, stood: Takes) -> Option<(AppOrigin, ResumeRun)> {
        let mut all = self.all();
        let it = all.get_mut(send.as_str()).filter(|it| !it.goes)?;
        let click = it.click.take()?;
        (it.goes, it.missed) = (true, false);
        let resume = ResumeRun {
            id: it.run.clone(),
            prompt: Some(it.text.clone()),
            delivery: Some(Arc::new(Letter(send.clone()))),
            stood: Some(stood),
            cols: it.size.0,
            rows: it.size.1,
        };
        Some((click, resume))
    }

    /// It did not go. With its click it can go by itself later.
    fn give_back(&self, send: &Id, click: Option<AppOrigin>) {
        let mut all = self.all();
        let Some(it) = all.get_mut(send.as_str()) else {
            return;
        };
        (it.goes, it.click) = (false, click);
        if it.missed && it.click.is_some() {
            self.again.notify_one();
        }
    }

    pub(super) fn forget(&self, send: &Id) {
        self.all().remove(send.as_str());
    }

    /// Nobody sends it any more, and then what comes back is called to forget that.
    /// An error when it is on its way.
    pub(super) fn stop(&self, send: &str) -> Result<impl FnOnce() + '_, WorkspaceError> {
        let mut all = self.all();
        if all.get(send).is_some_and(|it| it.goes) {
            return Err(on_its_way());
        }
        let stopped = all.remove(send);
        let key = send.to_owned();
        Ok(move || {
            if let Some(stopped) = stopped {
                self.all().insert(key, stopped);
            }
        })
    }

    /// Those that a run could take now, of these runs or because something was
    /// missed.
    fn to_look_at(&self, runs: &HashSet<String>) -> Vec<Id> {
        let mut all = self.all();
        let mut found = Vec::new();
        for (id, it) in all.iter_mut() {
            let is_touched = runs.contains(&it.run);
            if it.goes {
                it.missed |= is_touched;
            } else if it.click.is_some() && (is_touched || it.missed) {
                it.missed = false;
                found.extend(Id::parse(id).ok());
            }
        }
        found
    }
}

fn on_its_way() -> WorkspaceError {
    refused("send_on_its_way", "this is being sent at this moment")
}

impl Reviews {
    fn waiting(&self) -> &Waiting {
        &self.inner.waiting
    }

    /// Keep the click of the user for a send that was just stored.
    pub(super) fn keep(
        &self,
        send: &Id,
        run: String,
        text: String,
        size: (u16, u16),
        click: AppOrigin,
    ) {
        let it = Waits {
            run,
            text,
            size,
            click: Some(click),
            goes: false,
            missed: false,
        };
        self.waiting().all().insert(send.to_string(), it);
    }

    /// Send it now, or let it wait and say why. The user has just clicked and has
    /// seen that it `does` this: a run that has been broken off or has ended since
    /// then gets nothing by itself. An error when it can never go, or did not.
    pub(super) async fn send_or_wait(
        &self,
        send: &Id,
        does: Does,
    ) -> Result<Option<CodingRun>, WorkspaceError> {
        let stood = {
            let _one = self.waiting().deciding.lock().await;
            let Some(run) = self.waiting().run_of(send) else {
                return Ok(None);
            };
            let (_, takes) = self.inner.agents.takes(&run).await?;
            let why = match takes {
                Takes::Now => None,
                Takes::Interrupted if does.reason == Some(ReviewReason::Interrupted) => None,
                Takes::Interrupted => Some(Some(ReviewReason::Interrupted)),
                Takes::Resumes if does.how != ReviewHow::Waits => None,
                Takes::Resumes => Some(Some(ReviewReason::RunEnded)),
                Takes::Later(until) => Some(why_later(until)),
                Takes::Never(_) => return Err(changed()),
            };
            match why {
                None => takes,
                Some(reason) => {
                    self.say_why(send, reason).await?;
                    return Ok(None);
                }
            }
        };
        self.deliver(send, stood).await
    }

    /// The user wants it to go although its run did not finish by itself, or once
    /// more after it could not. While the run is at work it waits again.
    pub(super) async fn send_again(
        &self,
        send: &Id,
        size: (u16, u16),
        click: AppOrigin,
    ) -> Result<Option<CodingRun>, WorkspaceError> {
        let over = sends::over;
        let stood = {
            let _one = self.waiting().deciding.lock().await;
            let run = self.waiting().run_of(send).ok_or_else(over)?;
            let (_, takes) = self.inner.agents.takes(&run).await?;
            let why = match takes {
                Takes::Now | Takes::Interrupted | Takes::Resumes => None,
                Takes::Later(until) => Some(why_later(until)),
                Takes::Never(_) => {
                    return Err(refused(
                        "send_by_hand",
                        "Goober cannot send this to its run; copy the text and paste it there",
                    ));
                }
            };
            {
                let mut all = self.waiting().all();
                let it = all.get_mut(send.as_str()).ok_or_else(over)?;
                if it.goes {
                    return Err(on_its_way());
                }
                (it.size, it.click) = (size, Some(click));
            }
            match why {
                None => takes,
                Some(reason) => {
                    self.say_why(send, reason).await?;
                    return Ok(None);
                }
            }
        };
        self.deliver(send, stood).await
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

    /// None when somebody else does it already, or when it does not stand like this
    /// with the run any more.
    async fn deliver(&self, send: &Id, stood: Takes) -> Result<Option<CodingRun>, WorkspaceError> {
        let Some((click, resume)) = self.waiting().take(send, stood) else {
            return Ok(None);
        };
        let (click, err) = match self.inner.agents.go_on(click, resume).await {
            Ok(run) => {
                self.waiting().forget(send);
                return Ok(Some(run.value));
            }
            Err(not_sent) => not_sent,
        };
        let busy = is_busy(&err);
        let reason = busy.unwrap_or(Some(ReviewReason::NotTaken));
        // Whatever the error is, what is stored says whether it went.
        match self.say_why(send, reason).await {
            Ok(false) => self.waiting().forget(send),
            _ => self
                .waiting()
                .give_back(send, click.filter(|_| busy.is_some())),
        }
        match busy {
            Some(_) => Ok(None),
            None => Err(err),
        }
    }

    /// For the engine to call once. Sends what waits when its run has finished, and
    /// says so of comments whose run has done a turn since it got them.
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
        let is_waiting = !self.waiting().all().is_empty();
        let read = move |store: &goober_store::Store| {
            store.read(|r| {
                let runs = "SELECT DISTINCT entity_id FROM events
                            WHERE seq > ?1 AND entity_type = 'coding_run'";
                let runs: Vec<String> = r.rows(runs, [last], |row| row.get(0))?;
                let is_news = !runs.is_empty() && sends::is_news(r)?;
                let purged = match is_waiting {
                    true => sends::purged(r)?,
                    false => Vec::new(),
                };
                Ok::<_, WorkspaceError>((runs, is_news, purged))
            })
        };
        let (runs, is_news, purged) = self.inner.database.run(read).await?;
        if is_news || !purged.is_empty() {
            let gone = purged.clone();
            let write = self.write(move |tx| {
                for send in &gone {
                    // Its comments went with the same purge.
                    sends::cancel(tx, send)?;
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
        let Some(run) = self.waiting().run_of(&send) else {
            return Ok(());
        };
        let reason = match self.inner.agents.takes(&run).await {
            Ok((_, Takes::Now)) => {
                let service = self.clone();
                // It can take a while, and other runs go on.
                tokio::spawn(async move {
                    if let Err(err) = service.deliver(&send, Takes::Now).await {
                        tracing::warn!(%send, code = err.code(), "a send did not go");
                    }
                });
                return Ok(());
            }
            Ok((_, Takes::Interrupted)) => Some(ReviewReason::Interrupted),
            Ok((_, Takes::Resumes)) => Some(ReviewReason::RunEnded),
            Ok((_, Takes::Later(until))) => why_later(until),
            // The run is gone, or nobody knows any more which conversation it is.
            Ok((_, Takes::Never(_))) => Some(ReviewReason::NotTaken),
            Err(err @ WorkspaceError::Store(_)) => return Err(err),
            Err(_) => Some(ReviewReason::NotTaken),
        };
        self.say_why(&send, reason).await?;
        Ok(())
    }
}
