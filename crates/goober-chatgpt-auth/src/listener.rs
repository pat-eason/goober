//! The one TCP listener of Goober.
//!
//! Goober listens on nothing but its Unix socket, with one exception, and this
//! file is it (docs/SECURITY.md, "Signing in with ChatGPT"). OpenAI's sign-in
//! can only send the browser back to `http://127.0.0.1:<port>/auth/callback`, so
//! for the length of one sign-in the engine listens there:
//!
//! - on 127.0.0.1 only, on a port that the system picks, never shared with
//!   another socket (`SO_REUSEADDR` and `SO_REUSEPORT` stay off);
//! - before the address for the browser is made, so nobody can take the port
//!   first;
//! - until one request with the right `state` came. Wrong requests never close
//!   it: anyone on this Mac and any web page can send them, and counting them
//!   would let them cancel the sign-in.
//!
//! Each connection is read for at most 2 seconds and 8 KiB, and at most 128 are
//! open at once: with one more, the oldest is dropped. Dropping the future of
//! [`Listener::wait`] closes the port and every connection at once.
//!
//! `scripts/check-listeners.sh` fails when a listener or a socket of the
//! Internet family appears anywhere else in `crates/*/src`.

use std::collections::VecDeque;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use goober_secrets::Secret;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::timeout;

use crate::callback::{self, Callback, MAX_REQUEST, Verdict};

/// How long one connection may take to send its request.
pub const READ_TIME: Duration = Duration::from_secs(2);

/// Connections that are read at once.
pub const MAX_OPEN: usize = 128;

/// Connections that the system holds before they are accepted.
const BACKLOG: u32 = 128;

/// How long to wait when the system has no descriptor left for a connection.
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);

/// The port, open.
pub struct Listener {
    listener: TcpListener,
    port: u16,
}

impl Listener {
    /// Listen on 127.0.0.1, on a port that the system picks.
    pub async fn open() -> io::Result<Self> {
        let socket = TcpSocket::new_v4()?;
        socket.set_reuseaddr(false)?;
        socket.set_reuseport(false)?;
        socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let listener = socket.listen(BACKLOG)?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Answer requests until one has the right `state`, then close. Nothing
    /// else ends it: drop the future to cancel.
    pub async fn wait(self, state: &Secret) -> Callback {
        let state = std::sync::Arc::new(Secret::new(state.expose().to_owned()));
        let mut open = JoinSet::new();
        let mut order: VecDeque<AbortHandle> = VecDeque::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept() => match accepted {
                    Ok((stream, _)) => {
                        while order.len() >= MAX_OPEN {
                            if let Some(oldest) = order.pop_front() {
                                oldest.abort();
                            }
                        }
                        let state = std::sync::Arc::clone(&state);
                        let port = self.port;
                        order.push_back(open.spawn(serve(stream, port, state)));
                    }
                    // Out of descriptors, or a connection that was gone before
                    // it was taken. Neither ends the sign-in.
                    Err(err) => {
                        tracing::debug!(kind = ?err.kind(), "a connection to the sign-in port failed");
                        tokio::time::sleep(ACCEPT_PAUSE).await;
                    }
                },
                Some(done) = open.join_next() => {
                    order.retain(|it| !it.is_finished());
                    if let Ok(Some(callback)) = done {
                        // The listener and every other connection close here.
                        return callback;
                    }
                }
            }
        }
    }
}

/// One connection: its request, and the one answer it gets.
async fn serve(
    mut stream: TcpStream,
    port: u16,
    state: std::sync::Arc<Secret>,
) -> Option<Callback> {
    // Overwritten when it is dropped, also when the task is aborted: it can
    // hold the code.
    let mut read = zeroize::Zeroizing::new(Vec::with_capacity(1024));
    let verdict = timeout(READ_TIME, async {
        let mut chunk = zeroize::Zeroizing::new([0_u8; 1024]);
        loop {
            match callback::judge(&read, port, &state) {
                Verdict::More => {}
                done => return done,
            }
            let room = MAX_REQUEST.saturating_sub(read.len()).min(chunk.len());
            match stream.read(&mut chunk[..room.max(1)]).await {
                // The sender is done before its request was: the same 404 as
                // for any other wrong one. Nothing sent, nothing answered.
                Ok(0) if !read.is_empty() => return Verdict::NotFound,
                Ok(0) | Err(_) => return Verdict::More,
                Ok(n) => read.extend_from_slice(&chunk[..n]),
            }
        }
    })
    .await;
    drop(read);
    match verdict {
        Ok(Verdict::Callback(callback)) => {
            let _ = timeout(READ_TIME, stream.write_all(callback.page())).await;
            let _ = stream.shutdown().await;
            Some(callback)
        }
        Ok(Verdict::NotFound) => {
            let _ = timeout(READ_TIME, stream.write_all(callback::NOT_FOUND)).await;
            let _ = stream.shutdown().await;
            None
        }
        // Closed early, or too slow: no answer.
        Ok(Verdict::More) | Err(_) => None,
    }
}
