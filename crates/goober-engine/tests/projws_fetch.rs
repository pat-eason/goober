//! Getting what is new from the remotes of a repository. The remote is a folder
//! here, behind a stand-in for `ssh` that the user's own git settings name. Nothing
//! in this file uses a network.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use common::PATIENCE;
use projws::{Scene, commit, git, repository, snapshot, state, write};
use serde_json::{Value, json};

/// A server with a branch, and a clone that Goober knows.
struct Remote {
    scene: Scene,
    server: PathBuf,
    clone: PathBuf,
    id: String,
}

/// Runs on this Mac what `ssh` would run on the server, and notes down how it was
/// started.
const STAND_IN: &str = r#"#!/bin/sh
[ "$JUST_LOOKING" ] && exit
/usr/bin/env > "$(dirname "$0")/env"
for last; do :; done
exec /bin/sh -c "$last"
"#;

impl Remote {
    fn new() -> Self {
        let mut scene = Scene::with(|command, _| {
            command
                .env("SSH_AUTH_SOCK", "/nowhere/agent")
                .env("SSH_ASKPASS", "/nowhere/asks")
                .env("GOOBER_CANARY", "x");
        });
        let server = repository(&scene.real.join("server"));
        let clone = scene.real.join("shop");
        let to = clone.to_str().expect("text");
        git(
            &server,
            &["clone", "-q", server.to_str().expect("text"), to],
        );
        let address = format!("ssh://git@code.invalid{}", server.display());
        git(&clone, &["remote", "set-url", "origin", &address]);
        let id = scene.add(&clone);
        let remote = Self {
            scene,
            server,
            clone,
            id,
        };
        remote.ssh(STAND_IN);
        write(
            &remote.scene.home.path().join(".gitconfig"),
            &format!("[core]\n\tsshCommand = {}\n", remote.at("ssh").display()),
        );
        remote
    }

    fn at(&self, name: &str) -> PathBuf {
        self.scene.real.join("bin").join(name)
    }

    /// Put another program in the place of `ssh`.
    fn ssh(&self, text: &str) {
        script(&self.at("ssh"), text);
    }

    fn refs(&mut self) -> Value {
        let id = json!({"id": self.id});
        self.scene.app.call("repository.refs", id)
    }

    fn names(&mut self) -> Vec<String> {
        let names = self.refs()["names"].clone();
        serde_json::from_value(names).expect("names")
    }

    fn fetch(&mut self) -> Value {
        let id = json!({"id": self.id});
        self.scene.app.ask("repository.fetch", id)
    }

    /// The codes of the remotes, or the one of the call.
    fn code(&mut self) -> String {
        let answer = self.fetch();
        let code = answer["error"]["code"].as_str().map(str::to_owned);
        let remotes = &answer["result"]["remotes"];
        code.unwrap_or_else(|| format!("{} {}", text(&remotes[0]["name"]), remotes[0]["code"]))
    }

    /// Somebody pushes a commit to this branch.
    fn push(&self, branch: &str, file: &str) -> String {
        git(&self.server, &["checkout", "-q", "-B", branch]);
        write(&self.server.join(file), "new\n");
        commit(&self.server, file)
    }
}

fn text(value: &Value) -> String {
    value.as_str().expect("text").to_owned()
}

fn script(path: &Path, text: &str) {
    write(path, text);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod");
    // macOS looks at a new program before it lets it start, which can take longer
    // than a test waits.
    let mut first = std::process::Command::new(path);
    let _ = first.env_clear().env("JUST_LOOKING", "1").output();
}

#[test]
fn fetch_gets_what_is_new() {
    let mut remote = Remote::new();
    assert_eq!(
        remote.names(),
        ["refs/heads/main", "refs/remotes/origin/main"]
    );
    assert_eq!(remote.refs()["fetched_at"], Value::Null);
    let own = git(&remote.clone, &["rev-parse", "main"]);
    write(&remote.clone.join("src/main.txt"), "not saved\n");
    let index = fs::read(remote.clone.join(".git/index")).expect("reads");
    let config = fs::read(remote.clone.join(".git/config")).expect("reads");
    let hook = remote.clone.join(".git/hooks/reference-transaction");
    let marker = remote.scene.real.join("marker");
    script(
        &hook,
        &format!(
            "#!/bin/sh\n[ \"$JUST_LOOKING\" ] || touch {}\n",
            marker.display()
        ),
    );

    let newer = remote.push("main", "newer.txt");
    let other = remote.push("feature/by-a-colleague", "other.txt");
    let answer = remote.fetch();
    assert_eq!(
        answer["result"],
        json!({"remotes": [{"name": "origin", "code": null}]})
    );
    assert_eq!(
        remote.names(),
        [
            "refs/heads/main",
            "refs/remotes/origin/feature/by-a-colleague",
            "refs/remotes/origin/main"
        ]
    );
    let at = |name: &str| git(&remote.clone, &["rev-parse", name]);
    assert_eq!(at("origin/main"), newer);
    assert_eq!(at("origin/feature/by-a-colleague"), other);

    // Nothing of the user's has changed.
    assert_eq!(at("refs/heads/main"), own);
    let read = |name: &str| fs::read(remote.clone.join(name)).expect("reads");
    assert_eq!(read("src/main.txt"), b"not saved\n");
    assert_eq!(read(".git/index"), index);
    assert_eq!(read(".git/config"), config);
    assert!(!marker.exists(), "a hook ran");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("later");
    let fetched = remote.refs()["fetched_at"].as_i64().expect("a time");
    let since = i64::try_from(now.as_millis()).expect("fits") - fetched;
    assert!((-1000..60_000).contains(&since), "{since}");

    let more = json!({"base_ref": "origin/main"});
    let made = remote.scene.project(&remote.id, "from here", more);
    assert_eq!(state(&made), "ready");
    assert!(projws::path(&made).join("newer.txt").exists());
}

/// Git gets the agent of ssh, which has the user's keys. It asks nobody.
#[test]
fn fetch_environment() {
    let mut remote = Remote::new();
    assert_eq!(remote.code(), "origin null");
    let env = fs::read_to_string(remote.at("env")).expect("was started");
    let has = |line: &str| env.lines().any(|it| it == line);
    for line in [
        "SSH_AUTH_SOCK=/nowhere/agent",
        "SSH_ASKPASS=/usr/bin/false",
        "SSH_ASKPASS_REQUIRE=force",
        "GIT_ASKPASS=/usr/bin/false",
        "GIT_TERMINAL_PROMPT=0",
        "GIT_ALLOW_PROTOCOL=https:ssh",
    ] {
        assert!(has(line), "{line}");
    }
    assert!(!env.contains("GOOBER_CANARY"));
}

/// A branch that is gone at the remote can be the only one that has a commit.
#[test]
fn fetch_deletes_nothing() {
    let mut remote = Remote::new();
    remote.push("old", "old.txt");
    assert_eq!(remote.code(), "origin null");
    git(&remote.server, &["checkout", "-q", "main"]);
    git(&remote.server, &["branch", "-q", "-D", "old"]);
    for name in ["fetch.prune", "remote.origin.prune", "fetch.pruneTags"] {
        git(&remote.clone, &["config", name, "true"]);
    }
    git(&remote.clone, &["tag", "mine"]);
    assert_eq!(remote.code(), "origin null");
    let names = remote.names();
    for kept in ["refs/remotes/origin/old", "refs/tags/mine"] {
        assert!(names.iter().any(|it| it == kept), "{kept}: {names:?}");
    }
}

#[test]
fn fetch_not_by_the_repositorys_own_way() {
    let mut remote = Remote::new();
    let marker = remote.scene.real.join("marker");
    let touch = format!("touch {}; false", marker.display());
    remote.push("main", "newer.txt");
    let mirror = "+refs/heads/*:refs/heads/*";
    for (name, value) in [
        ("core.sshCommand", touch.as_str()),
        ("credential.helper", &format!("!{touch}")),
        ("remote.origin.uploadpack", &touch),
        ("remote.origin.vcs", "evil"),
        ("remote.origin.proxy", "http://nowhere.invalid"),
        ("remote.origin.fetch", mirror),
        ("url.https://nowhere.invalid/.insteadOf", "ssh://"),
    ] {
        let config = remote.clone.join(".git/config");
        let as_it_was = fs::read(&config).expect("reads");
        git(&remote.clone, &["config", "--add", name, value]);
        let before = snapshot(&remote.clone);
        assert_eq!(remote.code(), "fetch_own_settings", "{name}");
        assert_eq!(projws::differences(&remote.clone, &before), [""; 0]);
        assert!(!marker.exists() && !remote.at("env").exists(), "{name}");
        fs::write(&config, as_it_was).expect("writes");
    }
    // The same in the settings of one worktree, and in a file that is included.
    git(
        &remote.clone,
        &["config", "extensions.worktreeConfig", "true"],
    );
    let own = remote.clone.join(".git/config.worktree");
    write(&own, "[core]\n\tsshCommand = evil\n");
    assert_eq!(remote.code(), "fetch_own_settings");
    fs::remove_file(&own).expect("removes");
    let more = remote.scene.real.join("more");
    write(&more, "[core]\n\tsshCommand = evil\n");
    let path = more.to_str().expect("text");
    git(&remote.clone, &["config", "include.path", path]);
    assert_eq!(remote.code(), "fetch_own_settings");
}

#[test]
fn fetch_says_why_not() {
    let mut remote = Remote::new();
    remote.push("main", "newer.txt");
    for (says, code) in [
        (
            "git@code.invalid: Permission denied (publickey).",
            "fetch_no_access",
        ),
        ("Host key verification failed.", "fetch_no_access"),
        (
            "ssh: Could not resolve hostname code.invalid: nodename nor servname provided",
            "fetch_unreachable",
        ),
        (
            "ssh: connect to host code.invalid port 22: Connection refused",
            "fetch_unreachable",
        ),
    ] {
        remote.ssh(&format!("#!/bin/sh\necho '{says}' >&2\nexit 255\n"));
        assert_eq!(remote.code(), format!("origin \"{code}\""), "{says}");
        assert_eq!(remote.refs()["fetched_at"], Value::Null);
    }

    for address in [
        remote.server.display().to_string(),
        format!("file://{}", remote.server.display()),
        "http://nowhere.invalid/x".to_owned(),
        "git://nowhere.invalid/x".to_owned(),
        "ext::sh -c true".to_owned(),
    ] {
        git(&remote.clone, &["config", "remote.origin.url", &address]);
        assert_eq!(remote.code(), "origin \"fetch_protocol\"", "{address}");
    }

    git(&remote.clone, &["remote", "remove", "origin"]);
    assert_eq!(remote.code(), "fetch_no_remote");
    remote.id = "nobody".to_owned();
    assert_eq!(remote.code(), "repository_not_found");
}

/// One that is away keeps nothing from the next.
#[test]
fn fetch_from_each_remote() {
    let mut remote = Remote::new();
    let address = format!("ssh://git@code.invalid{}", remote.server.display());
    for name in ["a", "team/b"] {
        git(&remote.clone, &["remote", "add", name, &address]);
    }
    let gone = "ssh://git@code.invalid/nowhere";
    git(&remote.clone, &["remote", "set-url", "origin", gone]);
    let answer = remote.fetch();
    let remotes = &answer["result"]["remotes"];
    let named: Vec<_> = (0..3).map(|at| text(&remotes[at]["name"])).collect();
    assert_eq!(named, ["origin", "a", "team/b"]);
    assert_eq!(remotes[0]["code"], "fetch_no_access");
    assert_eq!(
        (&remotes[1]["code"], &remotes[2]["code"]),
        (&Value::Null, &Value::Null)
    );
    let names = remote.names();
    assert!(names.iter().any(|it| it == "refs/remotes/team/b/main"));

    for number in 0..9 {
        let name = format!("more{number}");
        git(&remote.clone, &["remote", "add", &name, &address]);
    }
    let answer = remote.fetch();
    let remotes = answer["result"]["remotes"].as_array().expect("a list");
    let left: Vec<_> = remotes.iter().map(|it| it["code"].as_str()).collect();
    assert_eq!(left.len(), 12);
    assert_eq!(left[9], None);
    assert_eq!(&left[10..], [Some("fetch_left_out"); 2]);
}

/// It can take long, and the rest goes on.
#[test]
fn fetch_once_at_a_time() {
    let mut remote = Remote::new();
    let (began, go) = (remote.at("began"), remote.at("go"));
    remote.ssh(&format!(
        "#!/bin/sh\n[ \"$JUST_LOOKING\" ] && exit\ntouch {}\nwhile [ ! -e {} ]; do sleep 0.05; done\n\
         for last; do :; done\nexec /bin/sh -c \"$last\"\n",
        began.display(),
        go.display()
    ));
    let id = json!({"id": remote.id});
    let waiting = remote.scene.app.send("repository.fetch", id);
    let end = Instant::now() + PATIENCE;
    while !began.exists() {
        assert!(Instant::now() < end, "it never began");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(remote.code(), "fetch_running");
    let made = remote.scene.project(&remote.id, "meanwhile", json!({}));
    assert_eq!(state(&made), "ready");
    write(&go, "");
    let answer = remote.scene.app.answer(waiting);
    assert_eq!(answer["result"]["remotes"][0]["code"], Value::Null);
    assert_eq!(remote.code(), "origin null");
}
