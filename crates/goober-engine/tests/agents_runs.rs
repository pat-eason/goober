//! Starting, parking and resuming a coding tool, with a stand-in for it.

mod agents;
mod codex;
mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use agents::{Tool, Yard};
use common::wait_for;
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::{Value, json};
use workspace::App;

const FIRST_LINE: &str = "The user sent the text below from Goober.\n\n";

fn exists(pid: i32) -> bool {
    kill(Pid::from_raw(pid), None).is_ok()
}

#[test]
fn coding_cwd_default() {
    let mut yard = Yard::new();
    let (run, tool) = yard.start(json!({}));
    let found = yard.until(&run, "idle");
    assert_eq!(tool.call["cwd"], json!(yard.folder));
    assert_eq!(found["folder"]["text"], json!(yard.folder));
    assert_eq!(found["tool"], "claude");
    assert_eq!(found["project_id"], json!(yard.project));
    assert_eq!(found["can_resume"], true);

    let argv = tool.argv();
    let settings = tool.call["settings_path"].as_str().expect("a path");
    let expected = ["--settings", settings, "--session-id", &tool.session()];
    assert_eq!(argv, expected);
    assert_eq!(tool.call["mentions_off"], Value::Null);

    // The settings are the engine's own, and for nobody else.
    let dir = yard.scene.engine.run_dir().join("hooks");
    assert_eq!(yard.settings_files().len(), 1);
    assert!(settings.starts_with(dir.to_str().expect("text")));
    let mode = |path: &std::path::Path| fs::metadata(path).expect("there").permissions().mode();
    assert_eq!(mode(&dir) & 0o777, 0o700);
    assert_eq!(mode(settings.as_ref()) & 0o777, 0o600);

    // Nothing was put where a tool keeps its own things, or in the workspace.
    let mut home: Vec<_> = fs::read_dir(yard.home())
        .expect("lists")
        .map(|it| {
            it.expect("an entry")
                .file_name()
                .into_string()
                .expect("text")
        })
        .collect();
    home.sort();
    assert_eq!(home, [".zprofile", "asked-version", "bin", "tools"]);
    assert_eq!(fs::read_dir(&yard.folder).expect("lists").count(), 0);
}

#[test]
fn a_folder_inside_the_workspace() {
    let mut yard = Yard::new();
    let inside = yard.folder.join("docs");
    fs::create_dir(&inside).expect("creates");
    let (run, tool) = yard.start(json!({"folder": inside}));
    assert_eq!(tool.call["cwd"], json!(inside));
    yard.until(&run, "idle");
    yard.park(&run);

    let beside = yard.scene.real.join("garden2");
    fs::create_dir(&beside).expect("creates");
    std::os::unix::fs::symlink(&beside, yard.folder.join("link")).expect("links");
    for elsewhere in [beside, yard.home(), yard.folder.join("link")] {
        let code = yard.start_refused(json!({"folder": elsewhere}));
        assert_eq!(code, "folder_not_in_project");
    }
    let nowhere = yard.folder.join("nowhere");
    assert_eq!(
        yard.start_refused(json!({"folder": nowhere})),
        "folder_not_found"
    );
}

#[test]
fn coding_cwd_not_ready() {
    let mut yard = Yard::new();
    let workspace = yard.scene.app.query("SELECT id FROM workspace");
    let workspace = &workspace[0][0];
    for state in [
        "creating",
        "setup_running",
        "setup_failed",
        "missing",
        "removing",
        "trashed",
        "forgotten",
    ] {
        let params = json!({"workspace": workspace, "state": state});
        yard.scene.app.call("test.become", params);
        assert_eq!(
            yard.start_refused(json!({})),
            "workspace_not_ready",
            "{state}"
        );
    }
    assert_eq!(yard.asked(), 0, "nothing was started to find that out");
    let runs = yard.scene.app.query("SELECT id FROM coding_run");
    assert!(runs.is_empty());
    let nobody = json!({"project_id": "00000000-0000-0000-0000-000000000000"});
    assert_eq!(yard.start_refused(nobody), "project_not_found");
}

/// Also when many ask at the same moment.
#[test]
fn one_run_with_a_text_for_each_workspace() {
    let mut yard = Yard::new();
    let params = yard.params(json!({"brief": "Fix the tests"}));
    let mut client = yard.scene.engine.enter();
    for number in 1..=6 {
        client.send(&json!({"id": number, "method": "coding_run.start", "params": params}));
    }
    // They are answered in any order.
    let answers: Vec<_> = (1..=6)
        .map(|_| client.receive().expect("an answer"))
        .collect();
    // Only then are its terminals free for the other client.
    drop(client);
    let started = answers.iter().filter(|it| it["error"].is_null()).count();
    assert_eq!(started, 1);
    for answer in answers.iter().filter(|it| !it["error"].is_null()) {
        assert_eq!(answer["error"]["code"], "workspace_has_run");
    }
    let runs = yard.scene.app.query("SELECT id, state FROM coding_run");
    assert_eq!(runs.len(), 1);
    let run = runs[0][0].clone();
    let found = yard.get(&run);
    Tool::of(&yard, &found).done();
    yard.until(&run, "done");

    // Another project has a workspace of its own.
    let (other, _) = yard.another("shed");
    let (second, _tool) = yard.start(json!({"project_id": other}));
    yard.until(&second, "idle");

    // Once the first one is over there is room, and it cannot come back.
    wait_for("the engine sees that the client is gone", || {
        let answer = yard.scene.app.ask("coding_run.park", json!({"id": run}));
        answer["error"].is_null().then_some(())
    });
    let (third, mut tool) = yard.start(json!({}));
    tool.prompted();
    yard.until(&third, "working");
    let go_on = json!({"prompt": "Go on"});
    assert_eq!(yard.resume_refused(&run, go_on), "workspace_has_run");
    assert_eq!(yard.get(&run)["state"], "parked");
    let list = yard.scene.app.call(
        "coding_run.list",
        json!({"project_id": yard.project, "limit": 1}),
    );
    assert_eq!(list["items"][0]["id"], json!(third), "the newest first");
    let rest = json!({"project_id": yard.project, "after": list["next"]});
    let rest = yard.scene.app.call("coding_run.list", rest);
    assert_eq!(rest["items"][0]["id"], json!(run));
    assert_eq!(rest["items"].as_array().map(Vec::len), Some(1));
}

/// The user types what each of them does, so they can have several in one folder.
#[test]
fn runs_without_a_text_beside_each_other() {
    let mut yard = Yard::new();
    let codex = yard.home().join("bin/codex");
    codex::install(&codex);
    let (first, mut tool) = yard.start(json!({}));
    tool.prompted();
    yard.until(&first, "working");
    // Another tool than that of the project, and the same one once more.
    let (second, _codex) = yard.start(json!({"tool": "codex"}));
    assert_eq!(yard.get(&second)["tool"], "codex");
    let (third, _tool) = yard.start(json!({}));
    assert_eq!(yard.get(&third)["tool"], "claude");
    yard.until(&third, "idle");
    assert_eq!(yard.get(&first)["state"], "working");
    // One that ended comes back beside them as well.
    yard.park(&third);
    yard.resume(&third, json!({}));
    yard.until(&third, "idle");
    // What starts to change files at once does not.
    let text = json!({"brief": "Fix the tests"});
    assert_eq!(yard.start_refused(text), "workspace_has_run");
    let unknown = json!({"tool": "vim"});
    assert_eq!(yard.start_refused(unknown), "coding_tool_unknown");

    // All of them wait for the user now, so nobody is in its way.
    tool.done();
    yard.until(&first, "done");
    let (fourth, mut tool) = yard.start(json!({"brief": "Fix the tests"}));
    let text = json!({"brief": "Fix the docs"});
    assert_eq!(yard.start_refused(text.clone()), "workspace_has_run");
    tool.prompted();
    yard.until(&fourth, "working");
    assert_eq!(yard.start_refused(text.clone()), "workspace_has_run");
    // It was started with a text once, and that doesn't count for ever.
    tool.done();
    yard.until(&fourth, "done");
    yard.scene
        .app
        .call("coding_run.seen", json!({"id": fourth}));
    yard.until(&fourth, "idle");
    let (_fifth, _tool) = yard.start(text);
}

/// A workspace that a run is in cannot be taken away.
#[test]
fn a_run_holds_its_workspace() {
    let mut yard = Yard::new();
    let (_, repository) = yard.scene.repository("tools");
    let project = yard.scene.project(&repository, "shed", json!({}));
    let (run, _tool) = yard.start(json!({"project_id": project["id"]}));
    yard.until(&run, "idle");
    let seen = yard.scene.report(&project)["seen"].take();
    let code = yard.scene.remove_refused(&project, &seen);
    assert_eq!(code, "workspace_in_use");
    yard.park(&run);
    yard.scene.remove(&project);
    assert_eq!(yard.resume_refused(&run, json!({})), "workspace_not_ready");
    let (code, params) = ("workspace_not_ready", json!({"project_id": project["id"]}));
    assert_eq!(yard.start_refused(params), code);
}

#[test]
fn a_brief_is_one_argument() {
    let mut yard = Yard::new();
    // What a shell, the tool and a terminal would each make something of.
    let brief = "!rm -rf $HOME; `id` \"$(id)\" 'x'\n/clear @/etc/hosts --resume \u{202e}\u{1b}[2J";
    let (run, tool) = yard.start(json!({"brief": brief}));
    let found = yard.until(&run, "working");
    assert_eq!(found["live"]["question"], Value::Null);
    let argv = tool.argv();
    let shown =
        "!rm -rf $HOME; `id` \"$(id)\" 'x'\n/clear @/etc/hosts --resume <U+202E><U+001B>[2J";
    assert_eq!(argv[4], format!("{FIRST_LINE}{shown}"));
    assert_eq!(argv.len(), 5);
    assert_eq!(tool.call["mentions_off"], "1");
    // The terminal was given no keys.
    let look = yard
        .scene
        .app
        .call("test.terminal", json!({"id": tool.terminal}));
    assert_eq!(look["input_bytes"], 0);
    let stored = yard
        .scene
        .app
        .query("SELECT c.body FROM coding_run AS r JOIN content AS c ON c.id = r.brief_content_id");
    assert_eq!(stored, [[brief]], "as the user wrote it");
}

#[test]
fn texts_are_checked_first() {
    let mut yard = Yard::new();
    let (run, _tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    yard.park(&run);
    let asked = yard.asked();
    for (text, code) in [
        (" \n ".to_owned(), "prompt_empty"),
        ("x".repeat(64 * 1024), "prompt_too_long"),
        ("\u{200b}".repeat(10_000), "prompt_too_long"),
    ] {
        assert_eq!(yard.start_refused(json!({"brief": text})), code);
        assert_eq!(yard.resume_refused(&run, json!({"prompt": text})), code);
    }
    assert_eq!(yard.asked(), asked, "nothing was started for that");
    // The most that fits gets there whole.
    let most = "y".repeat(64 * 1024 - FIRST_LINE.len());
    let tool = yard.resume(&run, json!({"prompt": most}));
    assert_eq!(tool.argv()[4].len(), 64 * 1024);
}

#[test]
fn agents_park_resume() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    tool.prompted();
    yard.until(&run, "working");
    assert_eq!(yard.park_refused(&run), "run_busy");
    assert_eq!(yard.resume_refused(&run, json!({})), "run_busy");
    assert_eq!(
        yard.resume_refused(&run, json!({"prompt": "now"})),
        "run_busy"
    );
    for (input, code) in [
        (
            json!({"background_tasks": [{"type": "shell"}], "session_crons": []}),
            "run_has_background_work",
        ),
        (
            json!({"background_tasks": [], "session_crons": [{"id": "a"}]}),
            "run_has_background_work",
        ),
        (json!({}), "run_background_unknown"),
    ] {
        tool.fire("Stop", input);
        yard.until(&run, "done");
        wait_for("the run says so", || {
            (yard.park_refused(&run) == code).then_some(())
        });
    }
    let session = tool.session();
    tool.order(json!({"print": "the last words\n"}));
    tool.done();
    wait_for("nothing goes on any more", || {
        let answer = yard.scene.app.ask("coding_run.park", json!({"id": run}));
        answer["error"].is_null().then_some(())
    });
    let parked = yard.get(&run);
    assert_eq!(parked["state"], "parked");
    assert_eq!(parked["live"], Value::Null);
    assert!(!exists(tool.pid()), "its program has ended");
    assert!(yard.settings_files().is_empty());
    let screen = yard
        .scene
        .app
        .call("test.terminal", json!({"id": tool.terminal}));
    let text = screen["text"].to_string();
    assert!(text.contains("the last words"), "it can still be read");
    assert_eq!(yard.park_refused(&run), "run_not_running");

    let next = yard.resume(&run, json!({}));
    assert_eq!(next.argv()[2..], ["--resume", &session]);
    assert_eq!(next.call["cwd"], tool.call["cwd"]);
    assert_ne!(next.terminal, tool.terminal);
    assert_eq!(next.call["mentions_off"], Value::Null);
    let found = yard.until(&run, "idle");
    assert_eq!(found["terminal_id"], json!(next.terminal));
    assert_eq!(found["can_resume"], true);
    assert_eq!(yard.history(&run).last().map(String::as_str), Some("idle"));
    let runs = yard.scene.app.query("SELECT id FROM coding_run");
    assert_eq!(runs.len(), 1, "it is the same run");
}

/// With something to say, a run that waits is parked and resumed in one go.
#[test]
fn resume_prompt_argv() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    tool.prompted();
    tool.done();
    yard.until(&run, "done");
    let prompt = "Please rename it.\u{200b}";
    let next = yard.resume(&run, json!({"prompt": prompt}));
    assert!(!exists(tool.pid()));
    let text = format!("{FIRST_LINE}Please rename it.<U+200B>");
    assert_eq!(next.argv()[2..], ["--resume", &tool.session(), &text]);
    assert_eq!(next.call["mentions_off"], "1");
    yard.until(&run, "working");
    let history = yard.history(&run);
    assert!(history.contains(&"parked".to_owned()), "{history:?}");
}

#[test]
fn resume_session_id_checked() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    let knows = |yard: &mut Yard, run: &str, knows: bool| {
        wait_for("the run knows its conversation, or not", || {
            (yard.get(run)["can_resume"] == knows).then_some(())
        });
    };
    let other = "11111111-2222-4333-8444-555555555555";

    // Something that runs in the tool reports another conversation.
    let report = json!({"source": "startup", "session_id": other});
    tool.fire_as(
        json!({"fire": "SessionStart", "input": report, "wait": true, "from_a_child": true}),
    );
    knows(&mut yard, &run, false);
    assert_eq!(
        yard.resume_refused(&run, json!({"prompt": "x"})),
        "session_id_unverified"
    );
    // Its own one is known.
    tool.fire("SessionStart", json!({"source": "resume"}));
    knows(&mut yard, &run, true);
    yard.park(&run);

    for wrong in [
        json!({"session_id": "../../x", "source": "clear"}),
        json!({"session_id": other, "cwd": "/private/tmp"}),
        json!({ "session_id": null }),
    ] {
        let (run, mut tool) = yard.start(json!({}));
        yard.until(&run, "idle");
        tool.fire("SessionStart", wrong);
        knows(&mut yard, &run, false);
        yard.park(&run);
        assert_eq!(
            yard.resume_refused(&run, json!({})),
            "session_id_unverified"
        );
    }

    // The tool itself says that it has begun a new one.
    let (run, mut tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    tool.order(json!({"session": other}));
    tool.fire("SessionStart", json!({"source": "clear"}));
    wait_for("the new one is stored", || {
        let stored = yard.scene.app.query(&format!(
            "SELECT tool_session_id FROM coding_run WHERE id = '{run}'"
        ));
        (stored == [[other]]).then_some(())
    });
    tool.prompted();
    tool.done();
    yard.until(&run, "done");
    yard.park(&run);
    let next = yard.resume(&run, json!({}));
    assert_eq!(next.argv()[2..], ["--resume", other]);
}

/// The words of a program that was started with a new conversation, and its id.
fn begins(yard: &mut Yard, run: &str, tool: &Tool, before: &str) -> Vec<String> {
    let argv = tool.argv();
    let id = tool.session();
    assert_eq!(argv[2..4], ["--session-id".to_owned(), id.clone()]);
    assert_ne!(id, before, "no id is used twice");
    wait_for("the run is in the new one", || {
        let stored = format!("SELECT tool_session_id FROM coding_run WHERE id = '{run}'");
        (yard.scene.app.query(&stored) == [[id.as_str()]]).then_some(())
    });
    argv[4..].to_vec()
}

/// A tool keeps no conversation in which nothing was said, and finds none then. So a
/// text for such a run would be lost with the program that was to get it.
#[test]
fn a_run_that_was_never_used_begins() {
    let mut yard = Yard::new();
    let (run, tool) = yard.start(json!({}));
    yard.until(&run, "idle");

    // It is open. The text gets there, in the same run.
    let next = yard.resume(&run, json!({"prompt": "Rename it."}));
    assert!(!exists(tool.pid()));
    let text = format!("{FIRST_LINE}Rename it.");
    assert_eq!(begins(&mut yard, &run, &next, &tool.session()), [text]);
    yard.until(&run, "working");
    assert_eq!(yard.scene.app.query("SELECT id FROM coding_run").len(), 1);

    // From then on there is something to go on with, also when it was broken off.
    let mut tool = next;
    tool.fire("Interrupt", json!({}));
    yard.until(&run, "idle");
    let next = yard.resume(&run, json!({"prompt": "Rename it."}));
    assert_eq!(next.argv()[2..4], ["--resume".to_owned(), tool.session()]);

    // The user has cleared it, so it is in one again in which nothing was said.
    let mut tool = next;
    yard.until(&run, "working");
    tool.done();
    yard.until(&run, "done");
    let cleared = "11111111-2222-4333-8444-555555555555";
    tool.order(json!({"session": cleared}));
    tool.fire("SessionStart", json!({"source": "clear"}));
    yard.until(&run, "idle");
    let next = yard.resume(&run, json!({"prompt": "Rename it."}));
    assert_eq!(begins(&mut yard, &run, &next, cleared).len(), 1);

    // And back in one that there is.
    let mut tool = next;
    yard.until(&run, "working");
    tool.done();
    yard.until(&run, "done");
    let first = tool.session();
    tool.order(json!({"session": cleared}));
    tool.fire("SessionStart", json!({"source": "clear"}));
    tool.order(json!({"session": first}));
    tool.fire("SessionStart", json!({"source": "resume"}));
    yard.until(&run, "idle");
    let next = yard.resume(&run, json!({"prompt": "Rename it."}));
    assert_eq!(next.argv()[2..4], ["--resume".to_owned(), first]);
}

/// The same when its program has ended, also with the engine.
#[test]
fn an_ended_run_that_was_never_used_begins() {
    let mut yard = Yard::new();
    let (run, tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    yard.park(&run);
    let next = yard.resume(&run, json!({}));
    let nothing: [String; 0] = [];
    assert_eq!(begins(&mut yard, &run, &next, &tool.session()), nothing);
    yard.until(&run, "idle");

    let mut yard = yard.next_engine(true);
    yard.until(&run, "lost");
    let again = yard.resume(&run, json!({}));
    assert_eq!(begins(&mut yard, &run, &again, &next.session()), nothing);
    yard.until(&run, "idle");
}

/// The report of a turn's beginning can get lost, and its end says as well that
/// something was said. So does a question that nobody has answered.
#[test]
fn a_turn_whose_beginning_nobody_heard() {
    let mut yard = Yard::new();
    for (event, input, state) in [
        (
            "Stop",
            json!({"background_tasks": [], "session_crons": []}),
            "done",
        ),
        ("StopFailure", json!({}), "errored"),
        (
            "PermissionRequest",
            json!({"tool_name": "Bash", "tool_input": {"command": "ls"}}),
            "needs_you",
        ),
    ] {
        let (run, mut tool) = yard.start(json!({}));
        yard.until(&run, "idle");
        let kept = yard.home().join("kept");
        fs::create_dir_all(&kept).expect("creates");
        fs::write(kept.join(tool.session()), "").expect("writes");
        tool.fire(event, input);
        yard.until(&run, state);
        tool.order(json!({"exit": 0}));
        yard.until(&run, "ended");
        let next = yard.resume(&run, json!({}));
        assert_eq!(next.argv()[2..], ["--resume".to_owned(), tool.session()]);
        yard.until(&run, "idle");
        yard.park(&run);
    }
}

/// For a run of an engine that did not write down whether anything was said in it,
/// everything stays as it was.
#[test]
fn a_run_of_an_older_engine_goes_on() {
    let mut yard = Yard::new();
    let (run, tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    yard.park(&run);
    let scene = yard.scene.after_a_crash(|dir| {
        let db = rusqlite::Connection::open(dir.join("goober.db")).expect("opens");
        let keeps = "SELECT sql FROM sqlite_schema WHERE name = 'events_no_update'";
        let keeps: String = db.query_row(keeps, [], |row| row.get(0)).expect("there");
        let changed = db.execute_batch(&format!(
            "DROP TRIGGER events_no_update;
             UPDATE events SET payload = json_remove(payload, '$.data.empty');
             {keeps};"
        ));
        changed.expect("changes");
    });
    let mut yard = Yard { scene, ..yard };
    yard.waits(json!({}));
    let kept = yard.home().join("kept");
    fs::create_dir_all(&kept).expect("creates");
    fs::write(kept.join(tool.session()), "").expect("writes");
    let next = yard.resume(&run, json!({}));
    assert_eq!(next.argv()[2..], ["--resume".to_owned(), tool.session()]);
}

/// However a program ends, its run does not say that it works.
#[test]
fn a_program_that_ends() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    tool.prompted();
    yard.until(&run, "working");
    kill(Pid::from_raw(tool.pid()), Signal::SIGKILL).expect("signal");
    let ended = yard.until(&run, "ended");
    assert_eq!(ended["live"], Value::Null);
    assert!(yard.settings_files().is_empty());
    assert_eq!(yard.park_refused(&run), "run_not_running");

    // It can go on all the same, and ends by itself this time.
    let mut tool = yard.resume(&run, json!({}));
    yard.until(&run, "idle");
    tool.asks("ls");
    yard.until(&run, "needs_you");
    tool.order(json!({"exit": 0}));
    let ended = yard.until(&run, "ended");
    assert_eq!(ended["live"], Value::Null);

    // The user closes its terminal.
    let tool = yard.resume(&run, json!({}));
    yard.until(&run, "idle");
    let closed = json!({"id": tool.terminal});
    yard.scene.app.call("terminal.close", closed);
    yard.until(&run, "ended");
    assert!(!exists(tool.pid()));
}

#[test]
fn a_program_that_is_stopped() {
    let mut yard = Yard::new();
    let (run, mut tool) = yard.start(json!({}));
    tool.prompted();
    yard.until(&run, "working");
    tool.order(json!({"stop": true}));
    let found = yard.until(&run, "unknown");
    assert_eq!(found["live"]["reason"], "stopped");
    assert_eq!(yard.park_refused(&run), "run_busy");
    kill(Pid::from_raw(tool.pid()), Signal::SIGCONT).expect("signal");
    yard.until(&run, "working");
}

/// The engine ends before the programs do, or together with them.
#[test]
fn an_engine_that_ends() {
    for killed in [true, false] {
        let mut yard = Yard::new();
        let (run, mut tool) = yard.start(json!({}));
        tool.prompted();
        yard.until(&run, "working");
        let (session, pid) = (tool.session(), tool.pid());
        let mut yard = yard.next_engine(killed);
        let found = yard.get(&run);
        let state = if killed { "lost" } else { "ended" };
        assert_eq!(found["state"], state);
        assert_eq!(found["live"], Value::Null);
        assert!(yard.settings_files().is_empty(), "nothing is left over");
        // The terminal went away with the engine, and so does the tool.
        wait_for("the tool has ended", || (!exists(pid)).then_some(()));
        let next = yard.resume(&run, json!({}));
        assert_eq!(next.argv()[2..], ["--resume", &session]);
        yard.until(&run, "idle");
    }
}

/// Nobody hears of it when the app goes away in the middle. The run starts, or
/// it leaves nothing.
#[test]
fn a_client_that_leaves() {
    let mut yard = Yard::new();
    let params = yard.params(json!({}));
    let mut client = yard.scene.engine.enter();
    client.send(&json!({"id": 1, "method": "coding_run.start", "params": params}));
    wait_for("it is under way", || (yard.asked() > 0).then_some(()));
    drop(client);
    let run = wait_for("the run is there", || {
        let runs = yard.scene.app.query("SELECT id FROM coding_run");
        runs.into_iter().flatten().next()
    });
    yard.until(&run, "idle");
}

#[test]
fn a_tool_that_is_not_there() {
    let mut yard = Yard::without_tool();
    assert_eq!(yard.start_refused(json!({})), "coding_tool_not_found");
    let check = json!({"tool": "claude"});
    let code = yard.scene.app.code("coding_tool.check", check.clone());
    assert_eq!(code, "coding_tool_not_found");
    let other = json!({"tool": "another"});
    let code = yard.scene.app.code("coding_tool.check", other);
    assert_eq!(code, "coding_tool_unknown");

    // It is somewhere else, and the user says where.
    let path = yard.home().join("else where/claude");
    let set = |yard: &mut Yard, path: Value| {
        let params = json!({"tool": "claude", "path": path});
        yard.scene.app.ask("coding_tool.set_path", params)
    };
    let answer = set(&mut yard, json!(path));
    assert_eq!(answer["error"]["code"], "coding_tool_path_missing");
    yard.install(&path);
    assert!(set(&mut yard, json!(path))["error"].is_null());
    let checked = yard.scene.app.call("coding_tool.check", check.clone());
    assert_eq!(
        checked,
        json!({
            "version": "2.1.348", "too_old": false, "oldest": "2.1.335", "unsupported": false,
            "path": path, "at_path": true,
        })
    );
    let (run, _tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    yard.park(&run);

    // What the shell finds comes first.
    yard.install(&yard.home().join("bin/claude"));
    let checked = yard.scene.app.call("coding_tool.check", check);
    assert_eq!(checked["at_path"], false);
    // The app cannot set it in the way of other settings.
    let key = json!({"key": "tools.claude.path", "value": "/bin/sh"});
    let answer = yard.scene.app.ask("settings.set", key);
    assert!(!answer["error"].is_null());
}

#[test]
fn versions_are_looked_at_each_time() {
    let mut yard = Yard::new();
    let (run, _tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    yard.park(&run);
    let version = yard.home().join("version");
    for (says, code) in [
        ("2.1.334 (Claude Code)\n", "coding_tool_too_old"),
        ("2.0.999 (Claude Code)\n", "coding_tool_too_old"),
        ("something else\n", "coding_tool_silent"),
        ("", "coding_tool_silent"),
    ] {
        fs::write(&version, says).expect("writes");
        assert_eq!(yard.start_refused(json!({})), code, "{says:?}");
        assert_eq!(yard.start_refused(json!({"brief": "x"})), code);
        assert_eq!(yard.resume_refused(&run, json!({"prompt": "x"})), code);
        assert_eq!(yard.get(&run)["state"], "parked");
    }
    let runs = yard.scene.app.query("SELECT id FROM coding_run");
    assert_eq!(runs.len(), 1, "none of them left anything");
    // One that is newer than this code, after a shell that has something to say.
    fs::write(&version, "Good morning\n2.2.0 (Claude Code)\n").expect("writes");
    yard.resume(&run, json!({}));
    yard.until(&run, "idle");
}

/// A run that cannot start leaves nothing behind, and one that cannot be resumed
/// is as it was.
#[test]
fn a_start_that_fails() {
    let mut yard = Yard::new();
    let (run, _tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    yard.park(&run);
    let nothing = json!({"hook": yard.home().join("nothing")});
    yard.scene.app.call("test.agents", nothing);
    assert_eq!(yard.start_refused(json!({"brief": "canary"})), "internal");
    assert_eq!(yard.resume_refused(&run, json!({})), "internal");
    let runs = yard.scene.app.query("SELECT id, state FROM coding_run");
    assert_eq!(runs, [[run.clone(), "parked".to_owned()]]);
    let left = yard
        .scene
        .app
        .query("SELECT count(*) FROM content WHERE body LIKE '%canary%'");
    assert_eq!(left, [["0"]], "the brief is gone as well");
    assert!(yard.settings_files().is_empty());
    yard.waits(json!({}));

    // The folder goes away, or another one takes its place.
    fs::rename(&yard.folder, yard.scene.real.join("away")).expect("renames");
    let code = yard.resume_refused(&run, json!({}));
    assert_eq!(code, "folder_not_found");
    assert_eq!(yard.get(&run)["state"], "parked");
}
