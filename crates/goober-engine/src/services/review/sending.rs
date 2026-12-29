//! Showing what would be sent, and sending exactly that.
//!
//! A text gets to a coding tool in one way only: as the one argument of a program
//! that is started for it, new or in the conversation that there is. Nothing is
//! ever typed into a terminal. Where that is not possible the user copies the text.
//! To agents it gets as a message of the user's: see `asking`.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use goober_agents::prompt;
use goober_protocol::agents::CodingRun;
use goober_protocol::chat::ChatLimits;
use goober_protocol::review::{
    PreviewReview, ReviewCopied, ReviewHow, ReviewPreview, ReviewReason, ReviewSend,
    ReviewSendState, ReviewSent, ReviewSource, ReviewTarget, ReviewVia, SendReview, SendReviewNow,
};
use goober_protocol::workspace::{ById, StoredText, Versioned};
use goober_store::{ContentKind, Id, Store, WriteTx};

use crate::bound::{Kind, Shown, same};
use crate::connection::AppOrigin;
use crate::services::agents::{Entered, Errand, StartRun, argument, not_ready, to_its_end};
use crate::services::terminal::check_size;
use crate::services::workspace::{WorkspaceError, versioned};

use super::rows::{self, Folder};
use super::sends::{self, NewSend};
use super::shown::{Does, Held, Now, Seen, To, What};
use super::{Reviews, refused};

/// Who gets it, with which tool, and what a send does there.
struct Recipient {
    to: To,
    /// None for agents.
    tool: Option<String>,
    does: Does,
    seen: Seen,
}

impl Reviews {
    // Showing -----------------------------------------------------------------

    /// Show what the tool or the agents would get, and what a send would do now.
    /// Changes nothing.
    pub async fn preview(
        &self,
        origin: AppOrigin,
        params: PreviewReview,
    ) -> Result<Versioned<ReviewPreview>, WorkspaceError> {
        let what = What::new(params.what)?;
        let id = params.workspace_id.clone();
        let folder = self.read(move |r| rows::folder(r, &id)).await?;
        let Recipient {
            to,
            tool,
            does,
            seen,
        } = self.recipient(&folder, params.to).await?;
        let (conversation, begins) = (seen.mark(), seen.is_empty);
        let held = Held {
            folder: params.workspace_id,
            what,
            to,
            tool,
            does,
            seen,
        };
        let previews = self.inner.previews.clone();
        self.read(move |r| {
            let now = held.now(r)?;
            if !held.has_all(&now) {
                return Err(refused(
                    "comment_not_draft",
                    "one of these comments is gone, or was sent already; look at them again",
                ));
            }
            let parts = now.pieces.parts(&now.text, held.first(), held.guard()?);
            let (tool, to) = (held.tool.clone(), held.to.clone());
            // As each of them counts.
            let (size, limit) = match &to {
                To::Agents(_) => (now.text.chars().count(), ChatLimits::MESSAGE),
                To::Run(_) | To::New(_) => (now.text.len(), prompt::BYTES),
            };
            let shown = previews.show(&origin, Kind::Review, now.bytes(), held);
            let expires_in = previews.time_left(&shown).unwrap_or_default();
            let preview = ReviewPreview {
                preview_id: shown.to_string(),
                expires_in_ms: u64::try_from(expires_in.as_millis()).unwrap_or(u64::MAX),
                parts,
                size: number(size),
                limit: number(limit),
                text: now.text,
                thread: now.thread,
                how: does.how,
                reason: does.reason.map(|it| sends::word(it).to_owned()),
                by_hand: does.by_hand,
                tool,
                run_id: match to {
                    To::Run(run) => Some(run),
                    To::New(_) | To::Agents(_) => None,
                },
                conversation,
                begins,
                without_quote: now.pieces.without_quote,
                keys: now.pieces.keys,
            };
            versioned(r, preview)
        })
        .await
    }

    /// Whether agents can get it is looked up with the text.
    async fn recipient(
        &self,
        folder: &Folder,
        target: ReviewTarget,
    ) -> Result<Recipient, WorkspaceError> {
        let agents = &self.inner.agents;
        match target {
            ReviewTarget::Unknown => Err(refused(
                "review_target_unknown",
                "to: this engine cannot send to that",
            )),
            ReviewTarget::Run(target) => {
                let stands = agents.stands(&target.run_id).await?;
                let run = stands.run;
                if !works_in(&run, folder) {
                    return Err(refused(
                        "run_not_in_workspace",
                        "to: this run works in another folder",
                    ));
                }
                Ok(Recipient {
                    to: To::Run(run.id),
                    tool: Some(run.tool),
                    does: Does::of(stands.takes),
                    seen: Seen {
                        seq: stands.seq,
                        conversation: stands.conversation,
                        is_empty: stands.is_empty,
                    },
                })
            }
            ReviewTarget::Chat(to) => Ok(Recipient {
                to: To::Agents(to),
                tool: None,
                does: Does::ASKS,
                seen: Seen::default(),
            }),
            ReviewTarget::NewRun(new) => {
                let path = folder.path.clone();
                let path = path.ok_or_else(|| not_ready("creating"))?;
                let project = folder.project.to_string();
                let at_work = agents.at_work(project.clone(), path.clone()).await?;
                if at_work.is_some() {
                    return Err(refused(
                        "workspace_has_run",
                        "a coding run is at work in this workspace already; send it to that one",
                    ));
                }
                let before = agents.before(project, new.tool, path).await?;
                Ok(Recipient {
                    to: To::New(new.session_id),
                    tool: Some(before.tool.name.to_owned()),
                    does: Does::STARTS,
                    seen: Seen::default(),
                })
            }
        }
    }

    // Sending -----------------------------------------------------------------

    /// Send what was shown, or nothing. It goes to its end also when the client is
    /// gone, like everything that starts a coding tool.
    pub async fn send(
        &self,
        origin: AppOrigin,
        params: SendReview,
    ) -> Result<Versioned<ReviewSent>, WorkspaceError> {
        // That is a mistake of the screen's, and costs the user nothing.
        check_size(params.cols, params.rows)?;
        let previews = &self.inner.previews;
        // Once, whatever comes of it.
        let shown: Shown<Held> = previews.take(&origin, Kind::Review, &params.preview_id)?;
        let (service, shown) = (self.clone(), Arc::new(shown));
        let size = (params.cols, params.rows);
        to_its_end(async move {
            let to = shown.from.to.clone();
            let (send, run) = match to {
                To::New(_) => service.start_with(origin, shown, size).await?,
                To::Run(run) => service.go_on_with(origin, shown, run, size).await?,
                To::Agents(_) => (service.ask(origin, shown).await?, None),
            };
            service.sent(send, run).await
        })
        .await
    }

    async fn sent(
        &self,
        send: Id,
        run: Option<CodingRun>,
    ) -> Result<Versioned<ReviewSent>, WorkspaceError> {
        self.read(move |r| {
            let send = sends::find(r, send.as_str())?;
            versioned(r, ReviewSent { send, run })
        })
        .await
    }

    /// To a run that there is, now or when it has finished.
    async fn go_on_with(
        &self,
        origin: AppOrigin,
        shown: Arc<Shown<Held>>,
        run: String,
        size: (u16, u16),
    ) -> Result<(Id, Option<CodingRun>), WorkspaceError> {
        let does = shown.from.does;
        if does.how == ReviewHow::ByHand {
            return Err(refused(
                "send_by_hand",
                "Goober cannot send this to its run; copy the text and paste it there",
            ));
        }
        let to = Id::parse(&run)?;
        let held = Arc::clone(&shown.from);
        let added = self.write(move |tx| {
            let now = shown.from.now(tx)?;
            now.check(&shown)?;
            same(Kind::Review, &now.text, &fits(&shown.from, &now)?)?;
            let note = match &shown.from.what {
                What::Note(note) => Some(note.clone()),
                What::Comments(_) => None,
            };
            let new = NewSend {
                folder: &now.folder,
                via: ReviewVia::Argv,
                run: Some(&to),
                session: None,
                thread: None,
                plan: None,
                comments: &now.comment_ids(),
                source: shown.from.what.source(),
                note,
                text: tx.text(ContentKind::RENDERED_SEND, now.text),
            };
            Ok((sends::add(tx, new)?, now.raw))
        });
        let (send, raw) = added.await?.value;
        self.keep(&send, run, raw, size, origin, &held.seen);
        match self.send_or_wait(&send, does).await {
            Ok(run) => Ok((send, run)),
            Err(err) => {
                self.not_sent(send).await;
                Err(err)
            }
        }
    }

    /// The user learns at once that it did not go, and what they have is as it was.
    pub(super) async fn not_sent(&self, send: Id) {
        self.inner.waiting.forget(&send);
        let id = send.clone();
        let back = self.write(move |tx| match sends::waits(tx, &id)? {
            true => sends::cancel(tx, &id),
            // It went, and only what came after that has failed.
            false => Ok(()),
        });
        if let Err(err) = back.await {
            tracing::error!(%send, code = err.code(), "could not take a send back");
        }
    }

    /// To a new run.
    async fn start_with(
        &self,
        origin: AppOrigin,
        shown: Arc<Shown<Held>>,
        (cols, rows): (u16, u16),
    ) -> Result<(Id, Option<CodingRun>), WorkspaceError> {
        let first = Arc::clone(&shown);
        let looked = self.read(move |r| {
            let now = first.from.now(r)?;
            now.check(&first)?;
            fits(&first.from, &now)?;
            let path = now.folder.path.clone();
            let path = path.ok_or_else(|| not_ready("creating"))?;
            Ok((now.folder.project.to_string(), path, now.raw))
        });
        let (project, path, raw) = looked.await?;
        let send = Arc::new(Mutex::default());
        let start = StartRun {
            project,
            session: match &shown.from.to {
                To::New(session) => session.clone(),
                To::Run(_) | To::Agents(_) => None,
            },
            brief: Some(raw),
            tool: shown.from.tool.clone(),
            folder: Some(path),
            errand: Some(Box::new(First {
                shown,
                send: Arc::clone(&send),
            })),
            cols,
            rows,
        };
        let run = self.inner.agents.start(origin, start).await?.value;
        let send = lock(&send).clone();
        let send = send.ok_or_else(|| refused("send_not_found", "there is no such send"))?;
        Ok((send, Some(run)))
    }

    /// The user takes what was shown to the tool themselves.
    pub async fn copied(
        &self,
        origin: &AppOrigin,
        params: ReviewCopied,
    ) -> Result<Versioned<ReviewSend>, WorkspaceError> {
        let previews = &self.inner.previews;
        let shown: Shown<Held> = previews.take(origin, Kind::Review, &params.preview_id)?;
        let done = self.write(move |tx| {
            let now = shown.from.now(tx)?;
            now.check(&shown)?;
            let run = match &shown.from.to {
                To::Run(run) => Some(Id::parse(run)?),
                To::New(_) | To::Agents(_) => None,
            };
            let new = NewSend {
                folder: &now.folder,
                via: ReviewVia::Copied,
                run: run.as_ref(),
                session: None,
                thread: None,
                plan: None,
                comments: &now.comment_ids(),
                source: shown.from.what.source(),
                note: None,
                text: tx.text(ContentKind::RENDERED_SEND, now.text),
            };
            let send = sends::add(tx, new)?;
            sends::handed_over(tx, &send)?;
            versioned(tx, sends::find(tx, send.as_str())?)
        });
        Ok(done.await?.value)
    }

    // What waits --------------------------------------------------------------

    /// Send one that waits although its run did not finish by itself. Starts
    /// something, so it takes the origin over.
    pub async fn send_now(
        &self,
        origin: AppOrigin,
        params: SendReviewNow,
    ) -> Result<Versioned<ReviewSent>, WorkspaceError> {
        check_size(params.cols, params.rows)?;
        let (service, size) = (self.clone(), (params.cols, params.rows));
        to_its_end(async move {
            let id = params.id;
            let send = service.read(move |r| sends::find(r, &id)).await?;
            if send.state != ReviewSendState::Queued {
                return Err(sends::over());
            }
            let send = Id::parse(&send.id)?;
            let read = params.reason.as_deref();
            let run = service.send_again(&send, read, size, origin).await?;
            service.sent(send, run).await
        })
        .await
    }

    /// Take one back that has not gone, or that nobody may have read. Its comments
    /// are drafts again. It is also how the user says that they do not want a note
    /// any more that came back.
    pub async fn cancel(
        &self,
        _origin: &AppOrigin,
        params: ById,
    ) -> Result<Versioned<ReviewSend>, WorkspaceError> {
        // From here on nobody sends it.
        let undo = self.inner.waiting.stop(&params.id)?;
        let done = self.write(move |tx| {
            let now = sends::find(tx, &params.id)?;
            let is_unheard = now.reason.as_deref() == Some(sends::word(ReviewReason::RunEnded));
            match now.state {
                ReviewSendState::Queued | ReviewSendState::ReturnedToDraft => {}
                // Its tasks were asked for, and only the user can say otherwise.
                ReviewSendState::Sent if is_unheard && now.source != ReviewSource::Handoff => {}
                ReviewSendState::Sent | ReviewSendState::Cancelled => return Err(sends::over()),
            }
            sends::cancel(tx, &Id::parse(&now.id)?)?;
            versioned(tx, sends::find(tx, &params.id)?)
        });
        let done = done.await;
        if done.is_err() {
            undo();
        }
        Ok(done?.value)
    }

    // After the last engine -----------------------------------------------------

    /// Give back what the last engine did not send any more. Its clicks ended with
    /// it, so nothing of that goes by itself.
    pub(super) async fn give_back(&self) {
        let left = self.read(|r| Ok((sends::never_got(r)?, sends::waiting(r)?)));
        let (never_got, waiting) = left.await.unwrap_or_else(|err| {
            tracing::error!(code = err.code(), "could not look for what was not sent");
            Default::default()
        });
        for send in never_got.into_iter().chain(waiting) {
            let id = send.clone();
            let back = self.write(move |tx| {
                sends::keep_note(tx, &id)?;
                sends::give_back(tx, &id, ReviewReason::EngineRestarted)
            });
            if let Err(err) = back.await {
                // It is tried again at the next start, and does not go until then.
                tracing::error!(%send, code = err.code(), "could not give a send back");
            }
        }
        // Those that are left have a program that was started with them.
        let copies = self.write(|tx| {
            let left = sends::copies_left(tx)?;
            left.iter().try_for_each(|it| sends::delete_copy(tx, it))
        });
        if let Err(err) = copies.await {
            tracing::error!(code = err.code(), "could not delete what was sent");
        }
        if let Err(err) = self.write(sends::set_news).await {
            tracing::error!(code = err.code(), "could not say what was answered");
        }
    }

    pub(super) async fn read<T: Send + 'static>(
        &self,
        job: impl FnOnce(&goober_store::Reader<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<T, WorkspaceError> {
        let job = move |store: &Store| store.read(job);
        self.inner.database.run(job).await
    }
}

/// What a new run is started for: exactly what the user has agreed to.
struct First {
    shown: Arc<Shown<Held>>,
    /// For whoever starts it.
    send: Arc<Mutex<Option<Id>>>,
}

impl Errand for First {
    fn enter(
        &self,
        tx: &mut WriteTx<'_>,
        run: &Entered<'_>,
    ) -> Result<Option<String>, WorkspaceError> {
        let held = &*self.shown.from;
        same(Kind::Review, &held.tool.as_deref(), &Some(run.tool.name))?;
        let now = held.now(tx)?;
        now.check(&self.shown)?;
        same(Kind::Review, &now.folder.path.as_deref(), &Some(run.folder))?;
        let argument = fits(held, &now)?;
        let session = match &held.to {
            To::New(Some(session)) => Some(Id::parse(session)?),
            _ => None,
        };
        let new = NewSend {
            folder: &now.folder,
            via: ReviewVia::Argv,
            run: Some(run.run),
            session: session.as_ref(),
            thread: None,
            plan: None,
            comments: &now.comment_ids(),
            source: held.what.source(),
            // The run has it.
            note: None,
            text: tx.text(ContentKind::RENDERED_SEND, now.text),
        };
        let send = sends::add(tx, new)?;
        let brief = sends::brief_of(tx, run.run)?;
        sends::sent(tx, &send, run.run, &argument, brief.as_ref())?;
        *lock(&self.send) = Some(send);
        Ok(Some(now.raw))
    }

    fn started(&self, _tx: &mut WriteTx<'_>, _run: &Id) -> Result<(), WorkspaceError> {
        Ok(())
    }

    fn not_started(&self, tx: &mut WriteTx<'_>, _run: &Id) -> Result<(), WorkspaceError> {
        let send = lock(&self.send).clone();
        send.map_or(Ok(()), |send| sends::cancel(tx, &send))
    }
}

/// What the program gets, made in the way in which it is made for every run.
fn fits(held: &Held, now: &Now) -> Result<String, WorkspaceError> {
    let argument = argument("text", Some(&now.raw), held.guard()?)?;
    Ok(argument.map_or_else(String::new, |it| it.as_str().to_owned()))
}

/// Whether a run works in this folder, or in one that is in it.
fn works_in(run: &CodingRun, folder: &Folder) -> bool {
    let StoredText::Text(at) = &run.folder else {
        return false;
    };
    let root = folder.path.as_deref();
    let rest = root.and_then(|root| at.strip_prefix(root));
    let is_inside = rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    is_inside && run.project_id == folder.project.as_str()
}

fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
