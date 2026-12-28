//! Opening a file with an editor of the user's own, over the real socket. A script
//! stands in for what macOS has for it, and writes down what it was told.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use projws::{Scene, files_with, path, write};
use serde_json::{Value, json};
use workspace::{Canary, id};

/// The folder with apps of an engine that was built for tests.
fn apps(scene: &Scene) -> PathBuf {
    scene.engine.data_dir().join("applications")
}

fn install(apps: &Path, app: &str) {
    write(&apps.join(app).join("Contents/Info.plist"), "");
}

/// It ends with `status`, after it has written every argument on a line.
fn stand_in(apps: &Path, status: i32) {
    let told = apps.join("told");
    let script = format!(
        "#!/bin/sh\nfor it in \"$@\"; do printf '%s\\n' \"$it\"; done >> '{}'\nexit {status}\n",
        told.display()
    );
    write(&apps.join("open"), &script);
    let mode = fs::Permissions::from_mode(0o755);
    fs::set_permissions(apps.join("open"), mode).expect("a mode");
    // macOS looks at a new program before it starts for the first time. On a busy
    // Mac that takes longer than the engine waits for this one.
    let looked_at = Command::new(apps.join("open")).status();
    assert_eq!(looked_at.expect("starts").code(), Some(status));
    fs::remove_file(told).ok();
}

fn told(apps: &Path) -> Vec<String> {
    let told = fs::read_to_string(apps.join("told")).unwrap_or_default();
    let _ = fs::remove_file(apps.join("told"));
    told.lines().map(str::to_owned).collect()
}

fn code(answer: &Value) -> &str {
    answer["error"]["code"].as_str().unwrap_or("no error")
}

#[test]
fn a_file_opens_alone_and_a_folder_only_with_a_yes() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("pond");
    let project = scene.project(&repository, "Pond", json!({}));
    let (top, ws) = (path(&project), id(&project["workspace"]));
    write(&top.join("src/-a b.ts"), "text");
    let apps = apps(&scene);

    // None of them is there, and what it would take to open one isn't either.
    let list = scene.app.call("editors.list", json!({}));
    assert_eq!(list, json!({"items": []}));
    let open = json!({"editor": "zed", "workspace_id": ws, "path": "src/-a b.ts"});
    let no = scene.app.ask("editors.open", open.clone());
    assert_eq!(code(&no), "editor_not_found");

    install(&apps, "Zed.app");
    install(&apps, "Xcode.app");
    install(&apps, "Visual Studio Code.app");
    install(&apps, "Somebody Else.app");
    fs::create_dir_all(apps.join("Cursor.app")).expect("a folder");
    let list = scene.app.call("editors.list", json!({}));
    let known = json!({"items": [
        {"id": "vscode", "name": "Visual Studio Code"},
        {"id": "zed", "name": "Zed"},
        {"id": "xcode", "name": "Xcode"},
    ]});
    assert_eq!(list, known);
    let no = scene.app.ask("editors.open", open.clone());
    assert_eq!(code(&no), "editor_did_not_open");

    stand_in(&apps, 0);
    let text = |path: PathBuf| path.display().to_string();
    let app = |name: &str| text(apps.join(name));
    let file = text(top.join("src/-a b.ts"));
    let folder = text(top.clone());
    scene.app.call("editors.open", open.clone());
    assert_eq!(told(&apps), ["-a", &app("Zed.app"), &file]);

    // What an editor can run of these is said first, and nothing opens until then.
    write(&top.join("Shop.Code-Workspace"), "{}");
    let project = text(top.join("Shop.Code-Workspace"));
    let of = |path: Option<&str>| json!({"editor": "zed", "workspace_id": ws, "path": path});
    let ask = [None, Some("src"), Some("Shop.Code-Workspace")];
    for path in ask {
        let no = scene.app.ask("editors.open", of(path));
        assert_eq!(code(&no), "editor_may_run", "{path:?}");
        assert_eq!(told(&apps), [""; 0], "{path:?}");
    }
    let mut yes = of(None);
    yes["may_run"] = json!(true);
    scene.app.call("editors.open", yes);
    assert_eq!(told(&apps), ["-a", &app("Zed.app"), &folder]);
    // The yes holds for this folder in this editor, and for no other.
    for (path, all) in ask
        .into_iter()
        .zip([&folder, &text(top.join("src")), &project])
    {
        scene.app.call("editors.open", of(path));
        assert_eq!(told(&apps), ["-a", &app("Zed.app"), all]);
    }
    // Nor for another editor, and that one opens the project around any file.
    install(&apps, "WebStorm.app");
    let mut file_in = json!({"editor": "webstorm", "workspace_id": ws, "path": "src/-a b.ts"});
    let no = scene.app.ask("editors.open", file_in.clone());
    assert_eq!(code(&no), "editor_may_run");
    assert_eq!(told(&apps), [""; 0]);
    file_in["may_run"] = json!(true);
    scene.app.call("editors.open", file_in);
    assert_eq!(told(&apps), ["-a", &app("WebStorm.app"), &file]);
    let other = scene.project(&repository, "Lake", json!({}));
    let other = json!({"editor": "zed", "workspace_id": id(&other["workspace"])});
    let no = scene.app.ask("editors.open", other);
    assert_eq!(code(&no), "editor_may_run");
    assert_eq!(told(&apps), [""; 0]);

    stand_in(&apps, 1);
    let no = scene.app.ask("editors.open", open);
    assert_eq!(code(&no), "editor_did_not_open");
}

/// Whatever is asked for, nothing starts but one of those editors, and it gets
/// nothing from outside of the workspace.
#[test]
fn nothing_else_opens_and_nobody_hears_of_it() {
    let mut scene = Scene::with(|command, _| {
        command.env("GOOBER_LOG", "trace");
    });
    let (_, repository) = scene.repository("pond");
    let project = scene.project(&repository, "Pond", json!({}));
    let (top, ws) = (path(&project), id(&project["workspace"]));
    let name = Canary::new();
    let outside = scene.real.join("outside");
    write(&outside.join("secret"), "x");
    symlink(&outside, top.join("folder")).expect("a link");
    symlink(outside.join("secret"), top.join("file")).expect("a link");
    write(&top.join(&name.0), "text");
    let apps = apps(&scene);
    install(&apps, "Zed.app");
    stand_in(&apps, 0);

    let mut refused = |params: Value, why: &str| {
        let answer = scene.app.ask("editors.open", params.clone());
        assert_eq!(code(&answer), why, "{params}");
        assert_eq!(told(&apps), [""; 0], "{params}");
    };
    for editor in ["", "Zed.app", "../Zed.app", "/bin/sh", "first", "vscode"] {
        let params = json!({"editor": editor, "workspace_id": ws, "path": name.0});
        refused(params, "editor_not_found");
    }
    let of = |path: &str| json!({"editor": "zed", "workspace_id": ws, "path": path});
    refused(of("file"), "file_is_link");
    refused(of("folder"), "file_is_link");
    refused(of("folder/secret"), "file_not_found");
    refused(of("nothing"), "file_not_found");
    for path in ["../outside/secret", "/etc/hosts", "", ".git/config", "-a"] {
        let answer = scene.app.ask("editors.open", of(path));
        assert_ne!(code(&answer), "no error", "{path}");
        assert_eq!(told(&apps), [""; 0], "{path}");
    }

    scene.app.call("editors.open", of(&name.0));
    assert!(told(&apps).last().is_some_and(|it| it.ends_with(&name.0)));
    assert_eq!(files_with(&scene.engine, &[&name]), [""; 0]);
}
