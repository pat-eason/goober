//! The program that coding tools run as a hook, and what it sends.
//!
//! It tells the engine that something happened, and has no other effect on
//! anything. See `docs/SECURITY.md`, I8:
//!
//! - It prints nothing, to neither stream. A tool can take what a hook prints
//!   for an instruction or a decision.
//! - It always exits with 0. Another code can stop what the tool is doing.
//! - It is gone within [`DEADLINE`], whatever the engine or the tool does. The
//!   tool waits for it.
//! - It runs nothing, writes no file and reads none.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub mod input;
pub mod report;

pub use input::{Input, Tool};
pub use report::{About, Question, Report};

/// The socket that reports go to.
pub const ENV_SOCKET: &str = "GOOBER_HOOK_SOCKET";

/// The word that says which terminal a report is about.
pub const ENV_TOKEN: &str = "GOOBER_HOOK_TOKEN";

/// When the program ends, counted from its start.
pub const DEADLINE: Duration = Duration::from_millis(800);

/// How long to wait for the rest of the input. After that the event is reported
/// without it.
const INPUT: Duration = Duration::from_millis(400);

/// How long to try to reach the engine.
const CONNECT: Duration = Duration::from_millis(600);

const _: () = assert!(DEADLINE.as_millis() < 1000 && INPUT.as_millis() < DEADLINE.as_millis());

/// What the program was started with: `[--tool <name>] <event>`. Without
/// `--tool` it is Claude Code. None for anything else, which is then reported
/// as nothing.
pub fn arguments(args: &[String]) -> Option<(Tool, &str)> {
    match args {
        [event] => Some((Tool::Claude, event)),
        [flag, tool, event] if flag == "--tool" => Some((Tool::named(tool)?, event)),
        _ => None,
    }
}

/// Report `event`, with what stands in `input`, and return in time.
///
/// Reading and sending each have a thread, because neither can be told to give
/// up. Whoever calls this ends the process afterwards.
pub fn run<R: Read + Send + 'static>(
    tool: Tool,
    event: &str,
    input: R,
    socket: Option<std::ffi::OsString>,
    token: Option<String>,
) {
    let end = Instant::now() + DEADLINE;
    let at = SystemTime::now().duration_since(UNIX_EPOCH);
    let at = at.map_or(0, |it| u64::try_from(it.as_micros()).unwrap_or(0));
    let left = || end.saturating_duration_since(Instant::now());

    let (parsed, reading) = mpsc::channel();
    let (read_all, all_read) = mpsc::channel::<()>();
    let reader = move || {
        let mut input = io::BufReader::with_capacity(64 * 1024, input);
        let _ = parsed.send(Input::read(&mut input));
        // A tool that cannot get rid of its input may call that a failure.
        let _ = io::copy(&mut input, &mut io::sink());
        drop(read_all);
    };
    let reads = thread::Builder::new().spawn(reader).is_ok();
    let input = reading.recv_timeout(INPUT).unwrap_or_default();

    if let (Some(event), Some(socket), Some(token)) = (report::word(event), socket, token) {
        let report = input.report_for(tool, &event, token, at);
        let (sent, sending) = mpsc::channel::<()>();
        let sender = move || {
            let _ = send(&report, &socket);
            drop(sent);
        };
        if thread::Builder::new().spawn(sender).is_ok() {
            // Ends with an error once the other side is dropped.
            let _ = sending.recv_timeout(left());
        }
    }
    if reads {
        let _ = all_read.recv_timeout(left());
    }
}

/// The system refuses a connection when there is no engine, and also when too
/// many others wait to be let in. So it is worth trying again for a while, and
/// without sleeping: a program that floods the socket doesn't sleep either, and
/// takes each place that gets free in the meantime.
fn connect(socket: &std::ffi::OsStr) -> io::Result<UnixStream> {
    let end = Instant::now() + CONNECT;
    loop {
        match UnixStream::connect(socket) {
            Err(err) if err.kind() == io::ErrorKind::ConnectionRefused && Instant::now() < end => {
                thread::yield_now();
            }
            done => return done,
        }
    }
}

/// Send a report and wait until the engine has taken it. The tool goes on when
/// this program ends, so what happens next is also reported next.
fn send(report: &Report, socket: &std::ffi::OsStr) -> io::Result<()> {
    let mut connection = connect(socket)?;
    connection.write_all(&serde_json::to_vec(report)?)?;
    connection.shutdown(Shutdown::Write)?;
    // Nothing is ever sent back. It ends when the engine closes it.
    io::copy(&mut connection, &mut io::sink())?;
    Ok(())
}
