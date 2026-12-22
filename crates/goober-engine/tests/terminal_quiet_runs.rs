//! The terminal of a coding run has no number, and nobody guesses from outside
//! whether the run has something to lose: it says itself what it does.

mod agents;
mod common;
mod delivery;
mod projws;
mod workspace;

use agents::Yard;
use serde_json::{Value, json};
use workspace::App;

#[test]
fn terminal_quiet_never_of_a_run() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let (run, tool) = yard.start(json!({}));
    yard.until(&run, "idle");
    let app = &mut yard.scene.app;
    let of_run = json!({"id": tool.terminal});
    let found = app.value("terminal.get", of_run.clone());
    assert_eq!(found["owner"], "coding_run");
    assert_eq!(found["number"], Value::Null);
    assert_eq!(found["screen"]["activity"], Value::Null);
    // It takes no number from the others.
    let shell = json!({
        "argv": ["/bin/cat"], "project_id": project, "in_place_of": tool.terminal,
        "cols": 80, "rows": 24,
    });
    let first = app.value("terminal.spawn", shell);
    assert_eq!(
        (&first["number"], &first["name"]),
        (&json!(1), &Value::Null)
    );

    let careful = json!({"id": tool.terminal, "only_if_idle": true});
    let answer = app.call("terminal.close", careful);
    assert_eq!(answer, json!({"refused": "unknown"}));
    assert_eq!(
        app.value("terminal.get", of_run.clone())["state"],
        "running"
    );
    assert_eq!(yard.get(&run)["state"], "idle");

    let app = &mut yard.scene.app;
    let answer = app.call("terminal.close", of_run.clone());
    assert_eq!(answer, json!({"refused": null}));
    assert_ne!(app.value("terminal.get", of_run)["state"], "running");
}
