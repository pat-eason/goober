//! A plan for a coding tool that is open already.
//!
//! It goes the way of everything that is sent here. It is stored first, then the
//! program of the run is ended, and its conversation goes on with the text as the one
//! argument: now, or when the run has finished. Until then the user can take it back.
//!
//! The handoffs know what a plan says and what is written down of it: see [`Plan`].
//! What is known here is to whom it goes, and when. The two are always written down in
//! one transaction, so no task was asked for in a text that nobody got.
//!
//! **To which run.** [`Reviews::open_in`] names one for the user to see, and
//! [`Reviews::hand_over`] sends to that one and no other. It is of the tool that they
//! have chosen, in this project, and works in exactly this folder. Of several it is the
//! one that can take a text now, and of those the one that was used last. When one is at
//! work in the folder it is that one or none, because only one can be.
//!
//! **What was deleted does not go.** A text that waits is a copy of tasks, decisions and
//! documents, and the user's own words in it can repeat what was said. If one of the first
//! is deleted for good, the send comes back: [`gone`]. So it does when the session of the
//! plan is deleted, or something that those words can repeat: that deletion takes the text
//! with it, see [`plans_that_wait`]. The transaction in which it would go looks for all of
//! this as well, so nothing slips between the two.

use std::sync::Arc;

use goober_protocol::agents::CodingRun;
use goober_protocol::review::{
    ReviewByHand, ReviewHow, ReviewReason, ReviewSend, ReviewSendState, ReviewSource, ReviewVia,
};
use goober_store::{ContentId, ContentKind, Id, StoreError, WriteTx};

use crate::connection::AppOrigin;
use crate::services::agents::to_its_end;
use crate::services::workspace::{Rows, WorkspaceError};

use super::sends::{self, NewSend};
use super::shown::{Does, Seen};
use super::{Reviews, refused, rows};

/// For SQL: what the user wrote for each run, when it was started and with each plan that
/// was sent to it later. Those have a `send_id`, and the session whose plan it was.
macro_rules! briefs {
    () => {
        "(SELECT id AS run_id, NULL AS send_id, session_id, thread_id, brief_content_id,
            created_seq FROM coding_run
          UNION ALL SELECT run_id, id, plan_session_id, plan_thread_id, brief_content_id,
            created_seq FROM review_send WHERE source = 'handoff')"
    };
}
pub(in crate::services) use briefs;

/// What the user hands off, and what is written down of it.
pub(in crate::services) trait Plan: Send + Sync + 'static {
    /// The text, when everything in it still is what the user was shown. An error
    /// undoes the transaction, and nothing is sent.
    fn check(&self, tx: &mut WriteTx<'_>) -> Result<Letter, WorkspaceError>;

    /// Write down what is in it, once the send is there.
    fn enter(&self, tx: &mut WriteTx<'_>, send: &Id) -> Result<(), WorkspaceError>;
}

pub(in crate::services) struct Letter {
    /// Before anything is written out for the tool.
    pub(in crate::services) raw: String,
    /// What the tool gets, to the letter.
    pub(in crate::services) text: String,
}

/// A run that a plan can be for.
pub(in crate::services) struct Open {
    pub(in crate::services) run: CodingRun,
    /// There are others, so it needs a name.
    pub(in crate::services) is_one_of_several: bool,
    does: Does,
    seen: Seen,
}

impl Open {
    pub(in crate::services) fn how(&self) -> ReviewHow {
        self.does.how
    }

    /// Why it would wait longer than until the end of a turn, or what the user should
    /// know of it.
    pub(in crate::services) fn reason(&self) -> Option<String> {
        self.does.reason.map(|it| sends::word(it).to_owned())
    }

    /// Why Goober can't give it anything.
    pub(in crate::services) fn by_hand(&self) -> Option<ReviewByHand> {
        self.does.by_hand
    }

    /// Nothing was said in it yet.
    pub(in crate::services) fn is_empty(&self) -> bool {
        self.seen.is_empty
    }

    /// Whether a click can send something to it. Nothing goes over a question of the
    /// tool or an error, which the user has to see first.
    pub(in crate::services) fn can_be_given(&self) -> bool {
        let is_in_the_way = [ReviewReason::NeedsYou, ReviewReason::Errored];
        let is_in_the_way = self
            .does
            .reason
            .is_some_and(|it| is_in_the_way.contains(&it));
        matches!(self.does.how, ReviewHow::Now | ReviewHow::Waits) && !is_in_the_way
    }
}

/// A run that the user was shown, as it stands at the click.
pub(in crate::services) struct Shown {
    run: Id,
    does: Does,
    /// What they knew of it when they clicked. If it was broken off or has ended since,
    /// the text waits until they say it again.
    seen: Seen,
}

/// Everything that it takes to send a plan.
pub(in crate::services) struct HandOver {
    /// The id of the folder.
    pub(in crate::services) folder: String,
    /// The session whose plan it is, and the thread that it came from.
    pub(in crate::services) session: Id,
    pub(in crate::services) thread: Option<Id>,
    /// What the user has written of it, so that they have it again if it does not go.
    pub(in crate::services) brief: Option<String>,
    /// From [`Reviews::look_again`].
    pub(in crate::services) to: Shown,
    pub(in crate::services) plan: Arc<dyn Plan>,
    pub(in crate::services) size: (u16, u16),
}

impl Reviews {
    /// The run that a plan for this tool in this folder could go to. None when none is
    /// open, and when another tool or one in another part of the folder is at work.
    pub(in crate::services) async fn open_in(
        &self,
        project: &str,
        folder: &str,
        tool: &str,
        at_work: Option<&CodingRun>,
    ) -> Result<Option<Open>, WorkspaceError> {
        let agents = &self.inner.agents;
        let runs = agents.open_in(project, folder, tool).await?;
        let is_one_of_several = runs.len() > 1;
        let mut last = None;
        for id in runs {
            if at_work.is_some_and(|it| it.id != id) {
                continue;
            }
            let open = self.open(&id, is_one_of_several).await?;
            match open.does.how {
                // It has ended in the meantime.
                ReviewHow::Resumes | ReviewHow::Starts | ReviewHow::Asks => {}
                ReviewHow::Now => return Ok(Some(open)),
                ReviewHow::Waits | ReviewHow::ByHand => last = last.or(Some(open)),
            }
        }
        Ok(last)
    }

    async fn open(&self, run: &str, is_one_of_several: bool) -> Result<Open, WorkspaceError> {
        let stands = self.inner.agents.stands(run).await?;
        Ok(Open {
            does: Does::of(stands.takes),
            seen: Seen {
                seq: stands.seq,
                conversation: stands.conversation,
                is_empty: stands.is_empty,
            },
            run: stands.run,
            is_one_of_several,
        })
    }

    /// Look at the run once more that the user was shown. None when it is not what they
    /// have seen: they were not offered to send anything to it, it is in another
    /// conversation, or something is in the way now. That it has begun something or
    /// finished it since then only says when the text goes.
    pub(in crate::services) async fn look_again(
        &self,
        open: &Open,
    ) -> Result<Option<Shown>, WorkspaceError> {
        let now = self.open(&open.run.id, open.is_one_of_several).await?;
        let then = open.seen.conversation.clone();
        let is_there = then.is_none() || then == now.seen.conversation;
        if !(open.can_be_given() && now.can_be_given() && is_there) {
            return Ok(None);
        }
        Ok(Some(Shown {
            run: Id::parse(&open.run.id)?,
            does: now.does,
            seen: Seen {
                seq: open.seen.seq,
                conversation: then,
                is_empty: open.seen.is_empty,
            },
        }))
    }

    /// Send a plan to this run, now or when it has finished. It goes to its end also when
    /// the client is gone.
    pub(in crate::services) async fn hand_over(
        &self,
        origin: AppOrigin,
        it: HandOver,
    ) -> Result<ReviewSend, WorkspaceError> {
        let service = self.clone();
        to_its_end(async move { service.hand_over_now(origin, it).await }).await
    }

    async fn hand_over_now(
        &self,
        origin: AppOrigin,
        it: HandOver,
    ) -> Result<ReviewSend, WorkspaceError> {
        let HandOver {
            folder,
            session,
            thread,
            brief,
            to: Shown { run, does, seen },
            plan,
            size,
        } = it;
        let to = run.clone();
        let added = self.write(move |tx| {
            none_waits(tx, &session)?;
            let Letter { raw, text } = plan.check(tx)?;
            let text = tx.text(ContentKind::RENDERED_SEND, text);
            let new = NewSend {
                folder: &rows::folder(tx, &folder)?,
                via: ReviewVia::Argv,
                run: Some(&to),
                session: None,
                thread: None,
                plan: Some((&session, thread.as_ref())),
                comments: &[],
                source: ReviewSource::Handoff,
                note: brief,
                text,
            };
            let send = sends::add(tx, new)?;
            plan.enter(tx, &send)?;
            Ok((send, raw))
        });
        let (send, raw) = added.await?.value;
        self.keep(&send, run.to_string(), raw, size, origin, &seen);
        if let Err(err) = self.send_or_wait(&send, does).await {
            self.not_sent(send).await;
            return Err(err);
        }
        self.read(move |r| sends::find(r, send.as_str())).await
    }
}

/// The plans of this session that went to a run that was open, wait for one or came back,
/// the last one first. Those that wait have their text with them.
pub(in crate::services) fn of_plan(
    db: &impl Rows,
    session: &Id,
) -> Result<Vec<(ReviewSend, Option<String>)>, StoreError> {
    let sql = format!(
        "{} WHERE s.plan_session_id = ?1 AND s.state <> 'cancelled' ORDER BY s.created_seq DESC",
        rows::SENDS
    );
    let sends = db.rows(&sql, [session.as_str()], rows::send)?;
    let sends = sends.into_iter().map(|send| {
        let text = match send.state {
            ReviewSendState::Queued => sends::text(db, &Id::parse(&send.id)?)?,
            _ => None,
        };
        Ok((send, text))
    });
    sends.collect()
}

/// That no text from the plan of this session waits. One at a time, so that the page of
/// the plan can say what becomes of it. Nothing is started with that plan meanwhile
/// either: it would be built twice.
pub(in crate::services) fn none_waits(db: &impl Rows, session: &Id) -> Result<(), WorkspaceError> {
    let waits = db.one(
        "SELECT 1 FROM review_send WHERE plan_session_id = ?1 AND state = 'queued'",
        [session.as_str()],
        |_| Ok(()),
    )?;
    match waits {
        None => Ok(()),
        Some(()) => Err(refused(
            "handoff_waits",
            "a text from this plan waits for a coding tool already; take that one back first",
        )),
    }
}

/// What is to be deleted with a session, or with something else that was said: the text of
/// each plan of that session which no run has got yet, and the user's own words in it. And
/// the same of the sends that are `listed`, because those words can repeat what is deleted.
/// Each text comes with its send, which [`gone`] finds after that.
///
/// One whose program is just being started counts too. It can still come to nothing, and
/// then it would wait again.
pub(in crate::services) fn plans_that_wait(
    db: &impl Rows,
    session: Option<&Id>,
    listed: &[String],
) -> Result<Vec<(String, ContentId)>, StoreError> {
    let texts = db.rows(
        "SELECT s.id, t.id FROM review_send AS s
           JOIN content AS whole ON whole.id = s.rendered_content_id
           JOIN content AS t ON t.id IN (s.rendered_content_id, s.brief_content_id)
         WHERE s.source = 'handoff' AND s.state IN ('queued', 'sent')
           AND (s.plan_session_id = ?1 OR s.id IN (SELECT value FROM json_each(?2)))",
        (
            session.map(Id::as_str),
            serde_json::json!(listed).to_string(),
        ),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let texts = texts.into_iter();
    texts
        .map(|(send, text)| Ok((send, ContentId::parse(&text)?)))
        .collect()
}

/// Those that wait although something in them was deleted for good.
pub(super) fn gone(db: &impl Rows) -> Result<Vec<Id>, WorkspaceError> {
    let waiting = db.rows(
        "SELECT id FROM review_send WHERE source = 'handoff' AND state = 'queued'
         ORDER BY created_seq",
        [],
        |row| row.get::<_, String>(0),
    )?;
    let mut gone = Vec::new();
    for send in waiting {
        let send = Id::parse(&send)?;
        if sends::is_deleted(db, &send)? {
            gone.push(send);
        }
    }
    Ok(gone)
}
