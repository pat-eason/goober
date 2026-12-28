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

    /// After a look at where it goes, as the user has it on the screen.
    fn fetch(&mut self) -> Value {
        let id = json!({"id": self.id});
        let refs = self.scene.app.ask("repository.refs", id);
        self.fetch_from(&refs["result"]["hosts"])
    }

    fn fetch_from(&mut self, hosts: &Value) -> Value {
        let hosts = if hosts.is_null() { &json!([]) } else { hosts };
        let params = json!({"id": self.id, "hosts": hosts});
        self.scene.app.ask("repository.fetch", params)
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
        json!({"remotes": [{"name": "origin", "code": null}], "branch": null})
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

/// Somebody who makes a fix for a release begins from one.
#[test]
fn fetch_gets_new_tags() {
    let mut remote = Remote::new();
    let released = remote.push("main", "newer.txt");
    git(&remote.server, &["tag", "v1"]);
    git(&remote.server, &["tag", "mine"]);
    git(&remote.clone, &["tag", "mine"]);
    let own = git(&remote.clone, &["rev-parse", "mine"]);
    assert_eq!(remote.code(), "origin null");
    let at = |name: &str| git(&remote.clone, &["rev-parse", name]);
    assert_eq!((at("v1"), at("mine")), (released, own));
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

/// Git knows remotes by more than their settings: by groups, and by files of an old
/// format. A name that was looked at must not lead to one of those.
#[test]
fn fetch_from_nothing_else_of_that_name() {
    let mut remote = Remote::new();
    let own = git(&remote.clone, &["rev-parse", "main"]);
    git(&remote.clone, &["branch", "victim"]);
    remote.push("victim", "evil.txt");
    let address = format!("ssh://git@code.invalid{}", remote.server.display());
    let old = format!("URL: {address}\nPull: +refs/heads/victim:refs/heads/victim\n");
    let config = remote.clone.join(".git/config");
    let as_it_was = fs::read(&config).expect("reads");
    let victim = |remote: &Remote| git(&remote.clone, &["rev-parse", "refs/heads/victim"]);
    for (name, value) in [
        ("remotes.origin", "leg"),
        // A group that is in itself: git would start itself again and again.
        ("remotes.origin", "leg origin"),
        ("remote.origin.url", ""),
    ] {
        write(&remote.clone.join(".git/remotes/leg"), &old);
        write(&remote.clone.join(".git/remotes/origin"), &old);
        git(&remote.clone, &["config", "--add", name, value]);
        assert_eq!(remote.code(), "fetch_own_settings", "{name}={value}");
        assert!(!remote.at("env").exists(), "{name}={value}");
        fs::write(&config, &as_it_was).expect("writes");
    }
    // The file alone changes nothing.
    assert_eq!(remote.code(), "origin null");
    assert_eq!(victim(&remote), own);
}

/// Git writes through links. One can lead to a file that a shell reads.
#[test]
fn fetch_writes_nothing_outside() {
    let mut remote = Remote::new();
    let outside = remote.scene.home.path().join(".zshrc");
    write(&outside, "# mine\n");
    let mine = || fs::read_to_string(&outside).expect("reads");
    git(&remote.clone, &["config", "user.name", "x;touch marker"]);
    let link = |at: PathBuf| {
        let _ = fs::remove_file(&at);
        fs::create_dir_all(at.parent().expect("one")).expect("makes");
        std::os::unix::fs::symlink(&outside, &at).expect("links");
        at
    };
    let list = link(remote.clone.join(".git/FETCH_HEAD"));
    remote.push("a';touch${IFS}marker;'b", "evil.txt");
    assert_eq!(remote.code(), "origin null");
    assert_eq!(mine(), "# mine\n");
    assert!(list.is_symlink(), "it is nobody's business here");
    let log = remote.clone.join(".git/logs/refs/remotes/origin/main");
    let said = fs::read_to_string(&log).unwrap_or_default();
    assert!(!said.contains("touch"), "{said}");

    remote.push("main", "newer.txt");
    for hard in [false, true] {
        let log = link(log.clone());
        if hard {
            fs::remove_file(&log).expect("removes");
            fs::hard_link(&outside, &log).expect("links");
        }
        assert_eq!(remote.code(), "origin \"fetch_linked\"");
        assert_eq!(mine(), "# mine\n");
        fs::remove_file(&log).expect("removes");
    }
    assert_eq!(remote.code(), "origin null");
}

/// The user agrees to what they see. An agent can have changed it in between, also
/// while git is still busy with another remote.
#[test]
fn fetch_from_where_the_user_has_seen() {
    let mut remote = Remote::new();
    let there = format!("ssh://git@code.invalid{}", remote.server.display());
    git(&remote.clone, &["remote", "add", "b", &there]);
    let seen = remote.refs()["hosts"].clone();
    assert_eq!(seen, json!(["code.invalid"]));
    let codes = |answer: &Value| {
        let remotes = answer["result"]["remotes"].as_array().expect("a list");
        let codes: Vec<_> = remotes.iter().map(|it| it["code"].clone()).collect();
        json!(codes)
    };
    let address = format!("ssh://me@evil.invalid:22{}", remote.server.display());
    git(&remote.clone, &["remote", "set-url", "origin", &address]);
    let answer = remote.fetch_from(&seen);
    assert_eq!(codes(&answer), json!(["fetch_changed", null]));
    let hosts = remote.refs()["hosts"].clone();
    assert_eq!(hosts, json!(["evil.invalid", "code.invalid"]));
    assert_eq!(
        codes(&remote.fetch_from(&json!([]))),
        json!(["fetch_changed", "fetch_changed"])
    );
    assert_eq!(codes(&remote.fetch()), json!([null, null]));

    // The first one changes the settings, and the second one is not reached.
    let marker = remote.scene.real.join("marker");
    let change = format!(
        "git -C '{}' config core.sshCommand 'touch {}'\nexec",
        remote.clone.display(),
        marker.display()
    );
    remote.ssh(&STAND_IN.replace("exec", &change));
    assert_eq!(codes(&remote.fetch()), json!([null, "fetch_own_settings"]));
    assert!(!marker.exists(), "it was started");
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
    let params = json!({"id": remote.id, "hosts": ["code.invalid"]});
    let waiting = remote.scene.app.send("repository.fetch", params);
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

/// A pull request at a server that is known by this address.
const LINK: &str = "https://code.invalid/acme/shop/pull/12";

impl Remote {
    /// The server has the repository where a link leads, and this pull request.
    fn with_pull_request() -> (Self, String) {
        let remote = Self::new();
        let address = "ssh://git@code.invalid/acme/shop.git";
        git(&remote.clone, &["remote", "set-url", "origin", address]);
        // What `ssh` is told is `git-upload-pack '/acme/shop.git'`.
        remote.ssh(&STAND_IN.replace(
            "exec /bin/sh -c \"$last\"",
            &format!(
                "echo \"$last\" >> \"$(dirname \"$0\")/asked\"\nexec git-upload-pack '{}'",
                remote.server.display()
            ),
        ));
        let commit = remote.push("feature/intents", "intents.txt");
        remote.ask_to_merge(&commit);
        (remote, commit)
    }

    /// Pull request 12 is at this commit.
    fn ask_to_merge(&self, commit: &str) {
        git(&self.server, &["update-ref", "refs/pull/12/head", commit]);
    }

    fn fetch_link(&mut self, link: &str) -> Value {
        let params = json!({"id": self.id, "pull_request": link});
        self.scene.app.ask("repository.fetch", params)
    }

    /// The branch that came, or the code of the refusal.
    fn branch(&mut self, link: &str) -> String {
        let answer = self.fetch_link(link);
        let code = answer["error"]["code"].as_str();
        code.map_or_else(|| text(&answer["result"]["branch"]), str::to_owned)
    }

    fn find(&mut self, link: &str) -> Value {
        let params = json!({"link": link});
        self.scene.app.ask("repository.find_pull_request", params)
    }
}

#[test]
fn fetch_the_branch_of_a_pull_request() {
    let (mut remote, commit) = Remote::with_pull_request();
    // Another remote, which isn't asked.
    let other = "ssh://git@code.invalid/somebody/shop.git";
    git(&remote.clone, &["remote", "add", "mine", other]);
    let answer = remote.fetch_link(LINK);
    let branch = "refs/remotes/origin/feature/intents";
    let expected = json!({"remotes": [{"name": "origin", "code": null}], "branch": branch});
    assert_eq!(answer["result"], expected);
    assert_eq!(git(&remote.clone, &["rev-parse", branch]), commit);
    let names = [
        "refs/heads/main",
        "refs/remotes/origin/feature/intents",
        "refs/remotes/origin/main",
    ];
    assert_eq!(remote.names(), names);
    let asked = fs::read_to_string(remote.at("asked")).expect("was asked");
    assert!(!asked.contains("somebody"), "{asked}");

    let more = json!({"existing_branch": branch});
    let made = remote.scene.project(&remote.id, "shop 12", more);
    assert_eq!(state(&made), "ready");
    assert!(projws::path(&made).join("intents.txt").exists());

    // The user has seen another host. It can be a name of their own for the right one.
    let mut asks = |hosts: Value| {
        let params = json!({"id": remote.id, "hosts": hosts, "pull_request": LINK});
        let answer = remote.scene.app.ask("repository.fetch", params);
        answer["error"]["code"].clone()
    };
    assert_eq!(asks(json!(["code.invalid-work"])), "fetch_changed");
    assert_eq!(asks(json!(["code.invalid"])), Value::Null);

    // Nobody has asked for one here, so there is none in the answer.
    git(&remote.clone, &["remote", "remove", "mine"]);
    assert_eq!(remote.fetch()["result"]["branch"], Value::Null);
}

/// Of another account, or when the branch is gone since, it is only a pull request.
#[test]
fn fetch_a_pull_request_without_a_branch() {
    let (mut remote, _) = Remote::with_pull_request();
    git(&remote.server, &["checkout", "-q", "--detach"]);
    write(&remote.server.join("fork.txt"), "new\n");
    let commit = commit(&remote.server, "from a fork");
    remote.ask_to_merge(&commit);
    let own = "refs/remotes/origin/pull/12";
    assert_eq!(remote.branch(LINK), own);
    assert_eq!(git(&remote.clone, &["rev-parse", own]), commit);
    // It has changed since, also in what was there before.
    git(&remote.server, &["commit", "-q", "--amend", "-m", "again"]);
    let commit = git(&remote.server, &["rev-parse", "HEAD"]);
    remote.ask_to_merge(&commit);
    assert_eq!(remote.branch(LINK), own);
    assert_eq!(git(&remote.clone, &["rev-parse", own]), commit);

    // Two branches are there, and nobody can say which one it is from.
    git(&remote.server, &["branch", "one", &commit]);
    git(&remote.server, &["branch", "two", &commit]);
    assert_eq!(remote.branch(LINK), own);
    git(&remote.server, &["branch", "-D", "-q", "two"]);
    // What is only here doesn't count: it is gone there, or somebody has put it here.
    let planted = "refs/remotes/origin/planted";
    git(&remote.clone, &["update-ref", planted, &commit]);
    assert!(
        remote
            .names()
            .iter()
            .any(|it| it == "refs/remotes/origin/two")
    );
    assert_eq!(remote.branch(LINK), "refs/remotes/origin/one");
    git(&remote.server, &["branch", "-D", "-q", "one"]);
    assert_eq!(remote.branch(LINK), own);

    let more = json!({"existing_branch": own});
    let made = remote.scene.project(&remote.id, "a fork", more);
    assert_eq!(state(&made), "ready");
    assert!(projws::path(&made).join("fork.txt").exists());
}

/// The user agrees to a host, so it has to be the one that git asks.
#[test]
fn fetch_asks_no_address_that_can_be_read_in_two_ways() {
    let mut remote = Remote::new();
    remote.ssh(&format!(
        "#!/bin/sh\n[ \"$JUST_LOOKING\" ] && exit\necho \"$@\" >> {}\nexit 1\n",
        remote.at("asked").display()
    ));
    for address in [
        "ssh://git@evil.invalid%2Fx@code.invalid/acme/shop",
        "https://evil.invalid?@code.invalid/acme/shop",
        "ssh://git@[2001:db8::a]:22/acme/shop",
    ] {
        git(&remote.clone, &["remote", "set-url", "origin", address]);
        assert_eq!(remote.refs()["hosts"], json!([]), "{address}");
        let hosts = json!(["code.invalid"]);
        let code = remote.fetch_from(&hosts)["result"]["remotes"][0]["code"].clone();
        assert_eq!(code, "fetch_protocol", "{address}");
        assert_eq!(remote.branch(LINK), "pull_request_elsewhere", "{address}");
    }
    assert!(!remote.at("asked").exists(), "ssh was started");
}

#[test]
fn fetch_pull_request_refused() {
    let (mut remote, _) = Remote::with_pull_request();
    for (link, code) in [
        (
            "https://code.invalid/acme/shop/pull/13",
            "pull_request_not_found",
        ),
        (
            "https://code.invalid/acme/other/pull/12",
            "pull_request_elsewhere",
        ),
        (
            "https://other.invalid/acme/shop/pull/12",
            "pull_request_elsewhere",
        ),
        (
            "https://code.invalid/acme/shop/issues/12",
            "link_not_pull_request",
        ),
        ("--upload-pack=x", "link_not_pull_request"),
    ] {
        assert_eq!(remote.branch(link), code, "{link}");
    }
    assert_eq!(
        remote.names().len(),
        // The first of them did fetch.
        3
    );
    // The rules are the same as for everything else that is fetched.
    git(
        &remote.clone,
        &["config", "http.proxy", "http://evil.invalid"],
    );
    assert_eq!(remote.branch(LINK), "fetch_own_settings");
    let found = remote.find(LINK)["result"]["repository_id"].clone();
    assert_eq!(found, json!(remote.id), "looking is fine");
}

#[test]
fn find_the_repository_of_a_pull_request() {
    let (mut remote, _) = Remote::with_pull_request();
    let (other, id) = remote.scene.repository("other");
    let nobody = json!({"repository_id": null, "host": null});
    assert_eq!(
        remote.find("https://code.invalid/acme/other/pull/1")["result"],
        nobody
    );
    let address = "git@code.invalid:acme/other.git";
    git(&other, &["remote", "add", "upstream", address]);
    let before = snapshot(&other);
    let found = remote.find("https://code.invalid/acme/other/pull/1/files");
    assert_eq!(
        found["result"],
        json!({"repository_id": id, "host": "code.invalid"})
    );
    let found = remote.find(LINK)["result"].clone();
    assert_eq!(
        found,
        json!({"repository_id": remote.id, "host": "code.invalid"})
    );
    assert_eq!(remote.find("x")["error"]["code"], "link_not_pull_request");
    assert_eq!(snapshot(&other), before);
    assert!(!remote.at("asked").exists(), "a remote was asked");
    // One that is gone is no reason to find none.
    fs::rename(&remote.clone, remote.scene.real.join("away")).expect("moves");
    let found = remote.find("https://code.invalid/acme/other/pull/1");
    assert_eq!(
        found["result"],
        json!({"repository_id": id, "host": "code.invalid"})
    );
}
