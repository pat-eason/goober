//! An engine with a project whose coding tool is Codex, and a stand-in for it.
//!
//! No test starts the real Codex. The home folder is a new one, made up for the
//! test, and its start-up file sets the whole search path, so the Codex that this
//! machine has is not found either.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::agents::{Tool, Yard};
use crate::workspace::App;

const CODEX: &str = include_str!("fake-codex.pl");

pub const FIRST_LINE: &str = "The user sent the text below from Goober.\n\n";

/// With the stand-in installed as `codex`, and the project set to it.
pub fn yard() -> Yard {
    let mut yard = Yard::without_tool();
    install(&yard.home().join("bin/codex"));
    let project = yard.project.clone();
    let tool = json!({"id": project, "coding_tool": "codex"});
    yard.scene.app.value("project.update", tool);
    yard
}

pub fn install(path: &Path) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("creates");
    fs::write(path, CODEX).expect("writes");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("may run");
}

/// The user trusts Goober's hooks in `/hooks`. Until then the stand-in, like
/// Codex, skips them.
pub fn trust(yard: &Yard) {
    fs::write(yard.home().join("trusted"), "").expect("writes");
}

/// Let the stand-in say this instead of its own help, or version.
pub fn say(yard: &Yard, what: &str, text: &str) {
    fs::write(yard.home().join(what), text).expect("writes");
}

/// The hooks that the engine passes, for the program that hooks run in these
/// tests.
pub fn hooks() -> String {
    goober_agents::codex::hooks(crate::agents::hook_program())
}

/// The run's program ends, as when the user quits it.
pub fn quit(yard: &mut Yard, run: &str, tool: &mut Tool) {
    tool.tell(json!({"exit": 0}));
    yard.until(run, "ended");
}

/// The first turn, which is when Codex starts its session. The session that the
/// stand-in has.
pub fn first_turn(yard: &mut Yard, run: &str, tool: &mut Tool) -> String {
    tool.fire("SessionStart", json!({"source": "startup"}));
    yard.until(run, "idle");
    tool.fire("UserPromptSubmit", json!({"prompt": "go on"}));
    yard.until(run, "working");
    tool.session()
}

/// How many terminals the stand-in was started in, ever.
pub fn started(yard: &Yard) -> usize {
    let dir: PathBuf = yard.home().join("tools");
    fs::read_dir(dir).map_or(0, Iterator::count)
}
