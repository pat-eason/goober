//! What Goober believes about a Codex run: from its hooks once the user trusts
//! them, only that its program runs before, and which conversation it is in.
//! With a stand-in for Codex in a made-up home folder; see `codex/mod.rs`.

mod agents;
mod codex;
mod common;
mod delivery;
mod projws;
mod workspace;

use std::time::{Duration, Instant};

use agents::Yard;
use common::wait_for;
use serde_json::{Value, json};
use workspace::App;

/// AC4: with trusted hooks, the states come from the same table as for Claude
/// Code, for the events that Codex has.
#[test]
fn codex_states_from_hooks() {
    let mut yard = codex::yard();
    codex::trust(&yard);
    let (run, mut tool) = yard.start(json!({}));
    // Nothing comes before the first turn.
    assert_eq!(yard.get(&run)["state"], "starting");
    codex::first_turn(&mut yard, &run, &mut tool);

    let bash =
        json!({"tool_name": "Bash", "tool_input": {"command": "cargo test", "description": "d"}});
    tool.fire("PermissionRequest", bash.clone());
    let asks = yard.until(&run, "needs_you");
    assert_eq!(asks["live"]["reason"], "question");
    let question = json!({"tool": "Bash", "about": "command", "text": "cargo test"});
    assert_eq!(asks["live"]["question"], question);
    let mut used = bash;
    used["tool_response"] = json!("ok");
    tool.fire("PostToolUse", used);
    yard.until(&run, "working");

    // A patch is file content, and no question text.
    let canary = "canary9e2c";
    let patch = json!({"tool_name": "apply_patch", "tool_input": {"command": format!("*** Begin Patch\n+{canary}")}});
    tool.fire("PermissionRequest", patch.clone());
    let asks = yard.until(&run, "needs_you");
    let question = json!({"tool": "apply_patch", "about": null, "text": null});
    assert_eq!(asks["live"]["question"], question);
    tool.fire("PostToolUse", patch);
    yard.until(&run, "working");
    wait_for("the last step", || {
        let found = yard.get(&run);
        (found["live"]["last_step"]["kind"] == "edit").then_some(())
    });

    let stop = json!({"stop_hook_active": false, "last_assistant_message": canary});
    tool.fire("Stop", stop);
    let done = yard.until(&run, "done");
    assert_eq!(done["live"]["running"], 0);
    // Codex does not say what goes on after a turn, and commands can.
    assert_eq!(yard.park_refused(&run), "run_background_unknown");
    tool.fire("UserPromptSubmit", json!({"prompt": "again"}));
    yard.until(&run, "working");
    tool.fire("Interrupt", json!({}));
    yard.until(&run, "idle");
    // Events that Goober does not take from Codex change nothing. The order is
    // done once the engine has taken the report.
    tool.order(json!({"report": "StopFailure"}));
    tool.order(json!({"report": "Notification", "input": {"detail": "permission_prompt"}}));
    assert_eq!(yard.get(&run)["state"], "idle");
    tool.fire("UserPromptSubmit", json!({"prompt": "once more"}));
    yard.until(&run, "working");

    codex::quit(&mut yard, &run, &mut tool);
    let history = yard.history(&run);
    let expected = [
        "starting",
        "idle",
        "working",
        "needs_you",
        "working",
        "needs_you",
        "working",
        "done",
        "working",
        "idle",
        "working",
        "ended",
    ];
    let states: Vec<&str> = history
        .iter()
        .map(String::as_str)
        .filter(|it| *it != "session")
        .collect();
    assert_eq!(states, expected);
    let all = yard.scene.app.query("SELECT payload FROM events");
    assert!(!format!("{all:?}").contains(canary), "no content is kept");
}

/// AC5: before the user trusts the hooks, Goober says only that the program
/// runs: `starting`, with the reason `untracked`, and then `ended`. Never a
/// state that it cannot know, and never something that waits for the user.
#[test]
fn codex_untrusted_is_honest() {
    let mut yard = codex::yard();
    yard.waits(json!({"start_ms": 50}));
    let (run, mut tool) = yard.start(json!({"brief": "fix the tests"}));
    let found = wait_for("it says what it knows", || {
        let found = yard.get(&run);
        (found["live"]["reason"] == "untracked").then_some(found)
    });
    assert_eq!(found["state"], "starting");
    assert_eq!(found["can_resume"], false);

    // Codex skips the hooks, whatever happens in it, and the user types.
    for event in [
        "SessionStart",
        "UserPromptSubmit",
        "PermissionRequest",
        "Stop",
    ] {
        let fired = tool.order(json!({"fire": event}));
        assert_eq!(fired, json!([]), "{event}: no hook ran");
    }
    yard.scene.app.call(
        "terminal.input",
        json!({"id": tool.terminal, "data": "y\r"}),
    );
    // Nothing that it could say comes later: it stays as it is for a while.
    let until = Instant::now() + Duration::from_millis(500);
    while Instant::now() < until {
        let found = yard.get(&run);
        assert_eq!(found["state"], "starting");
        assert_eq!(found["live"]["question"], Value::Null);
        std::thread::sleep(Duration::from_millis(20));
    }
    let waiting = json!({"project_id": yard.project});
    let page = yard.scene.app.call("coding_run.list", waiting);
    let needs_you = page["items"].as_array().expect("a list").iter();
    assert_eq!(needs_you.filter(|it| it["state"] == "needs_you").count(), 0);
    assert_eq!(yard.park_refused(&run), "run_busy");

    codex::quit(&mut yard, &run, &mut tool);
    let history = yard.history(&run);
    assert!(
        history.iter().all(|it| it == "starting" || it == "ended"),
        "{history:?}"
    );
    assert_eq!(history.last().map(String::as_str), Some("ended"));
    let reasons = yard.scene.app.query(&format!(
        "SELECT json_extract(payload, '$.data.reason') FROM events
         WHERE entity_id = '{run}' AND kind = 'coding_run.starting'"
    ));
    assert!(
        reasons.iter().flatten().any(|it| it == "untracked"),
        "{reasons:?}"
    );
    assert_eq!(
        yard.resume_refused(&run, json!({})),
        "session_id_unverified"
    );
}

/// AC6: the first session that a start reports with the terminal's token is the
/// run's. Another one later marks it as changed: no text goes to it then, but
/// it can go on without one, also after the engine has ended.
#[test]
fn codex_session_bound() {
    let mut yard = codex::yard();
    codex::trust(&yard);
    let (run, mut tool) = yard.start(json!({}));
    let first = codex::first_turn(&mut yard, &run, &mut tool);
    let bound = wait_for("it is bound", || {
        let found = yard.get(&run);
        (found["can_resume"] == true).then_some(found)
    });
    assert_eq!(bound["session_changed"], false);
    let stored = |yard: &mut Yard| {
        yard.scene.app.query(&format!(
            "SELECT tool_session_id, tool_session_changed FROM coding_run WHERE id = '{run}'"
        ))
    };
    assert_eq!(stored(&mut yard), [[first.clone(), "null".to_owned()]]);

    // The same one again, as after a conversation was made shorter: nothing.
    tool.fire("SessionStart", json!({"source": "compact"}));
    tool.fire("Stop", json!({"stop_hook_active": false}));
    yard.until(&run, "done");
    assert_eq!(yard.get(&run)["session_changed"], false);

    // Another one, from the same terminal.
    let other = "11111111-2222-4333-8444-555555555555";
    tool.order(json!({"session": other}));
    tool.fire("SessionStart", json!({"source": "clear"}));
    wait_for("it is marked", || {
        (yard.get(&run)["session_changed"] == true).then_some(())
    });
    assert_eq!(stored(&mut yard), [[first.clone(), "1".to_owned()]]);
    let before = codex::started(&yard);
    assert_eq!(
        yard.resume_refused(&run, json!({"prompt": "go on"})),
        "session_id_unverified"
    );
    assert_eq!(codex::started(&yard), before, "nothing was started");
    assert_eq!(yard.get(&run)["state"], "idle", "nor parked");

    // Without a text it goes on with the first one.
    codex::quit(&mut yard, &run, &mut tool);
    let mut next = yard.resume(&run, json!({}));
    assert_eq!(next.argv().last(), Some(&first));
    codex::quit(&mut yard, &run, &mut next);

    // And so it stays after the engine has ended.
    let mut yard = yard.next_engine(true);
    assert_eq!(yard.get(&run)["session_changed"], true);
    assert_eq!(
        yard.resume_refused(&run, json!({"prompt": "go on"})),
        "session_id_unverified"
    );

    // A run whose first report comes from another program in its terminal is
    // bound to that one: Goober cannot tell them apart, and says so in
    // docs/SECURITY.md. Its own later report then marks it.
    let (run, mut tool) = yard.start(json!({}));
    let report = json!({"session": other, "folder": yard.folder, "detail": "startup"});
    tool.order(json!({"report": "SessionStart", "input": report}));
    wait_for("the first one binds", || {
        (yard.get(&run)["can_resume"] == true).then_some(())
    });
    tool.fire("SessionStart", json!({"source": "startup"}));
    wait_for("its own one marks it", || {
        (yard.get(&run)["session_changed"] == true).then_some(())
    });
    codex::quit(&mut yard, &run, &mut tool);
}
