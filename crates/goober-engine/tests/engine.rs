//! The engine binary, from the outside.

mod common;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::os::unix::process::parent_id;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use common::{Client, ENGINE, Engine, PATIENCE, data_dir, first_line, hello, temp_dir, wait_for};
use goober_protocol::frame::{FrameKind, encode};
use goober_protocol::handshake::PROTOCOL_VERSION;
use nix::sys::resource::{Resource, getrlimit};
use nix::sys::signal::{Signal, kill};
use nix::unistd::{Pid, getsid};
use serde_json::{Value, json};

/// Run the engine to its end.
fn run(args: &[&str], data_dir: Option<&Path>, home: &Path) -> Output {
    let mut command = Command::new(ENGINE);
    command
        .args(args)
        .env("HOME", home)
        .env_remove("GOOBER_DATA_DIR");
    if let Some(dir) = data_dir {
        command.env("GOOBER_DATA_DIR", dir);
    }
    let mut engine = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the engine");
    let started = Instant::now();
    while engine.try_wait().expect("wait").is_none() {
        if started.elapsed() > PATIENCE {
            engine.kill().expect("kill the engine");
            panic!("the engine started instead of giving up");
        }
        thread::sleep(Duration::from_millis(5));
    }
    engine.wait_with_output().expect("read what it printed")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `sh -c` with the engine as `$0`.
fn shell(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script, ENGINE]);
    command
}

// Authentication

#[test]
fn auth_right_token() {
    let engine = Engine::start();
    let mut client = engine.connect();
    client.send(&hello(&engine.token()));
    let reply = client.receive().expect("a reply");
    let expected = json!({
        "welcome": {
            "protocol": PROTOCOL_VERSION,
            "engine_version": env!("CARGO_PKG_VERSION"),
            // `fake` says that this engine was built for tests.
            "capabilities": [
                "agent", "burst", "channel", "chatgpt", "claude_plan", "coding_run",
                "coding_tool", "context", "decisions", "docs", "editors", "engine", "events",
                "fake", "fake_chatgpt", "files", "handoff", "inbox", "limits", "links", "litellm",
                "message", "models", "pr", "price", "profile", "project", "provider",
                "repository", "review", "search", "secrets", "session", "settings", "skill",
                "tasks", "terminal", "thread", "unsent", "usage", "work", "work_layout", "workspace", "worktree",
            ],
            "scopes": ["all"],
        }
    });
    assert_eq!(reply, expected);
    assert_eq!(client.call("engine.ping", json!({})), json!({}));
}

#[test]
fn auth_wrong_token() {
    let engine = Engine::start();
    for token in ["", "0", &"0".repeat(64)] {
        let mut client = engine.connect();
        client.send(&hello(token));
        client.send(&json!({"id": 1, "method": "engine.ping"}));
        let reply = client.receive().expect("a reply");
        assert_eq!(reply["error"]["code"], "unauthorized");
        assert_eq!(reply.as_object().map(|reply| reply.len()), Some(1));
        assert_eq!(client.receive(), None);
    }
    engine.assert_alive();
}

#[test]
fn auth_protocol_mismatch() {
    let engine = Engine::start();
    let mut hello = hello(&engine.token());
    hello["protocol"]["minor"] = json!(PROTOCOL_VERSION.minor + 1);
    let mut client = engine.connect();
    client.send(&hello);
    let reply = client.receive().expect("a reply");
    assert_eq!(reply["error"]["code"], "protocol_mismatch");
    assert_eq!(client.receive(), None);
}

#[test]
fn auth_a_token_lives_as_long_as_its_engine() {
    let engine = Engine::start();
    let token = engine.token();
    engine.signal(Signal::SIGTERM);
    let (_, dir) = engine.wait();

    let engine = Engine::start_in(dir, &mut Command::new(ENGINE));
    assert_ne!(engine.token(), token);
    let mut client = engine.connect();
    client.send(&hello(&token));
    let reply = client.receive().expect("a reply");
    assert_eq!(reply["error"]["code"], "unauthorized");
}

/// What a process connecting with the right token gets: `welcome`, or
/// `refused` when the engine hangs up without a word.
fn try_to_enter(run_dir: &Path) -> &'static str {
    let mut client = wait_for("the engine", || Client::connect(run_dir).ok());
    let token = fs::read_to_string(run_dir.join("token")).expect("token");
    client.send(&hello(&token));
    match client.receive() {
        Some(reply) if reply["welcome"].is_object() => "welcome",
        Some(_) => "error",
        None => "refused",
    }
}

const CLIENT_RUN_DIR: &str = "GOOBER_TEST_RUN_DIR";
const CLIENT_RESULT: &str = "GOOBER_TEST_RESULT";
const CLIENT_ORPHAN: &str = "GOOBER_TEST_ORPHAN";

/// Not a test. The tests below start this binary again, with only this in it,
/// to have a client that is a process of its own.
#[test]
#[ignore = "started by other tests"]
fn client_process() {
    let Some(run_dir) = std::env::var_os(CLIENT_RUN_DIR) else {
        return;
    };
    if std::env::var_os(CLIENT_ORPHAN).is_some() {
        wait_for("launchd to adopt this", || (parent_id() == 1).then_some(()));
    }
    let outcome = try_to_enter(Path::new(&run_dir));
    let result = std::env::var_os(CLIENT_RESULT).expect("where to write");
    let new = Path::new(&result).with_extension("new");
    fs::write(&new, format!("{} {outcome}", std::process::id())).expect("write");
    fs::rename(new, result).expect("rename");
}

/// Start an engine that has `clients`, a piece of shell script in which
/// `$CLIENT` is a client process, running in the process that becomes it.
fn engine_with(clients: &str) -> Engine {
    let dir = temp_dir();
    let client = format!(
        "'{}' --exact client_process --ignored",
        std::env::current_exe().expect("this binary").display()
    );
    let script = format!("{clients}\nexec \"$0\"").replace("$CLIENT", &client);
    let mut command = shell(&script);
    command
        .env(CLIENT_RUN_DIR, data_dir(&dir).join("run"))
        .env("RESULTS", dir.path());
    Engine::start_in(dir, &mut command)
}

/// The pid of a client process, and what it got.
fn result(engine: &Engine, name: &str) -> (String, String) {
    let path = engine.data_dir().with_file_name(name);
    let text = wait_for(name, || fs::read_to_string(&path).ok());
    let (pid, outcome) = text.split_once(' ').expect("pid and outcome");
    (pid.to_owned(), outcome.to_owned())
}

#[test]
fn control_rejects_descendants() {
    let engine = engine_with(
        "GOOBER_TEST_RESULT=\"$RESULTS/child\" $CLIENT >/dev/null 2>&1 &
         (GOOBER_TEST_RESULT=\"$RESULTS/grandchild\" $CLIENT >/dev/null 2>&1; true) &",
    );
    for name in ["child", "grandchild"] {
        let (pid, outcome) = result(&engine, name);
        assert_eq!(outcome, "refused", "{name}");
        let line = format!("pid={pid} reason=descends_from_engine");
        wait_for("the refusal in the log", || {
            engine.log().contains(&line).then_some(())
        });
    }

    // This process started the engine, so it is above it, not below. And a
    // process the engine did not start is let in too.
    assert_eq!(try_to_enter(&engine.run_dir()), "welcome");
    let path = engine.data_dir().with_file_name("sibling");
    let status = Command::new(std::env::current_exe().expect("this binary"))
        .args(["--exact", "client_process", "--ignored"])
        .env(CLIENT_RUN_DIR, engine.run_dir())
        .env(CLIENT_RESULT, &path)
        .stdout(Stdio::null())
        .status()
        .expect("run a client");
    assert!(status.success());
    assert_eq!(result(&engine, "sibling").1, "welcome");
}

/// The limit that docs/SECURITY.md states. If this starts to fail the engine
/// has become stricter, and the documents should say so.
#[test]
fn an_orphaned_descendant_is_not_recognized() {
    let engine = engine_with(
        "(GOOBER_TEST_ORPHAN=1 GOOBER_TEST_RESULT=\"$RESULTS/orphan\" $CLIENT >/dev/null 2>&1 &)",
    );
    assert_eq!(result(&engine, "orphan").1, "welcome");
}

// Who may call what

fn registry() -> Vec<Value> {
    let home = temp_dir();
    let output = run(&["--print-protocol"], None, home.path());
    assert!(output.status.success());
    let printed: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(printed["protocol"], json!(PROTOCOL_VERSION));
    printed["methods"].as_array().expect("methods").clone()
}

/// The compiler refuses a method without an origin; see `origin_enforced` in
/// registry.rs. This is the same promise from the outside, for every method.
#[test]
fn origin_enforced_over_the_whole_registry() {
    // Should one of these requests ever get through, it must not be to the
    // Keychain.
    let engine = Engine::with_keys_in_memory();
    let token = engine.token();
    let methods = registry();
    assert!(!methods.is_empty());
    for method in methods {
        assert_eq!(method["origin"], "app", "{method}");
        let request = json!({"id": 1, "method": method["name"], "params": {}});

        // Without a handshake.
        let mut client = engine.connect();
        client.send(&request);
        let reply = client.receive().expect("a reply");
        assert_eq!(reply["error"]["code"], "unauthorized", "{method}");
        assert_eq!(client.receive(), None);

        // With the right token, as anything but the app, on either channel.
        for kind in [json!("mcp"), json!("hook"), json!("App"), json!(null)] {
            for channel in ["control", "stream"] {
                let mut client = engine.connect();
                let mut hello = hello(&token);
                hello["client_kind"] = kind.clone();
                hello["channel"] = json!(channel);
                client.send(&hello);
                client.send(&request);
                let reply = client.receive().expect("a reply");
                assert_eq!(reply["error"]["code"], "client_kind_refused", "{kind}");
                assert_eq!(client.receive(), None);
            }
        }

        // As the app, on the connection that is not for requests.
        let mut control = engine.enter();
        let mut client = engine.enter_stream(&mut control);
        client.send(&request);
        assert_eq!(client.receive(), None);
    }
}

// Files

fn mode(path: &Path) -> u32 {
    let found = fs::symlink_metadata(path).expect("metadata");
    found.permissions().mode() & 0o7777
}

#[test]
fn perms() {
    let dir = temp_dir();
    let engine = Engine::start_in(dir, &mut shell("umask 0; exec \"$0\""));
    let run_dir = engine.run_dir();
    assert_eq!(mode(&engine.data_dir()), 0o700);
    assert_eq!(mode(&run_dir), 0o700);
    assert_eq!(mode(&run_dir.join("engine.sock")), 0o600);
    assert_eq!(mode(&run_dir.join("hook.sock")), 0o600);
    assert_eq!(mode(&run_dir.join("token")), 0o600);
    assert_eq!(mode(&run_dir.join("lock")), 0o600);
    let mut names: Vec<_> = fs::read_dir(&run_dir)
        .expect("list")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    names.sort();
    assert_eq!(names, ["engine.sock", "hook.sock", "lock", "token"]);
}

#[test]
fn perms_of_an_opened_up_run_directory_are_restored() {
    // Whatever the mask is, and for one permission too many as for all.
    for (found, mask) in [(0o777, "000"), (0o755, "022"), (0o701, "000")] {
        let dir = temp_dir();
        let data = data_dir(&dir);
        let run_dir = data.join("run");
        fs::create_dir_all(&run_dir).expect("create");
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).expect("chmod");
        fs::set_permissions(&run_dir, fs::Permissions::from_mode(found)).expect("chmod");
        let engine = Engine::start_in(dir, &mut shell(&format!("umask {mask}; exec \"$0\"")));
        assert_eq!(mode(&engine.run_dir()), 0o700, "from {found:03o}");
    }
}

#[test]
fn perms_that_let_others_in_are_refused() {
    let dir = temp_dir();
    let data = data_dir(&dir);
    fs::create_dir(&data).expect("create");
    // Everybody, the group alone, and others alone.
    for found in [0o777, 0o720, 0o702] {
        fs::set_permissions(&data, fs::Permissions::from_mode(found)).expect("chmod");
        let output = run(&[], Some(&data), dir.path());
        assert_eq!(output.status.code(), Some(1), "{found:03o}");
        assert!(stderr(&output).contains("unsafe_dir"), "{output:?}");
        assert!(!data.join("run").exists());
    }

    // Somebody else's directory behind a link is not a run directory.
    let data = dir.path().join("linked");
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir(&data).expect("create");
    fs::create_dir(&elsewhere).expect("create");
    std::os::unix::fs::symlink(&elsewhere, data.join("run")).expect("link");
    let output = run(&[], Some(&data), dir.path());
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read_dir(&elsewhere).expect("list").count(), 0);
}

#[test]
fn a_socket_path_that_does_not_fit_is_explained() {
    let dir = temp_dir();
    // `/run/engine.sock` takes 16 bytes of the 103.
    let fill = |length: usize| {
        let used = dir.path().as_os_str().len() + 1;
        dir.path().join("d".repeat(length - 16 - used))
    };
    let too_long = fill(104);
    let output = run(&[], Some(&too_long), dir.path());
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("socket_path_too_long"), "{message}");
    assert!(message.contains("104 bytes"), "{message}");
    assert!(message.contains("allows 103"), "{message}");
    assert!(!too_long.exists(), "nothing was created");

    // The longest path that fits works.
    let mut engine = Command::new(ENGINE)
        .env("GOOBER_DATA_DIR", fill(103))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the engine");
    let ready = first_line(engine.stdout.take().expect("stdout"));
    let entered = ready.map(|_| try_to_enter(&fill(103).join("run")));
    engine.kill().expect("kill the engine");
    engine.wait().expect("wait for the engine");
    assert_eq!(entered, Some("welcome"));
}

// Starting and stopping

#[test]
fn single_instance() {
    let engine = Engine::start();
    let socket = engine.run_dir().join("engine.sock");
    let before = (engine.token(), fs::metadata(&socket).expect("socket").ino());
    for args in [&[][..], &["--daemonize"]] {
        let output = run(args, Some(&engine.data_dir()), Path::new("/"));
        assert_eq!(output.status.code(), Some(75), "{output:?}");
        assert!(stderr(&output).contains("already_running"), "{output:?}");
        assert!(output.stdout.is_empty());
    }
    let after = (engine.token(), fs::metadata(&socket).expect("socket").ino());
    assert_eq!(after, before);
    engine.assert_alive();
}

#[test]
fn single_instance_after_a_crash() {
    let engine = Engine::start();
    let token = engine.token();
    engine.signal(Signal::SIGKILL);
    let (_, dir) = engine.wait();
    let run_dir = data_dir(&dir).join("run");
    assert!(run_dir.join("engine.sock").exists(), "a stale socket");
    // A crash while starting leaves these.
    UnixListener::bind(run_dir.join("engine.new")).expect("bind");
    fs::write(run_dir.join("token.new"), "half a tok").expect("write");

    let engine = Engine::start_in(dir, &mut Command::new(ENGINE));
    assert_ne!(engine.token(), token);
    assert!(!engine.run_dir().join("engine.new").exists());
    assert!(!engine.run_dir().join("token.new").exists());
    engine.assert_alive();
}

#[test]
fn sigterm_and_sigint_stop_the_engine_cleanly() {
    for signal in [Signal::SIGTERM, Signal::SIGINT] {
        let engine = Engine::start();
        let mut client = engine.enter();
        engine.signal(signal);
        assert_eq!(client.receive(), None);
        let (status, dir) = engine.wait();
        assert_eq!(status.code(), Some(0));
        let left: Vec<_> = fs::read_dir(data_dir(&dir).join("run"))
            .expect("list")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(left, ["lock"]);
    }
}

/// Ends a detached engine, which is nobody's child, when the test is over.
struct Detached(Pid);

impl Drop for Detached {
    fn drop(&mut self) {
        let _ = kill(self.0, Signal::SIGKILL);
    }
}

#[test]
fn daemonize() {
    let dir = temp_dir();
    let output = run(&["--daemonize"], Some(&data_dir(&dir)), dir.path());
    assert!(output.status.success(), "{output:?}");
    let ready: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let pid = Pid::from_raw(ready["pid"].as_i64().expect("pid") as i32);
    let engine = Detached(pid);

    // It has a session of its own, and it answers.
    assert_eq!(getsid(Some(pid)), Ok(pid));
    let run_dir = data_dir(&dir).join("run");
    assert_eq!(try_to_enter(&run_dir), "welcome");
    let log = data_dir(&dir).join("logs/engine.log");
    assert_eq!(mode(&log), 0o600);
    assert_eq!(mode(log.parent().expect("parent")), 0o700);

    kill(pid, Signal::SIGTERM).expect("stop the engine");
    wait_for("the engine to end", || {
        kill(pid, None).is_err().then_some(())
    });
    std::mem::forget(engine);
    let log = fs::read_to_string(log).expect("log");
    assert!(log.contains("ready"), "{log}");
    assert!(log.contains("stopped"), "{log}");
    assert!(!run_dir.join("engine.sock").exists());
}

#[test]
fn nofile() {
    let engine = Engine::start_in(temp_dir(), &mut shell("ulimit -Sn 256; exec \"$0\""));
    let (_, hard) = getrlimit(Resource::RLIMIT_NOFILE).expect("limit");
    let expected = hard.min(10_240);
    assert!(expected > 256);
    let line = format!("open file limit before=256 soft={expected}");
    assert!(engine.log().contains(&line), "{}", engine.log());
}

#[cfg(debug_assertions)] // Release builds default to the real directory.
#[test]
fn data_dir_guard() {
    let home = temp_dir();
    let real = goober_paths::live_data_dir(home.path());
    for (data_dir, code) in [
        (None, "data_dir_required"),
        (Some(real.as_path()), "data_dir_is_live"),
    ] {
        for args in [&[][..], &["--daemonize"]] {
            let output = run(args, data_dir, home.path());
            assert_eq!(output.status.code(), Some(1));
            assert!(stderr(&output).contains(code), "{output:?}");
        }
    }
    assert_eq!(fs::read_dir(home.path()).expect("list").count(), 0);
}

/// How the app asks, with HOME as the only variable.
fn print_data_dir(home: &Path, data_dir: Option<&Path>) -> Output {
    let mut command = Command::new(ENGINE);
    command
        .arg("--print-data-dir")
        .env_clear()
        .env("HOME", home);
    if let Some(dir) = data_dir {
        command.env("GOOBER_DATA_DIR", dir);
    }
    command.current_dir("/").output().expect("run the engine")
}

/// A release build says where the user's data is. A development build has no
/// such place and refuses as it does when it starts. Neither makes anything.
#[test]
fn print_data_dir_says_and_does_nothing() {
    let home = temp_dir();
    let live = goober_paths::live_data_dir(home.path());
    let refused = |output: Output, code: &str| {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(stderr(&output).contains(code), "{output:?}");
    };
    let line = |dir: &Path| format!("{}\n", dir.display()).into_bytes();

    let asked = print_data_dir(home.path(), None);
    if cfg!(debug_assertions) {
        refused(asked, "data_dir_required");
        refused(print_data_dir(home.path(), Some(&live)), "data_dir_is_live");
    } else {
        assert!(asked.status.success(), "{asked:?}");
        assert_eq!(asked.stdout, line(&live));
        assert_eq!(stderr(&asked), "");
        // What cannot be found from everywhere is no answer.
        for home in ["", "home"] {
            refused(print_data_dir(Path::new(home), None), "home_unset");
        }
    }
    // One that was chosen is the one it would use, in either build.
    let chosen = home.path().join("chosen");
    let asked = print_data_dir(home.path(), Some(&chosen));
    assert!(asked.status.success(), "{asked:?}");
    assert_eq!(asked.stdout, line(&chosen));
    let relative = print_data_dir(home.path(), Some(Path::new("chosen")));
    refused(relative, "data_dir_not_absolute");
    assert_eq!(fs::read_dir(home.path()).expect("list").count(), 0);
}

#[test]
fn version_and_usage() {
    let home = temp_dir();
    let output = run(&["--version"], None, home.path());
    let expected = concat!("goober-engine ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    for wrong in [&["--port"][..], &["--version", "x"]] {
        assert_eq!(run(wrong, None, home.path()).status.code(), Some(2));
    }
}

// What must never happen

/// `lsof` output for one process.
fn lsof(engine: &Engine, filter: &[&str]) -> String {
    let pid = engine.pid().to_string();
    let output = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-p", &pid])
        .args(filter)
        .output()
        .expect("run lsof");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn no_tcp() {
    let engine = Engine::start();
    let _client = engine.enter();
    // It does see this process and its socket.
    assert!(lsof(&engine, &["-U"]).contains("engine"));
    assert_eq!(lsof(&engine, &["-iTCP"]), "");
    assert_eq!(lsof(&engine, &["-i"]), "");
}

#[test]
fn the_token_is_never_logged() {
    let dir = temp_dir();
    let engine = Engine::start_in(dir, Command::new(ENGINE).env("GOOBER_LOG", "trace"));
    let token = engine.token();
    let wrong = "deadbeef".repeat(8);

    let mut client = engine.enter();
    assert_eq!(client.call("engine.ping", json!({})), json!({}));
    // As parameters, as a method name, and after the handshake.
    client.call("engine.ping", json!({"token": token}));
    client.call("engine.ping", json!(token));
    client.call(&token, json!({}));
    client.send(&hello(&token));
    assert_eq!(client.receive(), None);
    let mut hellos = vec![hello(&wrong), json!(token), json!([token]), json!({})];
    for field in ["protocol", "client_kind", "channel", "token"] {
        let mut hello = hello(&token);
        hello[field] = json!({ &token: token });
        hellos.push(hello);
    }
    for hello in hellos {
        let mut client = engine.connect();
        client.send(&hello);
        let reply = client.receive().expect("a reply").to_string();
        assert!(!reply.contains(&token) && !reply.contains(&wrong));
        assert_eq!(client.receive(), None);
    }
    // Without a frame around it.
    let mut client = engine.connect();
    client.send_bytes(token.as_bytes());
    assert_eq!(client.receive(), None);

    let pid = engine.pid();
    engine.signal(Signal::SIGTERM);
    let (_, dir) = engine.wait();
    let log = fs::read_to_string(dir.path().join("log")).expect("log");
    // The log did see all of that.
    for seen in [
        "connected",
        "answered",
        "unauthorized",
        "stopped",
        "bad_frame",
    ] {
        assert!(log.contains(seen), "{seen} is missing for {pid}:\n{log}");
    }
    // Not even a part of it.
    for part in [&token[..8], &token[56..], &wrong[..8]] {
        assert!(!log.contains(part), "{log}");
    }
}

/// Damaged and cut-off frames, before and after the handshake.
#[test]
fn hostile_frames_do_not_hurt_the_engine() {
    let engine = Engine::start();
    let greeting = encode(
        FrameKind::Control,
        &[hello(&engine.token()).to_string().as_bytes()],
    )
    .expect("encode");
    let mut random = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |limit: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random >> 8) as usize % limit
    };
    let (mut welcomed, mut rejected, mut dropped) = (0, 0, 0);
    for round in 0..400 {
        let mut client = engine.connect();
        let mut bytes = greeting.clone();
        let noise: Vec<u8> = (0..next(200)).map(|_| next(256) as u8).collect();
        match round % 4 {
            // Past the handshake, noise, bare and in a good frame.
            0 => bytes.extend(noise),
            1 => bytes.extend(encode(FrameKind::Control, &[&noise]).expect("encode")),
            damage => {
                for _ in 0..1 + next(3) {
                    let at = next(bytes.len());
                    bytes[at] = next(256) as u8;
                }
                if damage == 3 {
                    bytes.truncate(next(bytes.len() + 1));
                }
            }
        }
        client.send_bytes(&bytes);
        client.finish_sending();
        // Wait for the end, or the engine would find most of these gone before
        // it has read them.
        match client.receive() {
            Some(reply) if reply["welcome"].is_object() => welcomed += 1,
            Some(_) => rejected += 1,
            None => dropped += 1,
        }
        while client.receive().is_some() {}
    }
    assert!(welcomed >= 200, "{welcomed} {rejected} {dropped}");
    assert!(
        rejected > 0 && dropped > 0,
        "{welcomed} {rejected} {dropped}"
    );
    engine.assert_alive();
    let log = engine.log();
    assert!(!log.contains("panicked"), "{log}");
    assert!(!log.contains(&engine.token()), "{log}");
}
