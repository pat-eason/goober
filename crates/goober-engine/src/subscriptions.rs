//! Delivering events to the clients that follow them.
//!
//! There is no queue of events. The log is the queue: a subscription is a place
//! in it, and the task that writes to the client's socket reads the next page
//! from that place whenever the socket has taken the last one. Catching up and
//! following new events are the same loop, so there is no moment at which one
//! hands over to the other, and nothing to lose or repeat there.
//!
//! Whoever commits an event only raises a number that this loop watches. What
//! a slow client costs is one page in memory, and its own lateness.
//!
//! A page is read in a read transaction of its own, which ends before the page
//! is sent. So a client that takes an hour over the log does not keep the
//! store from cleaning its files.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use goober_protocol::events::{Event, Push};
use goober_protocol::frame::{FrameError, FrameKind, encode};
use goober_protocol::message::{ErrorBody, ErrorCode};
use goober_store::{EventRecord, StoreError, params};
use serde_json::Value;
use tokio::sync::Notify;

use crate::connection::AppOrigin;
use crate::database::Database;

/// How many events, committed since a client subscribed, may wait for it. The
/// same number of live messages may.
const MAX_WAITING: usize = 4_096;

/// Live messages have to be kept in memory, so their size counts too.
const MAX_WAITING_BYTES: usize = 4 * 1024 * 1024;

/// What is read from the log and written to a socket at once. One event that
/// is larger goes alone.
const PAGE_EVENTS: usize = 256;
const PAGE_BYTES: usize = 256 * 1024;

/// Wait before reading again when all readers are busy or a purge ended this
/// one.
const READ_RETRY: Duration = Duration::from_millis(50);

/// Who follows the event log. Copies are the same list.
#[derive(Clone)]
pub struct Subscriptions {
    database: Database,
    /// Every open control connection, subscribed or not.
    connections: Arc<Mutex<HashMap<u64, Arc<Outlet>>>>,
}

impl Subscriptions {
    pub(crate) fn new(database: Database) -> Self {
        Self {
            database,
            connections: Arc::default(),
        }
    }

    /// Send the connection that `origin` came in on every event after
    /// `since_seq`, starting right after the answer to this request. Returns
    /// the last event there is.
    pub async fn subscribe(&self, origin: &AppOrigin, since_seq: u64) -> Result<i64, ErrorBody> {
        let since = i64::try_from(since_seq).unwrap_or(i64::MAX);
        let mut newest = self.database.committed();
        if since > newest {
            newest = self.database.look_up_committed().await.map_err(|err| {
                tracing::error!(%err, "could not read the event log");
                ErrorBody::new(ErrorCode::Internal, "the event log cannot be read")
            })?;
        }
        if since > newest {
            return Err(ErrorBody::new(
                "since_seq_ahead",
                "there is no such event yet; fetch the state again",
            ));
        }
        let outlet = self.outlet(origin)?;
        let mut state = outlet.lock();
        if state.subscription.is_some() {
            return Err(ErrorBody::new(
                "already_subscribed",
                "this connection has a subscription; end it first",
            ));
        }
        state.last_id += 1;
        state.subscription = Some(Subscription {
            id: state.last_id,
            answering: Some(origin.request()),
            cursor: since,
            joined: newest,
            live: VecDeque::new(),
            live_bytes: 0,
            overflowed: false,
        });
        Ok(newest)
    }

    /// Send the connection nothing more. Its answer is the last it hears of the
    /// subscription. Not an error without one: the engine may just have ended
    /// it with `resync_required`.
    pub fn unsubscribe(&self, origin: &AppOrigin) -> Result<(), ErrorBody> {
        self.outlet(origin)?.lock().subscription = None;
        Ok(())
    }

    /// Send something that is not in the log to everybody who is subscribed at
    /// this moment. Never waits.
    ///
    /// It arrives after every event that was committed before this call and
    /// before every later one, so it can refer to them. A client that is too
    /// slow for it has to fetch the state again, as with events.
    pub fn live(&self, kind: &str, payload: Value) -> Result<(), FrameError> {
        self.live_to(|_| true, kind, payload)
    }

    /// The same for some of them. `to` is asked for each connection.
    pub(crate) fn live_to(
        &self,
        to: impl Fn(u64) -> bool,
        kind: &str,
        payload: Value,
    ) -> Result<(), FrameError> {
        let frame: Arc<[u8]> = push_frame(&Push::Live {
            kind: kind.to_owned(),
            payload,
        })?
        .into();
        let after = self.database.committed();
        let connections = lock(&self.connections);
        for (_, outlet) in connections.iter().filter(|(id, _)| to(**id)) {
            if let Some(subscription) = &mut outlet.lock().subscription {
                subscription.push(after, Arc::clone(&frame));
                outlet.changed.notify_one();
            }
        }
        Ok(())
    }

    /// Whether the connection that `origin` came in on gets live messages now.
    pub(crate) fn is_subscribed(&self, origin: &AppOrigin) -> Result<bool, ErrorBody> {
        Ok(self.outlet(origin)?.lock().subscription.is_some())
    }

    /// Have something done when the connection that `origin` came in on has
    /// ended, and all of its requests with it. It must not wait.
    pub(crate) fn at_end(
        &self,
        origin: &AppOrigin,
        job: impl FnOnce() + Send + 'static,
    ) -> Result<(), ErrorBody> {
        self.outlet(origin)?.lock().at_end.push(Box::new(job));
        Ok(())
    }

    /// Enter a connection, which can subscribe until the result is dropped.
    pub(crate) fn connect(&self, connection: u64) -> Feed {
        let outlet = Arc::<Outlet>::default();
        lock(&self.connections).insert(connection, Arc::clone(&outlet));
        Feed {
            subscriptions: self.clone(),
            connection,
            outlet,
        }
    }

    fn outlet(&self, origin: &AppOrigin) -> Result<Arc<Outlet>, ErrorBody> {
        let connections = lock(&self.connections);
        // A connection outlives the requests it started.
        connections
            .get(&origin.connection())
            .cloned()
            .ok_or_else(|| ErrorBody::new(ErrorCode::Internal, "the connection has ended"))
    }
}

/// What the rest of the engine and the task that writes to a client share.
#[derive(Default)]
struct Outlet {
    state: Mutex<State>,
    /// Wakes that task. New events do so by themselves.
    changed: Notify,
}

impl Outlet {
    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }
}

#[derive(Default)]
struct State {
    subscription: Option<Subscription>,
    last_id: u64,
    /// See [`Subscriptions::at_end`].
    at_end: Vec<Box<dyn FnOnce() + Send>>,
}

struct Subscription {
    /// Tells this one from a later one of the same connection.
    id: u64,
    /// The request that asked for it, until it has been answered.
    answering: Option<u64>,
    /// The last event that was handed over for sending.
    cursor: i64,
    /// The last event there was when the client subscribed. Those up to here
    /// are history, and the client may take its time over them.
    joined: i64,
    live: VecDeque<Live>,
    live_bytes: usize,
    /// A live message had to be dropped.
    overflowed: bool,
}

struct Live {
    /// The last event that was committed before it.
    after: i64,
    frame: Arc<[u8]>,
}

/// What to do next for one client.
enum Step {
    Wait,
    Send(Vec<u8>),
    /// Read up to `limit` events after `after`, for subscription `id`.
    Read {
        id: u64,
        after: i64,
        limit: usize,
    },
}

impl State {
    fn step(&mut self, committed: i64) -> Step {
        let Some(subscription) = &mut self.subscription else {
            return Step::Wait;
        };
        if subscription.answering.is_some() {
            return Step::Wait;
        }
        if subscription.overflowed || subscription.waiting(committed) > MAX_WAITING {
            return Step::Send(self.resync());
        }
        let live = subscription.take_live();
        if !live.is_empty() {
            return Step::Send(live);
        }
        // Up to the next live message, which comes between two events.
        let until = subscription.live.front().map_or(committed, |it| it.after);
        match usize::try_from(until - subscription.cursor) {
            Ok(left) if left > 0 => Step::Read {
                id: subscription.id,
                after: subscription.cursor,
                limit: left.min(PAGE_EVENTS),
            },
            _ => Step::Wait,
        }
    }

    /// Turn the events that were read for subscription `id` into frames. `None`
    /// when that one has ended meanwhile.
    fn page(&mut self, id: u64, events: Vec<EventRecord>) -> Option<Vec<u8>> {
        let subscription = self.subscription.as_mut().filter(|it| it.id == id)?;
        let mut frames = Vec::new();
        for event in events {
            let seq = event.seq;
            let Ok(frame) = push_frame(&Push::Event(to_wire(event))) else {
                break;
            };
            frames.extend(frame);
            subscription.cursor = seq;
        }
        if frames.is_empty() {
            // The next event does not fit in a frame, or it is not where the
            // writer said it is. The client can still get past it.
            tracing::error!(after = subscription.cursor, "an event cannot be sent");
            return Some(self.resync());
        }
        Some(frames)
    }

    /// End the subscription. Nothing follows the frame this returns.
    fn resync(&mut self) -> Vec<u8> {
        self.subscription = None;
        // A few fixed bytes always fit.
        push_frame(&Push::ResyncRequired).unwrap_or_default()
    }
}

impl Subscription {
    /// Events committed since the client subscribed that it does not have yet.
    fn waiting(&self, committed: i64) -> usize {
        usize::try_from(committed - self.cursor.max(self.joined)).unwrap_or(0)
    }

    fn push(&mut self, after: i64, frame: Arc<[u8]>) {
        self.live_bytes += frame.len();
        if self.live.len() == MAX_WAITING || self.live_bytes > MAX_WAITING_BYTES {
            self.overflowed = true;
            self.live = VecDeque::new();
            self.live_bytes = 0;
        }
        if !self.overflowed {
            self.live.push_back(Live { after, frame });
        }
    }

    /// The live messages whose turn it is.
    fn take_live(&mut self) -> Vec<u8> {
        let mut frames = Vec::new();
        while let Some(live) = self.live.front()
            && live.after <= self.cursor
            && (frames.is_empty() || frames.len() + live.frame.len() <= PAGE_BYTES)
        {
            frames.extend_from_slice(&live.frame);
            self.live_bytes -= live.frame.len();
            self.live.pop_front();
        }
        frames
    }
}

/// One connection's place in [`Subscriptions`].
pub(crate) struct Feed {
    subscriptions: Subscriptions,
    connection: u64,
    outlet: Arc<Outlet>,
}

impl Feed {
    /// The next frames to write, once there are some. They count as sent.
    pub(crate) async fn next(&self) -> Vec<u8> {
        let database = &self.subscriptions.database;
        let mut committed = database.watch();
        loop {
            let newest = *committed.borrow_and_update();
            let step = self.outlet.lock().step(newest);
            let (id, after, limit) = match step {
                Step::Send(frames) => return frames,
                Step::Read { id, after, limit } => (id, after, limit),
                Step::Wait => {
                    tokio::select! {
                        // Fails only without a database, which this one has.
                        _ = committed.changed() => {}
                        () = self.outlet.changed.notified() => {}
                    }
                    continue;
                }
            };
            let frames = match read_page(database, after, limit).await {
                Ok(events) => self.outlet.lock().page(id, events),
                Err(StoreError::ReadersBusy | StoreError::ReadExpired) => {
                    tokio::time::sleep(READ_RETRY).await;
                    None
                }
                Err(err) => {
                    tracing::error!(connection = self.connection, %err, "could not read events");
                    let mut state = self.outlet.lock();
                    let current = state.subscription.as_ref().is_some_and(|it| it.id == id);
                    current.then(|| state.resync())
                }
            };
            if let Some(frames) = frames {
                return frames;
            }
        }
    }

    /// The answer to `request` is on its way to the client. If that request was
    /// a subscription, its events may follow.
    pub(crate) fn answered(&self, request: u64) {
        if let Some(subscription) = &mut self.outlet.lock().subscription
            && subscription.answering == Some(request)
        {
            subscription.answering = None;
            self.outlet.changed.notify_one();
        }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        // In this order, so that nothing is added after these are taken.
        lock(&self.subscriptions.connections).remove(&self.connection);
        let jobs = std::mem::take(&mut self.outlet.lock().at_end);
        for job in jobs {
            job();
        }
    }
}

/// At least one event, if there is one, and no more than fit a page.
async fn read_page(
    database: &Database,
    after: i64,
    limit: usize,
) -> Result<Vec<EventRecord>, StoreError> {
    database
        .run(move |store| {
            store.read(|r| {
                // Sizes first: the log also keeps what an event did to each
                // table, which can be large and is not sent.
                let fit = r.query(
                    "SELECT count(*) FROM (
                       SELECT sum(octet_length(payload)) OVER (ORDER BY seq) AS total
                       FROM (SELECT seq, payload FROM events
                             WHERE seq > ?1 ORDER BY seq LIMIT ?2))
                     WHERE total <= ?3",
                    params![after, limit as i64, PAGE_BYTES as i64],
                    |row| row.get::<_, i64>(0),
                )?;
                let fit = fit.first().map_or(0, |fit| *fit as usize);
                r.events_since(after, fit.max(1))
            })
        })
        .await
}

fn to_wire(event: EventRecord) -> Event {
    Event {
        // Numbers start at 1.
        seq: event.seq.unsigned_abs(),
        ts: event.ts,
        actor: event.actor,
        kind: event.kind,
        entity_type: event.entity_type,
        entity_id: event.entity_id,
        data: event.data.into_iter().collect(),
    }
}

fn push_frame(push: &Push) -> Result<Vec<u8>, FrameError> {
    // Serializing these types into memory cannot fail.
    let json = serde_json::to_vec(push).unwrap_or_default();
    encode(FrameKind::Control, &[&json])
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_connection_that_has_ended_is_forgotten() {
        let all = Subscriptions::new(Database::closed());
        let feeds: Vec<_> = (0..3).map(|connection| all.connect(connection)).collect();
        assert_eq!(lock(&all.connections).len(), 3);
        drop(feeds);
        assert!(lock(&all.connections).is_empty());
    }
}
