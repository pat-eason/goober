//! Starting, typing, resizing, ending: terminals over the real socket.

mod common;
mod terminal;

use std::fs;

use common::{Engine, temp_dir, wait_for};
use goober_protocol::terminal::TerminalLimits;
use serde_json::{Value, json};
use terminal::{App, MUCH, home, read_file, start, start_with};

#[test]
fn terminal_basic() {
    let engine = start();
    let mut app = App::enter(&engine);
    let id = app.spawn(&["sh"]);
    let view = app.attach(&id, MUCH);
    app.input(&id, "echo h'i'\r");
    app.read_to(view, "\nhi\r\n");

    app.input(&id, "stty size\r");
    app.read_to(view, "\n24 80\r\n");
    app.call(
        "terminal.resize",
        json!({"id": id, "cols": 100, "rows": 30}),
    );
    app.input(&id, "stty size\r");
    app.read_to(view, "\n30 100\r\n");
    let list = app.call("terminal.list", json!({}));
    let screen =
        json!({"cols": 100, "rows": 30, "finishing": false, "activity": null, "title": null});
    assert_eq!(list["items"][0]["screen"], screen);

    // Whoever sees the end finds it written down.
    app.input(&id, "exit 7\r");
    app.read_until(view, |seen| seen.ended);
    let ended = app.call("terminal.get", json!({ "id": id }));
    assert_eq!(ended["value"]["state"], "exited");
    assert_eq!(ended["value"]["exit_code"], 7);
}

/// A view ends only once the end of its program is written down. When that
/// fails it ends all the same, and its last output never waits for it.
#[test]
fn a_view_ends_when_the_end_cannot_be_stored() {
    let engine = start();
    let mut app = App::enter(&engine);
    let id = app.spawn(&["sh", "-c", "read line; echo last; exit 7"]);
    let view = app.attach(&id, MUCH);
    // Nobody else can write while another program does, and the engine does not
    // wait for that for ever.
    let other = rusqlite::Connection::open(engine.data_dir().join("goober.db")).expect("opens");
    other.execute_batch("BEGIN IMMEDIATE").expect("begins");
    app.input(&id, "\r");
    app.read_to(view, "last\r\n");
    app.read_until(view, |seen| seen.ended);
    let found = app.call("terminal.get", json!({ "id": id }));
    assert_eq!(found["value"]["state"], "running");

    // The next engine knows that it cannot be.
    other.execute_batch("ROLLBACK").expect("ends");
    engine.signal(nix::sys::signal::Signal::SIGTERM);
    let (_, dir) = engine.wait();
    let engine = start_with(dir, |_| {});
    let found = App::enter(&engine).call("terminal.get", json!({ "id": id }));
    assert_eq!(found["value"]["state"], "lost");
}

/// What is in the arguments reaches the program and nobody else. The user's
/// shell starts the program, and would do all of this if it read them.
#[test]
fn terminal_no_injection() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let dir = dir.path();
    let trap = dir.join("pwn").display().to_string();
    let args = [
        format!("; touch {trap}"),
        format!("$(touch {trap})"),
        format!("`touch {trap}`"),
        format!("\"; touch {trap}; \""),
        format!("'; touch {trap}; '"),
        format!("a\ntouch {trap}\n"),
        format!("&& touch {trap} &"),
        "$HOME * ~ \\ ${IFS} \u{1b}]0;x\u{7}".to_owned(),
        String::new(),
        "-c".to_owned(),
        "--".to_owned(),
    ];
    let out = dir.join("out").display().to_string();
    let script = "open F, '>', shift; print F map { \"[$_]\\n\" } @ARGV; close F";
    let mut argv = vec!["perl", "-e", script, "--", &out];
    argv.extend(args.iter().map(String::as_str));
    let id = app.spawn(&argv);
    assert_eq!(app.wait_for_state(&id, "exited")["exit_code"], 0);

    let expected: String = args.iter().map(|arg| format!("[{arg}]\n")).collect();
    assert_eq!(fs::read_to_string(&out).expect("reads"), expected);
    assert_eq!(fs::read_dir(dir).expect("lists").count(), 1, "only `out`");

    // Nor is it text when it is the name of the program.
    let id = app.spawn(&[&format!("true; touch {trap}")]);
    assert_ne!(app.wait_for_state(&id, "exited")["exit_code"], 0);
    assert_eq!(fs::read_dir(dir).expect("lists").count(), 1, "only `out`");
}

#[test]
fn without_a_program_it_is_the_users_shell() {
    let engine = start_with(temp_dir(), |command| {
        command.env("SHELL", "/bin/bash");
    });
    let mut app = App::enter(&engine);
    let id = app.spawn_with(json!({"cols": 200, "rows": 24}));
    let view = app.attach(&id, MUCH);
    app.input(
        &id,
        "shopt -q login_shell && echo \"login $(/bin/pwd -P) $GOOBER_TERMINAL_ID\"\r",
    );
    let home = home_of(&engine);
    app.read_to(view, &format!("\nlogin {home} {id}\r\n"));
}

fn home_of(engine: &Engine) -> String {
    let dir = engine.data_dir();
    let home = dir.parent().expect("a parent").join("home");
    let home = home.canonicalize().expect("exists");
    home.display().to_string()
}

/// Requests are answered side by side, but what is typed stays in order.
#[test]
fn input_arrives_in_the_order_it_was_sent() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let out = dir.path().join("out").display().to_string();
    let id = app.spawn(&[
        "sh",
        "-c",
        "stty raw -echo; echo ready; exec head -c 20000 >$0",
        &out,
    ]);
    let view = app.attach(&id, MUCH);
    app.read_to(view, "ready");

    let text: String = (0..4_000).map(|number| format!("{number:04} ")).collect();
    // Fifty pieces at once, so that they can overtake each other.
    for some in text.as_bytes().chunks(50 * 5) {
        for piece in some.chunks(5) {
            let data = std::str::from_utf8(piece).expect("text");
            app.send("terminal.input", json!({"id": id, "data": data}));
        }
        for _ in some.chunks(5) {
            let answer = app.control.receive().expect("an answer");
            assert!(answer["error"].is_null(), "{answer}");
        }
    }
    app.wait_for_state(&id, "exited");
    assert_eq!(fs::read_to_string(&out).expect("reads"), text);
}

/// A program that reads nothing holds up whoever types into it, and nobody else.
#[test]
fn input_that_nobody_reads_is_given_up() {
    let engine = start();
    let mut app = App::enter(&engine);
    let deaf = app.spawn(&["sh", "-c", "stty raw -echo; echo ready; exec sleep 600"]);
    let view = app.attach(&deaf, MUCH);
    app.read_to(view, "ready");
    let cat = app.spawn(&["cat"]);
    let much = "x".repeat(500_000);

    // Typing into the other one goes on meanwhile. The engine gives up after
    // some seconds, and on a very busy machine that can be sooner.
    let mut overtook = false;
    for _ in 0..5 {
        let stuck: Vec<u64> = (0..3)
            .map(|_| app.send("terminal.input", json!({"id": deaf, "data": much})))
            .collect();
        let other = app.send("terminal.input", json!({"id": cat, "data": "hello\r"}));
        for number in 0..4 {
            let answer = app.control.receive().expect("an answer");
            if answer["id"] == other {
                assert!(answer["error"].is_null(), "{answer}");
                overtook |= number == 0;
            } else {
                assert!(stuck.iter().any(|id| answer["id"] == *id), "{answer}");
                assert_eq!(answer["error"]["code"], "input_stalled", "{answer}");
            }
        }
        if overtook {
            break;
        }
    }
    assert!(overtook, "one terminal holds up another");
    // Too much at once is refused before any of it is typed.
    let too_much = "x".repeat(TerminalLimits::INPUT_BYTES + 1);
    let params = json!({"id": cat, "data": too_much});
    assert_eq!(app.code("terminal.input", params), "input_too_large");
}

/// The beginning of a paste and then Return would be a command that nobody
/// wrote.
#[test]
fn nothing_is_typed_after_a_piece_that_was_cut_short() {
    let engine = start();
    let mut app = App::enter(&engine);
    let dir = temp_dir();
    let [cue, out] = ["cue", "out"].map(|name| dir.path().join(name).display().to_string());
    // Reads nothing at first, and then all there is.
    let script = "stty raw -echo; echo ready; until [ -e $0 ]; do sleep 0.05; done; \
                  exec perl -e 'open F, \">\", shift; $| = 1; \
                  while (sysread STDIN, my $got, 9999) { syswrite F, $got }' $1";
    let id = app.spawn(&["sh", "-c", script, &cue, &out]);
    let view = app.attach(&id, MUCH);
    app.read_to(view, "ready");
    for data in ["x".repeat(500_000), "RETURN".to_owned()] {
        app.send("terminal.input", json!({"id": id, "data": data}));
    }
    for _ in 0..2 {
        let answer = app.control.receive().expect("an answer");
        assert_eq!(answer["error"]["code"], "input_stalled", "{answer}");
        // From the first answer on there is somebody who reads.
        fs::write(&cue, "").expect("a cue");
    }
    // Once the rest of it has been read there is room again.
    app.input(&id, "after");
    let got = wait_for("what was typed later", || {
        let got = fs::read_to_string(&out).ok()?;
        got.ends_with("after").then_some(got)
    });
    assert!(!got.contains("RETURN"), "typed behind half a paste");
}

#[test]
fn what_cannot_be_started_is_refused() {
    let engine = start();
    let mut app = App::enter(&engine);
    let long = "x".repeat(TerminalLimits::ARGS_BYTES);
    let many = vec!["x"; TerminalLimits::ARGS + 1];
    for (params, code) in [
        (json!({"cols": 1}), "size_out_of_range"),
        (json!({"rows": 0}), "size_out_of_range"),
        (json!({"cols": 1_001}), "size_out_of_range"),
        (json!({"rows": 501}), "size_out_of_range"),
        (json!({"cols": -1}), "bad_params"),
        (json!({"cols": 70_000}), "bad_params"),
        (json!({"owner": "claude"}), "bad_params"),
        (json!({"argv": [""]}), "program_invalid"),
        (json!({"argv": ["-a", "x", "sh"]}), "program_invalid"),
        (json!({"argv": ["echo", "a\0b"]}), "argument_characters"),
        (json!({"argv": ["echo", long]}), "arguments_too_long"),
        (json!({"argv": many}), "arguments_too_long"),
        (json!({"env_allowlist": [""]}), "variable_refused"),
        (json!({"env_allowlist": ["A=B"]}), "variable_refused"),
        (json!({"env_allowlist": ["GOOBER_LOG"]}), "variable_refused"),
        (
            json!({"env_allowlist": ["DYLD_INSERT_LIBRARIES"]}),
            "variable_refused",
        ),
        (
            json!({"env_allowlist": vec!["A"; TerminalLimits::VARIABLES + 1]}),
            "environment_too_large",
        ),
        (json!({"cwd": "somewhere"}), "folder_not_absolute"),
        (json!({"cwd": "/no/such/place"}), "folder_not_found"),
        (json!({"cwd": "/etc/hosts"}), "folder_not_a_folder"),
        (json!({"project_id": "x"}), "project_not_found"),
        (json!({"cwd": "/", "project_id": "x"}), "project_not_found"),
    ] {
        let mut spawn = json!({"argv": ["true"], "cols": 80, "rows": 24});
        let more = params.as_object().expect("an object").clone();
        spawn.as_object_mut().expect("an object").extend(more);
        let answer = app.ask("terminal.spawn", spawn);
        assert_eq!(answer["error"]["code"], code, "{params}: {answer}");
    }
    // Nothing of it is left, not even an event.
    assert_eq!(app.query("SELECT count(*) FROM terminal"), [["0"]]);
    assert_eq!(app.query("SELECT count(*) FROM events"), [["0"]]);

    for method in ["get", "attach", "input", "resize", "kill", "close"] {
        let mut params = json!({"id": "01ARZ3NDEKTSV4RRFFQ69G5FAV"});
        match method {
            "attach" => params["view"] = json!(1),
            "input" => params["data"] = json!("x"),
            "resize" => params["rows"] = json!(24),
            _ => {}
        }
        match method {
            "attach" => params["credit"] = json!(1),
            "resize" => params["cols"] = json!(80),
            _ => {}
        }
        let code = app.code(&format!("terminal.{method}"), params);
        assert_eq!(code, "terminal_not_found", "{method}");
    }
}

#[test]
fn terminals_are_listed_and_remembered() {
    let engine = start();
    let mut app = App::enter(&engine);
    let running = app.spawn(&["cat"]);
    let ended = app.spawn(&["sh", "-c", "echo last words; exit 3"]);
    let killed = app.spawn(&[
        "sh",
        "-c",
        "trap '' HUP; echo ready; while :; do sleep 1; done",
    ]);
    app.wait_for_state(&ended, "exited");
    let view = app.attach(&killed, MUCH);
    app.read_to(view, "ready");

    let listed = app.call("terminal.list", json!({}));
    let items = listed["items"].as_array().expect("items").iter();
    let ids: Vec<_> = items.map(|it| it["id"].as_str().expect("an id")).collect();
    assert_eq!(ids, [&killed, &ended, &running], "newest first");
    let page = app.call("terminal.list", json!({"limit": 2}));
    assert_eq!(page["items"].as_array().expect("items").len(), 2);
    let next = json!({"after": page["next"]});
    let page = app.call("terminal.list", next);
    assert_eq!(page["items"][0]["id"], json!(running));
    assert_eq!(page["next"], Value::Null);

    let first = &page["items"][0];
    assert_eq!(first["owner"], "shell");
    assert_eq!(first["state"], "running");
    assert_eq!(first["cwd"], json!({"text": home_of(&engine)}));

    // This one does not go when it is asked to.
    let gone = app.call("terminal.kill", json!({ "id": killed }));
    assert_eq!(gone["value"]["state"], "exited");
    assert_eq!(gone["value"]["exit_code"], Value::Null);
    app.read_until(view, |seen| seen.ended);
    let end = app.query(
        "SELECT json_extract(payload, '$.data.signal') FROM events
         WHERE kind = 'terminal.exited' ORDER BY seq DESC LIMIT 1",
    );
    assert_eq!(end, [["SIGKILL"]]);

    // Those that have ended can be looked at until they are closed.
    let view = app.attach(&ended, 0);
    app.read_until(view, |seen| seen.ended);
    assert!(app.views[&view].shows("last words"));
    let input = json!({"id": ended, "data": "x"});
    assert_eq!(app.code("terminal.input", input), "terminal_ended");
    app.call("terminal.close", json!({ "id": ended }));
    let attach = json!({"id": ended, "view": 99, "credit": 0});
    assert_eq!(app.code("terminal.attach", attach), "terminal_not_found");
    let found = app.call("terminal.get", json!({ "id": ended }));
    assert_eq!(found["value"]["exit_code"], 3);
    assert_eq!(found["value"]["screen"], Value::Null);

    // Closing one that runs ends it.
    app.call("terminal.close", json!({ "id": running }));
    let found = app.call("terminal.get", json!({ "id": running }));
    assert_eq!(found["value"]["state"], "exited");
}

/// There is room for so many terminals. One that could not start needs none.
#[test]
fn a_failed_start_takes_no_place() {
    let engine = start();
    let mut app = App::enter(&engine);
    let first = app.spawn(&["true"]);
    // Ones that have ended count too: they still take memory. Starting so many
    // for real would leave none for anybody else on this machine.
    let refused = json!({"argv": ["true"], "cols": 80, "rows": 24, "cwd": "/no/such/place"});
    for _ in 0..TerminalLimits::TERMINALS + 10 {
        let code = app.code("terminal.spawn", refused.clone());
        assert_eq!(code, "folder_not_found", "a failed start keeps a place");
    }
    app.wait_for_state(&first, "exited");
}

/// For whoever watches a coding tool: that the user may have answered it, and
/// never what they said.
#[test]
fn answers_are_counted() {
    let engine = start();
    let mut app = App::enter(&engine);
    let id = app.spawn(&["cat"]);
    let count = |app: &mut App| app.call("test.answers", json!({ "id": id }));
    for (typed, expected) in [("a", 0), ("y", 1), ("\x1b[B", 1), ("\r", 2), ("\x1b", 3)] {
        app.input(&id, typed);
        assert_eq!(count(&mut app), expected, "{typed:?}");
    }
}

#[test]
fn a_terminal_starts_at_home() {
    let dir = temp_dir();
    let home = home(&dir);
    let engine = start_with(dir, |_| {});
    let mut app = App::enter(&engine);
    let out = home.join("out");
    let id = app.spawn(&["sh", "-c", "/bin/pwd -P >$0", out.to_str().expect("text")]);
    app.wait_for_state(&id, "exited");
    let home = home.canonicalize().expect("exists");
    assert_eq!(read_file(&out), format!("{}\n", home.display()));
    wait_for("the terminal's end", || {
        app.look(&id)["status"].as_str().map(str::to_owned)
    });
}
