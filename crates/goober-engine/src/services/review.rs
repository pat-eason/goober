//! Comments of the user's on the lines of a file.
//!
//! Somebody who reads what a coding tool has changed writes down what they think
//! of it, line by line, and then sends all of it back. A comment belongs to a
//! folder: the workspace of a project, or one that a build has for itself. It says
//! which lines it is about and keeps what these said, because the file goes on
//! changing.
//!
//! **Nothing gets lost.** A comment is stored while it is being written. It never
//! moves to other lines, and is never marked as done by anybody but the user. One
//! that another window has changed meanwhile is not written over.
//!
//! **What is stored.** The text of a comment, its lines and the path of the file
//! are content, so a purge finds them. Events have ids and nothing else. Of a file
//! that may contain secrets only the path and the numbers of the lines are kept,
//! and never what these say.
//!
//! **Nothing is sent that the user did not read.** The text is shown to the letter
//! first. A send takes the id of what was shown, once, and if anything about it is
//! different by then, nothing goes.
//!
//! - `rows` is what is in the database of comments, and `sends` of what was sent.
//! - `lines` looks at the files, to say how it stands with the lines of a comment.
//! - `text` puts together what is sent, and `shown` what the user agrees to.
//! - `sending` is what the user can do, `waiting` what goes to a coding tool later, and
//!   `asking` what goes to agents, as a thread in one of their sessions.
//! - `handing` sends the plan of a session to a coding tool, for the handoffs.

use std::sync::Arc;

use goober_files::{may_hold_secrets, open::check_path};
use goober_protocol::message::ErrorBody;
use goober_protocol::review::{
    AddReviewComment, ListReview, MarkReviewDone, PreviewReview, ReviewComment, ReviewCopied,
    ReviewLimits, ReviewLines, ReviewList, ReviewPlace, ReviewPurge, ReviewState, SendReview,
    SendReviewNow, UpdateReviewComment,
};
use goober_protocol::workspace::{ById, TextPurge, Versioned};
use goober_store::{Committed, Id, Store, Value, WriteTx};

use super::agents::Agents;
use super::changes::Changes;
use super::chat::Chat;
use super::files::Files;
use super::workspace::words::long;
use super::workspace::{WorkspaceError, purge_outcome, versioned};
use crate::bound::Previews;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use waiting::Waiting;

mod asking;
mod handing;
mod lines;
mod rows;
mod sending;
mod sends;
mod shown;
mod text;
mod waiting;

pub(super) use asking::messages_of;
pub(super) use handing::{
    HandOver, Letter, Open, Plan, briefs, none_waits, of_plan, plans_that_wait,
};

/// The commands and queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Reviews {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    files: Files,
    changes: Changes,
    previews: Previews,
    agents: Agents,
    chat: Chat,
    waiting: Waiting,
}

impl Reviews {
    pub(crate) fn new(
        database: Database,
        files: Files,
        changes: Changes,
        previews: Previews,
        agents: Agents,
        chat: Chat,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                files,
                changes,
                previews,
                agents,
                chat,
                waiting: Waiting::default(),
            }),
        }
    }

    /// Clear up after an engine that ended while somebody was writing, or while
    /// something waited to be sent. Whoever starts one waits for this, and gets
    /// their comments in any case. It has to come before the coding runs that never
    /// started are taken back: what was to go there refers to them.
    pub(crate) async fn recover(&self) {
        self.give_back().await;
        let done = self.write(|tx| Ok(rows::purge_replaced(tx, None)?)).await;
        if let Err(err) = done {
            tracing::warn!(code = err.code(), "older texts of comments are still there");
        }
    }

    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, WorkspaceError> + Send + 'static,
    ) -> Result<Committed<T>, WorkspaceError> {
        let job = move |store: &Store| store.write(job);
        self.inner.database.run(job).await
    }

    /// Everything about one folder. It looks at the files, so it can say which
    /// lines have changed. Changes nothing.
    pub async fn list(&self, params: ListReview) -> Result<Versioned<ReviewList>, WorkspaceError> {
        let folder = params.workspace_id.clone();
        let job = move |store: &Store| {
            store.read(|r| {
                let folder = rows::folder(r, &folder)?;
                versioned(r, rows::list(r, &folder)?)
            })
        };
        let mut found = self.inner.database.run(job).await?;
        self.look_at_lines(&params.workspace_id, &mut found.value.comments)
            .await;
        Ok(found)
    }

    /// Store a comment. The folder can be in any state but forgotten: what somebody
    /// has written is kept, whatever is going on there.
    pub async fn add(
        &self,
        _origin: &AppOrigin,
        params: AddReviewComment,
    ) -> Result<Versioned<ReviewComment>, WorkspaceError> {
        let body = body(params.body)?;
        let client = client_id(&params.client_id)?;
        let place = checked(params.place)?;
        let is_secret = may_hold_secrets(&place.path)
            || place.old_path.as_deref().is_some_and(may_hold_secrets);
        let quote = params.quote.map(|it| quote(&place, &it)).transpose()?;
        let done = self.write(move |tx| {
            if let Some(there) = rows::with_client_id(tx, &params.client_id)? {
                // Its answer was lost, and the text of it was not.
                return versioned(tx, there);
            }
            let folder = rows::folder(tx, &params.workspace_id)?;
            let new = rows::NewComment {
                folder: &folder,
                client,
                place: &place,
                // Not stored, not even for the user themselves.
                quote: quote.filter(|_| !is_secret),
                body,
            };
            let id = rows::add(tx, new)?;
            rows::check_room(tx, &folder.id)?;
            versioned(tx, rows::find(tx, id.as_str())?)
        });
        Ok(done.await?.value)
    }

    /// Change what a draft says. One that was sent stays as somebody has got it.
    pub async fn update(
        &self,
        _origin: &AppOrigin,
        params: UpdateReviewComment,
    ) -> Result<Versioned<ReviewComment>, WorkspaceError> {
        let body = body(params.body)?;
        let done = self.write(move |tx| {
            let now = rows::find(tx, &params.id)?;
            check_free(&now)?;
            match now.state {
                ReviewState::Draft | ReviewState::Queued => {}
                ReviewState::Sent | ReviewState::Answered => {
                    return Err(refused(
                        "comment_sent",
                        "this comment was sent, so it cannot be changed; add another one",
                    ));
                }
                ReviewState::Done => {
                    return Err(refused(
                        "comment_done",
                        "this comment is done, so it cannot be changed; add another one",
                    ));
                }
            }
            if now.revision != params.revision {
                return Err(refused(
                    "comment_changed",
                    "this comment was changed somewhere else; look at it again",
                ));
            }
            let id = Id::parse(&now.id)?;
            let grows = body.len() > now.body.len();
            rows::update(tx, &id, &now, body)?;
            if grows {
                rows::check_room(tx, &rows::folder_of(tx, &id)?)?;
            }
            if !params.writing {
                rows::purge_replaced(tx, Some(&id))?;
            }
            versioned(tx, rows::find(tx, &params.id)?)
        });
        Ok(done.await?.value)
    }

    /// The user says that a comment is done, or takes that back.
    pub async fn mark_done(
        &self,
        _origin: &AppOrigin,
        params: MarkReviewDone,
    ) -> Result<Versioned<ReviewComment>, WorkspaceError> {
        let done = self.write(move |tx| {
            let now = rows::find(tx, &params.id)?;
            check_free(&now)?;
            if params.done != (now.state == ReviewState::Done) {
                let id = Id::parse(&now.id)?;
                rows::mark_done(tx, &id, &now, params.done)?;
                if !params.done {
                    rows::check_room(tx, &rows::folder_of(tx, &id)?)?;
                }
            }
            versioned(tx, rows::find(tx, &params.id)?)
        });
        Ok(done.await?.value)
    }

    /// Delete a comment for good, with everything it ever said and with every text
    /// that it was sent in. Whoever got that text still has it. A message to agents
    /// stays in its thread, and the answer says in which.
    pub async fn delete(
        &self,
        _origin: &AppOrigin,
        params: ById,
    ) -> Result<Versioned<ReviewPurge>, WorkspaceError> {
        let done = self.write(move |tx| {
            let now = rows::find(tx, &params.id)?;
            check_free(&now)?;
            let id = Id::parse(&now.id)?;
            // Nobody knows any more where it went once it is gone.
            let threads = asking::threads_with(tx, &id)?;
            rows::delete(tx, &id)?;
            versioned(tx, threads)
        });
        let done = done.await?;
        let TextPurge {
            finished,
            blocked_by,
        } = purge_outcome(done.purge);
        let Versioned { seq, value } = done.value;
        Ok(Versioned {
            seq,
            value: ReviewPurge {
                finished,
                blocked_by,
                threads: value,
            },
        })
    }
}

/// One that is on its way stays as the user has seen it.
fn check_free(comment: &ReviewComment) -> Result<(), WorkspaceError> {
    if comment.state == ReviewState::Queued {
        return Err(refused(
            "comment_queued",
            "this comment waits to be sent; cancel that first",
        ));
    }
    Ok(())
}

fn body(text: String) -> Result<String, WorkspaceError> {
    let text = long("body", text, ReviewLimits::BODY)?;
    text.filter(|it| !it.trim().is_empty())
        .ok_or_else(|| refused("comment_empty", "body: there has to be one"))
}

fn client_id(text: &str) -> Result<Value, WorkspaceError> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    let fits = (1..=ReviewLimits::CLIENT_ID).contains(&text.len()) && text.bytes().all(allowed);
    let value = Value::token(text).ok().filter(|_| fits);
    // The log does not take one that looks like the hash of a text.
    value.ok_or_else(|| {
        refused(
            "client_id_invalid",
            "client_id: letters, digits and dashes, and not a hash",
        )
    })
}

fn checked(place: ReviewPlace) -> Result<ReviewPlace, WorkspaceError> {
    check_path(&place.path)?;
    place.old_path.as_deref().map_or(Ok(()), check_path)?;
    let (first, last) = (place.start_line, place.end_line);
    if first == 0 || last < first || last - first >= ReviewLimits::LINES {
        return Err(refused(
            "lines_out_of_range",
            "place: a comment is about 1 to 200 lines that follow each other",
        ));
    }
    Ok(place)
}

/// The lines as they are kept. One can be as long as its file, and nobody sees all
/// of it.
fn quote(place: &ReviewPlace, text: &str) -> Result<String, WorkspaceError> {
    let lines: Vec<_> = text.split('\n').map(cut).collect();
    if lines.len() != (place.end_line - place.start_line + 1) as usize {
        return Err(refused(
            "quote_has_other_lines",
            "quote: has to have as many lines as the comment is about",
        ));
    }
    Ok(lines.join("\n"))
}

/// The part of a line that is kept, and compared.
fn cut(line: &str) -> &str {
    let end = line.char_indices().nth(ReviewLimits::LINE);
    end.map_or(line, |(at, _)| &line[..at])
}

fn refused(code: &'static str, message: &'static str) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

/// Everything the app can ask this service for. Each takes an origin, which only a
/// request of the app has: neither an agent nor a tool has a way here.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, service: &Reviews) {
    let mut on = Methods { registry, service: service.clone() };
    on.add("review.list", |it, _, p: ListReview| async move { it.list(p).await });
    on.add("review.add", |it, origin, p: AddReviewComment| async move { it.add(&origin, p).await });
    on.add("review.update", |it, origin, p: UpdateReviewComment| async move { it.update(&origin, p).await });
    on.add("review.mark_done", |it, origin, p: MarkReviewDone| async move { it.mark_done(&origin, p).await });
    on.add("review.delete", |it, origin, p: ById| async move { it.delete(&origin, p).await });
    on.add("review.preview", |it, origin, p: PreviewReview| async move { it.preview(origin, p).await });
    on.add("review.send", |it, origin, p: SendReview| async move { it.send(origin, p).await });
    on.add("review.send_now", |it, origin, p: SendReviewNow| async move { it.send_now(origin, p).await });
    on.add("review.copied", |it, origin, p: ReviewCopied| async move { it.copied(&origin, p).await });
    on.add("review.cancel", |it, origin, p: ById| async move { it.cancel(&origin, p).await });
}

/// What the compiler must refuse. What a user has written comes from the app, so
/// all of these take an origin, which only a request of the app has. This compiles:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::review::Reviews;
/// use goober_protocol::review::{AddReviewComment, MarkReviewDone};
///
/// async fn add(it: &Reviews, origin: &AppOrigin, params: AddReviewComment) {
///     let _ = it.add(origin, params).await;
/// }
/// async fn done(it: &Reviews, origin: &AppOrigin, params: MarkReviewDone) {
///     let _ = it.mark_done(origin, params).await;
/// }
/// ```
///
/// and these, for somebody without one, do not:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::review::Reviews;
/// use goober_protocol::review::AddReviewComment;
///
/// async fn add(it: &Reviews, params: AddReviewComment) {
///     let _ = it.add(params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::review::Reviews;
/// use goober_protocol::review::MarkReviewDone;
///
/// async fn done(it: &Reviews, params: MarkReviewDone) {
///     let _ = it.mark_done(params).await;
/// }
/// ```
///
/// What sends something takes the origin over, so one click is one send. This
/// compiles:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::review::Reviews;
/// use goober_protocol::review::{SendReview, SendReviewNow};
///
/// async fn send(it: &Reviews, origin: AppOrigin, params: SendReview) {
///     let _ = it.send(origin, params).await;
/// }
/// async fn now(it: &Reviews, origin: AppOrigin, params: SendReviewNow) {
///     let _ = it.send_now(origin, params).await;
/// }
/// ```
///
/// and these do not, without one and with one that is used twice:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::review::Reviews;
/// use goober_protocol::review::SendReview;
///
/// async fn send(it: &Reviews, params: SendReview) {
///     let _ = it.send(params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::review::Reviews;
/// use goober_protocol::review::SendReviewNow;
///
/// async fn now(it: &Reviews, params: SendReviewNow) {
///     let _ = it.send_now(params).await;
/// }
/// ```
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::review::Reviews;
/// use goober_protocol::review::SendReview;
///
/// async fn twice(it: &Reviews, origin: AppOrigin, one: SendReview, two: SendReview) {
///     let _ = it.send(origin, one).await;
///     let _ = it.send(origin, two).await;
/// }
/// ```
#[cfg(doctest)]
pub mod review_origin {}

struct Methods<'a> {
    registry: &'a mut Registry,
    service: Reviews,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Reviews, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let service = self.service.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(service.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

/// How it stands with the lines of a comment, before anybody has looked.
const NOT_LOOKED: ReviewLines = ReviewLines::Unknown;
