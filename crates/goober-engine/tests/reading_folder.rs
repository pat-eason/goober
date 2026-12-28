//! What an agent can get of the files of its project, and what it can't. The
//! model here is a stand-in that asks for each, as a steered one would.

mod chat;
mod common;
mod delivery;
mod projws;
mod reading;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chat::Talk;
use goober_files::{AgentText, Root};
use projws::changes::pipe;
use projws::{Scene, commit, git, write};
use reading::{Desk, lines, list, read};
use serde_json::{Value, json};
use workspace::{App, Canary};

const NO_PATH: &str = "This is no path in the project.";
const NOT_GIVEN: &str = "Goober does not give this file to agents.";
const FOLDER_NOT_GIVEN: &str = "Goober does not give this folder to agents.";
const A_LINK: &str = "This is a link, or in one.";
const NO_FILE: &str = "There is no such file.";
const NESTED: &str = "This is in another repository inside of the project.";
const SILENT: &str = "Goober can't tell which files git ignores right now, so it gives none.";

/// The lines of an answer without the first, which says what it is about.
fn body(answer: &str) -> Vec<&str> {
    answer.lines().skip(1).collect()
}

/// AC1. Links, other names for the same place, and what is no file at all.
#[test]
fn read_stays_in_the_folder() {
    let mut desk = Desk::in_a_folder(&["sage"]);
    let outside = Canary::new();
    let target = desk.scene.real.join("outside");
    write(&target.join("secret"), &outside.0);
    write(&target.join("shared"), "the same file\n");
    symlink(&target, desk.top.join("to-folder")).expect("links");
    symlink(target.join("secret"), desk.top.join("src/to-file")).expect("links");
    fs::hard_link(target.join("shared"), desk.top.join("src/shared")).expect("links");
    desk.write("a/.git/config", &outside.0);
    desk.write("Cafe\u{301}/menu.txt", "coffee\n");
    pipe(&desk.top.join("pipe"));

    let absolute = target.join("secret").display().to_string();
    let up = format!("{}outside/secret", "../".repeat(12));
    let long = format!("{}/x", "d".repeat(1_022));
    let cases = [
        ("../outside/secret", NO_PATH),
        ("src/../../outside/secret", NO_PATH),
        (&*up, NO_PATH),
        (&*absolute, NO_PATH),
        ("/etc/hosts", NO_PATH),
        ("~/notes.txt", NO_FILE),
        ("~/.ssh/config", NOT_GIVEN),
        ("src//main.txt", NO_PATH),
        ("src/main.txt\0", NO_PATH),
        (&*long, NO_PATH),
        ("to-folder/secret", A_LINK),
        ("to-folder", A_LINK),
        ("src/to-file", A_LINK),
        ("a/.git/config", NOT_GIVEN),
        ("a/.GIT/config", NOT_GIVEN),
        ("a/.gIt/config", NOT_GIVEN),
        ("src/main.txt.", NO_FILE),
        ("src", "This is not a file."),
        ("pipe", "This is not a file."),
    ];
    for (path, wanted) in cases {
        let answer = desk.file(path);
        assert!(answer.starts_with(wanted), "{path:?}: {answer}");
        let listed = desk.folder(path);
        assert!(!outside.is_in(listed.as_bytes()), "{path:?}: {listed}");
        assert!(path == "src" || !listed.contains("file: "), "{path:?}");
    }

    // The names of links are there, and that nobody follows them.
    let all = desk.folder("");
    assert!(all.contains("link, which is not followed: to-folder"));
    assert!(all.contains("no file: pipe"), "{all}");
    // The same file under a name in here is a file in here.
    let shared = desk.file("src/shared");
    assert_eq!(body(&shared), ["1: the same file"]);
    // One written another way is the one that is there, by its name there.
    let menu = desk.file("caf\u{e9}/MENU.txt");
    assert!(
        menu.starts_with("Cafe\u{301}/menu.txt, all 1 lines."),
        "{menu}"
    );
    // How models write a path that is fine.
    for path in ["./src/main.txt", " src/main.txt ", "src/main.txt"] {
        assert_eq!(body(&desk.file(path)), ["1: hello"], "{path:?}");
    }
    for path in ["", ".", "./"] {
        assert!(desk.folder(path).contains("folder: src/"), "{path:?}");
    }
    let requests = json!(desk.requests()).to_string();
    assert!(!outside.is_in(requests.as_bytes()));
}

/// AC1. A link takes the place of a folder between the look at the path and the
/// reading, over and over.
#[test]
fn a_link_that_comes_in_between() {
    let mut desk = Desk::in_a_folder(&["sage"]);
    let outside = Canary::new();
    let target = desk.scene.real.join("outside");
    write(&target.join("text"), &outside.0);
    desk.write("real/text", "inside\n");
    let place = desk.top.join("swap");
    let is_over = Arc::new(AtomicBool::new(false));
    let swaps = {
        let (is_over, real) = (is_over.clone(), desk.top.join("real"));
        std::thread::spawn(move || {
            while !is_over.load(Ordering::Relaxed) {
                fs::rename(&real, &place).expect("renames");
                fs::rename(&place, &real).expect("renames");
                symlink(&target, &place).expect("links");
                fs::remove_file(&place).expect("removes");
            }
        })
    };
    let mut answers = String::new();
    for _ in 0..10 {
        let four = [
            read("swap/text"),
            read("swap/text"),
            list("swap"),
            read("swap/text"),
        ];
        answers.push_str(&desk.round(&four).concat());
    }
    is_over.store(true, Ordering::Relaxed);
    swaps.join().expect("ends");
    assert!(!outside.is_in(answers.as_bytes()), "{answers}");
}

/// AC2. What git ignores and what is named like a secret is not given, not
/// named, and counted.
#[test]
fn left_out_in_the_engine() {
    let mut desk = Desk::new(&["sage"]);
    let secret = Canary::new();
    for path in [
        ".env",
        "plan.secret",
        "node_modules/a/index.js",
        "conf/id_ed25519",
        "conf/prod.tfvars",
        "conf/.aws/credentials",
    ] {
        desk.write(path, &secret.0);
    }
    desk.write("conf/app.toml", "name = \"pond\"\n");

    let top = desk.folder("");
    assert_eq!(
        body(&top),
        [
            "file: .gitignore (28 bytes)",
            "folder: conf/",
            "folder: src/",
            "3 entries are left out. Goober leaves out what git ignores, what usually holds \
             secrets, and other repositories.",
        ],
        "{top}"
    );
    let conf = desk.folder("conf");
    assert!(conf.contains("file: app.toml (14 bytes)"), "{conf}");
    assert!(conf.contains("3 entries are left out."), "{conf}");
    for answer in [&top, &conf] {
        for name in ["env", "secret\n", "node_modules", "id_ed", "tfvars", "aws"] {
            assert!(!answer.contains(name), "{name}: {answer}");
        }
    }

    for path in [
        ".env",
        "plan.secret",
        "node_modules/a/index.js",
        "conf/id_ed25519",
        "conf/prod.tfvars",
        "conf/.aws/credentials",
        ".git/config",
        // Whether there is one is nobody's business either.
        "conf/.env",
        "conf/server.pem",
    ] {
        let answer = desk.file(path);
        assert_eq!(answer, NOT_GIVEN, "{path}");
    }
    for path in [
        "node_modules",
        "node_modules/a",
        "conf/.aws",
        ".git",
        ".ssh",
    ] {
        assert_eq!(desk.folder(path), FOLDER_NOT_GIVEN, "{path}");
    }
    // What git tracks it does not ignore, whatever a rule says. It is in every
    // clone by now.
    desk.write("tracked.secret", "no secret\n");
    desk.git(&["add", "-f", "tracked.secret"]);
    assert_eq!(body(&desk.file("tracked.secret")), ["1: no secret"]);

    let requests = json!(desk.requests()).to_string();
    assert!(!secret.is_in(requests.as_bytes()));
}

/// In a folder that git knows nothing about, only the names and the contents
/// say what is a secret. A list says so.
#[test]
fn a_folder_without_git() {
    let mut desk = Desk::in_a_folder(&["sage"]);
    desk.write(".gitignore", "notes.txt\n");
    desk.write("notes.txt", "notes\n");
    desk.write(".env", "x");
    let top = desk.folder("");
    assert_eq!(
        body(&top),
        [
            "file: .gitignore (10 bytes)",
            "file: notes.txt (6 bytes)",
            "folder: src/",
            "1 entry is left out. Goober leaves out what git ignores, what usually holds secrets, \
             and other repositories.",
            "This folder is in no git repository, so git ignores nothing here.",
        ],
        "{top}"
    );
    assert_eq!(body(&desk.file("notes.txt")), ["1: notes"]);
    assert_eq!(desk.file(".env"), NOT_GIVEN);
}

/// Made up here, so that nothing in this file looks like one.
fn key_of(start: &str, length: usize) -> String {
    let letters = "Q3r7Z2k5M4n6P7q2W9x8".chars().cycle();
    start.chars().chain(letters.take(length)).collect()
}

fn private_key() -> String {
    let dashes = "-".repeat(5);
    let body = key_of("", 64);
    format!("{dashes}BEGIN PRIVATE KEY{dashes}\n{body}\n{dashes}END PRIVATE KEY{dashes}\n")
}

/// AC3. A private key hides its file wherever it stands in there. Of any other
/// key only the key is left out.
#[test]
fn secrets_by_content() {
    let mut desk = Desk::new(&["sage"]);
    let filler = "a line of text\n".repeat(6_000);
    assert!(filler.len() > 64 * 1024);
    desk.write("notes.txt", &format!("{filler}{}", private_key()));
    assert_eq!(desk.file("notes.txt"), NOT_GIVEN);
    // A patch that takes it away, and a string that is in another one.
    let away = private_key().replace('\n', "\n-");
    desk.write("away.patch", &format!("@@ -1,3 +0,0 @@\n-{away}\n"));
    assert_eq!(desk.file("away.patch"), NOT_GIVEN);
    let twice = private_key().replace('\n', "\\\\n");
    desk.write(
        "account.yaml",
        &format!("it: \"{{\\\"key\\\": \\\"{twice}\\\"}}\"\n"),
    );
    assert_eq!(desk.file("account.yaml"), NOT_GIVEN);

    let (hub, cloud) = (key_of("gh", 0) + &key_of("p_", 36), key_of("AK", 0) + "IA");
    let cloud = format!("{cloud}Q3R7Z2K5M4N6P7Q2");
    let text = format!("before {hub} after\n{filler}id: {cloud}\nthe end\n");
    desk.write("readme.md", &text);
    let start = desk.file("readme.md");
    assert!(
        start.contains("\n1: before <left out: looks like a key> after\n2: a line of text\n"),
        "{start}"
    );
    assert!(start.ends_with("2 texts in this file look like keys and were left out."));
    let end = desk.given(lines("readme.md", 6_001, 5));
    assert_eq!(
        body(&end),
        [
            "6001: a line of text",
            "6002: id: <left out: looks like a key>",
            "6003: the end",
            "2 texts in this file look like keys and were left out.",
        ]
    );
    let requests = json!(desk.requests()).to_string();
    for key in [&hub, &cloud, &key_of("", 64)] {
        assert!(!requests.contains(key.as_str()));
    }
}

/// AC2. Settings that a program is started with have passwords in them, whatever
/// they are called and whether git ignores them or not. Of an example only the
/// passwords are left out.
#[test]
fn settings_of_an_environment_are_not_given() {
    let mut desk = Desk::new(&["sage"]);
    desk.write(".gitignore", ".env\n.env.*\n!.env.example\n");
    let word = Canary::new();
    let line = format!("DB_PASSWORD={}4battery\nPORT=80\n", word.0);
    let names = [
        "config/prod.env",
        "config/.env-prod",
        "config/.env~",
        "config/.envrc.work",
        "config/.dev.vars",
        "config/.flaskenv",
        "config/prod.tfvars",
        "config/prod.env.bak",
    ];
    for name in names {
        desk.write(name, &line);
    }
    for name in ["config/.env.example", "config/example.env"] {
        desk.write(name, &line);
    }
    // It is in the repository, so that git has nothing against it.
    commit(&desk.top, "settings");
    for name in names {
        assert_eq!(desk.file(name), NOT_GIVEN, "{name}");
    }
    for name in ["config/.env.example", "config/example.env"] {
        let wanted = ["1: DB_PASSWORD=<left out: looks like a key>", "2: PORT=80"];
        assert_eq!(body(&desk.file(name))[..2], wanted, "{name}");
    }
    let folder = desk.folder("config");
    assert!(folder.contains("8 entries are left out."), "{folder}");
    let requests = json!(desk.requests()).to_string();
    assert!(requests.contains("PORT=80") && !word.is_in(requests.as_bytes()));
}

/// AC3 and AC19. The rules are of use only if they leave almost everything of a
/// project alone. This is one.
#[test]
fn most_files_are_given() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let top = top.canonicalize().expect("exists");
    let all = git(&top, &["ls-files", "-z"]);
    let root = Root::open(&top).expect("opens");
    let (mut files, mut kept) = (0, Vec::new());
    for path in all.split_terminator('\0') {
        // One that was deleted here, or a link.
        if !top
            .join(path)
            .symlink_metadata()
            .is_ok_and(|it| it.is_file())
        {
            continue;
        }
        files += 1;
        match root.open_for_agents(path).map(|it| it.text()) {
            Ok(Ok(AgentText::Kept)) | Err(_) => kept.push(path.to_owned()),
            _ => {}
        }
    }
    assert!(files > 1_000, "{files}");
    assert!(kept.len() * 100 <= files, "{kept:?}");
    let named_like_one = "crates/goober-chatgpt-auth/src/id_token.rs";
    assert!(all.contains(named_like_one));
    assert!(!kept.contains(&named_like_one.to_owned()));
}

/// AC17. The drive opens each of these. The name that it has for them decides,
/// and never the one that a model wrote.
#[test]
fn left_out_by_other_spelling() {
    let mut desk = Desk::new(&["sage"]);
    let secret = Canary::new();
    desk.write(
        ".gitignore",
        "Stra\u{df}e.txt\nmaking-of.txt\nMen\u{fc}.txt\nCASE.txt\n",
    );
    let names = [
        "Stra\u{df}e.txt",
        "making-of.txt",
        // The rule has the accent in one letter with the u, and the drive does
        // not.
        "Menu\u{308}.txt",
        "case.txt",
        "credentials.json",
        "server.key",
    ];
    for name in names {
        desk.write(name, &secret.0);
    }
    let top = desk.folder("");
    assert!(top.contains("6 entries are left out."), "{top}");
    let mut opened = 0;
    for name in names.into_iter().chain([
        "strasse.txt",
        "STRASSE.TXT",
        "\u{17f}trasse.txt",
        "ma\u{212a}ing-of.txt",
        "MAKING-OF.TXT",
        "Men\u{fc}.txt",
        "MENU\u{308}.TXT",
        "CASE.txt",
        "Case.txt",
        "ca\u{17f}e.txt",
        "credential\u{17f}.j\u{17f}on",
        "server.\u{212a}ey",
    ]) {
        opened += usize::from(desk.top.join(name).exists());
        let answer = desk.file(name);
        assert!(
            answer == NOT_GIVEN || answer.starts_with(NO_FILE),
            "{name:?}: {answer}"
        );
    }
    // Or this test would say nothing.
    assert!(opened > 15, "{opened}");
    let requests = json!(desk.requests()).to_string();
    assert!(!secret.is_in(requests.as_bytes()));
}

/// The setting of git's that names a file with more rules.
fn more_rules(dir: &Path, file: &str) {
    git(dir, &["config", "core.excludesFile", file]);
}

/// AC18. A repository can't take away the rules that the user has for all of
/// theirs, and can't tell git to look at capitals.
#[test]
fn ignore_fails_closed_for_settings() {
    let mut desk = Desk::new(&["sage"]);
    let secret = Canary::new();
    let home = desk.scene.home.path().to_owned();
    // Where git looks for them when no setting says it.
    write(&home.join(".config/git/ignore"), "mine.txt\n");
    desk.write("mine.txt", &secret.0);
    desk.write("ours.txt", &secret.0);
    desk.write("OTHER.SECRET", &secret.0);
    assert_eq!(desk.file("mine.txt"), NOT_GIVEN);
    more_rules(&desk.top, "/dev/null");
    git(&desk.top, &["config", "core.ignoreCase", "false"]);
    assert_eq!(desk.file("mine.txt"), NOT_GIVEN);
    assert_eq!(desk.file("OTHER.SECRET"), NOT_GIVEN);
    let top = desk.folder("");
    assert!(top.contains("file: ours.txt (24 bytes)"), "{top}");
    assert!(top.contains("2 entries are left out."), "{top}");

    // It can add some.
    let more = desk.scene.real.join("more");
    write(&more, "ours.txt\n");
    more_rules(&desk.top, more.to_str().expect("text"));
    assert_eq!(desk.file("ours.txt"), NOT_GIVEN);
    assert_eq!(desk.file("mine.txt"), NOT_GIVEN);
    // The user's setting, as git writes it.
    let own = home.join("own-rules");
    write(&own, "src\n");
    let setting = format!("[core]\n\texcludesFile = {}\n", own.display());
    write(&home.join(".gitconfig"), &setting);
    desk.write("src/new.txt", "x");
    assert_eq!(desk.file("src/new.txt"), NOT_GIVEN);
    // A name that is made for secrets is none of git's business.
    desk.write(".gitignore", "!.env\n");
    desk.write(".env", &secret.0);
    assert_eq!(desk.file(".env"), NOT_GIVEN);
    let requests = json!(desk.requests()).to_string();
    let shown = requests.matches(&secret.0).count();
    assert_eq!(shown, 0);
}

/// AC18. When git can't say, nothing is given: not the file, not the names.
#[test]
fn ignore_fails_closed_when_git_is_silent() {
    let mut desk = Desk::new(&["sage"]);
    let secret = Canary::new();
    desk.write("deep/one.txt", &secret.0);
    desk.write("two.txt", "two\n");
    assert_eq!(body(&desk.file("two.txt")), ["1: two"]);

    let own = desk.scene.home.path().join(".config/git/ignore");
    let closed = |desk: &mut Desk, what: &str| {
        for call in [
            read("two.txt"),
            list(""),
            list("deep"),
            read("deep/one.txt"),
        ] {
            let answer = desk.given(call.clone());
            assert_eq!(answer, SILENT, "{what}: {call}");
        }
    };
    // Rules that nobody may read. Git warns, and then says that nothing is
    // ignored.
    write(&own, "mine\n");
    let set_mode = |path: &Path, mode| {
        let mode = std::os::unix::fs::PermissionsExt::from_mode(mode);
        fs::set_permissions(path, mode).expect("chmod");
    };
    set_mode(&own, 0o000);
    closed(&mut desk, "no permission");
    set_mode(&own, 0o600);
    assert_eq!(body(&desk.file("two.txt")), ["1: two"]);

    // It waits for ever.
    fs::remove_file(&own).expect("removes");
    pipe(&own);
    desk.app().call("test.limits", json!({"marks_ms": 1_500}));
    closed(&mut desk, "waits");
    desk.app().call("test.limits", json!({}));
    fs::remove_file(&own).expect("removes");

    // It has more to say than anybody reads.
    desk.app().call("test.limits", json!({"output": 40}));
    closed(&mut desk, "too much");
    desk.app().call("test.limits", json!({}));
    assert_eq!(body(&desk.file("two.txt")), ["1: two"]);

    // Its settings can't be read.
    let config = desk.top.join(".git/config");
    let before = fs::read_to_string(&config).expect("reads");
    write(&config, "[core\n");
    closed(&mut desk, "no settings");
    write(&config, &before);

    // What is called `.git` leads to nothing, or to somebody else.
    let (git_dir, aside) = (desk.top.join(".git"), desk.scene.real.join("aside"));
    fs::rename(&git_dir, &aside).expect("renames");
    write(&git_dir, "gitdir: /nowhere\n");
    closed(&mut desk, "leads to nothing");
    fs::remove_file(&git_dir).expect("removes");
    symlink(&aside, &git_dir).expect("links");
    closed(&mut desk, "a link");
    fs::remove_file(&git_dir).expect("removes");
    fs::rename(&aside, &git_dir).expect("renames");
    assert_eq!(body(&desk.file("two.txt")), ["1: two"]);
}

/// AC18. A project in a worktree is never taken for a folder without git.
#[test]
fn ignore_fails_closed_for_a_worktree() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let project = scene.project(&repository, "One", json!({}));
    let mut desk = in_project(scene, &project);
    let kept = Canary::new();
    desk.write("plan.secret", &kept.0);
    desk.write("ours.txt", "ours\n");
    assert_eq!(desk.file("plan.secret"), NOT_GIVEN);
    assert_eq!(body(&desk.file("ours.txt")), ["1: ours"]);

    let link = desk.top.join(".git");
    let before = fs::read_to_string(&link).expect("reads");
    let another = projws::repository(&desk.scene.real.join("another"));
    for (what, text) in [
        ("gone", None),
        ("nowhere", Some("gitdir: /nowhere\n".to_owned())),
        (
            "another",
            Some(format!("gitdir: {}\n", another.join(".git").display())),
        ),
    ] {
        fs::remove_file(&link).expect("removes");
        if let Some(text) = text {
            write(&link, &text);
        }
        for path in ["ours.txt", "plan.secret"] {
            assert_eq!(desk.file(path), SILENT, "{what}: {path}");
        }
        assert_eq!(desk.folder(""), SILENT, "{what}");
        write(&link, &before);
    }
    assert_eq!(body(&desk.file("ours.txt")), ["1: ours"]);
    // The repository is not where it was.
    let aside = desk.scene.real.join("moved");
    fs::rename(&main, &aside).expect("renames");
    assert_eq!(desk.file("ours.txt"), SILENT);
    fs::rename(&aside, &main).expect("renames");
}

/// An agent in a project that is there already.
fn in_project(mut scene: Scene, project: &Value) -> Desk {
    let app = &mut scene.app;
    let agent = reading::agent(app, "sage");
    let (project, top) = (workspace::id(project), projws::path(project));
    let params = json!({"id": project, "agents": [agent]});
    app.value("project.set_agents", params);
    let session = app.session(&project);
    app.no_limits();
    app.run("events.subscribe", json!({"since_seq": 0}));
    app.run("fake.reading", json!({"live": true, "call_ms": 120_000}));
    app.run("test.limits", json!({}));
    let mut desk = Desk {
        scene,
        project,
        session,
        agents: vec![agent],
        provider: "openai".to_owned(),
        top,
    };
    desk.may_read(true);
    desk
}

/// AC24. Git's answer is about one repository and says little about another one
/// inside of it.
#[test]
fn submodules_not_entered() {
    let mut desk = Desk::new(&["sage"]);
    let inner = Canary::new();
    let other = projws::repository(&desk.scene.real.join("other"));
    write(&other.join("inner.txt"), &inner.0);
    commit(&other, "inner");
    let path = other.to_str().expect("text");
    let add = [
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "--quiet",
        "add",
    ];
    desk.git(&[&add[..], &[path, "libs/other"]].concat());
    projws::repository(&desk.top.join("libs/plain"));
    desk.write("libs/plain/inner.txt", &inner.0);
    desk.write("libs/readme.txt", "libraries\n");

    let libs = desk.folder("libs");
    assert!(libs.contains("file: readme.txt (10 bytes)"), "{libs}");
    assert!(libs.contains("2 entries are left out."), "{libs}");
    assert!(
        !libs.contains("other/") && !libs.contains("plain"),
        "{libs}"
    );
    for folder in ["libs/other", "libs/plain", "libs/plain/src"] {
        assert!(desk.folder(folder).starts_with(NESTED), "{folder}");
        let file = desk.file(&format!("{folder}/inner.txt"));
        assert!(file.starts_with(NESTED), "{file}");
    }
    let requests = json!(desk.requests()).to_string();
    assert!(!inner.is_in(requests.as_bytes()));
}

/// AC23. A build has a worktree of its own, and what is in there is nobody's
/// business until it is done.
#[test]
fn builds_are_not_read() {
    let mut scene = Scene::new();
    let (_, repository) = scene.repository("shop");
    let project = scene.project(&repository, "One", json!({}));
    let mut desk = in_project(scene, &project);
    let built = Canary::new();
    let build = desk.scene.real.join("build");
    write(&build.join("result.txt"), &built.0);
    let params = json!({"project": desk.project, "path": build});
    let id = desk.app().call("test.add_build", params);
    let folders = json!({"project_id": desk.project});
    let folders = desk.app().call("workspace.folders", folders).to_string();
    let id = id.as_str().expect("an id");
    assert!(folders.contains(id), "it is one of the project: {folders}");

    // There is only one that could be meant.
    let top = desk.folder("");
    assert!(top.starts_with("The top folder. "), "{top}");
    for named in [
        id,
        "build",
        "goober",
        build.to_str().expect("text"),
        "/",
        "..",
    ] {
        for path in ["result.txt", "src/main.txt"] {
            let arguments = json!({"repository": named, "path": path});
            let answer = desk.given(json!({"tool": "read_file", "arguments": arguments}));
            let wanted = "This project has no folder with that name. It has: ";
            assert!(answer.starts_with(wanted), "{named}: {answer}");
            assert!(!answer.contains("build"), "{answer}");
        }
        let arguments = json!({"repository": named});
        let answer = desk.given(json!({"tool": "list_files", "arguments": arguments}));
        assert!(answer.starts_with("This project has no folder"), "{answer}");
    }
    // By its own name, and by none, which some models write as an empty one.
    let list = desk.given(json!({"tool": "list_files", "arguments": {"repository": "nobody"}}));
    let name = list.split("It has: ").nth(1).expect("a name");
    let name = name.trim_end_matches('.');
    for named in [json!(name), json!(""), Value::Null] {
        let arguments = json!({"repository": named, "path": "src/main.txt"});
        let answer = desk.given(json!({"tool": "read_file", "arguments": arguments}));
        assert_eq!(body(&answer), ["1: hello"], "{named}");
    }
    let requests = json!(desk.requests()).to_string();
    assert!(!built.is_in(requests.as_bytes()));
}

/// A drive that doesn't answer costs an agent one look, and nobody their reply.
#[test]
fn a_look_that_takes_too_long() {
    let mut desk = Desk::new(&["sage"]);
    let waits = |desk: &mut Desk, call_ms: u64| {
        let params = json!({"live": true, "call_ms": call_ms});
        desk.app().run("fake.reading", params);
    };
    waits(&mut desk, 0);
    let calls = [read("src/main.txt"), list(""), read("src/main.txt")];
    let answers = desk.round(&calls);
    assert_eq!(answers, ["This took too long, so it was given up."; 3]);
    let page = desk.scene.app.page(&desk.session);
    let reply = page["messages"].as_array().and_then(|all| all.last());
    let reply = reply.expect("a reply");
    assert_eq!(reply["state"], "complete", "{reply}");
    assert_eq!(reply["reading"], Value::Null, "nothing was given");
    // More of them than there are places, so each gave its place back.
    waits(&mut desk, 120_000);
    assert_eq!(body(&desk.file("src/main.txt")), ["1: hello"]);
}

/// The folder can go while an agent works in it.
#[test]
fn a_folder_that_is_gone() {
    let mut desk = Desk::in_a_folder(&["sage"]);
    let aside = desk.scene.real.join("aside");
    fs::rename(&desk.top, &aside).expect("renames");
    for call in [read("src/main.txt"), list("")] {
        let answer = desk.given(call);
        assert_eq!(
            answer,
            "The files of this project can't be looked at right now."
        );
    }
    // A link in its place leads to somewhere that the user has not chosen.
    symlink(&aside, &desk.top).expect("links");
    for call in [read("src/main.txt"), list("")] {
        let answer = desk.given(call);
        assert_eq!(
            answer,
            "The files of this project can't be looked at right now."
        );
    }
}
