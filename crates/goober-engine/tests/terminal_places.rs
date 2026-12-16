//! Which folder a terminal starts in, and which ones it may not.

mod common;
mod terminal;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use common::temp_dir;
use serde_json::{Value, json};
use terminal::{App, start};

/// Every state in which a workspace is not to be used.
const UNREADY: [&str; 6] = [
    "creating",
    "setup_running",
    "setup_failed",
    "missing",
    "removing",
    "trashed",
];

/// A folder of the test's own, as the drive spells it.
fn folder() -> (tempfile::TempDir, PathBuf) {
    let dir = temp_dir();
    let real = dir.path().canonicalize().expect("exists");
    (dir, real)
}

/// What to start: something that writes down where it is.
fn pwd(out: &Path, more: Value) -> Value {
    let mut params = json!({
        "argv": ["sh", "-c", "/bin/pwd -P >$0", out], "cols": 80, "rows": 24,
    });
    let more = more.as_object().expect("an object").clone();
    params.as_object_mut().expect("an object").extend(more);
    params
}

fn seed(app: &mut App, path: &Path, state: &str) -> String {
    let project = app.call("test.seed", json!({"path": path, "state": state}));
    project.as_str().expect("an id").to_owned()
}

fn set_state(app: &mut App, project: &str, state: &str) {
    app.call("test.change", json!({"project": project, "state": state}));
}

#[test]
fn terminal_default_cwd() {
    let engine = start();
    let mut app = App::enter(&engine);
    let (_dir, real) = folder();
    let place = real.join("shed");
    fs::create_dir(&place).expect("makes a folder");
    let out = real.join("out");
    let project = seed(&mut app, &place, "ready");
    let spawn = pwd(&out, json!({ "project_id": project }));

    let id = app.spawn_with(spawn.clone());
    let ended = app.wait_for_state(&id, "exited");
    assert_eq!(ended["project_id"], json!(project));
    assert_eq!(ended["cwd"], json!({"text": place}));
    let said = fs::read_to_string(&out).expect("reads");
    assert_eq!(Path::new(said.trim_end()), place);
    fs::remove_file(&out).expect("removes");

    let before = app.query("SELECT count(*) FROM terminal");
    for state in UNREADY.into_iter().chain(["forgotten"]) {
        set_state(&mut app, &project, state);
        let code = app.code("terminal.spawn", spawn.clone());
        assert_eq!(code, "workspace_not_ready", "{state}");
    }
    assert_eq!(app.query("SELECT count(*) FROM terminal"), before);
    assert!(!out.exists(), "something was started");

    // The folder has gone, or is another one now, and nobody has noticed yet.
    set_state(&mut app, &project, "ready");
    fs::rename(&place, real.join("moved")).expect("moves");
    let code = app.code("terminal.spawn", spawn.clone());
    assert_eq!(code, "folder_not_found");
    symlink(real.join("moved"), &place).expect("links");
    assert_eq!(app.code("terminal.spawn", spawn), "folder_changed");
}

#[test]
fn terminal_cwd_not_ready() {
    let engine = start();
    let mut app = App::enter(&engine);
    let (_dir, real) = folder();
    let (shed, build) = (real.join("shed"), real.join("build"));
    for inside in [shed.join("deep/down"), build.join("deep")] {
        fs::create_dir_all(inside).expect("makes folders");
    }
    // Beside it, with a name that starts the same.
    let beside = real.join("shed-2");
    fs::create_dir(&beside).expect("makes a folder");
    let link = real.join("link");
    symlink(shed.join("deep"), &link).expect("links");
    let out = real.join("out");

    for state in UNREADY {
        let params = json!({"path": shed, "state": state, "build": null});
        // One workspace at a time can have the path.
        let project = app.call("test.seed", params);
        for cwd in [
            shed.clone(),
            shed.join("deep/down"),
            link.join("down"),
            shed.join("deep/../deep"),
            PathBuf::from(shed.display().to_string().to_uppercase()),
        ] {
            for project in [Value::Null, project.clone()] {
                let spawn = pwd(&out, json!({"cwd": cwd, "project_id": project}));
                let answer = app.ask("terminal.spawn", spawn);
                let code = &answer["error"]["code"];
                // On a drive that tells capitals apart there is no such folder.
                let other_spelling = !cwd.exists() && *code == "folder_not_found";
                assert!(
                    *code == "workspace_not_ready" || other_spelling,
                    "{state}: {answer}"
                );
            }
        }
        let id = app.spawn_with(pwd(&out, json!({ "cwd": beside })));
        app.wait_for_state(&id, "exited");
        let project = project.as_str().expect("an id");
        set_state(&mut app, project, "forgotten");
    }
    // It is nobody's folder now.
    let id = app.spawn_with(pwd(&out, json!({"cwd": shed.join("deep")})));
    app.wait_for_state(&id, "exited");

    // A separate worktree for a build is one too.
    for state in UNREADY {
        let build = json!([build.join(state), state]);
        let place = real.join(format!("project of {state}"));
        let params = json!({"path": place, "state": "ready", "build": build});
        app.call("test.seed", params);
        let cwd = real.join("build").join(state).join("deep");
        fs::create_dir_all(&cwd).expect("makes folders");
        let code = app.code("terminal.spawn", pwd(&out, json!({ "cwd": cwd })));
        assert_eq!(code, "workspace_not_ready", "{state}");
    }
}

/// A folder is looked at once, and the program starts in just that one.
#[test]
fn a_folder_that_is_named_is_found_as_the_drive_knows_it() {
    let engine = start();
    let mut app = App::enter(&engine);
    let (_dir, real) = folder();
    let place = real.join("Shed with 'quotes' and $HOME");
    fs::create_dir(&place).expect("makes a folder");
    let link = real.join("link");
    symlink(&place, &link).expect("links");
    let out = real.join("out");
    let project = seed(&mut app, &real.join("elsewhere"), "missing");
    // A project that a terminal only belongs to need not be ready.
    let spawn = pwd(&out, json!({"cwd": link, "project_id": project}));
    let id = app.spawn_with(spawn);
    let ended = app.wait_for_state(&id, "exited");
    assert_eq!(ended["cwd"], json!({"text": place}));
    assert_eq!(ended["project_id"], json!(project));
    let said = fs::read_to_string(&out).expect("reads");
    assert_eq!(Path::new(said.trim_end()), place);

    let odd = real.join("line\nbreak");
    fs::create_dir(&odd).expect("makes a folder");
    let code = app.code("terminal.spawn", pwd(&out, json!({ "cwd": odd })));
    assert_eq!(code, "folder_characters");
    let pipe = real.join("pipe");
    nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).expect("makes a pipe");
    let code = app.code("terminal.spawn", pwd(&out, json!({ "cwd": pipe })));
    assert_eq!(code, "folder_not_a_folder");
}
