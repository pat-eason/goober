//! Listing and reading the files of a workspace, over the real socket.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::Path;

use projws::files::Look;
use projws::{Scene, git, path, snapshot, write};
use serde_json::json;
use workspace::{Canary, id};

fn pipe(path: &Path) {
    nix::unistd::mkfifo(path, nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
}

/// Nothing outside of the workspace, nothing of git's and nothing but files is
/// read, however it is asked for.
#[test]
fn files_path_guard() {
    let mut scene = Scene::new();
    let outside = Canary::new();
    let (_, repository) = scene.repository("pond");
    let project = scene.project(&repository, "Pond", json!({}));
    let (top, ws) = (path(&project), id(&project["workspace"]));
    write(&scene.real.join("outside/secret"), &outside.0);
    write(&top.join("a/b/file"), "inside");
    write(&top.join("a/.git/config"), "nested");
    let target = scene.real.join("outside");
    symlink(&target, top.join("to-folder")).expect("link");
    symlink(target.join("secret"), top.join("a/to-file")).expect("link");
    pipe(&top.join("pipe"));
    let _socket = UnixListener::bind(top.join("a/s")).expect("a socket");
    assert_eq!(scene.app.text(&ws, "a/b/file").as_deref(), Ok("inside"));

    // Up from the worktree to the main checkout and to the canary.
    let up = format!("{}outside/secret", "../".repeat(12));
    let absolute = target.join("secret").display().to_string();
    for (path, code) in [
        ("..", "file_path_invalid"),
        (&*up, "file_path_invalid"),
        ("a/../../x", "file_path_invalid"),
        (&*absolute, "file_path_invalid"),
        ("/etc/hosts", "file_path_invalid"),
        ("", "file_path_invalid"),
        ("a//b/file", "file_path_invalid"),
        ("a/b/file/", "file_path_invalid"),
        ("a\0/b", "file_path_invalid"),
        ("a/b/file\0", "file_path_invalid"),
        // A worktree has a file there, which says where its record is.
        (".git", "file_in_git"),
        (".GIT", "file_in_git"),
        (".Git/config", "file_in_git"),
        ("a/.git/config", "file_in_git"),
        ("a/.gIT/config", "file_in_git"),
        ("to-folder", "file_is_link"),
        ("to-folder/secret", "file_is_link"),
        ("a/to-file", "file_is_link"),
        ("a", "file_not_regular"),
        ("pipe", "file_not_regular"),
        ("a/s", "file_not_regular"),
        ("gone", "file_not_found"),
    ] {
        let read = scene.app.read(&ws, path);
        assert_eq!(read["error"]["code"], code, "{path:?}");
        assert!(!outside.is_in(read.to_string().as_bytes()));
        // As a folder. These two are some.
        let list = scene.app.list(&ws, path);
        let is_one = ["", "a"].contains(&path);
        assert_eq!(list["error"].is_null(), is_one, "{path:?}");
        assert!(!outside.is_in(list.to_string().as_bytes()));
    }
    assert_eq!(
        scene.app.names(&ws, ""),
        [
            "file .gitignore",
            "folder a",
            "other pipe",
            "folder src",
            "link to-folder"
        ]
    );
    assert_eq!(
        scene.app.names(&ws, "a"),
        ["folder b", "other s", "link to-file"]
    );

    // Something else in its place, or a link to it.
    let away = scene.real.join("away");
    fs::rename(&top, &away).expect("rename");
    let gone = Err("folder_changed".to_owned());
    assert_eq!(scene.app.text(&ws, "a/b/file"), gone);
    for target in [&away, &scene.real.join("outside")] {
        symlink(target, &top).expect("link");
        assert_eq!(scene.app.text(&ws, "a/b/file"), gone);
        assert_eq!(scene.app.text(&ws, "secret"), gone);
        assert_eq!(scene.app.list(&ws, "")["error"]["code"], "folder_changed");
        fs::remove_file(&top).expect("remove the link");
    }
}

/// A listing has what is in one folder and nothing further down.
#[test]
fn files_list_lazy() {
    let mut scene = Scene::new();
    let ws = scene.in_folder("pond");
    let top = scene.real.join("pond");
    for number in 0..6_000 {
        write(&top.join(format!("many/{number:04}.txt")), "");
    }
    write(&top.join("a/deep/file"), "x");
    write(&top.join(".git/HEAD"), "x");
    write(&top.join(".env"), "x");
    assert_eq!(
        scene.app.names(&ws, ""),
        ["file .env", "folder a", "folder many"]
    );
    let list = scene.app.list(&ws, "")["result"].clone();
    let hints = list["entries"].as_array().expect("a list").iter();
    let hints: Vec<_> = hints.map(|it| it["secrets_hint"] == true).collect();
    assert_eq!(hints, [true, false, false]);
    assert_eq!(scene.app.names(&ws, "a"), ["folder deep"]);

    let many = scene.app.list(&ws, "many")["result"].clone();
    let entries = many["entries"].as_array().expect("a list");
    assert_eq!((entries.len(), &many["truncated"]), (5_000, &json!(true)));
    assert_eq!(entries[0]["name"], "0000.txt");
    assert_eq!(entries[4_999]["name"], "4999.txt");
    assert_eq!(scene.app.list(&ws, "many")["result"], many);
}

#[test]
fn files_limits() {
    let mut scene = Scene::new();
    let ws = scene.in_folder("pond");
    let top = scene.real.join("pond");
    let long = "\u{e9}".repeat(10_000);
    for (name, bytes) in [
        ("large", vec![b'a'; 3 * 1024 * 1024]),
        ("binary", b"a\0b".to_vec()),
        ("latin1", b"caf\xe9".to_vec()),
        ("long", format!("one\n{long}\nthree").into_bytes()),
        ("many", b"a\n".repeat(60_000)),
        ("lone", b"a\rb\nc\r\n".to_vec()),
        ("empty", Vec::new()),
        // As JSON this has 12 MiB, and a frame holds 4.
        ("wide", vec![1; 2 * 1024 * 1024]),
        ("quotes", vec![b'"'; 1024 * 1024]),
        ("locked", b"x".to_vec()),
    ] {
        write(&top.join(name), "");
        fs::write(top.join(name), bytes).expect("write");
    }
    fs::set_permissions(top.join("locked"), fs::Permissions::from_mode(0o000)).expect("chmod");
    let mut read = |name: &str| {
        let read = scene.app.read(&ws, name);
        assert!(read["error"].is_null(), "{name}: {read}");
        read["result"].clone()
    };
    for (name, state, size) in [
        ("large", "too_large", 3 * 1024 * 1024),
        ("binary", "binary", 3),
        ("latin1", "not_utf8", 4),
        ("wide", "too_large", 2 * 1024 * 1024),
    ] {
        let wanted = json!({"state": state, "size": size, "secrets_hint": false, "text": null});
        assert_eq!(read(name), wanted);
    }
    let empty = read("empty")["text"].clone();
    let wanted = json!({
        "text": "", "lines": 0, "truncated": false, "long_lines": [], "lone_cr": [],
    });
    assert_eq!(empty, wanted);
    let found = read("long")["text"].clone();
    assert_eq!(found["long_lines"], json!([{"line": 2, "chars": 10_000}]));
    assert_eq!(found["lines"], 3);
    let many = read("many")["text"].clone();
    assert_eq!(
        (&many["lines"], &many["truncated"]),
        (&json!(60_000), &json!(true))
    );
    assert_eq!(many["text"].as_str().map(str::len), Some(100_000));
    assert_eq!(read("lone")["text"]["lone_cr"], json!([1]));
    let quotes = read("quotes")["text"]["text"].clone();
    assert_eq!(quotes.as_str().map(str::len), Some(1024 * 1024));

    // One that cannot be read is in the list like the others.
    let locked = scene.app.text(&ws, "locked");
    assert_eq!(locked, Err("file_not_readable".to_owned()));
    assert_eq!(scene.app.names(&ws, "").len(), 10);
}

/// A project in a folder that is no checkout has the same rules.
#[test]
fn folder_files() {
    let mut scene = Scene::new();
    let ws = scene.in_folder("plain");
    let top = scene.real.join("plain");
    write(&top.join("src/main.rs"), "fn main() {}\n");
    symlink("/etc", top.join("etc")).expect("link");
    assert_eq!(scene.app.names(&ws, ""), ["link etc", "folder src"]);
    let text = scene.app.text(&ws, "src/main.rs");
    assert_eq!(text.as_deref(), Ok("fn main() {}\n"));
    let refused = |code: &str| Err(code.to_owned());
    assert_eq!(scene.app.text(&ws, "etc/hosts"), refused("file_is_link"));
    assert_eq!(scene.app.text(&ws, "../x"), refused("file_path_invalid"));
}

/// Only while the folder is there and nobody is taking it away.
#[test]
fn files_of_a_workspace_that_can_be_read() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("pond");
    let project = scene.project(&repository, "Pond", json!({}));
    let ws = id(&project["workspace"]);
    for (state, can_be_read) in [
        ("creating", false),
        ("setup_running", true),
        ("setup_failed", true),
        ("missing", false),
        ("removing", false),
        ("trashed", false),
        ("forgotten", false),
        ("ready", true),
    ] {
        let become_it = json!({"workspace": ws, "state": state});
        scene.app.call("test.become", become_it);
        let read = scene.app.text(&ws, ".gitignore");
        let list = scene.app.list(&ws, "")["error"]["code"].clone();
        match can_be_read {
            true => assert!(read.is_ok() && list.is_null(), "{state}"),
            false => {
                assert_eq!(read, Err("workspace_not_ready".to_owned()), "{state}");
                assert_eq!(list, "workspace_not_ready", "{state}");
                scene.app.call("events.subscribe", json!({"since_seq": 0}));
                let watched = scene.app.watch(&ws)["error"]["code"].clone();
                assert_eq!(watched, "workspace_not_ready", "{state}");
                scene.app.call("events.unsubscribe", json!({}));
            }
        }
    }
    let unknown = Err("workspace_not_found".to_owned());
    for nobody in ["", "x", &id(&project)] {
        assert_eq!(scene.app.text(nobody, ".gitignore"), unknown);
    }

    // A worktree that a build has for itself is one of them too.
    let build = scene.real.join("build");
    write(&build.join("made"), "here");
    let params = json!({"project": id(&project), "path": build});
    let build = scene.app.call("test.add_build", params);
    let build = build.as_str().expect("an id");
    assert_eq!(scene.app.text(build, "made").as_deref(), Ok("here"));
}

/// What git ignores is left out once somebody says what that is. When nobody
/// can, everything is shown.
#[test]
fn files_ignored() {
    let mut scene = Scene::new();
    let ws = scene.in_folder("pond");
    let top = scene.real.join("pond");
    for name in ["a", "b", "node_modules/x", "src/a", "src/c"] {
        write(&top.join(name), "");
    }
    let all = ["file a", "file b", "folder node_modules", "folder src"];
    assert_eq!(scene.app.names(&ws, ""), all);
    let ignore = json!({"names": ["node_modules", "a"]});
    scene.app.call("test.ignore", ignore);
    assert_eq!(scene.app.names(&ws, ""), ["file b", "folder src"]);
    assert_eq!(scene.app.names(&ws, "src"), ["file c"]);
    // It is hidden, and not forbidden.
    assert_eq!(scene.app.text(&ws, "a").as_deref(), Ok(""));
    scene.app.call("test.ignore", json!({"names": null}));
    assert_eq!(scene.app.names(&ws, ""), all);
}

/// Looking changes nothing: not a file, not git's own files, not a time.
#[test]
fn files_readonly() {
    let mut scene = Scene::new();
    let (repo, repository) = scene.repository("pond");
    // Programs that git would run if it were asked anything.
    let ran = scene.real.join("ran");
    let touch = format!("touch {}", ran.display());
    for key in ["filter.x.clean", "core.fsmonitor", "diff.external"] {
        git(&repo, &["config", key, &touch]);
    }
    let project = scene.project(&repository, "Pond", json!({}));
    let (top, ws) = (path(&project), id(&project["workspace"]));
    let _ = fs::remove_file(&ran);
    write(&top.join(".gitattributes"), "* filter=x\n");
    write(&top.join("a/file"), "x");
    let before = (snapshot(&top), snapshot(&repo));
    scene.app.call("events.subscribe", json!({"since_seq": 0}));
    assert_eq!(scene.app.watch(&ws)["result"], json!({}));
    for folder in ["", "a", "gone"] {
        scene.app.list(&ws, folder);
    }
    for file in [".gitignore", "a/file", "a", ".git", "gone"] {
        scene.app.read(&ws, file);
    }
    scene.app.unwatch(&ws);
    assert_eq!((snapshot(&top), snapshot(&repo)), before);
    assert!(!ran.exists());
}

/// Names can say anything, and arrive as they are.
#[test]
fn files_with_odd_names() {
    let mut scene = Scene::new();
    let ws = scene.in_folder("pond");
    let top = scene.real.join("pond");
    let odd = [
        "two\nlines",
        "rtl\u{202E}fdp.exe",
        "<b>bold<",
        "\u{1b}[31m",
        "-rf",
        " ",
        "back\\slash",
        "#?*",
    ];
    for name in odd {
        write(&top.join(name), name);
    }
    let listed = scene.app.list(&ws, "")["result"]["entries"].clone();
    let listed = listed.as_array().expect("a list").iter();
    let listed: Vec<String> = listed
        .map(|it| it["name"].as_str().expect("a name").to_owned())
        .collect();
    let mut wanted: Vec<_> = odd.iter().map(|it| (*it).to_owned()).collect();
    wanted.sort();
    assert_eq!(listed, wanted);
    for name in odd {
        assert_eq!(scene.app.text(&ws, name).as_deref(), Ok(name));
    }
}
