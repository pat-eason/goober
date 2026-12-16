//! Folders that go away and come back, and engines that die in the middle of
//! something.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use common::wait_for;
use projws::{Scene, commit, differences, git, path, snapshot, state, write};
use serde_json::{Value, json};
use workspace::{App, folder_params, id};

fn check(scene: &mut Scene) -> Value {
    scene.app.call("workspace.check", json!({}))
}

/// The state of a project once the engine, which has just started, has looked
/// at it.
fn becomes(scene: &mut Scene, project: &Value, expected: &str) {
    let now = scene.until(&id(project), |state| state == expected);
    assert_eq!(state(&now), expected);
}

#[test]
fn missing_detected() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    scene.set_setup(&repository, Some("exit 1"), &[]);
    let two = scene.project(&repository, "two", json!({}));
    let plain = scene.real.join("plain");
    fs::create_dir(&plain).expect("create");
    let params = folder_params(&scene.channel, "plain", &plain);
    let folder = scene.app.value("project.create", params);
    let of = |project: &Value| project["workspace"]["id"].clone();
    let nothing = json!({"missing": [], "returned": [], "unknown": []});
    assert_eq!(check(&mut scene), nothing);

    let before = snapshot(&main);
    let away = |project: &Value| scene_away(project);
    for project in [&one, &two, &folder] {
        fs::rename(path(project), away(project)).expect("rename");
    }
    let one_only = scene.app.call("workspace.check", json!({"id": of(&one)}));
    assert_eq!(one_only["missing"], json!([of(&one)]));
    let mut checked = check(&mut scene);
    let missing = checked["missing"].as_array_mut().expect("a list");
    missing.sort_by_key(|id| id.to_string());
    assert_eq!(checked["missing"].as_array().map(Vec::len), Some(2));
    for project in [&one, &two, &folder] {
        becomes(&mut scene, project, "missing");
    }
    assert_eq!(check(&mut scene), nothing, "only what is new is told");

    // Something else in its place does not count.
    fs::create_dir(path(&one)).expect("create");
    assert_eq!(check(&mut scene), nothing);
    fs::remove_dir(path(&one)).expect("remove");
    symlink(away(&one), path(&one)).expect("link");
    assert_eq!(check(&mut scene), nothing);
    fs::remove_file(path(&one)).expect("remove");

    // They come back, and are what they were.
    for project in [&one, &two, &folder] {
        fs::rename(away(project), path(project)).expect("rename");
    }
    let checked = check(&mut scene);
    assert_eq!(checked["returned"].as_array().map(Vec::len), Some(3));
    becomes(&mut scene, &one, "ready");
    becomes(&mut scene, &two, "setup_failed");
    becomes(&mut scene, &folder, "ready");
    assert_eq!(differences(&main, &before), [""; 0], "git was left alone");

    // The same when the engine starts.
    fs::rename(path(&one), away(&one)).expect("rename");
    let mut scene = scene.after_a_stop();
    becomes(&mut scene, &one, "missing");
    fs::rename(away(&one), path(&one)).expect("rename");
    let mut scene = scene.after_a_stop();
    becomes(&mut scene, &one, "ready");
    assert_eq!(differences(&main, &before), [""; 0]);
    let unknown = json!({"id": "01J00000000000000000000000"});
    assert_eq!(
        scene.app.code("workspace.check", unknown),
        "workspace_not_found"
    );
    assert_eq!(scene.app.call("test.rebuild", json!({})), true);
}

/// Beside the folder, on the same drive.
fn scene_away(project: &Value) -> std::path::PathBuf {
    let path = path(project);
    let name = path.file_name().expect("a name").to_str().expect("text");
    path.with_file_name(format!("{name}-away"))
}

/// The engine is killed while git fills a worktree.
#[test]
fn a_crash_while_a_worktree_is_made() {
    for how in [
        "git goes on",
        "git is killed",
        "nothing is there",
        "only the folder",
    ] {
        let mut scene = Scene::new();
        let (main, repository) = scene.repository("shop");
        let (started, go_on) = (scene.real.join("started"), scene.real.join("go-on"));
        let filter = format!(
            "ps -o pgid= -p $$ >{}.new; mv {}.new {}; while [ ! -e {} ]; do sleep 0.05; done; cat",
            started.display(),
            started.display(),
            started.display(),
            go_on.display()
        );
        git(&main, &["config", "filter.odd.smudge", &filter]);
        write(&main.join(".gitattributes"), "main.txt filter=odd\n");
        commit(&main, "a filter");
        scene.set_setup(&repository, Some("touch ran"), &[]);
        let params = scene.params(&repository, "one", json!({}));
        scene.app.send("project.create", params);
        let group = wait_for("the filter to run", || fs::read_to_string(&started).ok());
        let group = nix::unistd::Pid::from_raw(group.trim().parse().expect("a number"));
        let tree = scene.root().join("shop/one");

        let kill = || nix::sys::signal::killpg(group, nix::sys::signal::Signal::SIGKILL);
        let place = tree.clone();
        let mut scene = scene.after_a_crash(move |_| match how {
            "git goes on" => {
                // It was not the engine's to take along, and gets done.
                write(&go_on, "");
                let done = || git(&main, &["worktree", "list", "--porcelain"]);
                wait_for("git to be done", || {
                    let listed = done();
                    (listed.contains("goober/one") && !listed.contains("locked")).then_some(())
                });
            }
            "git is killed" => kill().expect("is there"),
            _ => {
                kill().expect("is there");
                // As if it had been killed a moment earlier.
                fs::remove_dir_all(&place).expect("remove");
                if how == "only the folder" {
                    fs::create_dir(&place).expect("create");
                }
            }
        });
        let project = scene.app.call("project.list", json!({}))["items"][0].clone();
        let expected = match how {
            "git goes on" | "git is killed" => "setup_failed",
            _ => "missing",
        };
        becomes(&mut scene, &project, expected);
        assert_eq!(scene.failure(&project)["code"], "engine_stopped", "{how}");
        let branch = git(&scene.real.join("shop"), &["branch", "--list", "goober/*"]);
        assert!(branch.contains("goober/one"), "{how}");

        let retry = json!({"id": project["workspace"]["id"], "setup": "run"});
        if how == "git goes on" {
            scene.app.call("workspace.setup_retry", retry);
            let project = scene.settled(&id(&project));
            assert_eq!(state(&project), "ready");
            assert!(tree.join("ran").exists());
            assert_eq!(
                fs::read_to_string(tree.join("src/main.txt")).expect("reads"),
                "hello\n"
            );
            continue;
        }
        let code = scene.app.code("workspace.setup_retry", retry);
        let expected = match how {
            "git is killed" => "workspace_incomplete",
            "nothing is there" => "workspace_missing",
            _ => "setup_not_failed",
        };
        assert_eq!(code, expected, "{how}");
        assert!(!tree.join("ran").exists());
        // The user lets go of it, and may have the name again for another one.
        let there = tree.exists();
        for method in ["project.close", "project.purge"] {
            scene.app.value(method, json!({"id": project["id"]}));
        }
        assert_eq!(tree.exists(), there, "{how}");
    }
}

/// The engine is killed while a setup runs. Its shell may still run then.
#[test]
fn a_crash_while_a_setup_runs() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    let command = "echo $$ >pid.new; mv pid.new pid; echo work >work; sleep 600";
    scene.set_setup(&repository, Some(command), &[]);
    let params = scene.params(&repository, "one", json!({}));
    let running = scene.app.value("project.create", params);
    let pid = path(&running).join("pid");
    let shell = wait_for("the shell", || fs::read_to_string(&pid).ok());
    let shell = nix::unistd::Pid::from_raw(shell.trim().parse().expect("a pid"));
    let mut scene = scene.after_a_crash(|_| {});
    becomes(&mut scene, &running, "setup_failed");
    assert_eq!(scene.failure(&running)["code"], "engine_stopped");
    assert!(path(&running).join("work").exists());
    let _ = nix::sys::signal::killpg(shell, nix::sys::signal::Signal::SIGKILL);

    scene.set_setup(&repository, Some("cat work"), &[]);
    let retry = json!({"id": running["workspace"]["id"], "setup": "run"});
    scene.app.call("workspace.setup_retry", retry);
    let done = scene.settled(&id(&running));
    assert_eq!(scene.log(&done)["text"], "work\n");
}

/// A small drive, attached where worktrees go.
struct Drive(std::path::PathBuf);

impl Drive {
    fn attach(image: &Path, place: &Path) -> Self {
        let text = |path: &Path| path.to_str().expect("text").to_owned();
        let (image, at) = (text(image), text(place));
        let make = ["create", "-quiet", "-size", "20m", "-fs", "HFS+", &image];
        let attach = ["attach", "-quiet", "-nobrowse", "-mountpoint", &at, &image];
        for args in [&make[..], &attach[..]] {
            let done = std::process::Command::new("/usr/bin/hdiutil")
                .args(args)
                .status();
            assert!(done.expect("runs").success());
        }
        Self(place.to_owned())
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        let mut detach = std::process::Command::new("/usr/bin/hdiutil");
        let _ = detach
            .args(["detach", "-quiet", "-force"])
            .arg(&self.0)
            .status();
    }
}

/// A disk that is really full, first while files are copied and then while git
/// fills the worktree.
#[test]
#[ignore = "attaches a disk image for a moment"]
fn a_full_disk() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let root = scene.root();
    fs::create_dir(&root).expect("create");
    let _drive = Drive::attach(&scene.real.join("small.dmg"), &root);

    const SIZE: usize = 8 * 1024 * 1024;
    let names = ["a.secret", "b.secret", "c.secret"];
    for name in names {
        fs::write(main.join(name), vec![b'x'; SIZE]).expect("write");
    }
    scene.set_setup(&repository, None, &names);
    let made = scene.project(&repository, "one", json!({}));
    assert_eq!(scene.failure(&made)["code"], "disk_full");
    let tree = path(&made);
    for name in names {
        let copied = fs::metadata(tree.join(name)).map(|file| file.len());
        assert!(copied.is_ok_and(|size| size == SIZE as u64) || name == "c.secret");
    }
    assert!(!tree.join("c.secret").exists(), "there is no half a file");
    let around = fs::read_dir(tree.parent().expect("a parent")).expect("lists");
    assert_eq!(around.count(), 1);

    scene.set_setup(&repository, None, &[]);
    // Something that git cannot make smaller.
    let noise = (0..30_000_000_u64).map(|it| (it.wrapping_mul(2_654_435_761) >> 13) as u8);
    fs::write(main.join("large"), noise.collect::<Vec<_>>()).expect("write");
    commit(&main, "large");
    let before = snapshot(&main);
    assert_eq!(scene.refused(&repository, "two", json!({})), "disk_full");
    assert!(!root.join("shop/two").exists());
    assert_eq!(differences(&main, &before), [""; 0]);
}

/// Folders that nothing can be written to, one after the other: the one for
/// worktrees, the one for branches and the one for git's records.
#[test]
fn a_place_that_cannot_be_written_to() {
    use std::os::unix::fs::PermissionsExt;
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    scene.project(&repository, "one", json!({}));
    let around = scene.root().join("shop");
    let set = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
    };
    set(&around, 0o500);
    let before = snapshot(&main);
    let code = scene.refused(&repository, "two", json!({}));
    set(&around, 0o700);
    assert_eq!(code, "workspace_root_not_writable");
    assert_eq!(differences(&main, &before), [""; 0]);

    // The directory of the repository: no branch can be made.
    let heads = main.join(".git/refs/heads/goober");
    set(&heads, 0o500);
    let code = scene.refused(&repository, "two", json!({}));
    set(&heads, 0o700);
    assert_eq!(code, "branch_not_made");
    assert!(!around.join("two").exists());
    set(&heads, 0o755);

    // The records of worktrees: the branch is made and taken back.
    let records = main.join(".git/worktrees");
    set(&records, 0o500);
    let code = scene.refused(&repository, "two", json!({}));
    set(&records, 0o755);
    assert_eq!(code, "worktree_not_made");
    assert!(!around.join("two").exists());
    assert_eq!(differences(&main, &before), [""; 0]);
    assert_eq!(scene.app.query("SELECT count(*) FROM project"), [["1"]]);
}
