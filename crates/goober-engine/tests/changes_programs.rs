//! Looking at changes runs no program that a repository names, wherever it does
//! so, and is always about the repository that the workspace was made from.
//!
//! Each test ends with git as anybody would run it, to see that the traps work.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::path::{Path, PathBuf};

use projws::changes::{Tree, kinds, lines, script};
use projws::files::Look;
use projws::{Scene, commit, git, repository, try_git, write};
use serde_json::{Value, json};
use workspace::App;

/// Programs that leave a file when they have run.
struct Markers(PathBuf);

impl Markers {
    fn new(scene: &Scene) -> Self {
        let dir = scene.real.join("markers");
        fs::create_dir(&dir).expect("create");
        Self(dir)
    }

    /// A command that leaves a mark and then passes on what it gets.
    fn command(&self, name: &str) -> String {
        format!("touch {}; cat", self.0.join(name).display())
    }

    fn found(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.0).expect("lists");
        let name = |it: std::io::Result<fs::DirEntry>| it.expect("an entry").file_name();
        let mut names: Vec<_> = entries
            .map(|it| name(it).into_string().expect("text"))
            .collect();
        names.sort();
        names
    }

    fn clear(&self) {
        for name in self.found() {
            fs::remove_file(self.0.join(name)).expect("remove");
        }
    }
}

/// Settings that define a filter which leaves a mark for each of its parts.
fn filter(markers: &Markers, name: &str, mark: &str) -> String {
    let mut text = format!("[filter \"{name}\"]\n");
    for part in ["clean", "smudge", "process"] {
        let command = markers.command(&format!("{mark}-{part}"));
        text.push_str(&format!("\t{part} = \"{command}\"\n"));
    }
    text
}

fn append(path: &Path, text: &str) {
    let before = fs::read_to_string(path).unwrap_or_default();
    write(path, &format!("{before}{text}"));
}

/// Ask for everything there is about a workspace.
fn look_at_everything(scene: &mut Scene, tree: &Tree) -> Value {
    let list = scene.changes(&tree.id, "uncommitted");
    scene.changes(&tree.id, "since_base");
    for file in list["files"].as_array().expect("files") {
        let path = file["path"].as_str().expect("a path");
        for more in [
            json!({}),
            json!({"as_text": true}),
            json!({"compare": "since_base"}),
        ] {
            scene.diff(&tree.id, path, more);
        }
    }
    for folder in ["", "src"] {
        assert_eq!(scene.app.list(&tree.id, folder)["result"]["marks"], "known");
    }
    list
}

/// Change something while somebody watches, and wait until that is told.
fn change_while_watched(scene: &mut Scene, tree: &Tree) {
    scene.app.subscribe(0);
    assert_eq!(scene.app.watch(&tree.id)["result"], json!({}));
    write(&tree.path.join("src/while"), "watched\n");
    while scene.app.next()["kind"] != "files.changed" {}
    scene.app.unwatch(&tree.id);
}

#[test]
fn diff_no_repo_programs() {
    let mut scene = Scene::new();
    let markers = Markers::new(&scene);
    let names = ["main", "included", "own", "a=b", "deep"];
    let tree = scene.tree("shop", |main| {
        for name in names {
            write(&main.join(name), "one\n");
            append(
                &main.join(".gitattributes"),
                &format!("{name} filter={name}\n"),
            );
        }
        // A repository that the commit has as a link to a commit.
        let sub = repository(&main.join("sub"));
        write(&sub.join(".gitattributes"), "* filter=sub\n");
        commit(&sub, "sub");
        commit(main, "two");
    });
    let config = tree.main.join(".git/config");
    append(&config, &filter(&markers, "main", "main"));
    append(&config, &filter(&markers, "a=b", "equals"));
    let monitor = scene.real.join("monitor");
    script(&monitor, &markers.command("fsmonitor"));
    let hooks = scene.real.join("hooks");
    for hook in ["post-index-change", "post-checkout", "fsmonitor-watchman"] {
        script(&hooks.join(hook), &markers.command(hook));
    }
    append(
        &config,
        &format!(
            "[core]\n\tfsmonitor = {}\n\thooksPath = {}\n",
            monitor.display(),
            hooks.display()
        ),
    );
    // In a file that another one includes, which is somewhere else.
    let (one, two) = (
        scene.real.join("include-one"),
        scene.real.join("include-two"),
    );
    write(&two, &filter(&markers, "deep", "deep"));
    let include = |path: &Path| format!("[include]\n\tpath = {}\n", path.display());
    let first = filter(&markers, "included", "included");
    write(&one, &format!("{first}{}", include(&two)));
    append(&config, &include(&one));
    // And among those that only this worktree has.
    append(&config, "[extensions]\n\tworktreeConfig = true\n");
    let own = tree.main.join(".git/worktrees/one/config.worktree");
    write(&own, &filter(&markers, "own", "own"));

    // Two repositories inside, with settings of their own.
    let with_settings = |path: &Path, name: &str| {
        write(&path.join(".gitattributes"), &format!("* filter={name}\n"));
        append(&path.join(".git/config"), &filter(&markers, name, name));
        let monitor = format!("[core]\n\tfsmonitor = {}\n", monitor.display());
        append(&path.join(".git/config"), &monitor);
        write(&path.join("src/main.txt"), "HELLO\n");
    };
    with_settings(&repository(&tree.path.join("nested")), "nested");
    let sub = tree.path.join("sub");
    fs::remove_dir(&sub).expect("remove");
    git(
        &tree.path,
        &[
            "clone",
            "-q",
            tree.main.join("sub").to_str().expect("text"),
            "sub",
        ],
    );
    with_settings(&sub, "sub");
    // The same size as before, so git has to read them.
    for name in names {
        write(&tree.path.join(name), "two\n");
    }
    markers.clear();

    let list = look_at_everything(&mut scene, &tree);
    assert_eq!(markers.found(), [""; 0]);
    assert_eq!(
        kinds(&list),
        [
            "modified a=b",
            "modified deep",
            "modified included",
            "modified main",
            "nested nested",
            "modified own",
        ]
    );
    assert_eq!(list["filters_off"], true);
    assert_eq!(scene.lines(&tree.id, "a=b"), ["-one\n", "+two\n"]);
    change_while_watched(&mut scene, &tree);
    look_at_everything(&mut scene, &tree);
    // Of the ones inside something else can be checked out. They are one entry
    // each then too.
    write(&sub.join("more"), "x");
    git(
        &sub,
        &[
            "-c",
            "core.fsmonitor=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ],
    );
    markers.clear();
    let list = look_at_everything(&mut scene, &tree);
    assert!(kinds(&list).contains(&"nested sub".to_owned()), "{list}");
    assert_eq!(markers.found(), [""; 0]);

    let _ = try_git(&tree.path, &["status"]);
    for name in names {
        let _ = try_git(&tree.path, &["diff", "--", name]);
    }
    let _ = try_git(&sub, &["status"]);
    let found = markers.found();
    for mark in [
        "main",
        "included",
        "own",
        "equals",
        "deep",
        "sub",
        "fsmonitor",
    ] {
        let is_there = found.iter().any(|it| it.starts_with(mark));
        assert!(is_there, "{mark}: {found:?}");
    }
}

#[test]
fn diff_no_exec() {
    let mut scene = Scene::new();
    let markers = Markers::new(&scene);
    let tree = scene.tree("shop", |main| {
        write(&main.join("one"), "one\n");
        write(&main.join("two"), "one\n");
        write(
            &main.join(".gitattributes"),
            "one diff=odd\ntwo diff=text\n",
        );
        commit(main, "two");
    });
    let config = tree.main.join(".git/config");
    append(
        &config,
        &format!(
            "[diff]\n\texternal = \"{}\"\n[diff \"odd\"]\n\tcommand = \"{}\"\n\
             [diff \"text\"]\n\ttextconv = \"{}\"\n\tcachetextconv = true\n",
            markers.command("external"),
            markers.command("command"),
            markers.command("textconv")
        ),
    );
    for name in ["one", "two"] {
        write(&tree.path.join(name), "two\n");
    }
    look_at_everything(&mut scene, &tree);
    for name in ["one", "two"] {
        assert_eq!(scene.lines(&tree.id, name), ["-one\n", "+two\n"]);
    }
    assert_eq!(markers.found(), [""; 0]);

    // Git stops at the first one that says that it did not work.
    let _ = try_git(&tree.path, &["diff", "--", "one"]);
    let _ = try_git(&tree.path, &["diff", "--", "two"]);
    let _ = try_git(&tree.path, &["diff", "--no-ext-diff"]);
    assert_eq!(markers.found(), ["command", "external", "textconv"]);
}

/// What the user has set up for all repositories does run: without Git LFS every
/// file that it looks after would seem to have changed.
#[test]
fn diff_global_filter_runs() {
    let mut scene = Scene::new();
    let markers = Markers::new(&scene);
    // The commit has everything in capitals, and the folder does not.
    let tree = scene.tree("shop", |main| {
        write(&main.join("text"), "HELLO\n");
        write(&main.join("other"), "HELLO\n");
        write(&main.join(".gitattributes"), "text filter=quiet\n");
        commit(main, "two");
    });
    let upper = |mark: &str| {
        let marker = markers.0.join(mark);
        format!("touch {}; tr a-z A-Z", marker.display())
    };
    write(
        &scene.home.path().join(".gitconfig"),
        &format!("[filter \"quiet\"]\n\tclean = \"{}\"\n", upper("global")),
    );
    write(&tree.path.join("text"), "hello\n");
    let list = scene.changes(&tree.id, "uncommitted");
    assert_eq!(
        (kinds(&list), &list["filters_off"]),
        (vec![], &json!(false))
    );
    assert_eq!(markers.found(), ["global"]);
    assert_eq!(scene.lines(&tree.id, "text"), ["same"]);
    write(&tree.path.join("text"), "world\n");
    assert_eq!(scene.lines(&tree.id, "text"), ["-HELLO\n", "+WORLD\n"]);

    // The repository has one with the same name. Neither runs then.
    markers.clear();
    append(
        &tree.main.join(".git/config"),
        &format!(
            "[filter \"quiet\"]\n\tclean = \"{}\"\n",
            upper("repository")
        ),
    );
    assert_eq!(scene.lines(&tree.id, "text"), ["-HELLO\n", "+world\n"]);
    let diff = scene.diff(&tree.id, "text", json!({}));
    assert_eq!(diff["filters_off"], true);
    assert_eq!(markers.found(), [""; 0]);

    // The user's own file can also be one that the repository has.
    git(&tree.main, &["config", "--remove-section", "filter.quiet"]);
    let global = scene.home.path().join(".gitconfig");
    fs::rename(&global, tree.path.join("gitconfig")).expect("rename");
    std::os::unix::fs::symlink(tree.path.join("gitconfig"), &global).expect("link");
    scene.changes(&tree.id, "uncommitted");
    assert_eq!(markers.found(), [""; 0]);
}

/// A repository with Git LFS on a Mac without it. The files are pointers then.
///
/// The filter has another name here. Many computers have one that is called
/// `lfs`, and it would look for the server.
#[test]
fn lfs_pointer_reads() {
    let mut scene = Scene::new();
    let pointer = |digit: &str| {
        let id = digit.repeat(64);
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{id}\nsize 12345\n")
    };
    let tree = scene.tree("shop", |main| {
        let attributes = "*.bin filter=not-here diff=not-here merge=not-here -text\n";
        write(&main.join(".gitattributes"), attributes);
        write(&main.join("large.bin"), &pointer("1"));
        commit(main, "two");
        git(
            main,
            &["config", "lfs.url", "https://lfs.example.invalid/shop"],
        );
    });
    assert_eq!(scene.changed(&tree.id), [""; 0]);
    assert_eq!(scene.app.text(&tree.id, "large.bin"), Ok(pointer("1")));
    write(&tree.path.join("large.bin"), &pointer("2"));
    assert_eq!(scene.changed(&tree.id), ["modified large.bin"]);
    let diff = scene.lines(&tree.id, "large.bin");
    let line = |sign: &str, digit: &str| format!("{sign}oid sha256:{}\n", digit.repeat(64));
    assert_eq!(diff[1..3], [line("-", "1"), line("+", "2")]);
    assert_eq!(diff.len(), 4);
}

/// Everything in the workspace that says which repository it belongs to can be
/// changed by whoever works there.
#[test]
fn diff_repository_pinned() {
    let mut scene = Scene::new();
    let tree = scene.tree("shop", |main| {
        write(&main.join("a"), &"line\n\n".repeat(20));
        write(&main.join("b"), "b\n");
        commit(main, "two");
    });
    let text = fs::read_to_string(tree.path.join("a")).expect("reads");
    let text = text.replacen("line", "first", 1);
    write(&tree.path.join("a"), &format!("{text}last\n"));
    git(&tree.path, &["mv", "b", "renamed"]);
    write(&tree.path.join("new"), "new\n");
    let answers = |scene: &mut Scene| {
        [
            scene.changes(&tree.id, "uncommitted"),
            scene.changes(&tree.id, "since_base"),
            scene.diff(&tree.id, "a", json!({})),
            scene.diff(&tree.id, "renamed", json!({"old_path": "b"})),
            scene.diff(&tree.id, "new", json!({})),
            scene.app.list(&tree.id, "")["result"].take(),
        ]
    };
    let before = answers(&mut scene);
    assert_eq!(
        kinds(&before[0]),
        ["modified a", "added new", "renamed renamed"]
    );
    assert_eq!(before[2]["hunks"].as_array().map(Vec::len), Some(2));

    // Each of these would change what git says.
    let elsewhere = repository(&scene.real.join("elsewhere"));
    let missing = scene.real.join("missing");
    let missing = missing.to_str().expect("text");
    let settings = [
        ("core.worktree", elsewhere.to_str().expect("text")),
        ("diff.noprefix", "true"),
        ("diff.mnemonicPrefix", "true"),
        ("diff.context", "0"),
        ("diff.interHunkContext", "100"),
        ("diff.orderFile", missing),
        ("diff.submodule", "diff"),
        ("diff.ignoreSubmodules", "all"),
        ("diff.renames", "false"),
        ("diff.renameLimit", "1"),
        ("diff.relative", "true"),
        ("diff.suppressBlankEmpty", "true"),
        ("diff.wsErrorHighlight", "all"),
        ("diff.colorMoved", "zebra"),
        ("color.ui", "always"),
        ("color.diff", "always"),
        ("color.status", "always"),
        ("core.quotePath", "true"),
        ("core.bigFileThreshold", "1"),
        ("core.abbrev", "4"),
        ("status.short", "true"),
        ("status.branch", "true"),
        ("status.showStash", "true"),
        ("status.renames", "false"),
        ("status.relativePaths", "false"),
        ("status.showUntrackedFiles", "no"),
        ("status.submoduleSummary", "true"),
        ("submodule.recurse", "true"),
    ];
    let config = tree.main.join(".git/config");
    let plain = fs::read_to_string(&config).expect("reads");
    let global = scene.home.path().join(".gitconfig");
    let mut all = String::new();
    for (name, value) in settings {
        let (section, name) = name.split_once('.').expect("two parts");
        let setting = format!("[{section}]\n\t{name} = {value}\n");
        write(&config, &format!("{plain}{setting}"));
        // Which one it is, should the engine refuse to answer.
        println!("{section}.{name}");
        assert_eq!(answers(&mut scene), before, "{section}.{name}");
        all.push_str(&setting);
    }
    write(&config, &plain);
    write(&global, &all);
    assert_eq!(answers(&mut scene), before, "the user's own settings");
    write(&global, "");

    // The record says that the shared part of the repository is elsewhere. Git
    // looks for branches there, whatever it is told, and finds other ones.
    let shared = tree.main.join(".git/worktrees/one/commondir");
    let plain = fs::read_to_string(&shared).expect("reads");
    write(&shared, &format!("{}\n", elsewhere.join(".git").display()));
    for answer in [
        scene.ask_changes(&tree.id, "uncommitted"),
        scene.ask_diff(&tree.id, "a", json!({})),
    ] {
        assert_eq!(answer["error"]["code"], "workspace_git_changed", "{answer}");
    }
    write(&shared, &plain);
    assert_eq!(answers(&mut scene), before);

    // A path is never a pattern.
    for path in [":(top,glob)**", ":!a", "*", "[a]"] {
        let answer = scene.ask_diff(&tree.id, path, json!({}));
        assert_eq!(answer["error"]["code"], "file_not_found", "{path}");
        let odd = tree.path.join(path);
        write(&odd, "odd\n");
        let list = scene.app.list(&tree.id, path);
        assert_eq!(list["error"]["code"], "file_not_a_folder", "{path}");
        let diff = scene.diff(&tree.id, path, json!({}));
        assert_eq!(lines(&diff), ["+odd\n"], "{path}");
        fs::remove_file(&odd).expect("remove");
    }

    // The `.git` file leads to another repository, or to nothing.
    let file = tree.path.join(".git");
    let plain = fs::read_to_string(&file).expect("reads");
    write(&elsewhere.join("canary"), "canary\n");
    let others = scene.real.join("others");
    let others_path = others.to_str().expect("text");
    git(
        &elsewhere,
        &["worktree", "add", "-q", "--detach", others_path],
    );
    let of_others = fs::read_to_string(others.join(".git")).expect("reads");
    let to_main = format!("gitdir: {}\n", elsewhere.join(".git").display());
    for other in [&*of_others, &*to_main, "gitdir: /\n", ""] {
        write(&file, other);
        for answer in [
            scene.ask_changes(&tree.id, "uncommitted"),
            scene.ask_diff(&tree.id, "a", json!({})),
        ] {
            assert_eq!(answer["error"]["code"], "workspace_git_changed", "{answer}");
        }
        // The files are still those of the workspace, without marks.
        let list = scene.app.list(&tree.id, "");
        assert_eq!(list["result"]["marks"], "unknown");
    }
    fs::remove_file(&file).expect("remove");
    git(&tree.path, &["init", "-q"]);
    let answer = scene.ask_changes(&tree.id, "uncommitted");
    assert_eq!(answer["error"]["code"], "workspace_git_changed");
    fs::remove_dir_all(&file).expect("remove");
    write(&file, &plain);
    assert_eq!(answers(&mut scene), before);

    // Once the user has removed the repository there is none to ask about.
    scene
        .app
        .value("project.close", json!({"id": tree.project}));
    let remove = json!({"id": tree.repository});
    scene.app.value("repository.remove", remove);
    let answer = scene.ask_changes(&tree.id, "uncommitted");
    assert_eq!(answer["error"]["code"], "repository_removed");
}
