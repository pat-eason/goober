//! The program itself, as a coding tool starts it: whatever it is given and
//! whoever listens, it prints nothing and exits with 0.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use goober_hook::Report;
use serde_json::json;

/// Only a program that does not end at all takes this long. How fast it really
/// is depends on the machine: see [`hook_latency`].
const PATIENCE: Duration = Duration::from_secs(60);

fn hook(event: &[&str], socket: Option<&Path>) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_goober-hook"));
    command.args(event).env_clear();
    if let Some(socket) = socket {
        command.env("GOOBER_HOOK_SOCKET", socket);
        command.env("GOOBER_HOOK_TOKEN", "the-token");
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starts")
}

fn ended(child: &mut Child) -> ExitStatus {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("waits") {
            return status;
        }
        assert!(started.elapsed() < PATIENCE, "it goes on for ever");
        thread::sleep(Duration::from_millis(2));
    }
}

/// Prints nothing, exits with 0.
fn is_silent(mut child: Child, what: &str) {
    let status = ended(&mut child);
    assert_eq!(status.code(), Some(0), "{what}");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let (mut stdout, mut stderr) = (child.stdout.take(), child.stderr.take());
    stdout
        .as_mut()
        .expect("piped")
        .read_to_end(&mut out)
        .expect("reads");
    stderr
        .as_mut()
        .expect("piped")
        .read_to_end(&mut err)
        .expect("reads");
    assert!(out.is_empty() && err.is_empty(), "{what}: {out:?} {err:?}");
}

/// Give it this on its input, as far as it wants it.
fn feed(child: &mut Child, input: &[u8]) {
    let mut stdin = child.stdin.take().expect("piped");
    let _ = stdin.write_all(input);
}

fn listener() -> (tempfile::TempDir, std::path::PathBuf, UnixListener) {
    let dir = tempfile::Builder::new().prefix("gb-").tempdir_in("/tmp");
    let dir = dir.expect("a directory");
    let path = dir.path().join("s");
    let listener = UnixListener::bind(&path).expect("binds");
    (dir, path, listener)
}

/// The next connection, or a failure when none comes.
fn accepted(listener: &UnixListener) -> UnixStream {
    listener.set_nonblocking(true).expect("sets it");
    let started = Instant::now();
    loop {
        if let Ok((connection, _)) = listener.accept() {
            connection.set_nonblocking(false).expect("sets it");
            return connection;
        }
        assert!(started.elapsed() < PATIENCE, "it reports nothing");
        thread::sleep(Duration::from_millis(2));
    }
}

fn received(connection: &mut UnixStream) -> Report {
    let mut bytes = Vec::new();
    connection.read_to_end(&mut bytes).expect("reads");
    serde_json::from_slice(&bytes).expect("a report")
}

#[test]
fn a_report_arrives() {
    let (_dir, path, listener) = listener();
    let mut child = hook(&["PermissionRequest"], Some(&path));
    let input = json!({
        "session_id": "s-1", "cwd": "/w", "hook_event_name": "Stop", "tool_name": "Bash",
        "tool_input": {"command": "ls\u{1b}[0m"},
    });
    feed(&mut child, input.to_string().as_bytes());
    let mut connection = accepted(&listener);
    let report = received(&mut connection);
    assert_eq!(report.token, "the-token");
    assert_eq!(report.event, "PermissionRequest", "not what the input says");
    assert_eq!(report.question.expect("a question").text, "ls[0m");
    assert!(report.at > 1_700_000_000_000_000);
    // It waits until the engine has taken it.
    assert!(child.try_wait().expect("waits").is_none());
    drop(connection);
    is_silent(child, "a good report");
}

/// As Codex runs it: `--tool codex` before the event. A patch in the place of a
/// command is not the question.
#[test]
fn a_codex_report_arrives() {
    let (_dir, path, listener) = listener();
    for (tool, question) in [("Bash", Some("ls")), ("apply_patch", None)] {
        let mut child = hook(&["--tool", "codex", "PermissionRequest"], Some(&path));
        let input =
            json!({"session_id": "s-1", "tool_name": tool, "tool_input": {"command": "ls"}});
        feed(&mut child, input.to_string().as_bytes());
        let mut connection = accepted(&listener);
        let report = received(&mut connection);
        assert_eq!(report.event, "PermissionRequest");
        let text = report.question.map(|it| it.text);
        assert_eq!(text.as_deref(), question, "{tool}");
        drop(connection);
        is_silent(child, tool);
    }
    // Arguments that are not known are reported as nothing.
    for args in [
        &["--tool", "vim", "Stop"][..],
        &["--tool", "codex"],
        &["Stop", "Stop"],
        &["--tool", "codex", "Stop", "x"],
        &[],
    ] {
        let mut child = hook(args, Some(&path));
        feed(&mut child, b"{}");
        is_silent(child, &format!("{args:?}"));
    }
    listener.set_nonblocking(true).expect("sets it");
    assert!(listener.accept().is_err(), "nothing was reported");
}

#[test]
fn nobody_listens() {
    let (dir, path, listener) = listener();
    drop(listener);
    let nothing = dir.path().join("nothing");
    let folder = dir.path().to_owned();
    let long = dir.path().join("x".repeat(200));
    for (what, socket) in [
        ("a socket that nobody has", &path),
        ("no socket", &nothing),
        ("a folder", &folder),
        ("a path that is too long", &long),
    ] {
        let mut child = hook(&["Stop"], Some(socket));
        feed(&mut child, b"{\"session_id\": \"s\"}");
        is_silent(child, what);
    }
    let mut child = hook(&["Stop"], None);
    feed(&mut child, b"{}");
    is_silent(child, "no variables");
    for args in [&[][..], &[""], &["\u{1b}[0m"], &["Stop", "more"]] {
        let mut child = hook(args, Some(&path));
        feed(&mut child, b"{}");
        is_silent(child, "odd arguments");
    }
}

/// The engine accepts and then does nothing, or does not even accept.
#[test]
fn the_engine_is_slow() {
    let (_dir, path, listener) = listener();
    let mut child = hook(&["Stop"], Some(&path));
    feed(&mut child, b"{}");
    let held = accepted(&listener);
    is_silent(child, "never answered");
    drop(held);
    let mut child = hook(&["Stop"], Some(&path));
    feed(&mut child, b"{}");
    is_silent(child, "never accepted");
}

/// So many others wait to be let in that the system refuses the next one.
#[test]
fn the_queue_is_full() {
    let (_dir, path, listener) = listener();
    let mut waiting = Vec::new();
    while let Ok(connection) = UnixStream::connect(&path) {
        waiting.push(connection);
        assert!(waiting.len() < 100_000, "the queue has an end");
    }
    let mut child = hook(&["Stop"], Some(&path));
    feed(&mut child, b"{}");
    // Long enough to be refused, and not long enough to give up.
    thread::sleep(Duration::from_millis(50));
    for _ in &waiting {
        drop(accepted(&listener));
    }
    let mut connection = accepted(&listener);
    assert_eq!(received(&mut connection).event, "Stop");
    drop(connection);
    is_silent(child, "a full queue");
}

/// Input that never ends, with the engine there.
#[test]
fn the_input_does_not_end() {
    let (_dir, path, listener) = listener();
    for begun in ["", "{\"session_id\": \"s-1\", \"prompt\": \"half"] {
        let mut child = hook(&["Stop"], Some(&path));
        let mut stdin = child.stdin.take().expect("piped");
        stdin.write_all(begun.as_bytes()).expect("writes");
        let mut connection = accepted(&listener);
        let report = received(&mut connection);
        assert!(report.cut_off, "the event is told all the same");
        assert_eq!(report.event, "Stop");
        drop(connection);
        is_silent(child, "input that does not end");
        drop(stdin);
    }
}

#[test]
fn input_of_every_kind() {
    let (_dir, path, listener) = listener();
    let answers = thread::spawn(move || {
        let mut sizes = Vec::new();
        for connection in listener.incoming() {
            let mut bytes = Vec::new();
            let mut connection = connection.expect("accepts");
            connection.read_to_end(&mut bytes).expect("reads");
            if bytes == b"over" {
                return sizes;
            }
            assert!(serde_json::from_slice::<Report>(&bytes).is_ok());
            sizes.push(bytes.len());
        }
        sizes
    });
    let huge = format!("{{\"tool_response\": \"{}\"}}", "x".repeat(20_000_000));
    let inputs: [(&str, Vec<u8>); 8] = [
        ("nothing", Vec::new()),
        ("no text", vec![0xff; 100_000]),
        ("zeros", vec![0; 100_000]),
        ("half an object", b"{\"session_id\": ".to_vec()),
        ("deep", "[".repeat(1_000_000).into_bytes()),
        ("huge", huge.into_bytes()),
        ("text after it", b"{} {\"decision\": \"block\"}".to_vec()),
        (
            "a huge question",
            format!(
                "{{\"tool_input\": {{\"command\": \"{}\"}}}}",
                "y".repeat(5_000_000)
            )
            .into_bytes(),
        ),
    ];
    for (what, input) in &inputs {
        for event in ["PermissionRequest", "PostToolUse"] {
            let mut child = hook(&[event], Some(&path));
            feed(&mut child, input);
            is_silent(child, what);
        }
    }
    let mut end = UnixStream::connect(&path).expect("connects");
    end.write_all(b"over").expect("writes");
    drop(end);
    let sizes = answers.join().expect("listens");
    assert!(
        sizes
            .iter()
            .all(|it| *it <= goober_hook::report::REPORT_BYTES)
    );
}

/// Its streams are closed, or go to somebody who does not read.
#[test]
fn closed_streams() {
    let mut command = Command::new("/bin/sh");
    let script = format!("{} Stop <&- >&- 2>&-", env!("CARGO_BIN_EXE_goober-hook"));
    let status = command.args(["-c", &script]).env_clear().status();
    assert_eq!(status.expect("runs").code(), Some(0));
}

/// Not a test: how long it takes, which depends on what else the machine does.
///
/// ```text
/// cargo test --release -p goober-hook -- --ignored hook_latency --nocapture
/// ```
#[test]
#[ignore = "measures, and judges nothing"]
fn hook_latency() {
    let (_dir, path, listener) = listener();
    thread::spawn(move || {
        for connection in listener.incoming().flatten() {
            let mut connection = connection;
            let _ = received(&mut connection);
        }
    });
    let input = json!({"session_id": "s", "tool_response": "x".repeat(20_000)}).to_string();
    let mut times: Vec<_> = (0..300)
        .map(|_| {
            let started = Instant::now();
            let mut child = hook(&["PostToolUse"], Some(&path));
            feed(&mut child, input.as_bytes());
            child.wait().expect("waits");
            started.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "p50 {:?}, p95 {:?}, max {:?}",
        times[150], times[285], times[299]
    );
}
