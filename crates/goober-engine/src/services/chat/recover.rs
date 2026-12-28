//! Putting right what an engine left that did not get to finish.
//!
//! A reply that was being written keeps what was stored of it and is marked
//! `interrupted`. Its burst is over. What the request cost is not known, so the
//! most it can have cost stays in the books. Messages that were waiting go on
//! waiting: nothing is sent because the engine starts.

use goober_store::{Actor, ContentKind, Id, NewEvent, Row, RowChange, StoreError, WriteTx};

use super::Chat;
use super::history::Place;
use super::runner::ended;
use super::told;
use super::turn::{ENGINE_STOPPED, PART, WENT_ON};

impl Chat {
    /// For the engine to call once, before it serves anybody.
    pub(crate) async fn recover(&self) -> Result<(), StoreError> {
        self.inner.claude_plan.tidy_up().await;
        self.mend(None).await
    }

    /// The same in one place, where nothing is going on at the moment.
    pub(super) async fn mend(&self, place: Option<Place>) -> Result<(), StoreError> {
        let done = self
            .inner
            .database
            .run(move |store| store.write(move |tx| mend(tx, place.as_ref())))
            .await?;
        if done.value > 0 {
            tracing::warn!(bursts = done.value, "closed what was not finished");
        }
        Ok(())
    }
}

fn mend(tx: &mut WriteTx<'_>, place: Option<&Place>) -> Result<usize, StoreError> {
    let session = place.map(|place| place.session.as_str());
    let thread = place.and_then(|place| place.thread.as_ref().map(Id::as_str));
    // Two ways to say it, because only the first one finds its rows through an
    // index, and that is the one that runs before every burst.
    let here = match place {
        Some(_) => "session_id = ?1 AND thread_id IS ?2",
        None => "?1 IS NULL AND ?2 IS NULL",
    };
    let replies = tx.query(
        &format!(
            "SELECT id, session_id, thread_id FROM message WHERE {here} AND state = 'streaming'
             ORDER BY created_seq"
        ),
        (session, thread),
        found,
    )?;
    for (reply, session, thread) in replies {
        let reply = Id::parse(&reply)?;
        let place = Place::stored(&session, thread.as_deref())?;
        // What an agent wrote before it looked at something is not part of it.
        let parts = tx.query(
            "SELECT c.body FROM events AS e JOIN content AS c ON c.created_seq = e.seq
             WHERE e.entity_type = 'message' AND e.entity_id = ?1 AND e.kind = ?2
               AND e.seq > coalesce((SELECT max(b.seq) FROM events AS b
                 WHERE b.entity_type = 'message' AND b.entity_id = ?1 AND b.kind = ?3), 0)
             ORDER BY e.seq",
            (reply.as_str(), PART, WENT_ON),
            |row| row.get::<_, String>(0),
        )?;
        let text = parts.concat();
        let mut set = vec![
            ("state", "interrupted".into()),
            ("end_code", ENGINE_STOPPED.into()),
        ];
        if !text.is_empty() {
            let body = tx.text(ContentKind::MESSAGE, text);
            set.push(("body_content_id", (&body).into()));
        }
        tx.append(
            NewEvent::new(Actor::System, "message.interrupted", "message", &reply)
                .data("session_id", &place.session)
                .data("thread_id", place.thread.as_ref())
                .data("code", ENGINE_STOPPED)
                .row(RowChange::update("message", [("id", (&reply).into())], set)),
        )?;
    }

    let bursts = tx.query(
        &format!(
            "SELECT id, session_id, thread_id FROM burst
             WHERE {here} AND state IN ('running', 'waiting') ORDER BY created_seq"
        ),
        (session, thread),
        found,
    )?;
    for (burst, session, thread) in &bursts {
        tx.append(ended(
            &Id::parse(burst)?,
            &Place::stored(session, thread.as_deref())?,
            "burst.interrupted",
            "interrupted",
            Actor::System,
            None,
        ))?;
    }
    if place.is_none() {
        // Nobody is asked anything for these, so they need not wait.
        told::place_everywhere(tx)?;
    }
    Ok(bursts.len())
}

/// What was not finished, its session and its thread.
fn found(row: &Row<'_>) -> rusqlite::Result<(String, String, Option<String>)> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
}
