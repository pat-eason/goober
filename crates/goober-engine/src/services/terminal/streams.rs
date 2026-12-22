//! What connects the app's two connections, and the views whose output goes
//! over the second one.
//!
//! **Binding.** A control connection asks for a binding and gets a random word.
//! The `Hello` of a stream connection has to repeat it. It is good for one
//! attempt, for thirty seconds, for the process that asked for it, and only
//! while the control connection is open. So a stream connection always belongs
//! to one control connection, and whoever has the engine's token and nothing
//! else gets nothing.
//!
//! **Views.** Output is sent for the views of that control connection and no
//! others. Each view has a task that waits until there are both output and
//! credit, then for its turn to write, and only then takes the output. So
//! what a client does not read stays in the terminal's own queue, which is
//! limited, and a frame is never given up halfway.

use std::collections::HashMap;
use std::future::poll_fn;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use goober_protocol::frame::encode_output;
use goober_protocol::handshake::Token;
use goober_protocol::message::{ErrorBody, ErrorCode};
use goober_protocol::terminal::{StreamBinding, TerminalLimits};
use goober_pty::{Attachment, OutputStream, Received};
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use subtle::{Choice, ConstantTimeEq};
use tokio::io::AsyncWriteExt;
use tokio::net::unix::OwnedWriteHalf;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use crate::auth::new_token;
use crate::services::workspace::WorkspaceError;

/// From handing out a binding to its use.
const BINDING_LIFETIME: Duration = Duration::from_secs(30);

/// Output is held back this long to send fewer, larger frames. The first
/// output after a pause goes out at once.
const COALESCE: Duration = Duration::from_millis(16);

/// Output in one frame.
const FRAME_OUTPUT: usize = 128 * 1024;

/// Snapshots of one client that are being made or sent. Each can take some
/// megabytes until the client has read it.
const SNAPSHOTS_AT_ONCE: usize = 4;

/// Every control connection there is. Copies are the same list.
#[derive(Clone, Default)]
pub(crate) struct Streams(Arc<Mutex<HashMap<u64, Arc<Seat>>>>);

/// What belongs to one control connection.
pub(crate) struct Seat {
    control: u64,
    pid: i32,
    state: Mutex<SeatState>,
    pub(super) snapshots: Arc<Semaphore>,
}

struct SeatState {
    /// To ask whether the client is still there. `None` once the control
    /// connection has ended, so that this copy does not keep it open.
    control: Option<OwnedFd>,
    binding: Option<Binding>,
    wire: Option<Arc<Wire>>,
    last_view: u32,
    views: HashMap<u32, Arc<View>>,
}

struct Binding {
    word: Token,
    until: Instant,
}

impl Streams {
    /// Enter a control connection, whose peer is the process `pid`. `socket` is
    /// a copy of its descriptor. Everything that belongs to it ends when the
    /// result is dropped.
    pub(crate) fn connect(&self, control: u64, pid: i32, socket: OwnedFd) -> Seated {
        let seat = Arc::new(Seat {
            control,
            pid,
            state: Mutex::new(SeatState {
                control: Some(socket),
                binding: None,
                wire: None,
                last_view: 0,
                views: HashMap::new(),
            }),
            snapshots: Arc::new(Semaphore::new(SNAPSHOTS_AT_ONCE)),
        });
        lock(&self.0).insert(control, Arc::clone(&seat));
        Seated {
            streams: self.clone(),
            seat,
        }
    }

    pub(super) fn is_connected(&self, control: u64) -> bool {
        lock(&self.0).contains_key(&control)
    }

    pub(crate) fn seat(&self, control: u64) -> Result<Arc<Seat>, WorkspaceError> {
        // A connection outlives the requests it started.
        let seat = lock(&self.0).get(&control).cloned();
        seat.ok_or_else(|| {
            let ended = ErrorBody::new(ErrorCode::Internal, "the connection has ended");
            WorkspaceError::Refused(ended)
        })
    }

    /// Find the control connection that a stream connection belongs to. `word`
    /// is what its `Hello` said and `pid` the process that said it.
    pub(crate) fn claim(&self, word: Option<&Token>, pid: i32) -> Result<Claim, ErrorBody> {
        self.claim_at(word, pid, Instant::now())
    }

    fn claim_at(&self, word: Option<&Token>, pid: i32, now: Instant) -> Result<Claim, ErrorBody> {
        // The same answer whatever is wrong. The log does not say either: one
        // of these can only be a mistake of the app or somebody trying.
        let refused = || {
            let message = "the binding is missing, wrong, used or too old";
            ErrorBody::new(ErrorCode::StreamNotBound, message)
        };
        let word = word.ok_or_else(refused)?;
        let mut owner = None;
        // Looks at all of them, so that the time it takes says nothing.
        for seat in lock(&self.0).values() {
            let mut state = seat.lock();
            let right = match &state.binding {
                Some(binding) => binding
                    .word
                    .expose()
                    .as_bytes()
                    .ct_eq(word.expose().as_bytes()),
                None => Choice::from(0),
            };
            if right.into() {
                owner = state.binding.take().map(|it| (Arc::clone(seat), it.until));
            }
        }
        match owner {
            Some((seat, until)) if seat.pid == pid && now < until && seat.lock().is_open() => {
                Ok(Claim(seat))
            }
            _ => Err(refused()),
        }
    }
}

impl Seat {
    fn lock(&self) -> MutexGuard<'_, SeatState> {
        lock(&self.state)
    }

    /// A new binding. The one before it is worth nothing any more.
    pub(crate) fn bind(&self) -> io::Result<StreamBinding> {
        let word = new_token()?;
        self.lock().binding = Some(Binding {
            word: word.clone(),
            until: Instant::now() + BINDING_LIFETIME,
        });
        Ok(StreamBinding {
            binding: word,
            expires_in_ms: BINDING_LIFETIME.as_millis() as u64,
        })
    }

    /// Enter view `number`. From here on credit for it counts.
    pub(super) fn open_view(&self, number: u32, credit: u32) -> Result<Arc<View>, WorkspaceError> {
        let mut state = self.lock();
        if state.wire.is_none() {
            return Err(WorkspaceError::refused(
                "no_stream",
                "this connection has no stream connection that output could go to",
            ));
        }
        if number <= state.last_view {
            return Err(WorkspaceError::refused(
                "view_number_used",
                "view: has to be larger than every number used before",
            ));
        }
        if state.views.len() >= TerminalLimits::VIEWS {
            return Err(WorkspaceError::refused(
                "too_many_views",
                "this connection has as many views as it can have; detach one first",
            ));
        }
        state.last_view = number;
        let view = Arc::new(View {
            number,
            state: Mutex::new(ViewState {
                credit: credit.into(),
                output: Output::Coming,
                waiting: None,
            }),
        });
        state.views.insert(number, Arc::clone(&view));
        Ok(view)
    }

    /// Let go of view `number`, if it is there. Its terminal no longer waits
    /// for it.
    pub(super) fn close_view(&self, number: u32) {
        if let Some(view) = self.lock().views.remove(&number) {
            view.detach();
        }
    }

    /// Show `view` what `attachment` has, for as long as it is attached.
    /// `place` is given back once the snapshot was sent. `recorded` becomes true
    /// when the end of the program is in the database, or could not be stored.
    pub(super) fn show(
        self: Arc<Self>,
        view: Arc<View>,
        attachment: Attachment,
        place: OwnedSemaphorePermit,
        recorded: watch::Receiver<bool>,
    ) {
        let Attachment { snapshot, output } = attachment;
        let Some(wire) = self.lock().wire.clone() else {
            return; // It has just ended, and the views with it.
        };
        view.start(output);
        tokio::spawn(async move {
            // It only fails when the client has gone, and then nobody needs to
            // be told.
            let _ = view.send_all(&wire, snapshot.vt, place, recorded).await;
            let mut state = self.lock();
            let current = state.views.get(&view.number);
            if current.is_some_and(|it| Arc::ptr_eq(it, &view)) {
                state.views.remove(&view.number);
            }
            view.detach();
        });
    }

    /// End the stream connection `wire` and all views, if it still has the
    /// place.
    fn cut(&self, wire: &Arc<Wire>) {
        let left = {
            let mut state = self.lock();
            if !state.wire.as_ref().is_some_and(|it| Arc::ptr_eq(it, wire)) {
                return;
            }
            state.leave()
        };
        left.end();
    }
}

impl SeatState {
    /// Whether the client still has its control connection open. The kernel
    /// knows at once when it does not. The engine finds out when it next reads,
    /// and on a busy machine that takes a while.
    fn is_open(&self) -> bool {
        self.control.as_ref().is_some_and(|socket| {
            let mut socket = [PollFd::new(socket.as_fd(), PollFlags::POLLIN)];
            // Anything uncertain counts as closed.
            let asked = poll(&mut socket, PollTimeout::ZERO).is_ok();
            let gone = PollFlags::POLLHUP | PollFlags::POLLERR | PollFlags::POLLNVAL;
            asked && socket[0].revents().is_some_and(|it| !it.intersects(gone))
        })
    }

    /// Give up the place of the stream connection, with all views. They have to
    /// be ended once the state is unlocked.
    fn leave(&mut self) -> Left {
        Left {
            wire: self.wire.take(),
            views: std::mem::take(&mut self.views),
        }
    }
}

/// A stream connection that has lost its place, if there was one.
struct Left {
    wire: Option<Arc<Wire>>,
    views: HashMap<u32, Arc<View>>,
}

impl Left {
    fn end(self) {
        if let Some(wire) = self.wire {
            wire.cut.send_replace(true);
        }
        self.views.values().for_each(|view| view.detach());
    }
}

/// A control connection's place in [`Streams`].
pub(crate) struct Seated {
    streams: Streams,
    seat: Arc<Seat>,
}

impl Drop for Seated {
    fn drop(&mut self) {
        lock(&self.streams.0).remove(&self.seat.control);
        let left = {
            let mut state = self.seat.lock();
            state.control = None;
            state.binding = None;
            state.leave()
        };
        left.end();
    }
}

/// The right to be the stream connection of one control connection.
pub(crate) struct Claim(Arc<Seat>);

impl Claim {
    /// Take the place, after sending `welcome`. A stream connection that had it
    /// before ends. `None` when the control connection has ended or the client
    /// has gone.
    pub(crate) async fn take(self, writer: OwnedWriteHalf, welcome: &[u8]) -> Option<Bound> {
        let seat = self.0;
        let wire = Arc::new(Wire {
            writer: tokio::sync::Mutex::new(writer),
            cut: watch::Sender::new(false),
        });
        // Once the client is welcome it can attach, and output has to find its
        // way then. Until this lock is gone nothing overtakes the welcome.
        let mut writer = wire.writer.lock().await;
        // In one step. Between two, another stream connection could take the
        // place, and one of them would be forgotten and never end.
        let before = {
            let mut state = seat.lock();
            if !state.is_open() {
                return None;
            }
            let before = state.leave();
            state.wire = Some(Arc::clone(&wire));
            before
        };
        before.end();
        let welcomed = writer.write_all(welcome).await;
        drop(writer);
        let bound = Bound { seat, wire };
        welcomed.is_ok().then_some(bound)
    }
}

/// A stream connection in its place. All its views end when it is dropped.
pub(crate) struct Bound {
    seat: Arc<Seat>,
    wire: Arc<Wire>,
}

impl Bound {
    /// Let `bytes` more bytes of output through. Credit for a view that has
    /// ended or never was is worth nothing and does no harm.
    pub(crate) fn credit(&self, view: u32, bytes: u32) {
        let view = self.seat.lock().views.get(&view).cloned();
        if let Some(view) = view {
            view.grant(bytes);
        }
    }

    /// Returns when the control connection has ended, or has another stream.
    pub(crate) async fn cut(&self) {
        // Fails only without a sender, which is in this very value.
        let _ = self.wire.cut.subscribe().wait_for(|cut| *cut).await;
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        self.seat.cut(&self.wire);
        // Also when somebody else has the place by now: whatever is still
        // writing here has to stop and let go of the socket.
        self.wire.cut.send_replace(true);
    }
}

/// The sending half of a stream connection.
struct Wire {
    /// Whoever waits longest is next, so no view can keep the others out.
    writer: tokio::sync::Mutex<OwnedWriteHalf>,
    cut: watch::Sender<bool>,
}

/// The client has gone, or has another stream connection by now.
struct Gone;

impl Wire {
    /// Write the frame that `take` gives once it is this caller's turn.
    async fn send(&self, take: impl FnOnce() -> Option<Vec<u8>>) -> Result<(), Gone> {
        let mut cut = self.cut.subscribe();
        let write = async {
            let mut writer = self.writer.lock().await;
            match take() {
                Some(frame) => writer.write_all(&frame).await.map_err(|_| Gone),
                None => Ok(()),
            }
        };
        tokio::select! {
            biased;
            // A frame that is cut off does not matter on a connection that has
            // ended.
            _ = cut.wait_for(|cut| *cut) => Err(Gone),
            written = write => written,
        }
    }
}

/// One view of a terminal.
pub(super) struct View {
    number: u32,
    state: Mutex<ViewState>,
}

struct ViewState {
    /// How much more live output the client takes. Never runs over: it would
    /// take four billion of the largest grants.
    credit: u64,
    output: Output,
    /// The view's task, when it waits for credit.
    waiting: Option<Waker>,
}

enum Output {
    /// The snapshot is being made.
    Coming,
    Attached(OutputStream),
    Detached,
}

/// What a view's task finds.
enum Found {
    /// Output that there is credit for.
    Output,
    /// The program has ended and everything it printed was sent.
    End,
    Detached,
}

impl View {
    fn lock(&self) -> MutexGuard<'_, ViewState> {
        lock(&self.state)
    }

    fn wake(&self, change: impl FnOnce(&mut ViewState)) {
        let waker = {
            let mut state = self.lock();
            change(&mut state);
            state.waiting.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn grant(&self, bytes: u32) {
        self.wake(|state| state.credit = state.credit.saturating_add(bytes.into()));
    }

    /// Give the terminal's output back at once, also while the view's task is
    /// waiting for a client that does not read.
    fn detach(&self) {
        self.wake(|state| state.output = Output::Detached);
    }

    fn start(&self, output: OutputStream) {
        let mut state = self.lock();
        if matches!(state.output, Output::Coming) {
            state.output = Output::Attached(output);
        }
    }

    fn is_detached(&self) -> bool {
        matches!(self.lock().output, Output::Detached)
    }

    /// Everything the client gets to see of this view. A frame without output
    /// ends it, unless the client did.
    async fn send_all(
        &self,
        wire: &Wire,
        snapshot: Vec<u8>,
        place: OwnedSemaphorePermit,
        mut recorded: watch::Receiver<bool>,
    ) -> Result<(), Gone> {
        for part in snapshot.chunks(FRAME_OUTPUT) {
            let frame = || (!self.is_detached()).then(|| self.frame(part));
            wire.send(frame).await?;
        }
        drop((snapshot, place));

        let mut sent: Option<tokio::time::Instant> = None;
        loop {
            match self.wait_for(1).await {
                Found::Output => {}
                Found::End => {
                    // So that whoever sees the end finds it with `terminal.get`.
                    // Everything the program printed is on its way already.
                    // Fails when the terminal is gone, and then it was stored.
                    let _ = recorded.wait_for(|done| *done).await;
                    let end = || (!self.is_detached()).then(|| self.frame(&[]));
                    return wire.send(end).await;
                }
                Found::Detached => return Ok(()),
            }
            if let Some(sent) = sent {
                // Whatever this finds, the next turn looks again.
                let _ = tokio::time::timeout_at(sent + COALESCE, self.wait_for(FRAME_OUTPUT)).await;
            }
            wire.send(|| self.take()).await?;
            sent = Some(tokio::time::Instant::now());
        }
    }

    fn frame(&self, output: &[u8]) -> Vec<u8> {
        // Far below what fits in a frame.
        encode_output(self.number, output).unwrap_or_default()
    }

    /// Take as much output as there is credit for, and use that up.
    fn take(&self) -> Option<Vec<u8>> {
        let mut state = self.lock();
        let most = FRAME_OUTPUT.min(usize::try_from(state.credit).unwrap_or(usize::MAX));
        let Output::Attached(output) = &state.output else {
            return None;
        };
        if most == 0 {
            return None;
        }
        let Received::Data(data) = output.recv(most, Duration::ZERO) else {
            return None;
        };
        state.credit -= data.len() as u64;
        drop(state);
        Some(self.frame(&data))
    }

    /// Wait until there are `output` bytes to send, or as many as there is
    /// credit for, if that is less.
    async fn wait_for(&self, output: usize) -> Found {
        poll_fn(|cx| self.poll(cx, output)).await
    }

    fn poll(&self, cx: &mut Context<'_>, most: usize) -> Poll<Found> {
        let mut state = self.lock();
        let Output::Attached(output) = &state.output else {
            return Poll::Ready(Found::Detached);
        };
        // Without credit only the end is of interest.
        let credit = usize::try_from(state.credit).unwrap_or(usize::MAX);
        let enough = if credit == 0 {
            usize::MAX
        } else {
            most.min(credit)
        };
        if output.poll_ready(cx, enough).is_ready() {
            if output.pending() == 0 {
                return Poll::Ready(Found::End);
            }
            if credit > 0 {
                return Poll::Ready(Found::Output);
            }
        }
        state.waiting = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::Shutdown;
    use std::os::unix::net::UnixStream;
    use std::pin::pin;

    use goober_pty::{GridMode, Pty, TermSize};
    use tokio::io::AsyncReadExt;

    use super::*;
    use crate::spawn::{Environment, Program};

    const APP: i32 = 10;

    /// Enter a control connection of the app, and return the app's end of it.
    fn connect(streams: &Streams, control: u64) -> (Seated, UnixStream) {
        let (ours, theirs) = UnixStream::pair().expect("a pair");
        (streams.connect(control, APP, ours.into()), theirs)
    }

    fn refused(streams: &Streams, word: Option<&Token>, pid: i32, at: Instant) -> bool {
        match streams.claim_at(word, pid, at) {
            Ok(_) => false,
            Err(err) => {
                assert_eq!(err.code, "stream_not_bound");
                true
            }
        }
    }

    #[test]
    fn a_binding_works_once_and_for_one_process() {
        let streams = Streams::default();
        let now = Instant::now();
        let (first, _app) = connect(&streams, 1);
        let (second, _app) = connect(&streams, 2);
        let word = |seated: &Seated| seated.seat.bind().expect("random").binding;

        let (a, b) = (word(&first), word(&second));
        assert_ne!(a.expose(), b.expose());
        assert!(refused(&streams, None, APP, now));
        assert!(refused(&streams, Some(&Token::new("")), APP, now));
        assert!(refused(
            &streams,
            Some(&Token::new("x".repeat(64))),
            APP,
            now
        ));

        // It leads to the connection that asked, and only once.
        let Ok(claim) = streams.claim_at(Some(&b), APP, now) else {
            panic!("a good binding was refused");
        };
        assert_eq!(claim.0.control, 2);
        assert!(refused(&streams, Some(&b), APP, now));

        // Another process cannot use it, and has spoiled it by trying.
        assert!(refused(&streams, Some(&a), APP + 1, now));
        assert!(refused(&streams, Some(&a), APP, now));

        // A new one replaces the old one.
        let (old, new) = (word(&first), word(&first));
        assert!(refused(&streams, Some(&old), APP, now));
        assert!(streams.claim_at(Some(&new), APP, now).is_ok());

        // It gets old.
        let word_too_old = word(&first);
        let later = Instant::now() + BINDING_LIFETIME;
        assert!(refused(&streams, Some(&word_too_old), APP, later));

        // And it ends with the connection that asked for it.
        let last = word(&first);
        drop(first);
        assert!(refused(&streams, Some(&last), APP, now));
        assert!(!streams.is_connected(1) && streams.is_connected(2));
    }

    /// The app has closed its control connection, and the engine has not got to
    /// reading that yet: `Seated` is still there.
    #[tokio::test]
    async fn a_binding_is_over_before_the_engine_has_noticed() {
        type Leave = fn(UnixStream) -> Option<UnixStream>;
        let ways: [(&str, Leave); 3] = [
            ("closed", |_| None),
            ("closed with a request on the way", |mut app| {
                app.write_all(&[0; 1_000]).expect("writes");
                None
            }),
            ("half closed", |app| {
                app.shutdown(Shutdown::Write).expect("shuts");
                Some(app)
            }),
        ];
        for (how, leave) in ways {
            let streams = Streams::default();
            let (seated, mut app) = connect(&streams, 1);
            let word = || seated.seat.bind().expect("random").binding;
            // A request that nobody has read yet does not count as leaving.
            app.write_all(&[0; 1_000]).expect("writes");
            let claim = streams.claim(Some(&word()), APP);
            let claim = claim.unwrap_or_else(|_| panic!("a good binding was refused"));
            let unused = word();

            let _app = leave(app);
            // A program that another test starts at this moment has the socket
            // too, until it runs.
            let late = Instant::now() + Duration::from_secs(60);
            while seated.seat.lock().is_open() {
                assert!(Instant::now() < late, "{how}");
                std::thread::sleep(Duration::from_millis(1));
            }
            let now = Instant::now();
            assert!(refused(&streams, Some(&unused), APP, now), "{how}");
            // Nor is the place given to one that was let through just before.
            let (ours, _theirs) = tokio::net::UnixStream::pair().expect("a pair");
            let bound = claim.take(ours.into_split().1, b"welcome").await;
            assert!(bound.is_none(), "{how}");
        }
    }

    /// Two stream connections that come in at the same moment. One of them ends
    /// for the other, and none is left when the control connection is gone.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn no_stream_is_forgotten_when_two_come_at_once() {
        for _ in 0..2_000 {
            let streams = Streams::default();
            let (seated, _app) = connect(&streams, 1);
            let start = Arc::new(tokio::sync::Barrier::new(2));
            let mut taking = Vec::new();
            for _ in 0..2 {
                let word = seated.seat.bind().expect("random").binding;
                let claim = streams.claim(Some(&word), APP);
                let claim = claim.unwrap_or_else(|_| panic!("a good binding was refused"));
                let (ours, theirs) = tokio::net::UnixStream::pair().expect("a pair");
                let start = Arc::clone(&start);
                taking.push(tokio::spawn(async move {
                    start.wait().await;
                    let bound = claim.take(ours.into_split().1, b"welcome").await;
                    (bound.expect("a place"), theirs)
                }));
            }
            let mut bound = Vec::new();
            for taken in taking {
                bound.push(taken.await.expect("no panic"));
            }
            let over = || bound.iter().filter(|it| *it.0.wire.cut.borrow()).count();
            assert_eq!(over(), 1, "one for the other");
            drop(seated);
            assert_eq!(over(), 2, "both with the control connection");
        }
    }

    #[tokio::test]
    async fn views_are_numbered_and_bounded() {
        let streams = Streams::default();
        let (seated, _app) = connect(&streams, 1);
        let code = |number| match seated.seat.open_view(number, 0) {
            Ok(_) => None,
            Err(err) => Some(err.code().to_owned()),
        };
        assert_eq!(code(1).as_deref(), Some("no_stream"));

        let (ours, _theirs) = tokio::net::UnixStream::pair().expect("a pair");
        let word = seated.seat.bind().expect("random").binding;
        let Ok(claim) = streams.claim(Some(&word), APP) else {
            panic!("a good binding was refused");
        };
        let bound = claim.take(ours.into_split().1, b"welcome").await;
        let bound = bound.expect("a place");

        // Larger every time, and no more than there may be.
        assert_eq!(code(0).as_deref(), Some("view_number_used"));
        assert_eq!(code(7), None);
        for used in [7, 3] {
            assert_eq!(code(used).as_deref(), Some("view_number_used"));
        }
        let last = 7 + TerminalLimits::VIEWS as u32;
        for number in 8..last {
            assert_eq!(code(number), None);
        }
        assert_eq!(code(last).as_deref(), Some("too_many_views"));
        seated.seat.close_view(9);
        assert_eq!(code(last), None);

        // They go with the stream connection.
        drop(bound);
        assert_eq!(code(last + 1).as_deref(), Some("no_stream"));
        assert!(seated.seat.lock().views.is_empty());
    }

    /// Everything a program printed comes at once, and the end of the view only
    /// when the end of the program is stored.
    #[tokio::test]
    async fn the_end_of_a_view_waits_for_the_stored_end() {
        let env = Environment::new();
        let program = Program::new("/bin/echo", env).args(["last"]);
        let pty = Pty::open(TermSize::new(80, 24)).expect("a terminal");
        let terminal = program.host(pty, GridMode::ScreenOnly).expect("starts");
        terminal.ended().await;

        let streams = Streams::default();
        let (seated, _app) = connect(&streams, 1);
        let (ours, theirs) = tokio::net::UnixStream::pair().expect("a pair");
        let word = seated.seat.bind().expect("random").binding;
        let claim = streams.claim(Some(&word), APP);
        let claim = claim.unwrap_or_else(|_| panic!("a good binding was refused"));
        let bound = claim.take(ours.into_split().1, b"").await;
        let _bound = bound.expect("a place");

        let (stored, recorded) = watch::channel(false);
        let seat = Arc::clone(&seated.seat);
        let view = seat
            .open_view(1, 1_000)
            .unwrap_or_else(|_| panic!("a view"));
        let place = Arc::clone(&seat.snapshots).acquire_owned().await;
        seat.show(view, terminal.attach(), place.expect("a place"), recorded);

        let mut theirs = tokio::io::BufReader::new(theirs);
        let mut frame = async || {
            let length = theirs.read_u32().await.expect("a length");
            let mut frame = vec![0; length as usize + 1];
            theirs.read_exact(&mut frame).await.expect("a frame");
            frame.split_off(5)
        };
        let shown = String::from_utf8(frame().await).expect("text");
        assert!(shown.contains("last"), "{shown:?}");
        // However long it takes. A slow machine can only miss a mistake here.
        let mut end = pin!(frame());
        let early = tokio::time::timeout(Duration::from_millis(300), &mut end).await;
        assert!(early.is_err(), "it ended too early");
        stored.send_replace(true);
        assert_eq!(end.await, b"");
    }

    fn view(credit: u32) -> View {
        View {
            number: 1,
            state: Mutex::new(ViewState {
                credit: credit.into(),
                output: Output::Coming,
                waiting: None,
            }),
        }
    }

    #[test]
    fn credit_adds_up_without_running_over() {
        let view = view(u32::MAX);
        view.grant(u32::MAX);
        assert_eq!(view.lock().credit, 2 * u64::from(u32::MAX));
        view.lock().credit = u64::MAX - 1;
        view.grant(u32::MAX);
        view.grant(1);
        assert_eq!(view.lock().credit, u64::MAX);
    }

    /// The client can detach while the snapshot is still being made.
    #[test]
    fn a_view_that_is_detached_early_stays_detached() {
        let view = view(0);
        view.detach();
        assert!(view.is_detached());
        assert!(view.take().is_none());
        view.grant(1);
        assert!(view.is_detached());
    }
}
