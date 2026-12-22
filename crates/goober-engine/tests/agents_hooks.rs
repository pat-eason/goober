//! What hooks can tell the engine, and who may. The program that reports is the
//! real one, started by a stand-in for the coding tool.

mod agents;
mod common;
mod delivery;
mod projws;
mod workspace;

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;

use agents::Yard;
use common::{hello, wait_for};
use goober_engine::describe_protocol;
use goober_hook::Report;
use projws::files_with;
use serde_json::{Value, json};
use workspace::{App, Canary};

/// Send this to the socket of hooks and wait until the engine has closed it.
/// Returns what came back.
fn send(yard: &Yard, bytes: &[u8]) -> Vec<u8> {
    let path = yard.scene.engine.run_dir().join("hook.sock");
    let mut socket = UnixStream::connect(path).expect("connects");
    // The engine can be done before it has read all of it.
    let _ = socket.write_all(bytes);
    let _ = socket.shutdown(Shutdown::Write);
    let mut answer = Vec::new();
    let _ = socket.read_to_end(&mut answer);
    answer
}

fn report(token: &str, event: &str) -> Report {
    Report {
        token: token.to_owned(),
        at: u64::MAX,
        event: event.to_owned(),
        ..Report::default()
    }
}

/// The whole way of one run, from its first hook to its last.
#[test]
fn states_come_from_hooks() {
    let mut yard = Yard::new();
    yard.scene.app.subscribe(0);
    let (run, mut tool) = yard.start(json!({}));
    let idle = yard.until(&run, "idle");
    assert_eq!(idle["live"]["reason"], Value::Null);
    assert!(idle["live"]["reported_at"].is_i64());

    tool.prompted();
    yard.until(&run, "working");
    tool.asks("rm -rf node_modules\u{1b}[2K");
    let asks = yard.until(&run, "needs_you");
    let question = json!({
        "tool": "Bash", "about": "command", "text": "rm -rf node_modules[2K",
    });
    assert_eq!(asks["live"]["reason"], "question");
    assert_eq!(asks["live"]["question"], question);

    // The user presses a key in its terminal.
    let key = json!({"id": tool.terminal, "data": "y"});
    yard.scene.app.call("terminal.input", key);
    let works = yard.until(&run, "working");
    assert_eq!(works["live"]["question"], Value::Null);

    tool.fire("PostToolUse", json!({"tool_name": "Bash"}));
    tool.fire(
        "Stop",
        json!({"background_tasks": [{"type": "subagent"}, {"type": "shell"}]}),
    );
    let goes_on = yard.until(&run, "working_background");
    assert_eq!(goes_on["live"]["running"], 2);
    tool.prompted();
    tool.fire(
        "Stop",
        json!({"background_tasks": [{"type": "shell"}], "session_crons": [{"id": "a"}]}),
    );
    let done = yard.until(&run, "done");
    assert_eq!(done["live"]["running"], 1);
    assert_eq!(done["live"]["wakeups"], 1);
    yard.scene.app.call("coding_run.seen", json!({"id": run}));
    yard.until(&run, "idle");
    tool.prompted();
    tool.fire("StopFailure", json!({"error": "rate_limit"}));
    yard.until(&run, "errored");
    tool.prompted();
    yard.until(&run, "working");
    tool.fire("Interrupt", json!({"reason": "stop"}));
    yard.until(&run, "idle");
    tool.fire("SessionEnd", json!({"reason": "other"}));
    tool.order(json!({"exit": 0}));
    yard.until(&run, "ended");

    // The app was told of each, and of the question without its text in the log.
    let told = yard.scene.app.pushed_so_far();
    let questions: Vec<_> = told
        .iter()
        .filter(|it| it["kind"] == "coding_run.question")
        .map(|it| it["payload"].clone())
        .collect();
    assert_eq!(
        questions,
        [
            json!({"id": run, "question": question}),
            json!({"id": run, "question": null}),
        ]
    );
    let history = yard.history(&run);
    for state in [
        "starting",
        "working",
        "needs_you",
        "done",
        "errored",
        "ended",
    ] {
        assert!(history.contains(&state.to_owned()), "{state}: {history:?}");
    }
}

#[test]
fn a_session_that_does_not_start() {
    let mut yard = Yard::new();
    std::fs::write(yard.home().join("quiet"), "").expect("writes");
    yard.waits(json!({"start_ms": 50}));
    let (run, mut tool) = yard.start(json!({}));
    let asks = yard.until(&run, "needs_you");
    assert_eq!(asks["live"]["reason"], "not_reported");
    assert_eq!(asks["live"]["question"], Value::Null);
    assert_eq!(asks["can_resume"], false, "nobody knows of a conversation");
    tool.fire("SessionStart", json!({"source": "startup"}));
    assert_eq!(yard.until(&run, "idle")["can_resume"], true);
}

#[test]
fn silence_is_unknown() {
    let mut yard = Yard::new();
    yard.waits(json!({"sign_ms": 400}));
    let (run, mut tool) = yard.start(json!({}));
    tool.prompted();
    let found = yard.until(&run, "unknown");
    assert_eq!(found["live"]["reason"], "silent");
    tool.done();
    yard.until(&run, "done");
}

/// The run is known by the token and by the process, and by nothing that a
/// report says.
#[test]
fn hook_auth() {
    let mut yard = Yard::new();
    let (other, _) = yard.another("shed");
    let (first, mut first_tool) = yard.start(json!({}));
    let (second, mut second_tool) = yard.start(json!({"project_id": other}));
    yard.until(&first, "idle");
    yard.until(&second, "idle");

    // This test is not in the terminal, so the right token does not help.
    let right = first_tool.token();
    for token in ["", "x", &right[..63], right.as_str()] {
        let bytes = serde_json::to_vec(&report(token, "UserPromptSubmit")).expect("writes");
        assert!(send(&yard, &bytes).is_empty(), "nothing is said");
    }
    // Whatever one says about itself, it speaks for its own terminal.
    let lies = json!({
        "session_id": first_tool.session(), "cwd": yard.folder,
        "terminal_id": first_tool.terminal, "run": first,
    });
    second_tool.fire("UserPromptSubmit", lies);
    yard.until(&second, "working");
    assert_eq!(yard.get(&first)["state"], "idle");
    assert_eq!(yard.history(&first), ["starting", "idle"]);

    // A terminal with the token of the other: a program in the first one that
    // reports to the second.
    let stolen = second_tool.token();
    let script = first_tool.order(json!({
        "run_with_token": stolen, "event": "Stop",
    }));
    assert_eq!(script[0], json!({"status": 0, "printed": ""}));
    assert_eq!(yard.get(&second)["state"], "working");
    assert_eq!(yard.get(&first)["state"], "idle");

    // Once the program has ended, its token is worth nothing.
    first_tool.order(json!({"exit": 0}));
    yard.until(&first, "ended");
    let before = yard.history(&first);
    second_tool.order(json!({"run_with_token": right, "event": "UserPromptSubmit"}));
    send(
        &yard,
        &serde_json::to_vec(&report(&right, "Stop")).expect("writes"),
    );
    assert_eq!(yard.history(&first), before);
    assert_eq!(yard.get(&second)["state"], "working");
    yard.scene.engine.assert_alive();
}

/// The socket of hooks takes reports and nothing else.
#[test]
fn hook_socket_scope() {
    let mut yard = Yard::new();
    let (run, _tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    let path = yard.scene.engine.run_dir().join("hook.sock");
    let mode = std::fs::metadata(&path)
        .expect("there")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    let events = yard.scene.app.query("SELECT count(*) FROM events");
    let token = yard.scene.engine.token();
    let request = json!({"id": 1, "method": "coding_run.park", "params": {"id": run}});
    let frame = |message: &Value| {
        let body = message.to_string();
        let mut bytes = (body.len() as u32).to_le_bytes().to_vec();
        bytes.extend(body.as_bytes());
        bytes
    };
    let mut talk = frame(&hello(&token));
    talk.extend(frame(&request));
    let with_more =
        format!("{{\"token\": \"x\", \"at\": 1, \"event\": \"Stop\", \"method\": \"{token}\"}}");
    for bytes in [
        talk,
        request.to_string().into_bytes(),
        hello(&token).to_string().into_bytes(),
        with_more.into_bytes(),
        Vec::new(),
        b"{".repeat(1000),
        vec![b'x'; 10_000_000],
    ] {
        assert!(send(&yard, &bytes).is_empty());
    }
    assert_eq!(yard.scene.app.query("SELECT count(*) FROM events"), events);
    assert_eq!(yard.get(&run)["state"], "idle");

    // Whoever has no business here is sent away before it says anything, so it
    // cannot hold up those that have.
    let mut silent = UnixStream::connect(&path).expect("connects");
    let mut answer = Vec::new();
    let _ = silent.read_to_end(&mut answer);
    assert!(answer.is_empty());
    yard.scene.engine.assert_alive();
}

/// What the user and the agent write is in no event, no log and no file of the
/// engine but for the brief and the folder, which are content.
#[test]
fn hook_payload_no_content() {
    let canaries: Vec<_> = (0..6).map(|_| Canary::new()).collect();
    let [prompt, command, answer, path, message, reply] = &canaries[..] else {
        unreachable!();
    };
    let mut yard = Yard::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    yard.install(&yard.home().join("bin/claude"));
    let (run, mut tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    let everywhere = json!({
        "prompt": prompt.0, "last_assistant_message": answer.0,
        "transcript_path": format!("/{}", path.0), "message": message.0,
        "tool_name": "Bash", "tool_input": {"command": command.0, "file_path": path.0},
        "tool_response": {"stdout": answer.0}, "title": message.0, "error": reply.0,
        "source": reply.0, "reason": reply.0, "notification_type": reply.0,
        "background_tasks": [{"type": reply.0, "command": command.0}],
        "session_crons": [{"prompt": prompt.0}],
    });
    for event in [
        "UserPromptSubmit",
        "PostToolUse",
        "PostToolUseFailure",
        "Notification",
        "Interrupt",
        "StopFailure",
        "SessionEnd",
        "Stop",
        "PermissionRequest",
        "Elicitation",
    ] {
        tool.fire(event, everywhere.clone());
    }
    let asks = yard.until(&run, "needs_you");
    let text = asks["live"]["question"]["text"].as_str().expect("text");
    assert_eq!(text, message.0, "the app can show it");
    // A name that is wrong for an id gets no further than that.
    tool.fire(
        "SessionStart",
        json!({"session_id": reply.0, "source": "clear"}),
    );
    yard.until(&run, "idle");
    tool.done();
    yard.until(&run, "done");
    yard.park(&run);

    let all: Vec<_> = canaries.iter().collect();
    assert_eq!(files_with(&yard.scene.engine, &all), Vec::<String>::new());

    // The same with a tool that the engine cannot make sense of.
    let version = format!("{}\n", reply.0);
    std::fs::write(yard.home().join("version"), version).expect("writes");
    assert_eq!(yard.start_refused(json!({})), "coding_tool_silent");
    assert_eq!(files_with(&yard.scene.engine, &all), Vec::<String>::new());
}

/// What a run did last is known while it runs, and only of what kind it was.
#[test]
fn the_last_step() {
    let canary = Canary::new();
    let mut yard = Yard::new();
    yard.scene.app.subscribe(0);
    let (run, mut tool) = yard.start(json!({}));
    let idle = yard.until(&run, "idle");
    assert_eq!(idle["live"]["last_step"], Value::Null);
    tool.prompted();
    for (name, event, kind) in [
        ("Read", "PostToolUse", "read"),
        ("Bash", "PostToolUseFailure", "command"),
        ("mcp__a__b", "PostToolUse", "other"),
        ("Edit", "PostToolUse", "edit"),
    ] {
        let input = json!({"command": canary.0, "file_path": canary.0});
        tool.fire(event, json!({"tool_name": name, "tool_input": input}));
        let live = yard.get(&run)["live"].take();
        assert_eq!(live["last_step"]["kind"], kind, "{name}");
        assert!(live["last_step"]["at"].as_i64() > Some(1_700_000_000_000));
        assert!(!canary.is_in(live.to_string().as_bytes()));
    }
    wait_for("the app is told of the last one", || {
        let told = yard.scene.app.pushed_so_far();
        let mut steps = told.iter().filter(|it| it["kind"] == "coding_run.step");
        assert!(!canary.is_in(json!(told).to_string().as_bytes()));
        steps
            .any(|it| it["payload"]["id"] == run && it["payload"]["step"]["kind"] == "edit")
            .then_some(())
    });
    // It is still the last after the turn, whatever came of that.
    tool.fire("StopFailure", json!({"error": "rate_limit"}));
    let failed = yard.until(&run, "errored");
    assert_eq!(failed["live"]["last_step"]["kind"], "edit");
    let resumes = json!({"notification_type": "quota_auto_resume_fired"});
    tool.fire("Notification", resumes);
    yard.until(&run, "working");
    let events = "SELECT count(*) FROM events WHERE payload LIKE '%edit%'";
    assert_eq!(yard.scene.app.query(events), [["0"]]);

    // Nobody knows it after the engine, and the next program has done nothing.
    let mut yard = yard.next_engine(true);
    assert_eq!(yard.get(&run)["live"], Value::Null);
    let mut tool = yard.resume(&run, json!({}));
    let idle = yard.until(&run, "idle");
    assert_eq!(idle["live"]["last_step"], Value::Null);
    tool.order(json!({"exit": 0}));
    assert_eq!(yard.until(&run, "ended")["live"], Value::Null);
}

/// Every method of coding runs, when it works and when it does not: no brief,
/// prompt, path or folder is in an event, the log or an error.
#[test]
fn methods_tell_nothing() {
    let canary = Canary::new();
    let word = &canary.0;
    let mut yard = Yard::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    let tool_path = yard.home().join(word).join("claude");
    yard.install(&tool_path);
    let (project, folder) = yard.another(word);
    std::fs::create_dir(folder.join("inside")).expect("creates");

    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let mut ask = |yard: &mut Yard, method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = yard.scene.app.ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer["error"].to_string());
        }
        answer["result"].clone()
    };
    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| it["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = all.filter(|it| it.starts_with("coding_")).collect();
    let start = |more: Value| {
        let mut params = json!({"project_id": project, "cols": 80, "rows": 24});
        for (name, value) in more.as_object().expect("an object") {
            params[name] = value.clone();
        }
        params
    };
    for method in &all {
        for wrong in [
            json!({"id": word}),
            json!({"id": word, "cols": 80, "rows": 24, "prompt": word}),
            json!({"tool": word}),
            json!({"tool": word, "path": word}),
            json!({"tool": "claude", "path": format!("/{word}")}),
            start(json!({"project_id": word})),
            start(json!({"session_id": word})),
            start(json!({"folder": word})),
            start(json!({"folder": format!("/{word}")})),
            start(json!({"brief": word.repeat(5000)})),
            start(json!({ word: word })),
        ] {
            ask(&mut yard, method, wrong);
        }
    }
    // The tool is not there, and then it is.
    ask(&mut yard, "coding_run.start", start(json!({"brief": word})));
    let path = json!({"tool": "claude", "path": tool_path});
    ask(&mut yard, "coding_tool.set_path", path);
    ask(&mut yard, "coding_tool.check", json!({"tool": "claude"}));
    ask(&mut yard, "coding_tool.hooks", json!({"tool": "codex"}));
    let more = json!({"brief": word, "folder": folder.join("inside")});
    let run = ask(&mut yard, "coding_run.start", start(more));
    let id = run["value"]["id"].as_str().expect("a run").to_owned();
    yard.until(&id, "working");
    let this = json!({"id": id});
    ask(&mut yard, "coding_run.park", this.clone());
    let again = json!({"id": id, "cols": 80, "rows": 24, "prompt": word});
    ask(&mut yard, "coding_run.resume", again.clone());
    ask(&mut yard, "coding_run.start", start(json!({"brief": word})));
    let terminal = json!({"id": run["value"]["terminal_id"]});
    yard.scene.app.call("terminal.kill", terminal);
    yard.until(&id, "ended");
    let found = ask(&mut yard, "coding_run.resume", again);
    assert!(
        canary.is_in(found.to_string().as_bytes()),
        "the app is told"
    );
    yard.until(&id, "working");
    for method in ["coding_run.get", "coding_run.seen"] {
        ask(&mut yard, method, this.clone());
    }
    ask(&mut yard, "coding_run.list", json!({}));
    assert_eq!(called, all, "none was forgotten");

    assert!(failures.len() > 50, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    let app = &mut yard.scene.app;
    for events in app.query("SELECT kind || entity_id || payload FROM events") {
        assert!(!canary.is_in(events[0].as_bytes()), "{events:?}");
    }
    let log = yard.scene.engine.log();
    assert!(log.contains("terminal started"));
    assert!(!canary.is_in(log.as_bytes()), "the log has some of it");
    for file in yard.settings_files() {
        let bytes = std::fs::read(file).expect("reads");
        assert!(
            !canary.is_in(&bytes),
            "the settings of a run have some of it"
        );
    }
}

/// A program that reports without end fills neither the log nor the database.
#[test]
fn many_reports() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    // With more patience than a hook has, where one report has to count.
    tool.order(json!({"report": "UserPromptSubmit"}));
    yard.until(&run, "working");
    let events = yard.history(&run).len();
    for _ in 0..60 {
        tool.tell(json!({"fire": "PostToolUse", "input": {"tool_name": "Read"}}));
    }
    // It ends while some of them are still on their way.
    let over = json!({"background": [], "wakeups": 0});
    tool.order(json!({"report": "Stop", "input": over}));
    yard.until(&run, "done");
    // None of those that come now begins it again.
    tool.order(json!({"report": "UserPromptSubmit"}));
    yard.until(&run, "working");
    assert_eq!(yard.history(&run).len(), events + 2, "only what changed");
}

/// What one run does to the socket is no other run's loss. In this test a
/// connection that says nothing is kept for an hour, so one that had to wait for
/// another run's would never come to its turn. A hook gives up after less than a
/// second, which on a busy machine can be too early without any flood, so here
/// the tool reports with more patience.
#[test]
fn a_flood_hurts_nobody_else() {
    let mut yard = Yard::new();
    let (other, _) = yard.another("shed");
    let (bad, mut flooder) = yard.start(json!({}));
    let (good, mut tool) = yard.start(json!({"project_id": other}));
    yard.until(&bad, "idle");
    yard.until(&good, "idle");
    let mut expected = yard.history(&good);
    for how in ["hold", "storm"] {
        flooder.order(json!({"flood": how}));
        for _ in 0..20 {
            tool.order(json!({"report": "UserPromptSubmit"}));
            tool.order(json!({"report": "PermissionRequest"}));
            let over = json!({"background": [], "wakeups": 0});
            tool.order(json!({"report": "Stop", "input": over}));
            expected.extend(["working", "needs_you", "done"].map(str::to_owned));
        }
        let made = flooder.order(json!({"calm": true}))[0].as_u64();
        let history = wait_for("the last report is stored", || {
            let history = yard.history(&good);
            (history.len() >= expected.len() || yard.get(&good)["state"] == "done")
                .then_some(history)
        });
        assert_eq!(history, expected, "{how}, with {made:?} connections");
        assert!(made > Some(100), "{how}: {made:?} are no flood");
    }
    // Once it is over, the run that did it can report again. Not in the second
    // in which it flooded, which can last until now on a slow machine, and with
    // patience: a hook gives up before a busy machine has started it.
    wait_for("the run that flooded can report again", || {
        flooder.order(json!({"report": "UserPromptSubmit"}));
        (yard.get(&bad)["state"] == "working").then_some(())
    });
}

/// The engine holds still for a while, and the tool notices nothing.
#[test]
fn the_engine_does_not_answer() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    // The hooks have to give up by themselves, and each of them ends well.
    // Nobody can ask the engine whether they counted, so they are fired once.
    yard.scene.engine.signal(nix::sys::signal::Signal::SIGSTOP);
    let prompt = json!({"fire": "UserPromptSubmit", "input": {}, "wait": true});
    tool.fire_once(prompt);
    let asks = json!({"tool_name": "Bash", "tool_input": {"command": "ls"}});
    tool.fire_once(json!({"fire": "PermissionRequest", "input": asks, "wait": true}));
    yard.scene.engine.signal(nix::sys::signal::Signal::SIGCONT);
    // Afterwards it goes on as before.
    tool.prompted();
    yard.until(&run, "working");
}
