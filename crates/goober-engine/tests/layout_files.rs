//! The files that are open in tabs, that no text gets into a layout, and which
//! folders a project has.

mod agents;
mod common;
mod delivery;
mod layout;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use agents::Yard;
use layout::{
    Arrange, Shop, all_stored, database, drawer, file_tab, folder_of, new_id, session, sources,
    split, stack, tab,
};
use projws::{files_with, git, write};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

const PURGED: [&str; 0] = [];

/// As if there had been a migration. The copy has these.
fn copy_as_before_a_migration(yard: &Yard, words: &[&Canary]) {
    let data = yard.scene.engine.data_dir();
    let to = data.join("goober.db.bak");
    let copied = database(&data).execute("VACUUM INTO ?1", [to.to_str().expect("text")]);
    copied.expect("copies");
    let bytes = fs::read(to).expect("reads");
    for word in words {
        assert!(word.is_in(&bytes), "{word:?}");
    }
}

#[test]
fn file_tab_stored_as_content() {
    let mut yard = Yard::new();
    let shop = Shop::new(&mut yard);
    let folder = folder_of(&mut yard.scene.app, &shop.project);
    let word = Canary::new();
    let path = format!("src/{}.rs", word.0);
    write(&shop.folder.join(&path), "one\n");
    write(&shop.folder.join("src/main.txt"), "two\n");
    let outside = yard.scene.real.join("outside.txt");
    write(&outside, "three\n");
    symlink(&outside, shop.folder.join("out.txt")).expect("a link");
    symlink(yard.scene.real.clone(), shop.folder.join("up")).expect("a link");
    let app = &mut yard.scene.app;
    let [own, other] = [(); 2].map(|()| app.new_session(&shop.project));
    let place = session(&own);

    let absolute = shop.folder.join(&path);
    let absolute = absolute.to_str().expect("text");
    for (path, why) in [
        ("../outside.txt", "file_path_invalid"),
        ("src/../../outside.txt", "file_path_invalid"),
        (absolute, "file_path_invalid"),
        ("/etc/hosts", "file_path_invalid"),
        ("", "file_path_invalid"),
        (".git", "file_in_git"),
        (".git/config", "file_in_git"),
        ("src/.git/config", "file_in_git"),
        (".GIT/config", "file_in_git"),
        ("out.txt", "file_is_link"),
        ("up/outside.txt", "file_is_link"),
        ("nothing.txt", "file_not_found"),
        ("src", "file_not_regular"),
    ] {
        assert_eq!(app.file_refused(&own, &folder, path), why, "{path}");
    }
    let long = format!("{}/x.txt", "d".repeat(1_020));
    let refused = app.file_refused(&own, &folder, &long);
    assert_eq!(refused, "file_path_too_long");
    for unknown in [new_id(), shop.project.clone(), "x".to_owned()] {
        let refused = app.file_refused(&own, &unknown, &path);
        assert_eq!(refused, "folder_not_found");
        let refused = app.file_refused(&unknown, &folder, &path);
        assert_eq!(refused, "session_not_found");
    }
    let nothing = "SELECT count(*) FROM work_layout_file";
    assert_eq!(app.query(nothing), [["0"]]);

    // One path has one id, however often it is asked for.
    let file = app.file_ref(&own, &folder, &path);
    assert_eq!(file["path"], json!({ "text": path }));
    assert_eq!(file["folder_id"], *folder);
    assert_eq!(app.file_ref(&own, &folder, &path), file);
    let main = app.file_ref(&own, &folder, "src/main.txt");
    assert_ne!(main["ref"], file["ref"]);
    // Another session has its own, so that a purge of one leaves the other.
    let theirs = app.file_ref(&other, &folder, "src/main.txt");
    assert_ne!(theirs["ref"], main["ref"]);
    assert_eq!(app.query(nothing), [["3"]]);

    let tabs = [
        tab("session", &*own),
        file_tab(&file, true),
        file_tab(&main, false),
    ];
    let kept = app.set(&place, stack(&tabs));
    let selected = drawer(json!({"selection": file["ref"], "folder": folder}));
    let answer = app.set_drawer(&place, selected);
    assert_eq!(answer["error"], Value::Null);
    let files = app.layout(&place)["files"].clone();
    let files = files.as_array().expect("a list");
    assert_eq!(files.len(), 2);
    assert!(files.contains(&file) && files.contains(&main));
    app.set(
        &session(&other),
        stack(&[tab("session", &*other), file_tab(&theirs, false)]),
    );

    // The layout has the id, and only the text has the path.
    assert!(!word.is_in(all_stored(app).as_bytes()));
    assert!(all_stored(app).contains(file["ref"].as_str().expect("an id")));
    let events = app.query("SELECT kind || entity_id || payload FROM events");
    for event in events.iter().flatten() {
        assert!(!word.is_in(event.as_bytes()), "{event}");
    }
    copy_as_before_a_migration(&yard, &[&word]);

    // The file is deleted, and still a diff that somebody wants to look at. A
    // file that git never had is gone.
    git(&shop.folder, &["add", "src/main.txt"]);
    git(&shop.folder, &["commit", "-q", "-m", "main"]);
    fs::remove_file(shop.folder.join("src/main.txt")).expect("removes");
    fs::remove_file(shop.folder.join(&path)).expect("removes");
    let app = &mut yard.scene.app;
    let third = app.new_session(&shop.project);
    let gone = app.file_ref(&third, &folder, "src/main.txt");
    assert_eq!(gone["path"], json!({"text": "src/main.txt"}));
    assert_eq!(app.file_refused(&third, &folder, &path), "file_not_found");
    // The tabs that are open stay, whatever happens to the files.
    assert_eq!(app.layout(&place)["layout"], kept["layout"]);

    let purged = app.value("session.purge", json!({"id": own}));
    assert_eq!(purged["finished"], true);
    assert_eq!(files_with(&yard.scene.engine, &[&word]), PURGED);
    let app = &mut yard.scene.app;
    assert_eq!(app.query(nothing), [["2"]], "those of the other sessions");
    let of_it = format!("SELECT count(*) FROM work_layout WHERE place_id = '{own}'");
    assert_eq!(app.query(&of_it), [["0"]]);
    // What is left of the session has the chat, as at first.
    let left = app.layout(&place);
    assert_eq!(layout::tabs(&left["layout"]), [format!("session {own}")]);
    assert_eq!(left["files"], json!([]));
    assert_eq!(app.tabs_in(&session(&other)).len(), 2);
    let again = json!({
        "place": place, "layout": kept["layout"], "base_version": left["version"],
    });
    assert_eq!(app.code("work_layout.set", again), "tab_not_found");
    assert_eq!(app.call("test.rebuild", json!({})), true);

    // One text alone can go as well, and then its tab does.
    let ids = json!({"ids": [theirs["ref"]]});
    assert_eq!(app.call("test.purge", ids), "Finished");
    assert_eq!(app.tabs_in(&session(&other)), [format!("session {other}")]);
    write(&shop.folder.join("src/main.txt"), "again\n");
    let next = app.file_ref(&other, &folder, "src/main.txt");
    assert_ne!(next["ref"], theirs["ref"]);
}

/// A purge of the project gets the paths of all its sessions, and what its
/// terminals were called.
#[test]
fn a_purged_project_leaves_no_path() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let [path, name, earlier] = [(); 3].map(|()| Canary::new());
    write(&yard.folder.join(&path.0), "one\n");
    let app = &mut yard.scene.app;
    let folder = folder_of(app, &project);
    let own = app.new_session(&project);
    let file = app.file_ref(&own, &folder, &path.0);
    let terminal = app.shell(Some(&project));
    for name in [&earlier, &name] {
        let params = json!({"id": terminal, "name": name.0});
        app.value("terminal.rename", params);
    }
    let new = json!({ "new": project });
    app.set(
        &session(&own),
        stack(&[tab("session", &*own), file_tab(&file, false)]),
    );
    let to_come = tab("session", Value::Null);
    app.set(&new, stack(&[to_come, tab("terminal", &*terminal)]));
    copy_as_before_a_migration(&yard, &[&path, &name, &earlier]);

    let app = &mut yard.scene.app;
    app.call("terminal.close", json!({"id": terminal}));
    app.wait_until_ended(&terminal);
    app.value("project.close", json!({"id": project}));
    let purged = app.value("project.purge", json!({"id": project}));
    assert_eq!(purged["finished"], true, "{purged}");
    let left = files_with(&yard.scene.engine, &[&path, &name, &earlier]);
    assert_eq!(left, PURGED);
    let app = &mut yard.scene.app;
    let shown = app.value("terminal.get", json!({"id": terminal}));
    assert_eq!(shown["name"], "purged");
    let rows = "SELECT count(*) FROM work_layout WHERE place_kind = 'new'";
    assert_eq!(app.query(rows), [["0"]]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn layout_no_text() {
    let mut yard = Yard::new();
    let project = yard.project.clone();
    let words = [(); 5].map(|()| Canary::new());
    let [title, terminal_name, path, tab_name, run_brief] = &words;
    write(&yard.folder.join(&path.0), "one\n");
    let (run, _) = yard.start(json!({"brief": run_brief.0}));
    let app = &mut yard.scene.app;
    let folder = folder_of(app, &project);
    let own = app.new_session(&project);
    let place = session(&own);
    app.value("session.rename", json!({"id": own, "title": title.0}));
    let terminal = app.shell(Some(&project));
    let named = json!({"id": terminal, "name": terminal_name.0});
    app.value("terminal.rename", named);
    let file = app.file_ref(&own, &folder, &path.0);
    let tabs = [
        tab("session", &*own),
        tab("terminal", &*terminal),
        tab("coding_run", &*run),
        file_tab(&file, false),
    ];
    app.set(&place, split(stack(&tabs[..2]), stack(&tabs[2..])));
    let selected = drawer(json!({"selection": file["ref"], "folder": folder}));
    app.set_drawer(&place, selected);

    // A name for a tab has no place to go to, wherever it is put.
    for field in ["id", "ref", "title", "name"] {
        let mut named = tab("terminal", &*terminal);
        named[field] = json!(tab_name.0);
        let layout = stack(&[tab("session", &*own), named]);
        app.set_refused(&place, layout);
    }
    for field in ["selection", "folder", "title"] {
        let mut named = drawer(json!({}));
        named[field] = json!(tab_name.0);
        let answer = app.set_drawer(&place, named);
        assert!(answer["error"].is_object(), "{answer}");
    }

    let stored = all_stored(app);
    assert!(stored.contains(&*terminal) && stored.contains(&*run));
    for word in &words {
        assert!(!word.is_in(stored.as_bytes()), "{word:?}: {stored}");
    }
    assert_eq!(files_with(&yard.scene.engine, &[tab_name]), PURGED);

    // The table itself lets none in, should other code try to one day.
    let db = database(&yard.scene.engine.data_dir());
    for layout in [json!({"title": "claude"}), json!([title.0])] {
        let sql = "UPDATE work_layout SET layout = ?1";
        let refused = db.execute(sql, [layout.to_string()]);
        let why = refused.expect_err("no text").to_string();
        assert!(why.contains("a layout holds ids and no text"), "{why}");
    }
}

#[test]
fn folders_of_project() {
    let mut yard = Yard::new();
    let shop = Shop::new(&mut yard);
    let (shed, _) = yard.another("shed");
    let (idle_build, idle_folder) = shop.build(&mut yard, "later");
    let (with_run, run_folder) = shop.build(&mut yard, "build");
    let started = json!({"project_id": shop.project, "folder": run_folder});
    let (run, _tool) = yard.start(started);
    let project = shop.project.clone();
    let folders = |yard: &mut Yard, project: &str| {
        let params = json!({"project_id": project});
        let list = yard.scene.app.call("workspace.folders", params);
        list.as_array().expect("a list").clone()
    };
    // Which run has a build for itself is what the service of builds enters.
    let db = database(&yard.scene.engine.data_dir());
    db.execute(
        "UPDATE build_worktree SET coding_run_id = ?2 WHERE id = ?1",
        [&with_run, &run],
    )
    .expect("updates");
    let own = folder_of(&mut yard.scene.app, &project);
    let list = folders(&mut yard, &project);
    let text = |path: &Path| json!({"text": path});
    let of = |id: &str, run: Value, path: &Path, branch: &str, name: &str| {
        json!({
            "id": id, "kind": if id == own { "project" } else { "build" },
            "repository_id": shop.repository, "run_id": run, "state": "ready",
            "name": {"text": name}, "path": text(path), "branch": {"text": branch},
            "base": {"text": "refs/heads/main"},
        })
    };
    let branch = git(&shop.folder, &["branch", "--show-current"]);
    let name = shop.folder.file_name().expect("a name").to_str();
    let expected = [
        of(
            &own,
            Value::Null,
            &shop.folder,
            branch.trim(),
            name.expect("text"),
        ),
        of(
            &idle_build,
            Value::Null,
            &idle_folder,
            "goober/later",
            "build",
        ),
        of(&with_run, json!(run), &run_folder, "goober/build", "build"),
    ];
    assert_eq!(list, expected);

    // A folder that is no repository.
    let shed_folder = folder_of(&mut yard.scene.app, &shed);
    let list = folders(&mut yard, &shed);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], *shed_folder);
    assert_eq!(list[0]["repository_id"], Value::Null);
    assert_eq!(list[0]["branch"], Value::Null);
    assert_eq!(list[0]["base"], Value::Null);
    let unknown = json!({"project_id": new_id()});
    let code = yard.scene.app.code("workspace.folders", unknown);
    assert_eq!(code, "project_not_found");

    // The state is told as it is, and one that was given up is not there.
    for (state, there) in [("missing", 3), ("trashed", 3), ("forgotten", 2)] {
        db.execute(
            "UPDATE build_worktree SET state = ?2 WHERE id = ?1",
            [idle_build.as_str(), state],
        )
        .expect("updates");
        let list = folders(&mut yard, &project);
        assert_eq!(list.len(), there);
        let found = list.iter().find(|it| it["id"] == *idle_build);
        assert_eq!(found.is_some(), there == 3);
        assert!(found.is_none_or(|it| it["state"] == state));
    }
}

/// Until a project can have several folders of its own this is as near as a
/// test gets: the table without the rule that there is one.
#[test]
fn a_project_with_several_folders_or_none() {
    let mut yard = Yard::new();
    let (shed, _) = yard.another("shed");
    let project = yard.project.clone();
    // Another service still wants a folder for this.
    let without = yard.scene.app.new_session(&shed);
    let db = database(&yard.scene.engine.data_dir());
    let schema: String = db
        .query_row(
            "SELECT group_concat(sql, ';') FROM sqlite_schema
             WHERE tbl_name = 'workspace' AND sql IS NOT NULL AND type <> 'table'",
            [],
            |row| row.get(0),
        )
        .expect("the indexes and triggers");
    let table: String = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name = 'workspace' AND type = 'table'",
            [],
            |row| row.get(0),
        )
        .expect("the table");
    let several = table.replace(
        "project_id TEXT NOT NULL UNIQUE",
        "project_id TEXT NOT NULL",
    );
    assert_ne!(several, table);
    // It gets the folder of the other project beside its own, which has none
    // then.
    db.execute_batch(&format!(
        "PRAGMA legacy_alter_table = ON;
         BEGIN;
         CREATE TEMP TABLE kept AS SELECT * FROM workspace;
         DROP TABLE workspace;
         {several};
         INSERT INTO workspace SELECT * FROM kept ORDER BY created_seq DESC;
         {schema};
         UPDATE workspace SET project_id = '{project}';
         COMMIT;"
    ))
    .expect("changes the table");
    drop(db);

    // With another engine, which has seen no other table.
    let mut yard = yard.next_engine(true);
    let app = &mut yard.scene.app;
    let ids = "SELECT id FROM workspace ORDER BY created_seq";
    let ids: Vec<_> = app.query(ids).into_iter().flatten().collect();
    assert_eq!(ids.len(), 2);
    let folders = |app: &mut delivery::Follower, project: &str| -> Vec<Value> {
        let list = app.call("workspace.folders", json!({"project_id": project}));
        list.as_array().expect("a list").clone()
    };
    let list = folders(app, &project);
    let listed: Vec<_> = list.iter().map(id).collect();
    assert_eq!(listed, ids, "in the order in which they were made");
    assert_eq!(folders(app, &shed), [Value::Null; 0]);

    // Each of them can be chosen, and none is chosen by itself.
    let own = app.new_session(&project);
    let place = session(&own);
    assert_eq!(app.layout(&place)["drawer"]["folder"], Value::Null);
    let real = |of: &Value| of["path"]["text"].as_str().expect("a path").to_owned();
    let mut refs = Vec::new();
    for folder in &list {
        write(&Path::new(&real(folder)).join("same.txt"), "one\n");
        let chosen = drawer(json!({"folder": folder["id"]}));
        let answer = app.set_drawer(&place, chosen);
        assert_eq!(answer["result"]["drawer"]["folder"], folder["id"]);
        refs.push(app.file_ref(&own, &id(folder), "same.txt"));
    }
    // The same path in two folders is two files.
    assert_ne!(refs[0]["ref"], refs[1]["ref"]);
    let tabs = [
        tab("session", &*own),
        file_tab(&refs[0], false),
        file_tab(&refs[1], false),
    ];
    assert_eq!(app.set(&place, stack(&tabs))["files"], json!(refs));

    // A session can be opened without there being a folder.
    let place = session(&without);
    assert_eq!(app.tabs_in(&place), [format!("session {without}")]);
    let of_other = drawer(json!({"folder": ids[0]}));
    let refused = app.set_drawer(&place, of_other);
    assert_eq!(refused["error"]["code"], "drawer_invalid");
    let refused = app.file_refused(&without, &ids[0], "same.txt");
    assert_eq!(refused, "folder_not_found");
}

/// Whoever adds something here is told which folder it is about, and takes none
/// because it comes first.
#[test]
fn no_folder_is_taken_because_it_is_the_first() {
    let mut seen = 0;
    for (name, code) in sources(Path::new(env!("CARGO_MANIFEST_DIR"))) {
        if !name.starts_with("services/work_layout") {
            continue;
        }
        seen += 1;
        let code = code.split("#[cfg(test)]").next().unwrap_or_default();
        for (place, _) in code.match_indices("workspace") {
            let line_starts = code[..place].rfind('\n').map_or(0, |it| it + 1);
            let line = code[line_starts..].lines().next().unwrap_or_default();
            assert!(!line.contains("LIMIT") && !line.contains(".one("), "{line}");
        }
        for taken in ["LIMIT 1", ".first()", ".next()", "[0]"] {
            assert!(!code.contains(taken), "{name} takes one: {taken}");
        }
        // Every query over these tables is one that gives all of them.
        for (place, _) in code.match_indices("FROM workspace") {
            let before = &code[..place];
            let asked = before.rfind("db.rows(").max(before.rfind("tx.rows("));
            assert!(asked > before.rfind(".one("), "{name}");
        }
    }
    assert!(seen >= 5, "the files have other names now");
}
