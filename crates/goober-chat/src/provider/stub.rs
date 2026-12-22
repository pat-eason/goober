//! A provider on this machine, for tests. Speaks just enough HTTP.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// What the stub does with a request. The last one is repeated.
#[derive(Clone)]
pub(crate) enum Answer {
    /// Sends these bytes one after the other and closes the connection.
    Pieces(Vec<Vec<u8>>),
    /// Sends these bytes, then nothing more.
    Hang(Vec<u8>),
    /// Closes the connection without a word.
    Close,
    /// Looks at what the request says first.
    Depends(fn(&Value) -> Answer),
}

impl Answer {
    pub(crate) fn status(status: u16, headers: &str, body: &str) -> Self {
        Self::Pieces(vec![
            format!(
                "HTTP/1.1 {status} Stub\r\n{headers}content-length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes(),
        ])
    }

    /// A reply that streams these events and ends.
    pub(crate) fn events(events: &str) -> Self {
        Self::Pieces(vec![Self::stream(events)])
    }

    /// A reply that streams these events and stays open.
    pub(crate) fn events_then_hang(events: &str) -> Self {
        Self::Hang(Self::stream(events))
    }

    /// Without a length the reply lasts until the connection closes.
    pub(crate) fn stream(events: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{events}"
        )
        .into_bytes()
    }
}

/// One request as it came in.
#[derive(Clone)]
pub(crate) struct Seen {
    /// The request line and the headers, as sent.
    pub(crate) head: String,
    pub(crate) body: Vec<u8>,
}

impl Seen {
    pub(crate) fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }

    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (found, value) = line.split_once(": ")?;
            found.eq_ignore_ascii_case(name).then_some(value)
        })
    }
}

#[derive(Default)]
struct State {
    seen: Vec<Seen>,
    /// Connections that the other side has closed.
    closed: usize,
}

pub(crate) struct Stub {
    pub(crate) address: SocketAddr,
    state: Arc<Mutex<State>>,
    server: JoinHandle<()>,
}

impl Stub {
    pub(crate) async fn start(answers: Vec<Answer>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
        let address = listener.local_addr().expect("an address");
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        let server = tokio::spawn(async move {
            let answers = Arc::new(answers);
            while let Ok((connection, _)) = listener.accept().await {
                tokio::spawn(serve(connection, Arc::clone(&answers), Arc::clone(&shared)));
            }
        });
        Self {
            address,
            state,
            server,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    pub(crate) fn seen(&self) -> Vec<Seen> {
        self.state().seen.clone()
    }

    pub(crate) fn count(&self) -> usize {
        self.state().seen.len()
    }

    /// Waits until the other side has closed this many connections.
    pub(crate) async fn closed(&self, count: usize) {
        self.wait_for(|state| state.closed >= count).await;
    }

    /// Waits until this many requests have come in.
    pub(crate) async fn requests(&self, count: usize) {
        self.wait_for(|state| state.seen.len() >= count).await;
    }

    async fn wait_for(&self, reached: impl Fn(&State) -> bool) {
        let waiting = async {
            while !reached(&self.state()) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), waiting)
            .await
            .expect("it happens");
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn serve(mut connection: TcpStream, answers: Arc<Vec<Answer>>, state: Arc<Mutex<State>>) {
    let mut rest = Vec::new();
    while let Some(seen) = read(&mut connection, &mut rest).await {
        let answer = {
            let mut state = lock(&state);
            let answer = answers.get(state.seen.len()).or(answers.last());
            let answer = match answer {
                Some(Answer::Depends(on)) => Some(on(&seen.json())),
                answer => answer.cloned(),
            };
            state.seen.push(seen);
            answer
        };
        match answer {
            Some(Answer::Pieces(pieces)) => {
                let streams = pieces[0].windows(17).any(|w| w == b"connection: close");
                for piece in pieces {
                    if connection.write_all(&piece).await.is_err() {
                        break;
                    }
                    // Gives the other side the chance to read it by itself.
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                if streams {
                    return;
                }
            }
            Some(Answer::Hang(bytes)) => {
                let _ = connection.write_all(&bytes).await;
                let _ = connection.read(&mut [0]).await;
                break;
            }
            Some(Answer::Close | Answer::Depends(_)) | None => return,
        }
    }
    lock(&state).closed += 1;
}

/// None when the other side has closed the connection.
async fn read(connection: &mut TcpStream, rest: &mut Vec<u8>) -> Option<Seen> {
    let mut wanted = None;
    loop {
        if wanted.is_none()
            && let Some(end) = rest.windows(4).position(|w| w == b"\r\n\r\n")
        {
            let head = String::from_utf8(rest.drain(..end + 4).collect()).expect("ASCII headers");
            let seen = Seen {
                head,
                body: Vec::new(),
            };
            let length = seen
                .header("content-length")
                .map_or(0, |value| value.parse().expect("a length"));
            wanted = Some((seen, length));
        }
        if let Some((seen, length)) = &mut wanted
            && rest.len() >= *length
        {
            seen.body = rest.drain(..*length).collect();
            return wanted.map(|(seen, _)| seen);
        }
        let mut buffer = [0; 16 * 1024];
        let count = connection.read(&mut buffer).await.ok()?;
        if count == 0 {
            return None;
        }
        rest.extend_from_slice(&buffer[..count]);
    }
}
