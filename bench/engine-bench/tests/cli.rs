//! Runs the built program end to end, small.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

#[path = "../src/protocol.rs"]
#[allow(dead_code)]
mod protocol;
use protocol::{CONTROL, CREDIT, OUTPUT, read_frame, write_frame};

fn bench(data_dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_engine-bench"));
    command.args(args).env("GOOBER_DATA_DIR", data_dir);
    command
}

fn report(args: &[&str]) -> Value {
    let dir = tempfile::tempdir().expect("temp dir");
    let output = bench(dir.path(), args).output().expect("run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    serde_json::from_slice(&output.stdout).expect("JSON report")
}

/// JSON has no way to write a number that is not finite, so one of those is
/// missing here.
fn number(report: &Value, key: &str) -> f64 {
    let number = report[key].as_f64();
    number.unwrap_or_else(|| panic!("{key} is {}", report[key]))
}

/// The rate is what the report says was done, over the time it says that took.
/// How high it is depends on the machine, and judging that is for whoever reads
/// the report. `rounding` is how far the rounded numbers may be apart.
fn assert_rate(report: &Value, rate: &str, amount: f64, time: &str, rounding: f64) {
    let (said, time) = (number(report, rate), number(report, time));
    assert!(said > 0.0, "{rate} is 0");
    let off = (said - amount / time).abs();
    assert!(off <= rounding, "{rate} is {said}: {amount} in {time} s");
}

#[test]
fn run_reports_every_field_for_every_grid() {
    for grid in ["screen", "alacritty2000", "none"] {
        let report = report(&[
            "run",
            "--sessions=3",
            "--active=1",
            "--scrollback=2500",
            "--duration=1",
            "--idle-duration=1",
            "--grid",
            grid,
        ]);
        for key in [
            "cols",
            "rows",
            "duration_s",
            "engine_footprint_mb",
            "engine_rss_mb",
            "spawn_p95_ms",
            "snapshot_p95_ms",
            "samples",
            "uptime_at_measurement_s",
        ] {
            assert!(number(&report, key) > 0.0, "{grid}: {key} is 0");
        }
        // An engine with nothing to do may well use none.
        for key in ["cpu_idle_pct", "cpu_active_pct"] {
            assert!(number(&report, key) >= 0.0, "{grid}: {key}");
        }
        assert_eq!(report["grid_mode"], grid);
        let history = report["live_history_lines_max"].as_u64();
        let expected = if grid == "alacritty2000" { 2_000 } else { 0 };
        assert_eq!(history, Some(expected), "{grid}");
        assert!(number(&report, "stream_s") >= number(&report, "duration_s"));
        let streamed = number(&report, "stream_bytes") / 1e6;
        assert_rate(&report, "stream_mb_per_s", streamed, "stream_s", 0.002);
    }
}

#[test]
fn sqlite_reports_commits_and_rate() {
    let report = report(&["sqlite", "--events-per-sec=500", "--seconds=1"]);
    let steps = [
        "p50_commit_ms",
        "p95_commit_ms",
        "p99_commit_ms",
        "max_commit_ms",
    ];
    let steps = steps.map(|key| number(&report, key));
    assert!(steps[0] > 0.0 && steps.is_sorted(), "{steps:?}");
    // One event in each commit, unless told otherwise.
    assert_eq!(report["commits"], report["events"]);
    assert!(number(&report, "elapsed_s") >= number(&report, "seconds"));
    let events = number(&report, "events");
    assert_rate(
        &report,
        "sustained_events_per_sec",
        events,
        "elapsed_s",
        1.0,
    );
    assert_eq!(report["journal_mode"], "wal");
}

#[test]
fn the_live_data_directory_is_refused() {
    let home = std::env::var("HOME").expect("HOME");
    let live = goober_paths::live_data_dir(Path::new(&home));
    let output = bench(&live, &["sqlite", "--seconds=1"])
        .output()
        .expect("run");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("data_dir_is_live"));
}

struct Server {
    child: Child,
    out: BufReader<ChildStdout>,
    socket: UnixStream,
    next: u64,
    output: BTreeMap<u32, Vec<u8>>,
    _dir: tempfile::TempDir,
}

impl Server {
    fn start(args: &[&str]) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("gb-")
            .tempdir()
            .expect("temp dir");
        let mut child = bench(dir.path(), args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start");
        let mut out = BufReader::new(child.stdout.take().expect("stdout"));
        let mut line = String::new();
        out.read_line(&mut line).expect("ready line");
        let ready: Value = serde_json::from_str(&line).expect("ready JSON");
        let socket = ready["socket"].as_str().expect("socket path");
        let socket = UnixStream::connect(socket).expect("connect");
        // Only so that a server that hangs does not hang the test.
        let limit = Some(Duration::from_secs(60));
        socket.set_read_timeout(limit).expect("timeout");
        Self {
            child,
            out,
            socket,
            next: 0,
            output: BTreeMap::new(),
            _dir: dir,
        }
    }

    /// Read one frame. Output is filed by terminal; control is returned.
    fn read(&mut self) -> Option<Value> {
        let frame = read_frame(&mut self.socket).expect("read").expect("frame");
        if frame.kind == CONTROL {
            return Some(serde_json::from_slice(&frame.payload).expect("JSON"));
        }
        assert_eq!(frame.kind, OUTPUT);
        let (id, data) = frame.payload.split_at(4);
        let id = u32::from_be_bytes(id.try_into().expect("id"));
        self.output.entry(id).or_default().extend(data);
        None
    }

    fn call(&mut self, method: &str, params: &Value) -> Value {
        self.next += 1;
        let request = json!({"id": self.next, "method": method, "params": params});
        let request = request.to_string();
        write_frame(&mut self.socket, CONTROL, &[request.as_bytes()]).expect("write");
        loop {
            if let Some(response) = self.read()
                && response["id"] == self.next
            {
                return response;
            }
        }
    }

    fn credit(&mut self, terminal: u32, bytes: u32) {
        let parts = [&terminal.to_be_bytes()[..], &bytes.to_be_bytes()];
        write_frame(&mut self.socket, CREDIT, &parts).expect("write");
    }

    fn received(&self, terminal: u32) -> usize {
        self.output.get(&terminal).map_or(0, Vec::len)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Closing its input ends the server, which ends its terminals.
        drop(self.child.stdin.take());
        let mut rest = String::new();
        let _ = self.out.read_line(&mut rest);
        let _ = self.child.wait();
    }
}

#[test]
fn the_stream_server_attaches_streams_and_honours_credit() {
    let mut server = Server::start(&["serve", "--sessions=2", "--active=0", "--scrollback=100"]);
    let list = server.call("list", &json!({}));
    assert_eq!(list["result"]["terminals"], json!([0, 1]));

    // The snapshot needs no credit.
    let attach = server.call("attach", &json!({"terminal": 1}));
    let snapshot = attach["result"]["snapshot_bytes"].as_u64().expect("size") as usize;
    while server.received(1) < snapshot {
        server.read();
    }
    let text = String::from_utf8_lossy(&server.output[&1]).into_owned();
    assert!(text.contains("0001 000099"), "the last line is missing");

    let params = json!({"program": ["--wait", "flood", "--mb=3"], "cols": 120, "rows": 40});
    let spawned = server.call("spawn", &params);
    let flood = spawned["result"]["terminal"].as_u64().expect("id") as u32;
    let attach = server.call("attach", &json!({ "terminal": flood }));
    let snapshot = attach["result"]["snapshot_bytes"].as_u64().expect("size") as usize;
    server.call("input", &json!({"terminal": flood, "data": "\r"}));

    // Without credit nothing more arrives, however much is printed.
    std::thread::sleep(Duration::from_millis(500));
    server.call("list", &json!({}));
    assert_eq!(server.received(flood), snapshot);

    // With some credit, exactly that much does.
    server.credit(flood, 100_000);
    while server.received(flood) < snapshot + 100_000 {
        server.read();
    }
    std::thread::sleep(Duration::from_millis(300));
    server.call("list", &json!({}));
    assert_eq!(server.received(flood), snapshot + 100_000);

    // With plenty, everything does, followed by the end.
    server.credit(flood, u32::MAX);
    loop {
        if let Some(event) = server.read() {
            assert_eq!(event, json!({"event": "ended", "terminal": flood}));
            break;
        }
    }
    let stats = server.call("stats", &json!({}));
    let printed = stats["result"]["terminals"]
        .as_array()
        .and_then(|all| all.iter().find(|one| one["terminal"] == flood))
        .and_then(|one| one["output_bytes"].as_u64());
    assert_eq!(printed, Some((server.received(flood) - snapshot) as u64));

    let screen = server.call("screen", &json!({"terminal": 0}));
    assert_eq!(screen["result"]["cells"].as_array().map(Vec::len), Some(40));
    let unknown = server.call("attach", &json!({"terminal": 99}));
    assert_eq!(unknown["error"], "no such terminal");
}

#[test]
fn a_keystroke_comes_back_without_waiting_to_fill_a_frame() {
    let mut server = Server::start(&["serve", "--sessions=0"]);
    let params = json!({"program": ["echo"], "cols": 80, "rows": 24});
    let id = server.call("spawn", &params)["result"]["terminal"].as_u64();
    let id = id.expect("id") as u32;
    server.call("attach", &json!({ "terminal": id }));
    server.credit(id, 1_000_000);
    while !server
        .output
        .get(&id)
        .is_some_and(|out| String::from_utf8_lossy(out).contains("ready"))
    {
        server.read();
    }
    // One byte is far from a full frame, and nothing follows it. A server that
    // waits for more hangs here.
    for _ in 0..20 {
        let before = server.received(id);
        server.call("input", &json!({"terminal": id, "data": "x"}));
        while server.received(id) == before {
            server.read();
        }
    }
}
