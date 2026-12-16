//! Accepts connections, and turns away those that should not be there.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{io, mem};

use goober_protocol::handshake::{PROTOCOL_VERSION, Reply, Scope, Token, Welcome};
use nix::sys::socket::{getsockopt, sockopt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;

use crate::VERSION;
use crate::connection::{self, Accepted, reply_frame};
use crate::peer::Gatekeeper;
use crate::process::{Kernel, Ticks};
use crate::registry::Registry;
use crate::services::terminal::Streams;
use crate::subscriptions::Subscriptions;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// From accepting a connection to having sent `Welcome`.
    pub(crate) handshake: Duration,
    /// Connections that have not authenticated.
    pub(crate) unproven: usize,
    /// All connections. The app needs two.
    pub(crate) connections: usize,
    /// How long running requests may take to finish when the engine stops.
    pub(crate) shutdown: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            handshake: Duration::from_secs(5),
            unproven: 16,
            connections: 64,
            shutdown: Duration::from_secs(3),
        }
    }
}

/// Wait before trying again when accepting fails, which in practice means the
/// process is out of descriptors.
const ACCEPT_RETRY: Duration = Duration::from_millis(250);

pub(crate) struct Server {
    pub(crate) registry: Registry,
    pub(crate) subscriptions: Subscriptions,
    pub(crate) streams: Streams,
    pub(crate) token: Token,
    /// The `Welcome` frame. The same for every connection.
    pub(crate) welcome: Vec<u8>,
    pub(crate) gatekeeper: Gatekeeper,
    pub(crate) limits: Limits,
    refusals: RefusalLog,
}

impl Server {
    pub(crate) fn new(
        registry: Registry,
        subscriptions: Subscriptions,
        streams: Streams,
        token: Token,
        gatekeeper: Gatekeeper,
        limits: Limits,
    ) -> io::Result<Self> {
        let welcome = reply_frame(&Reply::Welcome(Welcome {
            protocol: PROTOCOL_VERSION,
            engine_version: VERSION.to_owned(),
            capabilities: registry.services(),
            scopes: vec![Scope::All],
        }))?;
        Ok(Self {
            registry,
            subscriptions,
            streams,
            token,
            welcome,
            gatekeeper,
            limits,
            refusals: RefusalLog::default(),
        })
    }

    /// Serve until `stopping` turns true, then give running requests a moment
    /// to finish.
    pub(crate) async fn serve(
        self: Arc<Self>,
        listener: UnixListener,
        mut stopping: watch::Receiver<bool>,
    ) {
        let unproven = Arc::new(Semaphore::new(self.limits.unproven));
        let all = Arc::new(Semaphore::new(self.limits.connections));
        let mut open = JoinSet::new();
        let mut id = 0;
        loop {
            let accepted = tokio::select! {
                biased;
                _ = stopping.wait_for(|stopping| *stopping) => break,
                Some(ended) = open.join_next() => {
                    if let Err(err) = ended {
                        tracing::error!(%err, "a connection failed");
                    }
                    continue;
                }
                accepted = listener.accept() => accepted,
            };
            let at = Ticks::now();
            let socket = match accepted {
                Ok((socket, _)) => socket,
                Err(err) => {
                    tracing::error!(%err, "could not accept a connection");
                    tokio::time::sleep(ACCEPT_RETRY).await;
                    continue;
                }
            };
            id += 1;
            // Nothing is read from a peer that fails this, and nothing is said to
            // it. It also never takes a place from one that may be the app.
            let peer = match self.gatekeeper.admit(&socket, at, &Kernel) {
                Ok(peer) => peer,
                Err(refusal) => {
                    self.refusals.record(id, &socket, &refusal);
                    continue;
                }
            };
            let places = (
                Arc::clone(&unproven).try_acquire_owned(),
                Arc::clone(&all).try_acquire_owned(),
            );
            let (Ok(unproven), Ok(place)) = places else {
                self.refusals.record(id, &socket, &"too_many_connections");
                continue;
            };
            let server = Arc::clone(&self);
            let stopping = stopping.clone();
            open.spawn(async move {
                let _place = place;
                let accepted = Accepted {
                    id,
                    socket,
                    at,
                    peer,
                };
                match connection::run(&server, accepted, unproven, stopping).await {
                    Ok(()) => tracing::debug!(connection = id, "closed"),
                    Err(end) => server.refusals.write(id, Some(peer.pid), &end),
                }
            });
        }
        drop(listener);
        let finished = async { while open.join_next().await.is_some() {} };
        if tokio::time::timeout(self.limits.shutdown, finished)
            .await
            .is_err()
        {
            tracing::warn!("stopped with requests still running");
        }
    }
}

/// Records connections the engine turned away or cut off, and stays small when
/// something connects in a loop.
#[derive(Default)]
struct RefusalLog(Mutex<Window>);

#[derive(Default)]
struct Window {
    started: Option<Instant>,
    written: u32,
    left_out: u64,
}

impl RefusalLog {
    const WINDOW: Duration = Duration::from_secs(10);
    const PER_WINDOW: u32 = 20;

    /// For a peer that was not identified.
    fn record(&self, connection: u64, socket: &UnixStream, reason: &dyn fmt::Display) {
        let pid = getsockopt(socket, sockopt::LocalPeerPid).ok();
        self.write(connection, pid, reason);
    }

    fn write(&self, connection: u64, pid: Option<i32>, reason: &dyn fmt::Display) {
        let (write, left_out) = self.count(Instant::now());
        if left_out > 0 {
            tracing::warn!(left_out, "more connections were turned away");
        }
        if write {
            tracing::warn!(connection, pid, %reason, "connection turned away");
        }
    }

    /// Whether to write this one, and how many earlier ones to own up to.
    fn count(&self, now: Instant) -> (bool, u64) {
        let mut window = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut left_out = 0;
        if window
            .started
            .is_none_or(|started| now.duration_since(started) >= Self::WINDOW)
        {
            left_out = mem::take(&mut *window).left_out;
            window.started = Some(now);
        }
        if window.written < Self::PER_WINDOW {
            window.written += 1;
            (true, left_out)
        } else {
            window.left_out += 1;
            (false, left_out)
        }
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
