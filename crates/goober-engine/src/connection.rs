//! One connection, from the handshake to the end.

use std::future::poll_fn;
use std::os::fd::AsFd;
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Instant;
use std::{fmt, io};

use goober_protocol::frame::{Credit, Frame, FrameDecoder, FrameError, FrameKind, encode};
use goober_protocol::handshake::{Channel, MAX_HELLO, Reply};
use goober_protocol::message::{ErrorBody, ErrorCode, Outcome, Request, Response};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch};
use tokio::task::JoinSet;
use zeroize::Zeroize;

use crate::auth::authenticate;
use crate::peer::{Peer, Refusal};
use crate::process::{Kernel, Ticks};
use crate::server::Server;
use crate::services::terminal::{Bound, Claim};
use crate::subscriptions::Feed;

/// Requests of one connection that may be waiting for an answer at once.
/// Further ones stay unread.
const MAX_RUNNING: usize = 64;

/// Frames waiting to be written to a client that reads slowly.
const MAX_OUTBOX: usize = 64;

const READ_CHUNK: usize = 16 * 1024;

/// Proof that a request came from the app.
///
/// This module makes one for each request on a connection that completed the
/// app's handshake, and nothing else can: the constructor is private, and an
/// origin cannot be copied. Anything that starts a process, types into a
/// terminal or changes what the user owns takes one, so text from an agent, a
/// hook or a provider can never get there on its own.
#[derive(Debug)]
pub struct AppOrigin {
    connection: u64,
    request: u64,
}

impl AppOrigin {
    /// How `--print-protocol` names this origin.
    pub const NAME: &'static str = "app";

    fn new(connection: u64, request: u64) -> Self {
        Self {
            connection,
            request,
        }
    }

    /// Which connection the request came in on.
    pub fn connection(&self) -> u64 {
        self.connection
    }

    /// The id the client gave the request.
    pub(crate) fn request(&self) -> u64 {
        self.request
    }
}

/// A connection whose peer passed the first check.
pub(crate) struct Accepted {
    pub(crate) id: u64,
    pub(crate) socket: UnixStream,
    pub(crate) at: Ticks,
    pub(crate) peer: Peer,
}

/// Why a connection ended, other than by the client closing it or the engine
/// shutting down. Printing one never shows what the client sent.
#[derive(Debug)]
pub(crate) enum End {
    Refused(Refusal),
    /// The handshake was answered with this error code.
    Rejected(String),
    HandshakeTimeout,
    Frame(FrameError),
    /// A known frame type in the wrong place.
    UnexpectedFrame(FrameKind),
    /// A control frame that is not a request.
    BadRequest,
    Io(io::Error),
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => refusal.fmt(f),
            Self::Rejected(code) => f.write_str(code),
            Self::HandshakeTimeout => f.write_str("handshake_timeout"),
            Self::Frame(err) => write!(f, "bad_frame: {err}"),
            Self::UnexpectedFrame(kind) => write!(f, "unexpected_frame: {kind:?}"),
            Self::BadRequest => f.write_str("bad_request"),
            Self::Io(err) => write!(f, "io: {err}"),
        }
    }
}

impl From<FrameError> for End {
    fn from(err: FrameError) -> Self {
        Self::Frame(err)
    }
}

impl From<io::Error> for End {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<Refusal> for End {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// Serve one connection. `unproven` is its place among the connections that
/// have not authenticated yet, given back as soon as it has.
pub(crate) async fn run(
    server: &Server,
    accepted: Accepted,
    unproven: OwnedSemaphorePermit,
    mut stopping: watch::Receiver<bool>,
) -> Result<(), End> {
    let Accepted {
        id,
        mut socket,
        at,
        peer,
    } = accepted;
    let mut decoder = FrameDecoder::with_max_payload(MAX_HELLO);
    let handshake = async {
        let Some(hello) = first_frame(&mut socket, &mut decoder).await? else {
            return Ok(None);
        };
        server.gatekeeper.confirm(&socket, at, peer, &Kernel)?;
        let purpose = authenticate(&hello.payload, &server.token);
        let entrance = purpose.and_then(|it| match it.channel {
            Channel::Control => Ok(Entrance::Control),
            Channel::Stream => {
                let claim = server.streams.claim(it.binding.as_ref(), peer.pid);
                claim.map(Entrance::Stream)
            }
        });
        match entrance {
            Ok(entrance) => Ok(Some(entrance)),
            Err(err) => {
                let code = err.code.clone();
                socket.write_all(&reply_frame(&Reply::Error(err))?).await?;
                Err(End::Rejected(code))
            }
        }
    };
    let entrance = tokio::select! {
        biased;
        _ = stopping.wait_for(|stopping| *stopping) => return Ok(()),
        shaken = tokio::time::timeout(server.limits.handshake, handshake) => {
            shaken.map_err(|_| End::HandshakeTimeout)??
        }
    };
    drop(unproven);
    let Some(entrance) = entrance else {
        return Ok(());
    };

    decoder.lift_max_payload();
    let (reader, mut writer) = socket.into_split();
    let incoming = Incoming {
        reader,
        decoder,
        chunk: vec![0; READ_CHUNK],
        stopping,
    };
    let pid = peer.pid;
    match entrance {
        Entrance::Control => {
            writer.write_all(&server.welcome).await?;
            tracing::info!(connection = id, pid, channel = "control", "connected");
            control(server, id, pid, incoming, writer).await
        }
        Entrance::Stream(claim) => {
            let Some(bound) = claim.take(writer, &server.welcome).await else {
                return Ok(());
            };
            tracing::info!(connection = id, pid, channel = "stream", "connected");
            stream(incoming, bound).await
        }
    }
}

/// What a connection was let in for.
enum Entrance {
    Control,
    Stream(Claim),
}

/// The first frame, or `None` if the client left instead.
async fn first_frame(
    socket: &mut UnixStream,
    decoder: &mut FrameDecoder,
) -> Result<Option<Frame>, End> {
    let mut chunk = [0; 1024];
    loop {
        match decoder.next_frame()? {
            Some(frame) if frame.kind == FrameKind::Control => return Ok(Some(frame)),
            Some(frame) => return Err(End::UnexpectedFrame(frame.kind)),
            None => {}
        }
        let length = socket.read(&mut chunk).await?;
        if length == 0 {
            return Ok(None);
        }
        decoder.feed(&chunk[..length]);
        chunk[..length].zeroize();
    }
}

pub(crate) fn reply_frame(reply: &Reply) -> io::Result<Vec<u8>> {
    let json = serde_json::to_vec(reply)?;
    encode(FrameKind::Control, &[&json]).map_err(io::Error::other)
}

/// The receiving half of an authenticated connection.
struct Incoming {
    reader: OwnedReadHalf,
    decoder: FrameDecoder,
    chunk: Vec<u8>,
    stopping: watch::Receiver<bool>,
}

impl Incoming {
    /// The next frame, or `None` when the client has left or the engine is
    /// shutting down.
    async fn next(&mut self) -> Result<Option<Frame>, End> {
        loop {
            if *self.stopping.borrow() {
                return Ok(None);
            }
            if let Some(frame) = self.decoder.next_frame()? {
                return Ok(Some(frame));
            }
            let length = tokio::select! {
                biased;
                _ = self.stopping.wait_for(|stopping| *stopping) => return Ok(None),
                read = self.reader.read(&mut self.chunk) => read?,
            };
            if length == 0 {
                return Ok(None);
            }
            self.decoder.feed(&self.chunk[..length]);
            // It can be an API key on its way to the Keychain, or a password
            // somebody types. The decoder and the frame do the same.
            self.chunk[..length].zeroize();
        }
    }
}

/// Answer requests until the client leaves, then let the running ones finish:
/// half a change is worse than one nobody hears about.
async fn control(
    server: &Server,
    id: u64,
    pid: i32,
    mut incoming: Incoming,
    writer: OwnedWriteHalf,
) -> Result<(), End> {
    let (outbox, answers) = mpsc::channel(MAX_OUTBOX);
    // Declared first, so that it is there until the last request has ended.
    let feed = server.subscriptions.connect(id);
    let socket = writer.as_ref().as_fd().try_clone_to_owned()?;
    let seated = server.streams.connect(id, pid, socket);
    let mut requests = Requests {
        server,
        connection: id,
        outbox,
        slots: Arc::new(Semaphore::new(MAX_RUNNING)),
        running: JoinSet::new(),
    };
    let read = async move {
        let end = loop {
            match incoming.next().await {
                Ok(Some(frame)) => {
                    if let Err(end) = requests.start(frame).await {
                        break Err(end);
                    }
                }
                Ok(None) => break Ok(()),
                Err(end) => break Err(end),
            }
        };
        // Before the requests: one of them can be waiting for the stream
        // connection to take something, which it may never do now.
        drop(seated);
        while requests.running.join_next().await.is_some() {}
        end
    };
    let (end, ()) = tokio::join!(read, write(writer, answers, &feed));
    end
}

/// The frame that answers a request, with the id of that request.
type Answered = (u64, Vec<u8>);

/// Write answers and events until no more answers can come or the client stops
/// taking them. This is the only place that writes to the client, so a client
/// that reads slowly holds up its own events and nobody else.
async fn write(mut writer: OwnedWriteHalf, mut answers: mpsc::Receiver<Answered>, feed: &Feed) {
    // Kept while answers are written: starting over each time would let a busy
    // client starve its own events.
    let mut events = pin!(feed.next());
    loop {
        tokio::select! {
            answer = answers.recv() => {
                let Some((request, frame)) = answer else {
                    return;
                };
                if writer.write_all(&frame).await.is_err() {
                    return;
                }
                feed.answered(request);
            }
            frames = &mut events => {
                if writer.write_all(&frames).await.is_err() {
                    return;
                }
                events.set(feed.next());
            }
        }
    }
}

struct Requests<'a> {
    server: &'a Server,
    connection: u64,
    outbox: mpsc::Sender<Answered>,
    slots: Arc<Semaphore>,
    running: JoinSet<()>,
}

impl Requests<'_> {
    async fn start(&mut self, frame: Frame) -> Result<(), End> {
        if frame.kind != FrameKind::Control {
            return Err(End::UnexpectedFrame(frame.kind));
        }
        let request: Request =
            serde_json::from_slice(&frame.payload).map_err(|_| End::BadRequest)?;
        drop(frame);
        while self.running.try_join_next().is_some() {}
        let Ok(slot) = Arc::clone(&self.slots).acquire_owned().await else {
            return Ok(()); // Nothing closes the semaphore.
        };

        let origin = AppOrigin::new(self.connection, request.id);
        let answer = Answer {
            connection: self.connection,
            request: request.id,
            started: Instant::now(),
            outbox: self.outbox.clone(),
            _slot: slot,
        };
        let registry = &self.server.registry;
        let Some((method, mut call)) = registry.call(&request.method, origin, request.params)
        else {
            let err = ErrorBody::new(ErrorCode::UnknownMethod, "there is no such method");
            answer.send("unknown", Outcome::Error(err)).await;
            return Ok(());
        };
        // Start the handler here, so that requests take effect in the order they
        // came. Most finish at once; one that has to wait moves to its own task.
        let first = poll_fn(|cx| Poll::Ready(std::pin::Pin::new(&mut call).poll(cx))).await;
        match first {
            Poll::Ready(outcome) => answer.send(method, outcome).await,
            Poll::Pending => {
                self.running.spawn(async move {
                    let outcome = call.await;
                    answer.send(method, outcome).await;
                });
            }
        }
        Ok(())
    }
}

/// The answer a request is owed. Holds its place among the running requests.
struct Answer {
    connection: u64,
    request: u64,
    started: Instant,
    outbox: mpsc::Sender<Answered>,
    _slot: OwnedSemaphorePermit,
}

impl Answer {
    async fn send(self, method: &'static str, outcome: Outcome) {
        let error = match &outcome {
            Outcome::Error(err) => Some(err.code.clone()),
            Outcome::Result(_) => None,
        };
        tracing::debug!(
            connection = self.connection,
            request = self.request,
            method,
            duration_us = self.started.elapsed().as_micros() as u64,
            error,
            "answered"
        );
        let frame = response_frame(self.request, outcome).or_else(|_| {
            let err = ErrorBody::new(
                ErrorCode::ResponseTooLarge,
                "the result does not fit in one frame",
            );
            response_frame(self.request, Outcome::Error(err))
        });
        if let Ok(frame) = frame {
            // Fails only once the client has stopped reading.
            let _ = self.outbox.send((self.request, frame)).await;
        }
    }
}

fn response_frame(id: u64, outcome: Outcome) -> Result<Vec<u8>, FrameError> {
    // Serializing a `Value` into memory cannot fail.
    let json = serde_json::to_vec(&Response { id, outcome }).unwrap_or_default();
    encode(FrameKind::Control, &[&json])
}

/// A stream connection carries terminal output out and credit in. This reads the
/// credit; each view has a task of its own that writes. It ends with the control
/// connection it belongs to.
async fn stream(mut incoming: Incoming, bound: Bound) -> Result<(), End> {
    let mut cut = pin!(bound.cut());
    loop {
        let frame = tokio::select! {
            biased;
            () = &mut cut => return Ok(()),
            frame = incoming.next() => frame?,
        };
        let Some(frame) = frame else {
            return Ok(());
        };
        if frame.kind != FrameKind::Credit {
            return Err(End::UnexpectedFrame(frame.kind));
        }
        let Credit { view, bytes } = Credit::decode(&frame.payload)?;
        bound.credit(view, bytes);
    }
}
