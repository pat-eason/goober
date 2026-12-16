//! Putting right what an engine left that did not get to finish.
//!
//! A reply that was being written keeps what was stored of it and is marked
//! `interrupted`. Its burst is over. What the request cost is not known, so the
//! most it can have cost stays in the books. Messages that were waiting go on
//! waiting: nothing is sent because the engine starts.

use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, WriteTx};

use super::Chat;
use super::history::Place;
use super::runner::ended;
use super::turn::{ENGINE_STOPPED, PART};

impl Chat {
    /// For the engine to call once, before it serves anybody.
    pub(crate) async fn recover(&self) -> Result<(), StoreError> {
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
            "SELECT id, session_id FROM message WHERE {here} AND state = 'streaming'
             ORDER BY created_seq"
        ),
        (session, thread),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (reply, session) in replies {
        let (reply, session) = (Id::parse(&reply)?, Id::parse(&session)?);
        let parts = tx.query(
            "SELECT c.body FROM events AS e JOIN content AS c ON c.created_seq = e.seq
             WHERE e.entity_type = 'message' AND e.entity_id = ?1 AND e.kind = ?2
             ORDER BY e.seq",
            (reply.as_str(), PART),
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
                .data("session_id", &session)
                .data("code", ENGINE_STOPPED)
                .row(RowChange::update("message", [("id", (&reply).into())], set)),
        )?;
    }

    let bursts = tx.query(
        &format!(
            "SELECT id, session_id FROM burst WHERE {here} AND state IN ('running', 'waiting')
             ORDER BY created_seq"
        ),
        (session, thread),
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    for (burst, session) in &bursts {
        let (burst, session) = (Id::parse(burst)?, Id::parse(session)?);
        tx.append(ended(
            &burst,
            &session,
            "burst.interrupted",
            "interrupted",
            Actor::System,
            None,
        ))?;
    }
    Ok(bursts.len())
}
