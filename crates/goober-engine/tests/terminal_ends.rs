//! How terminals end: one by one, with the engine, and when there is no room
//! for another.

mod common;
mod terminal;

use std::process::Command;
use std::time::{Duration, Instant};

use common::{Engine, temp_dir, wait_for};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use terminal::{App, MUCH, Seen, start, start_with};

/// The processes of a group, as `ps` sees them.
fn group(leader: &str) -> Vec<String> {
    let ps = Command::new("/bin/ps")
        .args(["-o", "pid=", "-g", leader])
        .output()
        .expect("runs ps");
    let pids = String::from_utf8_lossy(&ps.stdout).into_owned();
    pids.split_whitespace().map(str::to_owned).collect()
}

fn pid_of(app: &mut App, id: &str) -> String {
    app.look(id)["pid"].to_string()
}

#[test]
fn terminal_cleanup() {
    let engine = start();
    let mut app = App::enter(&engine);
    // One that goes when the terminal hangs up, and one that does not.
    for (trap, quick) in [("", true), ("trap '' HUP;", false)] {
        let script = format!("{trap} sleep 300 & echo ready; wait");
        let id = app.spawn(&["sh", "-c", &script]);
        let view = app.attach(&id, MUCH);
        app.read_to(view, "ready");
        let leader = pid_of(&mut app, &id);
        assert_eq!(group(&leader).len(), 2, "the shell and what it started");

        let started = Instant::now();
        app.call("terminal.close", json!({ "id": id }));
        if !quick {
            assert!(started.elapsed() >= Duration::from_secs(3), "no time to go");
        }
        // The last ones may be on their way out still.
        wait_for("the group to go", || {
            group(&leader).is_empty().then_some(())
        });
        let signal = app.query(&format!(
            "SELECT json_extract(payload, '$.data.signal') FROM events
             WHERE kind = 'terminal.exited' AND entity_id = '{id}'"
        ));
        assert_eq!(signal, [[if quick { "SIGHUP" } else { "SIGKILL" }]]);
    }
    // What a program leaves running ends with it, as with any other child of
    // the engine.
    let id = app.spawn(&["sh", "-c", "sleep 300 & exit 0"]);
    let leader = pid_of(&mut app, &id);
    app.wait_for_state(&id, "exited");
    wait_for("the group to go", || {
        group(&leader).is_empty().then_some(())
    });
}

/// A shell gives each job a group of its own, so the jobs are not in the group
/// that is killed. They hear of it from the shell and from the system.
#[test]
fn jobs_of_an_interactive_shell_are_hung_up() {
    for shell in ["/bin/zsh", "/bin/bash"] {
        let engine = start_with(temp_dir(), |command| {
            command.env("SHELL", shell);
        });
        let mut app = App::enter(&engine);
        let id = app.spawn_with(json!({"cols": 200, "rows": 24}));
        let view = app.attach(&id, MUCH);
        app.input(&id, "sleep 300 & echo job=$!=; sleep 301\r");
        let job = job(&mut app, view, "job");
        let leader = pid_of(&mut app, &id);
        // The one in the foreground has taken the terminal over.
        let foreground = wait_for("the second job", || {
            let front = ps("tpgid=", &leader);
            (front != leader && front != job).then_some(front)
        });
        for started in [&job, &foreground] {
            wait_until_it_sleeps(started);
        }
        app.call("terminal.close", json!({ "id": id }));
        for group_id in [&leader, &job, &foreground] {
            wait_for("a group to go", || group(group_id).is_empty().then_some(()));
        }
    }
}

/// A shell can be too late to pass the hangup on, because the machine is busy or
/// because it is busy itself. It is killed then. Its jobs still hear of it, and
/// those that do not want to may stay.
#[test]
fn jobs_of_a_killed_shell_are_hung_up() {
    for shell in ["/bin/zsh", "/bin/bash"] {
        let engine = start_with(temp_dir(), |command| {
            command.env("SHELL", shell);
        });
        let mut app = App::enter(&engine);
        let id = app.spawn_with(json!({"cols": 200, "rows": 24}));
        let view = app.attach(&id, MUCH);
        app.input(&id, "nohup sleep 302 >/dev/null 2>&1 & echo stays=$!=\r");
        let stays = job(&mut app, view, "stays");
        wait_until_it_sleeps(&stays);
        // The shell hears the hangup and does nothing about it.
        app.input(&id, "trap : HUP; sleep 300 & echo goes=$!=\r");
        let goes = job(&mut app, view, "goes");
        wait_until_it_sleeps(&goes);

        app.call("terminal.close", json!({ "id": id }));
        wait_for("the job to go", || group(&goes).is_empty().then_some(()));
        assert_eq!(group(&stays), [stays.as_str()]);
        let stays = nix::unistd::Pid::from_raw(stays.parse().expect("a pid"));
        nix::sys::signal::kill(stays, Signal::SIGKILL).expect("still runs");
    }
}

/// Wait for the shell to say `name=`, a pid and `=`, and return the pid.
fn job(app: &mut App, view: u32, name: &str) -> String {
    let name = format!("{name}=");
    let find = |seen: &Seen| {
        let text = String::from_utf8_lossy(&seen.bytes).into_owned();
        let digits = |it: &str| !it.is_empty() && it.bytes().all(|byte| byte.is_ascii_digit());
        let mut parts = text.split(&name).skip(1);
        parts.find_map(|part| {
            let (job, _) = part.split_once('=')?;
            digits(job).then(|| job.to_owned())
        })
    };
    let seen = app.read_until(view, |seen| find(seen).is_some());
    find(seen).expect("a job")
}

/// Wait until a job has become the program it is for. Before that it is a copy
/// of the shell, and zsh can lose a hangup that comes so early.
fn wait_until_it_sleeps(job: &str) {
    wait_for("the job to sleep", || {
        ps("comm=", job).ends_with("sleep").then_some(())
    });
}

fn ps(column: &str, pid: &str) -> String {
    let mut ps = Command::new("/bin/ps");
    let output = ps
        .args(["-o", column, "-p", pid])
        .output()
        .expect("runs ps");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn terminal_recovery() {
    let engine = start();
    let mut app = App::enter(&engine);
    let running = app.spawn(&["sleep", "300"]);
    let ended = app.spawn(&["true"]);
    app.wait_for_state(&ended, "exited");
    let leader = pid_of(&mut app, &running);

    engine.signal(Signal::SIGKILL);
    let (_, dir) = engine.wait();
    // The system hangs up the programs of an engine that is gone.
    wait_for("the program to go", || {
        group(&leader).is_empty().then_some(())
    });
    let engine = start_with(dir, |_| {});
    let mut app = App::enter(&engine);
    let found = app.call("terminal.get", json!({ "id": running }));
    assert_eq!(found["value"]["state"], "lost");
    assert_eq!(found["value"]["screen"], Value::Null);
    let found = app.call("terminal.get", json!({ "id": ended }));
    assert_eq!(found["value"]["state"], "exited");
    let attach = json!({"id": running, "view": 1, "credit": 0});
    assert_eq!(app.code("terminal.attach", attach), "terminal_not_found");
    let events = app.query("SELECT entity_id FROM events WHERE kind = 'terminal.lost'");
    assert_eq!(events, [[running]]);
}

/// Stopping the engine ends its terminals, and writes down how.
#[test]
fn terminals_end_with_the_engine() {
    let engine = start();
    let mut app = App::enter(&engine);
    let polite = app.spawn(&["sleep", "300"]);
    let stubborn = app.spawn(&[
        "sh",
        "-c",
        "trap '' HUP; echo ready; while :; do sleep 1; done",
    ]);
    let view = app.attach(&stubborn, MUCH);
    app.read_to(view, "ready");
    let leaders = [&polite, &stubborn].map(|id| pid_of(&mut app, id));
    engine.signal(Signal::SIGTERM);
    let (status, dir) = engine.wait();
    assert!(status.success());
    for leader in &leaders {
        wait_for("a group to go", || group(leader).is_empty().then_some(()));
    }
    let engine = start_with(dir, |_| {});
    let mut app = App::enter(&engine);
    for id in [polite, stubborn] {
        let found = app.call("terminal.get", json!({ "id": id }));
        assert_eq!(found["value"]["state"], "exited");
    }
}

/// The app goes away and comes back, and its terminals are still there.
#[test]
fn terminals_outlive_the_app() {
    let engine = start();
    let mut app = App::enter(&engine);
    let id = app.spawn(&["sh"]);
    let view = app.attach(&id, MUCH);
    app.input(&id, "word=kept\r");
    app.read_to(view, "word=kept");
    drop(app);

    // The engine may not have noticed yet that the first one left.
    let mut app = App::enter(&engine);
    let input = json!({"id": id, "data": "echo \"$word\" | tr k K\r"});
    wait_for("the terminal to be free", || {
        let answer = app.ask("terminal.input", input.clone());
        let code = answer["error"]["code"].as_str();
        assert!(code.is_none_or(|code| code == "terminal_in_use"));
        code.is_none().then_some(())
    });
    let view = app.attach(&id, MUCH);
    app.read_to(view, "Kept");
}

/// With few descriptors an engine can hold fewer terminals, says so, and still
/// has enough left for the app.
#[test]
fn terminal_fd_limit() {
    let dir = temp_dir();
    let home = terminal::home(&dir);
    std::fs::create_dir_all(&home).expect("makes a home");
    // The hard limit, so that the engine cannot raise it.
    let mut command = Command::new("/bin/sh");
    command
        .env_clear()
        .env("HOME", &home)
        .env("SHELL", "/bin/sh")
        .args(["-c", "ulimit -n 100; exec \"$0\" \"$@\""])
        .arg(std::env::current_exe().expect("this binary"));
    let engine = Engine::played_by("terminal::engine_process", dir, command);
    let mut app = App::enter(&engine);
    let spawn = json!({"argv": ["cat"], "cols": 80, "rows": 24});
    let mut started = Vec::new();
    let code = loop {
        let answer = app.ask("terminal.spawn", spawn.clone());
        match answer["result"]["value"]["id"].as_str() {
            Some(id) => started.push(id.to_owned()),
            None => break answer["error"]["code"].clone(),
        }
        assert!(started.len() < 100, "the limit had no effect");
    };
    assert_eq!(code, "pty_unavailable");
    assert!(started.len() >= 10, "only {} terminals", started.len());
    // The failed one is not in the list.
    let count = started.len().to_string();
    assert_eq!(app.query("SELECT count(*) FROM terminal"), [[count]]);

    // There is still room for connections, and what runs is unharmed.
    let mut connected: Vec<_> = (0..10).map(|_| engine.enter()).collect();
    for client in &mut connected {
        assert_eq!(client.call("engine.ping", json!({})), json!({}));
    }
    drop(connected);
    let view = app.attach(&started[0], MUCH);
    app.input(&started[0], "still here\r");
    app.read_to(view, "still here");

    // Closing one makes room.
    let last = started.pop().expect("a terminal");
    app.call("terminal.close", json!({ "id": last }));
    app.spawn(&["cat"]);
}
