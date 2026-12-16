//! Where text is kept, and that a purge gets all of it.

mod common;
mod delivery;
mod workspace;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use common::temp_dir;
use delivery::Follower;
use serde_json::{Value, json};
use workspace::worktrees::WORKTREES;
use workspace::{App, Canary, files_with, folders, id, start, start_with};

/// How many events hold a piece of any of these.
fn events_with(app: &mut Follower, canaries: &[&Canary]) -> usize {
    let events = app.query("SELECT kind || entity_type || entity_id || payload FROM events");
    let holds = |event: &&Vec<String>| canaries.iter().any(|it| it.is_in(event[0].as_bytes()));
    events.iter().filter(holds).count()
}

#[test]
fn persona_in_content() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (persona, about, edited) = (Canary::new(), Canary::new(), Canary::new());
    let sage = app.agent("sage");
    app.value("agent.update", json!({"id": sage, "persona": persona.0}));
    app.value("profile.update", json!({"about": about.0}));
    let channel = app.channel(&[&sage]);
    let (_dir, code) = folders();
    let project = app.folder(&channel, "Pond", &code);
    let session = json!({"project_id": project["id"]});
    let before = id(&app.value("session.create", session.clone()));
    app.value("profile.update", json!({"about": edited.0}));
    let after = id(&app.value("session.create", session));

    let all = [&persona, &about, &edited];
    assert_eq!(events_with(&mut app, &all), 0);
    for canary in all {
        let found = format!("SELECT kind FROM content WHERE body = '{}'", canary.0);
        assert_eq!(app.query(&found).len(), 1);
    }
    let mut about_in = |session: &str| {
        let found = app.call("test.participants", json!({"id": session}));
        found["profile"].clone()
    };
    assert_eq!(about_in(&before), json!({"text": about.0}));
    assert_eq!(about_in(&after), json!({"text": edited.0}));

    // Without the text there is still a profile, and it says what is missing.
    let ids = app.query("SELECT id FROM content WHERE kind = 'profile'");
    let ids: Vec<_> = ids.into_iter().flatten().collect();
    assert_eq!(app.call("test.purge", json!({"ids": ids})), "Finished");
    let profile = app.value("profile.get", json!({}));
    assert_eq!(profile["about"], "purged");
    assert_eq!(profile["name"], Value::Null);
    let found = app.call("test.participants", json!({"id": before}));
    assert_eq!(found["profile"], "purged");
    assert_eq!(files_with(&engine.data_dir(), &[&about, &edited]), [""; 0]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.value("profile.get", json!({})), profile);

    // A session that starts now starts without it, and a new text is a new
    // text even when it says the same.
    let made = app.value("session.create", json!({"project_id": project["id"]}));
    let found = app.call("test.participants", json!({"id": made["id"]}));
    assert_eq!(found["profile"], Value::Null);
    app.value("profile.update", json!({"about": about.0}));
    let profile = app.value("profile.get", json!({}));
    assert_eq!(profile["about"], json!({"text": about.0}));
    let cleared = app.value("profile.update", json!({"about": ""}));
    assert_eq!(cleared["about"], Value::Null);
}

#[test]
fn project_purge() {
    /// What goes, by the names in `seed.rs`.
    const GOES: [&str; 17] = [
        "build name",
        "earlier build path",
        "earlier build branch",
        "build base",
        "build path",
        "build branch",
        "trash path",
        "run folder",
        "terminal folder",
        "earlier review title",
        "review title",
        "comment anchor",
        "comment quote",
        "comment draft",
        "comment",
        "rendered comments",
        "file",
    ];
    const STAYS: [&str; 4] = ["repository", "brief", "thread title", "message"];

    let (_dir, real) = folders();
    let place = Canary::new();
    let root = real.join(&place.0);
    let engine = start_with(temp_dir(), |command| {
        command.env(WORKTREES, &root);
    });
    let mut app = Follower::enter(&engine);
    let sage = app.agent("sage");
    let channel = app.channel(&[&sage]);
    let [first, name, purpose, branch] = [(); 4].map(|()| Canary::new());
    // Somebody had a terminal open there before it was a project.
    let early = json!({"texts": {"shell folder": root.join(&first.0)}});
    let repository = app.call("test.seed", early);
    let project = app.value(
        "project.create",
        json!({
            "channel_id": channel, "name": first.0, "purpose": purpose.0,
            "workspace": {
                "kind": "worktree", "repository_id": repository, "branch": branch.0, "setup": "skip",
            },
        }),
    );
    let id = id(&project);
    let path = project["workspace"]["path"]["text"]
        .as_str()
        .expect("a path");
    app.value("project.rename", json!({"id": id, "name": name.0}));
    let title = Canary::new();
    let session = json!({"project_id": id, "title": title.0});
    let session = app.value("session.create", session);

    let goes: BTreeMap<_, _> = GOES.iter().map(|name| (*name, Canary::new())).collect();
    let stays: BTreeMap<_, _> = STAYS.iter().map(|name| (*name, Canary::new())).collect();
    let texts = goes.iter().chain(&stays);
    let mut texts: BTreeMap<_, _> = texts.map(|(name, it)| (*name, it.0.clone())).collect();
    // And another one later, further down.
    let deep = Canary::new();
    texts.insert("shell folder", format!("{path}/{}", deep.0));
    let seed = json!({"project": id, "session": session["id"], "texts": texts});
    app.call("test.seed", seed);

    // Beside it, another project in the same channel.
    let neighbour = Canary::new();
    let other = real.join(&neighbour.0);
    std::fs::create_dir(&other).expect("create");
    app.folder(&channel, &neighbour.0, &other);

    let own = [&place, &first, &name, &purpose, &branch, &deep];
    let goes: Vec<_> = goes.values().chain(own).collect();
    let stays: Vec<_> = stays.values().chain([&title, &neighbour]).collect();
    assert_eq!(events_with(&mut app, &goes), 0);
    assert_eq!(events_with(&mut app, &stays), 0);

    // As if there had been a migration.
    let data = engine.data_dir();
    let copied = Command::new("/bin/cp")
        .args([data.join("goober.db"), data.join("goober.db.bak")])
        .status();
    assert!(copied.expect("cp runs").success());

    let params = json!({"id": id});
    let seq = app.call("project.get", params.clone())["seq"].clone();
    assert_eq!(app.code("project.purge", params.clone()), "project_open");
    assert_eq!(app.call("project.get", params.clone())["seq"], seq);
    for canary in goes.iter().chain(&stays) {
        let found = files_with(&data, &[canary]);
        assert!(!found.is_empty(), "nothing to find of {canary:?}");
    }

    app.value("project.close", params.clone());
    let purged = app.value("project.purge", params.clone());
    let kept = json!({"titles": 2, "messages": 1, "briefs": 1});
    let finished = json!({"finished": true, "blocked_by": null, "kept": kept});
    assert_eq!(purged, finished);
    assert_eq!(files_with(&data, &goes), [""; 0]);
    for canary in &stays {
        assert!(
            !files_with(&data, &[canary]).is_empty(),
            "{canary:?} is gone"
        );
    }

    // What is left of it says so, also after a rebuild.
    let left = app.value("project.get", params.clone());
    assert_eq!(left["name"], "purged");
    assert_eq!(left["purpose"], "purged");
    assert_eq!(left["state"], "closed");
    assert_eq!(left["workspace"]["path"], "purged");
    assert_eq!(left["workspace"]["branch"], "purged");
    assert_eq!(left["workspace"]["state"], "forgotten");
    assert_eq!(app.call("test.rebuild", json!({})), true);
    assert_eq!(app.value("project.get", params.clone()), left);
    let claims = "SELECT count(*) FROM path_claim";
    assert_eq!(app.query(claims), [["1"]], "only the neighbour's");
    // Again: the same answer, and nothing new in the log.
    let seq = app.call("project.get", params.clone())["seq"].clone();
    let again = app.call("project.purge", params);
    assert_eq!(again, json!({"seq": seq, "value": finished}));
    assert_eq!(files_with(&data, &goes), [""; 0]);
}

/// Another program is reading the database, so old bytes of it cannot be
/// cleaned away yet. Nobody is told that the purge is done.
#[test]
fn project_purge_not_finished() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let channel = app.channel(&[]);
    let (_dir, real) = folders();
    let name = Canary::new();
    let project = app.folder(&channel, &name.0, &real);
    let params = json!({"id": project["id"]});
    app.value("project.close", params.clone());

    let mut other = Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg(engine.data_dir().join("goober.db"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("sqlite3 runs");
    let mut ask = other.stdin.take().expect("stdin");
    ask.write_all(b"BEGIN; SELECT 'reading', count(*) FROM events;\n")
        .expect("writes");
    let mut said = String::new();
    let mut lines = BufReader::new(other.stdout.take().expect("stdout"));
    lines.read_line(&mut said).expect("reads");
    assert!(said.starts_with("reading"), "{said}");

    let purged = app.value("project.purge", params.clone());
    assert_eq!(purged["finished"], false);
    assert_eq!(purged["blocked_by"], "database_in_use");
    // Goober itself shows it no more.
    let left = app.value("project.get", params.clone());
    assert_eq!(left["name"], "purged");
    assert!(!files_with(&engine.data_dir(), &[&name]).is_empty());
    let purged = app.value("project.purge", params.clone());
    assert_eq!(purged["finished"], false);
    assert!(engine.log().contains("a purge is not finished"));

    drop(ask);
    assert!(other.wait().expect("ends").success());
    let purged = app.value("project.purge", params);
    assert_eq!(purged["finished"], true);
    assert_eq!(purged["blocked_by"], Value::Null);
    assert_eq!(files_with(&engine.data_dir(), &[&name]), [""; 0]);
}
