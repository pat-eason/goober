//! What the schema itself refuses, whoever asks. All of it is raw SQL on a
//! connection that knows nothing of the store.

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use common::{Canary, World, data_dir, raw, seed};
use goober_store::{Actor, Store};
use rusqlite::Connection;
use tempfile::TempDir;

fn seeded() -> (TempDir, Store, World, Connection) {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    let db = raw(dir.path());
    (dir, store, world, db)
}

#[track_caller]
fn refused(db: &Connection, why: &str, sql: &str) {
    let err = db.execute_batch(sql).expect_err(sql).to_string();
    assert!(err.contains(why), "{sql}\n  said: {err}\n  not: {why}");
}

#[track_caller]
fn accepted(db: &Connection, sql: &str) {
    if let Err(err) = db.execute_batch(sql) {
        panic!("{sql}\n  said: {err}");
    }
}

/// `insert` with one part replaced, which has to be there.
fn with(insert: &str, part: &str, other: &str) -> String {
    assert!(insert.contains(part), "{part} is not in {insert}");
    insert.replacen(part, other, 1)
}

#[test]
fn immutable() {
    let (_dir, store, _world, db) = seeded();
    for sql in [
        "UPDATE events SET kind = 'x'",
        "UPDATE OR REPLACE events SET seq = 1 WHERE seq = 2",
        "DELETE FROM events",
        "DELETE FROM events WHERE seq = 1",
        "REPLACE INTO events SELECT * FROM events WHERE seq = 1",
        "INSERT INTO events (seq, id, ts, actor, kind, entity_type, entity_id, payload, v)
           VALUES (1, 'new', 0, 'user', 'x', 'x', 'x', '{}', 1)",
        "INSERT OR REPLACE INTO events (id, ts, actor, kind, entity_type, entity_id, payload, v)
           SELECT id, 0, 'user', 'x', 'x', 'x', '{}', 1 FROM events WHERE seq = 1",
        "INSERT INTO events (id, ts, actor, kind, entity_type, entity_id, payload, v)
           SELECT id, 0, 'user', 'x', 'x', 'x', '{}', 1 FROM events WHERE seq = 1
           ON CONFLICT DO UPDATE SET kind = 'x'",
    ] {
        refused(&db, "events are append only", sql);
    }
    for sql in [
        "UPDATE content SET body = 'x'",
        "UPDATE content SET kind = 'x'",
        "REPLACE INTO content SELECT id, kind, 'x', created_seq FROM content LIMIT 1",
    ] {
        refused(&db, "content is never changed", sql);
    }
    for sql in [
        "DELETE FROM content",
        "DELETE FROM content WHERE kind = 'message'",
    ] {
        refused(&db, "goober_may_purge", sql);
    }
    // Not even a command can: its queries only read.
    let blocked = store.write(|tx| {
        tx.query("DELETE FROM content RETURNING id", [], |row| {
            row.get::<_, String>(0)
        })
    });
    assert!(blocked.is_err());
    let blocked = store.read(|r| r.query("DELETE FROM content", [], |_| Ok(())));
    assert!(blocked.is_err());
}

#[test]
fn no_secret_columns() {
    let (_dir, _store, _world, db) = seeded();
    let columns: Vec<String> = db
        .prepare(
            "SELECT lower(c.name) FROM sqlite_schema AS m, pragma_table_info(m.name) AS c
             WHERE m.type IN ('table', 'view')",
        )
        .expect("prepares")
        .query_map([], |row| row.get(0))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    assert!(columns.len() > 200, "{} columns", columns.len());
    for name in [
        "api_key",
        "secret",
        "password",
        "access_token",
        "auth_token",
    ] {
        assert!(!columns.iter().any(|column| column == name), "{name}");
    }
}

#[test]
fn db_mode() {
    let dir = data_dir();
    let inner = dir.path().join("new");
    let mode = |path: &Path| {
        let data = std::fs::metadata(path).expect("exists");
        data.permissions().mode() & 0o777
    };
    let files = ["goober.db", "goober.db-wal", "goober.db-shm"];
    let store = Store::open(&inner).expect("opens");
    seed(&store);
    assert_eq!(mode(&inner), 0o700);
    for file in files {
        assert_eq!(mode(&inner.join(file)), 0o600, "{file}");
    }
    store.close().expect("closes");

    // Someone widened it.
    let wide = std::fs::Permissions::from_mode(0o644);
    std::fs::set_permissions(inner.join("goober.db"), wide).expect("sets");
    let store = Store::open(&inner).expect("opens");
    seed_one(&store);
    for file in files {
        assert_eq!(mode(&inner.join(file)), 0o600, "{file}");
    }
}

fn seed_one(store: &Store) {
    store.recover_orphans().expect("writes");
}

/// Every column that holds a copy of text has its id beside it, and is known
/// to the purge. A migration that forgets the second fails here.
#[test]
fn copies_of_text_are_declared() {
    let (_dir, _store, _world, db) = seeded();
    let undeclared: Vec<String> = db
        .prepare(
            "SELECT m.name || '.' || c.name
             FROM sqlite_schema AS m, pragma_table_info(m.name) AS c
             WHERE m.type = 'table'
               AND EXISTS (SELECT 1 FROM pragma_table_info(m.name) AS i
                           WHERE i.name = c.name || '_content_id'
                              OR i.name = replace(c.name, '_digest', '_content_id')
                                 AND c.name LIKE '%_digest')
               AND NOT EXISTS (SELECT 1 FROM content_copy
                               WHERE table_name = m.name AND column_name = c.name)
             ORDER BY 1",
        )
        .expect("prepares")
        .query_map([], |row| row.get(0))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    // A number or a name from the registry, never a copy.
    assert_eq!(undeclared, ["setting.value"]);
    refused(
        &db,
        "CHECK",
        "INSERT INTO setting VALUES ('k', 'text', 'content', 1)",
    );
    refused(
        &db,
        "CHECK",
        "UPDATE workspace SET branch = 'x' WHERE kind = 'folder'",
    );
}

#[test]
fn workspace_constraints() {
    let (_dir, _store, world, db) = seeded();
    // Projects that have no workspace yet.
    for project in ["p1", "p2"] {
        accepted(
            &db,
            &format!(
                "INSERT INTO project
                   (id, channel_id, name_content_id, color, icon, created_seq, updated_seq)
                 VALUES ('{project}', '{}', 'c', 'rose', 'leaf', 1, 1)",
                world.id("channel")
            ),
        );
    }
    let repository = world.id("repository").as_str();
    let worktree = format!(
        "INSERT INTO workspace (id, project_id, kind, repository_id, base_ref_content_id,
           base_commit, branch_content_id, created_by_goober, state, name_content_id,
           path_content_id, path, created_seq, updated_seq)
         VALUES ('w1', 'p1', 'worktree', '{repository}', 'base', 'commit', 'branch', 1,
           'ready', 'name', 'path', '/tmp/one', 1, 1)"
    );
    for part in [
        format!("'{repository}'"),
        "'base'".into(),
        "'commit'".into(),
        "'branch'".into(),
    ] {
        refused(&db, "CHECK", &with(&worktree, &part, "NULL"));
    }
    refused(&db, "CHECK", &with(&worktree, "'worktree'", "'copy'"));
    refused(&db, "CHECK", &with(&worktree, "'ready'", "'gone'"));
    refused(&db, "FOREIGN KEY", &with(&worktree, repository, "nothing"));
    accepted(&db, &worktree);

    let folder = "INSERT INTO workspace (id, project_id, kind, repository_id, created_by_goober,
           state, name_content_id, path_content_id, path, created_seq, updated_seq)
         VALUES ('w2', 'p2', 'folder', NULL, 0, 'ready', 'name', 'path', '/tmp/two', 1, 1)";
    refused(
        &db,
        "CHECK",
        &with(folder, "NULL", &format!("'{repository}'")),
    );
    refused(
        &db,
        "path already claimed",
        &with(folder, "/tmp/two", "/tmp/one"),
    );
    refused(
        &db,
        "path already claimed",
        &with(&with(folder, "/tmp/two", "/tmp/one"), "INSERT", "REPLACE"),
    );
    refused(&db, "UNIQUE", &with(folder, "'p2'", "'p1'"));
    accepted(&db, folder);
    refused(
        &db,
        "path already claimed",
        "UPDATE workspace SET path = '/tmp/one' WHERE id = 'w2'",
    );

    let build = format!(
        "INSERT INTO build_worktree (id, project_id, repository_id, base_ref_content_id,
           base_commit, branch_content_id, created_by_goober, state, name_content_id,
           path_content_id, path, created_seq, updated_seq)
         VALUES ('b1', 'p1', '{repository}', 'base', 'commit', 'branch', 1, 'ready', 'name',
           'path', '/tmp/three', 1, 1)"
    );
    refused(
        &db,
        "path already claimed",
        &with(&build, "/tmp/three", "/tmp/one"),
    );
    accepted(&db, &build);
    refused(
        &db,
        "path already claimed",
        "UPDATE workspace SET path = '/tmp/three' WHERE id = 'w2'",
    );
    // The claims can also be written to directly.
    refused(
        &db,
        "UNIQUE",
        "INSERT INTO path_claim VALUES ('/tmp/three', 'workspace', 'other')",
    );
    // A folder that Goober forgot can be used again.
    accepted(
        &db,
        "UPDATE workspace SET state = 'forgotten' WHERE id = 'w1';
         UPDATE workspace SET path = '/tmp/one' WHERE id = 'w2'",
    );
    refused(
        &db,
        "path already claimed",
        "UPDATE workspace SET state = 'ready' WHERE id = 'w1'",
    );

    let repository = "INSERT INTO repository (id, git_common_dir_content_id, git_common_dir,
           main_path_content_id, name_content_id, created_seq, updated_seq)
         VALUES ('r1', 'dir', '/tmp/repo/.git', 'path', 'name', 1, 1)";
    accepted(&db, repository);
    refused(
        &db,
        "UNIQUE constraint failed: repository.git_common_dir",
        &with(repository, "'r1'", "'r2'"),
    );
}

#[test]
fn review_constraints() {
    let (_dir, _store, world, db) = seeded();
    let workspace = format!("'{}'", world.id("workspace"));
    let build = format!("'{}'", world.id("build worktree"));
    let comment = format!(
        "INSERT INTO review_comment (id, workspace_id, build_worktree_id, state, anchor_status,
           anchor_content_id, quote_content_id, body_content_id, created_seq)
         VALUES ('c1', {workspace}, NULL, 'draft', 'current', 'anchor', 'quote', 'body', 1)"
    );
    refused(&db, "CHECK", &with(&comment, "'draft'", "'open'"));
    refused(&db, "CHECK", &with(&comment, "'current'", "'moved'"));
    refused(&db, "CHECK", &with(&comment, "NULL", &build));
    refused(&db, "CHECK", &with(&comment, &workspace, "NULL"));
    refused(&db, "FOREIGN KEY", &with(&comment, &workspace, "'nothing'"));
    accepted(&db, &comment);

    let send = "INSERT INTO review_send (id, source, target_kind, sent_via, state,
           rendered_content_id, created_seq, sent_seq)
         VALUES ('s1', 'comments', 'coding', 'argv', 'sent', 'text', 1, 2)";
    refused(&db, "CHECK", &with(send, "'coding'", "'email'"));
    refused(&db, "CHECK", &with(send, "'argv'", "'keystrokes'"));
    refused(&db, "CHECK", &with(send, "'sent'", "'lost'"));
    refused(&db, "CHECK", &with(send, "'comments'", "'other'"));
    refused(&db, "CHECK", &with(send, ", 2)", ", NULL)"));
    accepted(&db, send);
    accepted(&db, "INSERT INTO review_send_comment VALUES ('s1', 'c1')");
    refused(
        &db,
        "UNIQUE",
        "INSERT INTO review_send_comment VALUES ('s1', 'c1')",
    );
    // One comment in two sends.
    accepted(
        &db,
        &with(&with(send, "'s1'", "'s2'"), "'sent'", "'queued'"),
    );
    accepted(&db, "INSERT INTO review_send_comment VALUES ('s2', 'c1')");
}

#[test]
fn tasks_confirm_migration() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let (project, other, run) = (id("project"), id("folder project"), id("run"));
    let confirm = |id: &str, project: &str| {
        format!(
            "INSERT INTO task_confirmation VALUES ('{id}', {project}, 'confirmed', NULL, 1, 1, NULL)"
        )
    };
    accepted(&db, &confirm("c", &project));
    accepted(&db, &confirm("o", &other));
    let item = |of: &str, task: &str, revision: u32, place: u32| {
        format!("INSERT INTO task_confirmation_item VALUES ('{of}', {task}, {revision}, {place})")
    };
    let (first, later) = (id("task"), id("later task"));
    refused(
        &db,
        "a confirmation has tasks of its project",
        &item("o", &first, 1, 1),
    );
    refused(&db, "FOREIGN KEY", &item("c", &first, 9, 1));
    refused(&db, "CHECK", &item("c", &first, 1, 0));
    accepted(&db, &item("c", &first, 1, 1));
    refused(&db, "UNIQUE", &item("c", &later, 1, 1));
    accepted(&db, &item("c", &later, 1, 2));
    let left_out = |of: &str, task: &str| {
        format!("INSERT INTO task_confirmation_left_out VALUES ('{of}', {task}, 1)")
    };
    let why = "a confirmation leaves out other tasks of its project";
    refused(&db, why, &left_out("c", &first));
    refused(&db, why, &left_out("o", &first));
    let after =
        |after: &str| format!("INSERT INTO task_confirmation_after VALUES ('c', {later}, {after})");
    refused(&db, "FOREIGN KEY", &after(&id("suggestion")));
    accepted(&db, &after(&first));
    for table in [
        "item SET revision",
        "after SET task_id",
        "left_out SET revision",
    ] {
        let sql = format!("UPDATE task_confirmation_{table} = 1");
        refused(&db, "what was confirmed never changes", &sql);
    }

    // A run has one kickoff, and that has a confirmation that is used, or none.
    let kickoff = |run: &str, confirmation: &str, skipped: u8| {
        format!(
            "INSERT INTO task_kickoff VALUES ({run}, {confirmation}, {skipped}, 1, 0, 0, NULL, 1,
               NULL, NULL, NULL)"
        )
    };
    let another = format!(
        "INSERT INTO coding_run (id, project_id, tool, cwd_content_id, state, created_seq,
           updated_seq) VALUES ('r', {project}, 'x', 'text', 'starting', 1, 1)"
    );
    accepted(&db, &another);
    let why = "a run starts with a confirmation of its project";
    refused(&db, why, &kickoff("'r'", "'c'", 0));
    let set = |id: &str, set: &str| format!("UPDATE task_confirmation SET {set} WHERE id = '{id}'");
    refused(&db, "CHECK", &set("c", "state = 'void'"));
    accepted(&db, &set("c", "state = 'used'"));
    accepted(&db, &set("o", "state = 'used'"));
    refused(&db, why, &kickoff("'r'", "'o'", 0));
    refused(&db, "CHECK", &kickoff("'r'", "'c'", 1));
    refused(&db, "CHECK", &kickoff("'r'", "NULL", 0));
    refused(&db, "UNIQUE", &kickoff(&run, "NULL", 1));
    refused(&db, "UNIQUE", &kickoff("'r'", &id("confirmation"), 0));
    accepted(&db, &kickoff("'r'", "'c'", 0));
    refused(&db, "FOREIGN KEY", "DELETE FROM coding_run WHERE id = 'r'");
    accepted(
        &db,
        "UPDATE task_kickoff SET started_seq = 5 WHERE coding_run_id = 'r'",
    );
    refused(
        &db,
        "a run is started once",
        "UPDATE task_kickoff SET started_seq = 6",
    );
    // Used once, and never again after that.
    for again in ["state = 'confirmed'", "state = 'used'"] {
        refused(&db, "a confirmation is used once", &set("c", again));
    }
    accepted(&db, &set("c", "state = 'void', void_code = 'x'"));
    for again in ["'confirmed'", "'used'"] {
        let again = format!("state = {again}, void_code = NULL");
        refused(&db, "a confirmation is used once", &set("c", &again));
    }
}

/// A run can have been given a plan document of its project, in a version that there
/// is, and that never changes afterwards.
#[test]
fn kickoff_document_schema() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let document = id("document");
    for (run, project) in [("r", id("project")), ("o", id("folder project"))] {
        let run = format!(
            "INSERT INTO coding_run (id, project_id, tool, cwd_content_id, state, created_seq,
               updated_seq) VALUES ('{run}', {project}, 'x', 'text', 'starting', 1, 1)"
        );
        accepted(&db, &run);
    }
    let kickoff = |run: &str, of: &str| {
        format!("INSERT INTO task_kickoff VALUES ('{run}', NULL, 1, 5, 0, 0, NULL, 1, {of}, NULL)")
    };
    let why = "a run is given a version of a document of its project";
    refused(&db, why, &kickoff("o", &format!("{document}, 3")));
    refused(&db, why, &kickoff("r", &format!("{document}, 4")));
    refused(&db, why, &kickoff("r", &format!("{document}, NULL")));
    refused(&db, why, &kickoff("r", "'nothing', 1"));
    refused(&db, "CHECK", &kickoff("r", "NULL, 3"));
    accepted(&db, &kickoff("r", &format!("{document}, 3")));
    accepted(&db, &kickoff("o", "NULL, NULL"));
    let given = format!("document_id = {document}, document_version = 1");
    for (run, set) in [
        ("r", "document_version = 2"),
        ("r", "document_id = NULL, document_version = NULL"),
        ("o", given.as_str()),
    ] {
        let sql = format!("UPDATE task_kickoff SET {set} WHERE coding_run_id = '{run}'");
        refused(&db, "what a run was given never changes", &sql);
    }
    accepted(
        &db,
        "UPDATE task_kickoff SET started_seq = 5 WHERE coding_run_id = 'r'",
    );
}

/// A run can be given plans after its start, each with a send of its own. Whose plan it
/// is and who gets it never change, and what is in it goes with it.
#[test]
fn handoff_send_schema() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let (project, other, session) = (id("project"), id("folder project"), id("session"));
    for sql in [
        format!(
            "INSERT INTO session (id, project_id, kind, created_seq, updated_seq)
             VALUES ('second', {project}, 'chat', 1, 1), ('foreign', {other}, 'chat', 1, 1)"
        ),
        // One that no session has, and one of the other project.
        format!(
            "INSERT INTO coding_run (id, project_id, tool, cwd_content_id, state, created_seq,
               updated_seq) VALUES ('r', {project}, 'x', 'text', 'idle', 1, 1),
               ('o', {other}, 'x', 'text', 'idle', 1, 1)"
        ),
        format!(
            "INSERT INTO task_confirmation VALUES
               ('c', {project}, 'confirmed', NULL, 1, 1, {session}),
               ('d', {project}, 'confirmed', NULL, 1, 1, {session})"
        ),
        "UPDATE task_confirmation SET state = 'used' WHERE id IN ('c', 'd')".to_owned(),
    ] {
        accepted(&db, &sql);
    }

    let send = |id: &str, run: &str, session: &str, thread: &str| {
        format!(
            "INSERT INTO review_send (id, source, target_kind, sent_via, run_id, state,
               rendered_content_id, created_seq, plan_session_id, plan_thread_id)
             VALUES ('{id}', 'handoff', 'coding', 'argv', {run}, 'queued', 'text', 1, {session},
               {thread})"
        )
    };
    let why = "a plan goes to a run of its project";
    let thread = id("thread");
    refused(&db, why, &send("s", "'o'", &session, "NULL"));
    refused(&db, why, &send("s", "'r'", "'foreign'", "NULL"));
    refused(&db, why, &send("s", "'r'", "'second'", &thread));
    refused(&db, why, &send("s", "NULL", &session, "NULL"));
    accepted(&db, &send("s", "'r'", &session, &thread));
    accepted(&db, &send("t", "'r'", &session, "NULL"));
    // Comments are of no plan.
    let of_comments = send("u", "'r'", &session, "NULL").replace("'handoff'", "'comments'");
    refused(&db, "CHECK", &of_comments);
    for set in [
        "run_id = NULL",
        "run_id = 'o'",
        "plan_session_id = 'second'",
        "plan_thread_id = NULL",
        "source = 'note'",
    ] {
        let sql = format!("UPDATE review_send SET {set} WHERE id = 's'");
        refused(&db, "a plan is sent to one run", &sql);
    }

    let kickoff = |run: &str, confirmation: &str, send: &str| {
        let skipped = i32::from(confirmation == "NULL");
        format!(
            "INSERT INTO task_kickoff VALUES ('{run}', {confirmation}, {skipped}, 5, 0, 1, NULL, 1,
               NULL, NULL, {send})"
        )
    };
    let task = |send: &str| {
        let task = id("task");
        format!("INSERT INTO task_asked VALUES ('r', {task}, 1, 1, NULL, {send})")
    };
    let decision = |send: &str| {
        let decision = id("decision");
        format!(
            "INSERT INTO decision_asked VALUES ('r', {decision}, 1, 'open', NULL, 1, 1, {send})"
        )
    };
    let why = "a plan is sent to the run that gets it";
    refused(&db, why, &kickoff("o", "NULL", "'s'"));
    refused(&db, why, &kickoff("r", "NULL", &id("send")));
    refused(&db, why, &task("'s'"));
    refused(&db, why, &decision("'s'"));
    // The session of the plan counts here, and not that of the run, which has none.
    let of_session = "a run starts with a confirmation of its session";
    refused(&db, of_session, &kickoff("r", "'c'", "NULL"));
    accepted(&db, &kickoff("r", "'c'", "'s'"));
    refused(&db, "UNIQUE", &kickoff("r", "NULL", "'s'"));
    refused(&db, "UNIQUE", &kickoff("r", "'c'", "'t'"));
    accepted(&db, &kickoff("r", "'d'", "'t'"));
    // And what it was started with, once.
    accepted(&db, &kickoff("r", "NULL", "NULL"));
    refused(&db, "UNIQUE", &kickoff("r", "NULL", "NULL"));
    refused(
        &db,
        "a run is started once",
        "UPDATE task_kickoff SET send_id = NULL WHERE send_id = 't'",
    );
    // The same task and the same decision in each of the three.
    for send in ["NULL", "'s'", "'t'"] {
        for given in [task(send), decision(send)] {
            accepted(&db, &given);
            refused(&db, "UNIQUE", &given);
        }
    }
    refused(&db, "FOREIGN KEY", "DELETE FROM review_send WHERE id = 's'");
}

/// Whose plan a task is in can change, and only within its project. Whose plan
/// was confirmed never changes, and what is in it is of that plan.
#[test]
fn plan_session_schema() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let (project, other, session) = (id("project"), id("folder project"), id("session"));
    let session_of = |id: &str, project: &str| {
        format!(
            "INSERT INTO session (id, project_id, kind, created_seq, updated_seq)
             VALUES ('{id}', {project}, 'chat', 1, 1)"
        )
    };
    accepted(&db, &session_of("second", &project));
    accepted(&db, &session_of("foreign", &other));

    let set = |set: &str| format!("UPDATE task SET {set} WHERE id = {}", id("task"));
    let why = "a task is in a plan of its project";
    refused(&db, why, &set("plan_session_id = 'foreign'"));
    refused(&db, why, &set("plan_session_id = 'nothing'"));
    accepted(&db, &set("plan_session_id = 'second'"));
    accepted(&db, &set("plan_session_id = NULL"));
    // Not where it came from, however often it is moved.
    let suggestion = format!(
        "UPDATE task SET session_id = 'second' WHERE id = {}",
        id("suggestion")
    );
    refused(&db, "where a task came from never changes", &suggestion);
    let task = |id: &str, plan: &str| {
        format!(
            "BEGIN; INSERT INTO task (id, project_id, number, state, added_by, position,
               current_revision, accepted_seq, created_seq, updated_seq, plan_session_id)
             VALUES ('{id}', {project}, 90, 'open', 'user', 90, 1, 1, 1, 1, {plan});
             INSERT INTO task_version (id, task_id, revision, title_content_id, source_kind,
               created_seq) VALUES ('v-{id}', '{id}', 1, 'text', 'user', 1); COMMIT"
        )
    };
    refused(&db, why, &task("n", "'foreign'"));
    db.execute_batch("ROLLBACK").expect("goes back");
    accepted(&db, &task("n", &session));

    let confirm = |id: &str, session: &str| {
        format!(
            "INSERT INTO task_confirmation VALUES ('{id}', {project}, 'confirmed', NULL, 1, 1, {session})"
        )
    };
    let why = "a confirmation is of a session of its project";
    refused(&db, why, &confirm("c", "'foreign'"));
    accepted(&db, &confirm("c", &session));
    let change = |set: &str| format!("UPDATE task_confirmation SET {set} WHERE id = 'c'");
    for other in ["'second'", "NULL"] {
        let set = format!("session_id = {other}, state = 'used'");
        refused(&db, "a confirmation is of one session", &change(&set));
    }
    let of = |table: &str, task: &str, more: &str| {
        format!("INSERT INTO task_confirmation_{table} VALUES ('c', {task}, 1{more})")
    };
    let why = "a confirmation has tasks of one plan";
    let later = id("later task");
    refused(&db, why, &of("item", &later, ", 1"));
    refused(&db, why, &of("left_out", &later, ""));
    accepted(&db, &of("item", "'n'", ", 1"));

    // It starts a run of its session, and no other.
    let run = |id: &str, session: &str| {
        format!(
            "INSERT INTO coding_run (id, project_id, session_id, tool, cwd_content_id, state,
               created_seq, updated_seq) VALUES ('{id}', {project}, {session}, 'x', 'text',
               'starting', 1, 1)"
        )
    };
    accepted(&db, &run("of-second", "'second'"));
    accepted(&db, &run("of-none", "NULL"));
    accepted(&db, &run("of-it", &session));
    accepted(&db, &change("state = 'used'"));
    let kickoff = |run: &str| {
        format!(
            "INSERT INTO task_kickoff VALUES ('{run}', 'c', 0, 1, 0, 0, NULL, 1, NULL, NULL, NULL)"
        )
    };
    let why = "a run starts with a confirmation of its session";
    refused(&db, why, &kickoff("of-second"));
    refused(&db, why, &kickoff("of-none"));
    accepted(&db, &kickoff("of-it"));

    // One from before there were plans can still be made void, and be made again
    // by a rebuild with whatever it had.
    accepted(&db, &confirm("old", "NULL"));
    accepted(&db, &of("item", &later, ", 1").replace("'c'", "'old'"));
    accepted(
        &db,
        "UPDATE task_confirmation SET state = 'void', void_code = 'engine_restarted' WHERE id = 'old'",
    );
}

#[test]
fn tasks_schema() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let (project, other) = (id("project"), id("folder project"));
    let (session, sage, reply) = (id("session"), id("sage"), id("reply"));
    // A task and its first version, in one go as the store does it.
    let version = format!(
        "INSERT INTO task_version (id, task_id, revision, title_content_id, source_kind, agent_id,
           source_message_id, session_id, created_seq)
         VALUES ('v-' || 'n', 'n', 1, 'text', 'message', {sage}, {reply}, {session}, 1)"
    );
    let task = format!(
        "BEGIN; INSERT INTO task (id, project_id, number, session_id, state, added_by, agent_id,
           position, current_revision, suggestion_kind, replaces_task_id, replaces_revision,
           accepted_seq, done_seq, created_seq, updated_seq)
         VALUES ('n', {project}, 9, {session}, 'suggested', 'agent', {sage}, 9, 1, 'add', NULL,
           NULL, NULL, NULL, 1, 1);
         {version}; COMMIT"
    );
    let refused = |why: &str, sql: &str| {
        refused(&db, why, sql);
        if !db.is_autocommit() {
            db.execute_batch("ROLLBACK").expect("goes back");
        }
    };
    let last = "NULL, 1, 1)";
    for (part, wrong) in [
        ("'suggested'", "'waiting'"),
        ("'agent'", "'mcp'"),
        ("'add'", "'move'"),
        ("'add'", "NULL"),
        ("9, {session}", "0, {session}"),
        // A suggestion is not on the list, and nothing is on it without a yes.
        ("'suggested'", "'open'"),
        ("'suggested'", "'asked'"),
        ("NULL, NULL, 1, 1)", "5, NULL, 1, 1)"),
        (last, "5, 1, 1)"),
        // To change a task, it has to say which one and in which version.
        ("'add'", "'replace'"),
        ("'add'", "'drop'"),
    ] {
        let part = part.replace("{session}", &session);
        let wrong = wrong.replace("{session}", &session);
        refused("CHECK", &with(&task, &part, &wrong));
    }
    let later = id("later task");
    let names = |revision: &str| {
        let sql = with(
            &task,
            "'add', NULL,\n           NULL",
            &format!("'replace', {later}, {revision}"),
        );
        with(&sql, "'agent'", "'draft'")
    };
    refused("CHECK", &names("NULL"));
    // An agent in a conversation has not been shown the list.
    refused("CHECK", &with(&names("1"), "'draft'", "'agent'"));
    refused(
        "a task replaces one of its project",
        &names("1")
            .replace(&project, &other)
            .replacen(&session, "NULL", 1),
    );
    refused(
        "a task comes from a session of its project",
        &with(&task, &project, &other),
    );
    refused("UNIQUE", &with(&task, " 9, ", " 1, "));
    refused("FOREIGN KEY", &with(&task, &version, ""));
    for (part, wrong) in [
        ("'message'", "NULL"),
        ("'message'", "'web'"),
        ("'message'", "'user'"),
        ("'message'", "'draft'"),
        (&*reply, "NULL"),
        ("1, 'text'", "0, 'text'"),
    ] {
        let why = if wrong == "NULL" && part == "'message'" {
            "NOT NULL"
        } else {
            "CHECK"
        };
        refused(why, &with(&task, &version, &with(&version, part, wrong)));
    }
    accepted(&db, &task);
    accepted(
        &db,
        &names("1").replace("'n'", "'m'").replace(" 9, ", " 10, "),
    );

    let set = |what: &str| format!("UPDATE task SET {what} WHERE id = 'n'");
    for fixed in [
        "number = 12",
        "added_by = 'draft'",
        "thread_id = 'x'",
        "suggestion_kind = 'drop'",
    ] {
        refused("where a task came from never changes", &set(fixed));
    }
    refused("CHECK", &set("state = 'open'"));
    refused("CHECK", &set("state = 'done', accepted_seq = 5"));
    accepted(
        &db,
        &set("state = 'open', accepted_seq = 5, set_aside_seq = 6"),
    );
    refused("CHECK", &set("state = 'asked'"));
    accepted(
        &db,
        &set("state = 'done', set_aside_seq = NULL, done_seq = 7"),
    );
    // What replaces a task is never one.
    refused(
        "CHECK",
        "UPDATE task SET state = 'open', accepted_seq = 5 WHERE id = 'm'",
    );
    refused(
        "a version of a task is never changed",
        "UPDATE task_version SET title_content_id = 'x'",
    );

    let after = |one: &str, two: &str| format!("INSERT INTO task_dep VALUES ({one}, {two})");
    let first = id("task");
    refused("tasks in a circle", &after("'n'", "'n'"));
    accepted(&db, &after("'n'", &later));
    // The later task comes after the first one already.
    refused("tasks in a circle", &after(&first, &later));
    refused("tasks in a circle", &after(&first, "'n'"));
    refused("FOREIGN KEY", "DELETE FROM task WHERE id = 'n'");
    let elsewhere = with(&task, &project, &other).replace("'n'", "'o'");
    accepted(&db, &elsewhere.replacen(&session, "NULL", 1));
    refused("tasks of two projects", &after("'o'", "'n'"));
    refused(
        "remove it and add another",
        "UPDATE task_dep SET task_id = 'o'",
    );

    let asked = |task: &str, revision: u32| {
        format!(
            "INSERT INTO task_asked VALUES ({}, {task}, {revision}, 1, NULL, NULL)",
            id("run")
        )
    };
    refused("a run is asked for tasks of its project", &asked("'o'", 1));
    refused("FOREIGN KEY", &asked(&later, 2));
    refused("UNIQUE", &asked(&first, 1));
    accepted(&db, &asked(&later, 1));
    refused(
        "what a run was asked never changes",
        "UPDATE task_asked SET revision = 1",
    );
    refused(
        "CHECK",
        &format!("UPDATE project SET tasks_suggest = 2 WHERE id = {project}"),
    );
}

/// A decision with everything it says, in one go as the store writes it. Each
/// test replaces a part of it.
struct NewDecision {
    decision: String,
    version: String,
    options: Vec<String>,
}

impl NewDecision {
    fn sql(&self) -> String {
        format!(
            "BEGIN; {}; {}; {}; COMMIT",
            self.decision,
            self.version,
            self.options.join("; ")
        )
    }
}

#[test]
fn decisions_schema() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let (project, other) = (id("project"), id("folder project"));
    let (session, thread) = (id("session"), id("thread"));
    let (sage, moss, reply) = (id("sage"), id("moss"), id("reply"));
    let option = |position: u32| {
        format!(
            "INSERT INTO decision_option (id, decision_id, revision, position, text_content_id,
               written_by, agent_id, named_agent_id, source_message_id, created_seq)
             VALUES ('n-{position}', 'n', 1, {position}, 'text', 'agent', {sage}, NULL, {reply}, 1)"
        )
    };
    let new = |answers: &[u32]| {
        NewDecision {
        decision: format!(
            "INSERT INTO decision (id, project_id, number, session_id, thread_id, plan_session_id,
               state, raised_by, agent_id, source_message_id, current_revision,
               decided_position, decided_seq, set_aside_seq, created_seq, updated_seq)
             VALUES ('n', {project}, 9, {session}, NULL, {session}, 'open', 'agent', {sage}, {reply},
               1, NULL, NULL, NULL, 1, 1)"
        ),
        version: format!(
            "INSERT INTO decision_version (id, decision_id, revision, question_content_id,
               recommended_position, why_content_id, written_by, agent_id, source_message_id,
               created_seq)
             VALUES ('v', 'n', 1, 'question', 2, 'why', 'agent', {sage}, {reply}, 1)"
        ),
        options: answers.iter().map(|at| option(*at)).collect(),
    }
    };
    let refused = |why: &str, sql: &str| {
        refused(&db, why, sql);
        if !db.is_autocommit() {
            db.execute_batch("ROLLBACK").expect("goes back");
        }
    };

    // Two to four answers and one that the user wrote, counted from one. That
    // nobody else brings a fifth is for the engine to say.
    refused("FOREIGN KEY", &new(&[]).sql());
    refused("FOREIGN KEY", &new(&[1]).sql());
    refused("CHECK", &new(&[1, 2, 3, 4, 5, 6]).sql());
    refused("CHECK", &new(&[0, 1, 2]).sql());
    refused("answers are counted without a gap", &new(&[1, 3]).sql());
    refused("answers are counted without a gap", &new(&[2, 1]).sql());
    refused("UNIQUE", &new(&[1, 2, 2]).sql());

    // What the decision itself can be.
    let decision = |part: &str, wrong: &str| {
        let mut new = new(&[1, 2]);
        new.decision = with(&new.decision, part, wrong);
        new.sql()
    };
    let raised = format!("'agent', {sage}, {reply}");
    for (part, wrong) in [
        ("'open'", "'waiting'"),
        ("'open'", "'suggested'"),
        (", 9, ", ", 0, "),
        (raised.as_str(), "'mcp', NULL, NULL"),
        (raised.as_str(), "'agent', NULL, NULL"),
        (raised.as_str(), &format!("'user', {sage}, NULL")),
        (raised.as_str(), &format!("'user', NULL, {reply}")),
        (raised.as_str(), &format!("'agent', {sage}, NULL")),
        // It is decided when there is an answer, and only then.
        ("NULL, NULL, NULL, 1, 1)", "1, 5, NULL, 1, 1)"),
        ("NULL, NULL, NULL, 1, 1)", "NULL, NULL, 5, 1, 1)"),
        ("'open'", "'decided'"),
    ] {
        refused("CHECK", &decision(part, wrong));
    }
    let decided = |position: u32| {
        let sql = decision(
            "NULL, NULL, NULL, 1, 1)",
            &format!("{position}, 5, NULL, 1, 1)"),
        );
        with(&sql, "'open'", "'decided'")
    };
    refused("FOREIGN KEY", &decided(3));
    refused("FOREIGN KEY", &decided(0));
    refused(
        "FOREIGN KEY",
        &decision("\n               1, NULL", "\n 2, NULL"),
    );
    refused("UNIQUE", &decision(", 9, ", ", 1, "));
    refused(
        "a decision comes from a session of its project",
        &decision(&project, &other),
    );
    refused(
        "a decision is in a plan of its project",
        &with(&decision(&project, &other), &session, "NULL"),
    );
    let in_no_thread_of_it = "INSERT INTO session (id, project_id, kind, created_seq, updated_seq)
         VALUES ('s2', ";
    accepted(
        &db,
        &format!("{in_no_thread_of_it}{project}, 'chat', 1, 1)"),
    );
    refused(
        "a decision comes from a thread of its session",
        &decision(&format!("{session}, NULL"), &format!("'s2', {thread}")),
    );

    // What it says.
    let version = |part: &str, wrong: &str| {
        let mut new = new(&[1, 2]);
        new.version = with(&new.version, part, wrong);
        new.sql()
    };
    refused("FOREIGN KEY", &version("2, 'why'", "3, 'why'"));
    refused("FOREIGN KEY", &version("2, 'why'", "0, 'why'"));
    refused("CHECK", &version("2, 'why'", "NULL, 'why'"));
    refused("CHECK", &version("'agent'", "'somebody'"));
    refused("CHECK", &version("'agent'", "'user'"));
    refused("NOT NULL", &version("'question'", "NULL"));
    let mut one_is_enough = new(&[1]);
    let sql = with(
        &one_is_enough.version,
        "created_seq)",
        "created_seq, second_position)",
    );
    one_is_enough.version = with(&sql, &format!("{reply}, 1)"), &format!("{reply}, 1, 1)"));
    refused("CHECK", &one_is_enough.sql());
    let answer = |part: &str, wrong: &str| {
        let mut new = new(&[1, 2]);
        new.options[1] = with(&new.options[1], part, wrong);
        new.sql()
    };
    refused("CHECK", &answer("'agent'", "'somebody'"));
    refused("CHECK", &answer("'agent'", "'user'"));
    refused("NOT NULL", &answer("'text'", "NULL"));
    // Only an agent says whose idea it was, and never that it was its own.
    let own = format!("{sage}, {sage}");
    let named = format!("{sage}, NULL");
    refused("CHECK", &answer(&named, &own));
    let by_user = format!("'user', NULL, {moss}");
    refused("CHECK", &answer(&format!("'agent', {named}"), &by_user));

    let mut good = new(&[1, 2, 3, 4]);
    good.options[1] = with(&good.options[1], &named, &format!("{sage}, {moss}"));
    accepted(&db, &good.sql());

    let set = |what: &str| format!("UPDATE decision SET {what} WHERE id = 'n'");
    for fixed in [
        "number = 12",
        "raised_by = 'user'",
        "thread_id = 'x'",
        "source_message_id = NULL",
        "project_id = 'x'",
    ] {
        refused("where a decision came from never changes", &set(fixed));
    }
    refused(
        "FOREIGN KEY",
        &set("state = 'decided', decided_position = 5, decided_seq = 5"),
    );
    refused("FOREIGN KEY", &set("current_revision = 2"));
    refused("CHECK", &set("set_aside_seq = 5"));
    accepted(
        &db,
        &set("state = 'decided', decided_position = 4, decided_seq = 5"),
    );
    refused("CHECK", &set("state = 'open'"));
    accepted(&db, &set("set_aside_seq = 6"));
    accepted(&db, &set("plan_session_id = NULL"));
    accepted(&db, &set("plan_session_id = 's2'"));
    let elsewhere = format!(
        "INSERT INTO session (id, project_id, kind, created_seq, updated_seq)
         VALUES ('s3', {other}, 'chat', 1, 1)"
    );
    accepted(&db, &elsewhere);
    refused(
        "a decision is in a plan of its project",
        &set("plan_session_id = 's3'"),
    );
    refused(
        "a version of a decision is never changed",
        "UPDATE decision_version SET question_content_id = 'x'",
    );
    refused(
        "an answer is never changed",
        "UPDATE decision_option SET text_content_id = 'x'",
    );

    // What an agent's message had at its end.
    let block = format!("INSERT INTO decision_block VALUES ({reply}, 'raised', 'n', 1)");
    refused("UNIQUE", &block);
    let block = with(&block, &reply, &id("broken reply"));
    refused("CHECK", &with(&block, "'raised'", "'cut'"));
    refused("CHECK", &with(&block, "'raised'", "'unreadable'"));
    refused("CHECK", &with(&block, "'n'", "NULL"));
    accepted(&db, &block);
    refused(
        "a message is read once",
        "UPDATE decision_block SET outcome = 'repeated'",
    );

    // What the agents were told, and only in a message of Goober's.
    let message = |author: &str, agent: &str| {
        format!(
            "INSERT INTO message (id, session_id, kind, author, agent_id, body_content_id, state,
               created_seq, placed_seq)
             VALUES ('m', {session}, 'decision', '{author}', {agent}, 'text', 'complete', 1, 1)"
        )
    };
    for (author, agent) in [("user", "NULL"), ("agent", &sage), ("assistant", "NULL")] {
        refused("CHECK", &message(author, agent));
    }
    accepted(&db, &message("system", "NULL"));
    let told = "INSERT INTO decision_told VALUES ('m', 'n', 1, 'decided', 4, 1, 1)";
    refused("CHECK", &with(told, "'decided'", "'reopened'"));
    refused("CHECK", &with(told, "'decided'", "'said'"));
    refused("CHECK", &with(told, "4, 1, 1", "NULL, 1, 1"));
    refused("CHECK", &with(told, "4, 1, 1", "4, 0, 1"));
    refused("FOREIGN KEY", &with(told, "4, 1, 1", "5, 1, 1"));
    refused(
        "only a message of the kind decision tells of one",
        &with(told, "'m'", &reply),
    );
    accepted(&db, told);
    refused(
        "what the agents were told never changes",
        "UPDATE decision_told SET revision = 2",
    );

    let asked = format!(
        "INSERT INTO decision_asked VALUES ({}, 'n', 1, 'open', NULL, 1, 3, NULL)",
        id("run")
    );
    refused("CHECK", &with(&asked, "1, 3,", "1, 0,"));
    refused("CHECK", &with(&asked, "'open'", "'decided'"));
    refused("CHECK", &with(&asked, "'open'", "'dropped'"));
    refused("CHECK", &with(&asked, "NULL", "1"));
    refused("FOREIGN KEY", &with(&asked, "'n', 1", "'n', 2"));
    accepted(&db, &asked);
    refused("UNIQUE", &asked);
    refused(
        "what a run was given never changes",
        "UPDATE decision_asked SET state_then = 'decided', position = 1",
    );
    let mut elsewhere = new(&[1, 2]);
    elsewhere.decision = with(&elsewhere.decision, &project, &other)
        .replace(&session, "NULL")
        .replace(&raised, "'user', NULL, NULL");
    let elsewhere = elsewhere.sql();
    let elsewhere = elsewhere.replace("'n", "'o").replace("'v'", "'w'");
    accepted(&db, &elsewhere);
    refused(
        "a run is given decisions of its project",
        &with(&asked, "'n'", "'o'"),
    );
    refused(
        "CHECK",
        &format!("UPDATE project SET decisions_suggest = 2 WHERE id = {project}"),
    );
}

/// A document with its first version, in one go as the store writes it. Each test
/// replaces a part of it.
struct NewDocument {
    document: String,
    version: String,
    runs: String,
}

impl NewDocument {
    fn sql(&self) -> String {
        format!(
            "BEGIN; {}; {}; {}; COMMIT",
            self.document, self.version, self.runs
        )
    }
}

#[test]
fn plan_documents_schema() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let (project, other) = (id("project"), id("folder project"));
    let (session, sage, reply) = (id("session"), id("sage"), id("reply"));
    let version = |number: u32, writer: &str| {
        format!(
            "INSERT INTO plan_document_version (id, document_id, version, title_content_id,
               body_content_id, written_by, agent_id, pairing_id, source_message_id, burst_id,
               mark_outside, restored_from, proposal_id, created_seq)
             VALUES ('v{number}', 'n', {number}, 'title', 'body', {writer}, 1)"
        )
    };
    let agent = format!("'agent', {sage}, NULL, {reply}, NULL, 0, NULL, NULL");
    let run = |version: u32, from: u32, lines: u32, written_in: u32| {
        format!(
            "INSERT INTO plan_document_run VALUES ('n', {version}, {from}, {lines}, {written_in})"
        )
    };
    let new = || NewDocument {
        document: format!(
            "INSERT INTO plan_document (id, project_id, plan_session_id, state, current_version,
               created_seq, updated_seq) VALUES ('n', {project}, {session}, 'active', 1, 1, 1)"
        ),
        version: version(1, &agent),
        runs: format!("{}; {}", run(1, 1, 2, 1), run(1, 3, 1, 1)),
    };
    let refused = |why: &str, sql: &str| {
        refused(&db, why, sql);
        if !db.is_autocommit() {
            db.execute_batch("ROLLBACK").expect("goes back");
        }
    };

    // What the document itself can be.
    let document = |part: &str, wrong: &str| {
        let mut new = new();
        new.document = with(&new.document, part, wrong);
        new.sql()
    };
    refused("CHECK", &document("'active'", "'waiting'"));
    refused("FOREIGN KEY", &document("'active', 1", "'active', 2"));
    let elsewhere = "a document is in a plan of its project";
    refused(elsewhere, &document(&project, &other));
    refused(elsewhere, &document(&session, "'nowhere'"));

    // Who can have written a version. A tool that is connected begins a document
    // and changes none, and Goober says so of what it writes.
    let by = |number: u32, writer: &str| {
        let mut new = new();
        new.version = with(&new.version, &agent, writer);
        match number {
            1 => new.sql(),
            _ => version(number, writer),
        }
    };
    for writer in [
        "'system', NULL, NULL, NULL, NULL, 0, NULL, NULL".to_owned(),
        format!("'agent', NULL, NULL, {reply}, NULL, 0, NULL, NULL"),
        format!("'agent', {sage}, NULL, NULL, NULL, 0, NULL, NULL"),
        format!("'user', {sage}, NULL, NULL, NULL, 0, NULL, NULL"),
        format!("'user', NULL, NULL, {reply}, NULL, 0, NULL, NULL"),
        format!("'assistant', {sage}, NULL, NULL, NULL, 0, NULL, NULL"),
        "'outside', NULL, NULL, NULL, NULL, 0, NULL, NULL".to_owned(),
        format!("'outside', NULL, NULL, {reply}, NULL, 1, NULL, NULL"),
        "'user', NULL, NULL, NULL, NULL, 2, NULL, NULL".to_owned(),
        "'user', NULL, NULL, NULL, NULL, 0, 1, NULL".to_owned(),
        format!("'agent', {sage}, NULL, {reply}, NULL, 0, NULL, 'p'"),
    ] {
        refused("CHECK", &by(1, &writer));
    }
    for fine in [
        "'outside', NULL, NULL, NULL, NULL, 1, NULL, NULL",
        "'assistant', NULL, NULL, NULL, NULL, 0, NULL, NULL",
        "'user', NULL, NULL, NULL, NULL, 0, NULL, NULL",
    ] {
        accepted(&db, &with(&by(1, fine), "COMMIT", "ROLLBACK"));
    }

    // Each line has one writer, and none is left out in between.
    let runs = |runs: &str| {
        let mut new = new();
        new.runs = runs.to_owned();
        new.sql()
    };
    let line = "each line has one writer";
    refused(line, &runs(&run(1, 2, 1, 1)));
    refused(
        line,
        &runs(&format!("{}; {}", run(1, 1, 2, 1), run(1, 2, 1, 1))),
    );
    refused(
        line,
        &runs(&format!("{}; {}", run(1, 1, 2, 1), run(1, 4, 1, 1))),
    );
    refused("CHECK", &runs(&run(1, 1, 0, 1)));
    refused("CHECK", &runs(&run(1, 1, 1, 2)));
    refused("FOREIGN KEY", &runs(&run(2, 1, 1, 1)));
    accepted(&db, &new().sql());

    // The next versions.
    let user = "'user', NULL, NULL, NULL, NULL, 0, NULL, NULL";
    refused("versions are counted without a gap", &version(3, user));
    refused("UNIQUE", &with(&version(1, user), "'v1'", "'v0'"));
    let outside = "'outside', NULL, NULL, NULL, NULL, 1, NULL, NULL";
    refused("CHECK", &version(2, outside));
    refused(
        "CHECK",
        &version(2, &with(&agent, "0, NULL, NULL", "0, 1, NULL")),
    );
    refused("CHECK", &version(2, &with(user, "0, NULL", "0, 2")));
    refused(
        "CHECK",
        &version(2, &with(user, "0, NULL, NULL", "0, NULL, 'p'")),
    );
    let taken = with(outside, "1, NULL, NULL", "1, NULL, 'p'");
    refused("FOREIGN KEY", &version(2, &taken));
    accepted(&db, &version(2, user));
    accepted(&db, &version(3, &with(user, "0, NULL", "0, 1")));

    // A change that waits.
    let proposal = |id: &str, writer: &str, state: &str| {
        format!(
            "INSERT INTO plan_document_proposal (id, document_id, base_version, edits_content_id,
               written_by, agent_id, pairing_id, source_message_id, burst_id, mark_outside, state,
               taken_as, created_seq, ended_seq)
             VALUES ('{id}', 'n', 2, 'edits', {writer}, {state})"
        )
    };
    let sages = format!("'agent', {sage}, NULL, {reply}, NULL, 0");
    let (tools, waits) = (
        "'outside', NULL, NULL, NULL, NULL, 1",
        "'waiting', NULL, 1, NULL",
    );
    for (writer, state) in [
        ("'user', NULL, NULL, NULL, NULL, 0", waits),
        ("'outside', NULL, NULL, NULL, NULL, 0", waits),
        (sages.as_str(), "'waiting', 2, 1, NULL"),
        (sages.as_str(), "'waiting', NULL, 1, 5"),
        (sages.as_str(), "'taken', NULL, 1, 5"),
        (sages.as_str(), "'left', NULL, 1, NULL"),
        (sages.as_str(), "'gone', NULL, 1, 5"),
    ] {
        refused("CHECK", &proposal("p", writer, state));
    }
    refused(
        "FOREIGN KEY",
        &with(&proposal("p", &sages, waits), "'n', 2", "'n', 9"),
    );
    accepted(&db, &proposal("p", &sages, waits));
    refused("UNIQUE", &proposal("q", &sages, waits));
    accepted(&db, &proposal("q", tools, waits));
    refused("UNIQUE", &proposal("r", tools, waits));
    refused(
        "a proposal is never changed",
        "UPDATE plan_document_proposal SET edits_content_id = 'x'",
    );
    accepted(
        &db,
        "UPDATE plan_document_proposal SET state = 'left', ended_seq = 5 WHERE id = 'p'",
    );
    accepted(&db, &proposal("r", &sages, waits));
    refused(
        "a proposal ends once",
        "UPDATE plan_document_proposal SET state = 'waiting', ended_seq = NULL WHERE id = 'p'",
    );

    // What never changes, and how far somebody can have come.
    for (why, sql) in [
        (
            "a version of a document is never changed",
            "UPDATE plan_document_version SET body_content_id = 'x'",
        ),
        (
            "who wrote a line never changes",
            "UPDATE plan_document_run SET written_in = 1",
        ),
        (
            "where a document came from never changes",
            &format!("UPDATE plan_document SET project_id = {other} WHERE id = 'n'"),
        ),
        (
            elsewhere,
            "UPDATE plan_document SET plan_session_id = 'nowhere' WHERE id = 'n'",
        ),
        ("CHECK", "INSERT INTO plan_document_seen VALUES ('n', 1, 2)"),
        (
            "FOREIGN KEY",
            "INSERT INTO plan_document_seen VALUES ('n', 9, NULL)",
        ),
    ] {
        refused(why, sql);
    }
    accepted(
        &db,
        "UPDATE plan_document SET plan_session_id = NULL, current_version = 3 WHERE id = 'n'",
    );
    refused(
        "a document never goes back to an older version",
        "UPDATE plan_document SET current_version = 2 WHERE id = 'n'",
    );
    accepted(
        &db,
        "UPDATE plan_document SET state = 'purged' WHERE id = 'n'",
    );
    refused(
        "a deleted document does not come back",
        "UPDATE plan_document SET state = 'active' WHERE id = 'n'",
    );
}

#[test]
fn agent_reading_schema() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let (project, task) = (id("project"), id("task"));
    let refused = |why: &str, sql: &str| refused(&db, why, sql);
    let answer = format!("UPDATE project SET agent_reading = 'yes' WHERE id = {project}");
    refused("CHECK", &answer);
    let mark = format!("UPDATE task SET after_reading = 2 WHERE id = {task}");
    refused("CHECK", &mark);
    refused(
        "CHECK",
        &mark
            .replace("task", "decision")
            .replace("WHERE", "WHERE 1 --"),
    );

    let read = format!(
        "INSERT INTO message_read VALUES ({}, 1, {}, 3, 4, 'which')",
        id("broken reply"),
        id("asking burst")
    );
    refused("CHECK", &with(&read, "3, 4", "0, 0"));
    refused("CHECK", &with(&read, "3, 4", "-1, 4"));
    refused("NOT NULL", &with(&read, "'which'", "NULL"));
    refused(
        "FOREIGN KEY",
        &with(&read, &id("asking burst"), "'nothing'"),
    );
    accepted(&db, &read);
    refused("UNIQUE", &read);

    let model = "INSERT INTO model_tools VALUES ('openai', 'm', 1, 1)";
    refused("CHECK", &with(model, "1, 1", "2, 1"));
    accepted(&db, model);
    refused("UNIQUE", model);
    accepted(&db, &with(model, "openai", "anthropic"));
}

#[test]
fn documents_in_replies_schema() {
    let (_dir, _store, world, db) = seeded();
    let id = |name: &str| format!("'{}'", world.id(name));
    let refused = |why: &str, sql: &str| refused(&db, why, sql);
    let on = format!(
        "UPDATE agent SET plan_documents = 2 WHERE id = {}",
        id("sage")
    );
    refused("CHECK", &on);

    let read = format!(
        "INSERT INTO message_read_document VALUES ({}, {}, 3, {}, 0, 1, 1, 9)",
        id("reply"),
        id("document"),
        id("burst")
    );
    // Only one with a mark is worth a row.
    refused("CHECK", &with(&read, "0, 1, 1, 9", "0, 0, 0, 9"));
    refused("CHECK", &with(&read, "0, 1, 1, 9", "2, 1, 1, 9"));
    refused("FOREIGN KEY", &with(&read, ", 3, ", ", 7, "));
    refused("FOREIGN KEY", &with(&read, &id("burst"), "'nothing'"));
    accepted(&db, &read);
    refused("UNIQUE", &read);
}

#[test]
fn identifiers_schema() {
    let (_dir, _store, world, db) = seeded();
    for table in ["channel", "project"] {
        let required: i64 = db
            .query_row(
                "SELECT count(*) FROM pragma_table_info(?1)
                 WHERE name IN ('color', 'icon') AND \"notnull\" = 1",
                [table],
                |row| row.get(0),
            )
            .expect("reads");
        assert_eq!(required, 2, "{table}");
    }
    let key: Vec<String> = db
        .prepare("SELECT name FROM pragma_table_info('project_agent') WHERE pk > 0 ORDER BY pk")
        .expect("prepares")
        .query_map([], |row| row.get(0))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    assert_eq!(key, ["project_id", "agent_id"]);
    refused(
        &db,
        "UNIQUE",
        &format!(
            "INSERT INTO project_agent VALUES ('{}', '{}')",
            world.id("project"),
            world.id("sage")
        ),
    );

    let channel = "INSERT INTO channel (id, name_content_id, color, icon, created_seq, updated_seq)
         VALUES ('c1', 'name', 'sky', 'globe', 1, 1)";
    refused(
        &db,
        "NOT NULL",
        "INSERT INTO channel (id, name_content_id, created_seq, updated_seq)
         VALUES ('c1', 'name', 1, 1)",
    );
    refused(&db, "NOT NULL", &with(channel, "'sky'", "NULL"));
    refused(&db, "NOT NULL", &with(channel, "'globe'", "NULL"));
    refused(&db, "CHECK", &with(channel, "'sky'", "'#87ceeb'"));
    refused(&db, "CHECK", &with(channel, "'globe'", "'\u{1f310}'"));
    accepted(&db, channel);
    let stored: (String, String) = db
        .query_row(
            "SELECT color, icon FROM channel WHERE id = 'c1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("reads");
    assert_eq!(stored, ("sky".to_owned(), "globe".to_owned()));
}

#[test]
fn fts5_available() {
    let (_dir, _store, _world, db) = seeded();
    let (fts5, version): (i64, String) = db
        .query_row(
            "SELECT sqlite_compileoption_used('ENABLE_FTS5'), sqlite_version()",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("reads");
    assert_eq!(fts5, 1);
    let parts: Vec<u32> = version
        .split('.')
        .map(|n| n.parse().expect("a number"))
        .collect();
    assert!((parts[0], parts[1]) >= (3, 43), "{version}");

    let find = |words: &str| -> Vec<i64> {
        db.prepare("SELECT rowid FROM search_fts WHERE search_fts MATCH ?1")
            .expect("prepares")
            .query_map([words], |row| row.get(0))
            .expect("runs")
            .collect::<Result<_, _>>()
            .expect("reads")
    };
    accepted(
        &db,
        "INSERT INTO search_fts (rowid, title, body) VALUES (7, 'Caf\u{e9} garden', 'watering')",
    );
    assert_eq!(find("cafe"), [7], "case and accents do not matter");
    assert_eq!(find("wat*"), [7]);
    assert!(find("xylophone").is_empty());
    accepted(
        &db,
        "INSERT INTO search_fts (search_fts, rowid, title, body)
         VALUES ('delete', 7, 'Caf\u{e9} garden', 'watering')",
    );
    assert!(find("wat*").is_empty());
}

/// The document goes before the text in `content`, and the words before the text
/// they were made from. Whoever writes to these tables cannot get it wrong: no
/// words are ever left without what says which they are.
#[test]
fn a_text_goes_after_its_words() {
    let (_dir, _store, world, db) = seeded();
    let message = world.content("message").as_str();
    // As the store has it: it may delete a text during a purge, and a row that
    // is replaced counts as deleted.
    db.create_scalar_function(
        "goober_may_purge",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_INNOCUOUS,
        |_| Ok(true),
    )
    .expect("defines");
    db.execute_batch("PRAGMA recursive_triggers = 1")
        .expect("sets");
    db.execute_batch(&format!(
        "INSERT INTO search_doc (id, kind, ref_id, body_content_id, updated_seq)
           VALUES (7, 'message', 'a message', '{message}', 1);
         INSERT INTO search_text VALUES (7, '', 'watering the garden');
         INSERT INTO search_fts (rowid, title, body) VALUES (7, '', 'watering the garden');"
    ))
    .expect("adds");

    let gone = || -> i64 {
        let sql = "SELECT count(*) FROM search_gone WHERE id = 7";
        db.query_row(sql, [], |row| row.get(0)).expect("counts")
    };
    let no_content = format!("DELETE FROM content WHERE id = '{message}'");
    let no_text = "DELETE FROM search_text WHERE id = 7";
    let text_first = "the words go before the indexed text";
    for (why, sql) in [
        (
            "a text leaves the search index before it is deleted",
            &*no_content,
        ),
        (text_first, no_text),
        (
            text_first,
            "INSERT OR REPLACE INTO search_text VALUES (7, '', 'other words')",
        ),
        (
            "indexed text is replaced, not changed",
            "UPDATE search_text SET body = 'other words' WHERE id = 7",
        ),
        (
            "a search document keeps its number",
            "UPDATE search_doc SET id = 8 WHERE id = 7",
        ),
    ] {
        refused(&db, why, sql);
    }
    // A document can go before its words. Then its text stays, and is listed.
    assert_eq!(gone(), 0);
    accepted(&db, "DELETE FROM search_doc WHERE id = 7");
    assert_eq!(gone(), 1);
    accepted(&db, &no_content);
    refused(&db, text_first, no_text);
    let unlist = "DELETE FROM search_gone WHERE id = 7";
    refused(&db, "the indexed text goes before its number", unlist);
    accepted(
        &db,
        "INSERT INTO search_fts (search_fts, rowid, title, body)
         VALUES ('delete', 7, '', 'watering the garden')",
    );
    refused(&db, "the indexed text goes before its number", unlist);
    accepted(&db, no_text);
    accepted(&db, unlist);
    let left: i64 = db
        .query_row(
            "SELECT count(*) FROM search_fts_data WHERE instr(block, 'ering') > 0",
            [],
            |row| row.get(0),
        )
        .expect("reads");
    assert_eq!(left, 0);
}

#[test]
fn assistant_schema() {
    let (_dir, _store, world, db) = seeded();
    let action = "INSERT INTO assistant_action (id, principal, connection_label_content_id, tool,
           group_id, tier, args_content_id, state, result_content_id, created_seq)
         VALUES ('a1', 'mcp', 'label', 'rename', 'tidy', 'card', 'args', 'proposed', NULL, 1)";
    refused(&db, "CHECK", &with(action, "'mcp'", "'user'"));
    refused(&db, "CHECK", &with(action, "'card'", "'write'"));
    refused(&db, "CHECK", &with(action, "'proposed'", "'done'"));
    refused(&db, "CHECK", &with(action, "'label'", "NULL"));
    refused(
        &db,
        "CHECK",
        &with(&with(action, "'card'", "'read'"), "NULL", "'result'"),
    );
    accepted(&db, action);
    accepted(
        &db,
        &with(
            &with(&with(action, "'a1'", "'a2'"), "'mcp'", "'assistant'"),
            "'label'",
            "NULL",
        ),
    );

    let approval = "INSERT INTO assistant_approval
           (id, action_id, args_content_id, card_content_id, state, expires_at)
         VALUES ('v1', 'a1', 'args', 'card', 'open', 1)";
    refused(&db, "CHECK", &with(approval, "'open'", "'maybe'"));
    accepted(&db, approval);
    refused(
        &db,
        "UNIQUE constraint failed: assistant_approval.action_id",
        &with(approval, "'v1'", "'v2'"),
    );

    let pairing = "INSERT INTO mcp_pairing (id, team_id, signing_identifier, name_content_id,
           tier, project_scope, state, created_seq)
         VALUES ('m1', 'TEAM', 'com.example.one', 'name', 'look', 'all', 'active', 1)";
    refused(&db, "NOT NULL", &with(pairing, "'TEAM'", "NULL"));
    refused(&db, "NOT NULL", &with(pairing, "'com.example.one'", "NULL"));
    refused(&db, "CHECK", &with(pairing, "'TEAM'", "''"));
    refused(&db, "CHECK", &with(pairing, "'look'", "'all'"));
    refused(&db, "CHECK", &with(pairing, "'all'", "'none'"));
    refused(&db, "CHECK", &with(pairing, "'active'", "'paused'"));
    accepted(&db, pairing);
    refused(&db, "UNIQUE", &with(pairing, "'m1'", "'m2'"));
    refused(
        &db,
        "CHECK",
        "INSERT INTO mcp_attempt VALUES ('t1', 1, 'name', 'bad mood')",
    );

    let event = "INSERT INTO events (id, ts, actor, kind, entity_type, entity_id, payload, v)
         VALUES ('e1', 0, 'assistant', 'x', 'x', 'x', '{}', 1)";
    refused(&db, "CHECK", &with(event, "'assistant'", "'robot'"));
    accepted(&db, event);
    let _ = world;
}

#[test]
fn settings_schema() {
    let (_dir, _store, world, db) = seeded();
    let kinds: Vec<(String, String, bool)> = db
        .prepare(
            "SELECT key, typeof(value), value_content_id IS NOT NULL FROM setting ORDER BY key",
        )
        .expect("prepares")
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    let expected = [
        ("look.palette", "text", false),
        ("look.size", "real", false),
        ("workspaces_root", "null", true),
    ];
    assert_eq!(
        kinds,
        expected.map(|(key, kind, content)| (key.to_owned(), kind.to_owned(), content))
    );
    accepted(
        &db,
        "INSERT INTO setting_change (id, key, old_value, new_value, actor, seq)
           VALUES ('x1', 'look.size', 14, 15, 'user', 1);
         INSERT INTO setting_change (id, key, old_value, new_value, actor, seq, undone_seq)
           VALUES ('x2', 'look.palette', 'charcoal', 'paper', 'assistant', 1, 2);",
    );
    refused(
        &db,
        "CHECK",
        "INSERT INTO setting_change (id, key, actor, seq) VALUES ('x3', 'k', 'robot', 1)",
    );
    let canary = world.canary("setting text");
    let events: String = db
        .query_row("SELECT group_concat(payload) FROM events", [], |row| {
            row.get(0)
        })
        .expect("reads");
    assert_eq!(canary.pieces_in(events.as_bytes()), 0);
    let stored: String = db
        .query_row(
            "SELECT body FROM content WHERE id = (SELECT new_content_id FROM setting_change
             WHERE key = 'workspaces_root')",
            [],
            |row| row.get(0),
        )
        .expect("reads");
    assert!(canary.pieces_in(stored.as_bytes()) > 0);
}

#[test]
fn assistant_refs_schema() {
    let (dir, store, world, db) = seeded();
    let action = world.id("read action");
    for text in [
        "hello",
        "What did you say about the garden",
        "",
        "look.palette",
    ] {
        refused(
            &db,
            "CHECK",
            &format!("INSERT INTO assistant_action_ref VALUES ('{action}', 'message', '{text}')"),
        );
    }
    refused(
        &db,
        "CHECK",
        &format!("INSERT INTO assistant_action_ref VALUES ('{action}', 'some text', '{action}')"),
    );
    refused(
        &db,
        "CHECK",
        &format!("UPDATE assistant_action SET result_content_id = 'x' WHERE id = '{action}'"),
    );
    let reference: String = db
        .query_row("SELECT ref_id FROM assistant_action_ref", [], |row| {
            row.get(0)
        })
        .expect("reads");
    assert_eq!(reference, world.id("message").as_str());
    drop(db);

    let canary: &Canary = world.canary("message");
    assert!(!canary.files(dir.path()).is_empty(), "the scan can find it");
    let outcome = store
        .purge(Actor::User, &world.contents(&["message"]))
        .expect("purges");
    assert_eq!(outcome, goober_store::PurgeOutcome::Finished);
    assert_eq!(canary.files(dir.path()), []);
}

/// An approval is for a card that was drawn, and a purge finds its text.
#[test]
fn an_approval_needs_its_card() {
    let (_dir, _store, world, db) = seeded();
    refused(
        &db,
        "NOT NULL constraint failed: assistant_approval.card_content_id",
        &format!(
            "INSERT INTO assistant_approval
               (id, action_id, args_content_id, card_digest, state, expires_at)
             VALUES ('v1', '{}', 'args', 'digest', 'open', 1)",
            world.id("read action")
        ),
    );
}

#[test]
fn identifier_names() {
    let (_dir, _store, _world, db) = seeded();
    for table in ["channel", "project"] {
        for column in ["color", "icon"] {
            for name in ["sky", "git-branch", "web3", "arrow_up"] {
                accepted(&db, &format!("UPDATE {table} SET {column} = '{name}'"));
            }
            for name in ["", "#87ceeb", "Sky", "two words", "a.b", "\u{1f310}"] {
                let sql = format!("UPDATE {table} SET {column} = '{name}'");
                refused(&db, "CHECK", &sql);
            }
        }
    }
}

#[test]
fn tool_names() {
    let (_dir, _store, _world, db) = seeded();
    for column in ["tool", "group_id"] {
        accepted(
            &db,
            &format!("UPDATE assistant_action SET {column} = 'get_session'"),
        );
        for name in ["", "Rename", "rename2", "a-b", "a b", "../x", "\u{e9}"] {
            let sql = format!("UPDATE assistant_action SET {column} = '{name}'");
            refused(&db, "CHECK", &sql);
        }
    }
}

#[test]
fn usage_names_its_message() {
    let (_dir, _store, world, db) = seeded();
    let cost: i64 = db
        .query_row(
            "SELECT sum(cost_micro_usd) FROM usage_event WHERE message_id = ?1",
            [world.id("reply").as_str()],
            |row| row.get(0),
        )
        .expect("reads");
    assert_eq!(cost, 8_250);
    refused(
        &db,
        "FOREIGN KEY",
        "UPDATE usage_event SET message_id = 'nothing'",
    );
}

/// Nobody can say what one request to a plan costs. Every other row without an
/// amount has to say that it is not known.
#[test]
fn only_a_plan_or_the_unknown_has_no_amount() {
    let (_dir, _store, world, db) = seeded();
    let (paid, plan) = (world.id("usage").as_str(), world.id("plan usage").as_str());
    let set = |id: &str, basis: &str, cost: &str| {
        format!(
            "UPDATE usage_event SET cost_basis = '{basis}', cost_micro_usd = {cost}
             WHERE id = '{id}'"
        )
    };
    for id in [paid, plan] {
        for basis in ["measured", "estimated", "subscription_equivalent"] {
            refused(&db, "CHECK", &set(id, basis, "NULL"));
            accepted(&db, &set(id, basis, "1"));
        }
        for basis in ["unknown", "plan"] {
            refused(&db, "CHECK", &set(id, basis, "0"));
            refused(&db, "CHECK", &set(id, basis, "1"));
            accepted(&db, &set(id, basis, "NULL"));
        }
        refused(&db, "CHECK", &set(id, "free", "NULL"));
    }
}

/// A question is about money or about requests to a plan.
#[test]
fn a_question_counts_one_thing() {
    let (_dir, _store, world, db) = seeded();
    let burst = world.id("plan burst").as_str();
    for column in ["question_reserve", "question_spent", "question_limit"] {
        refused(
            &db,
            "CHECK",
            &format!("UPDATE burst SET {column} = 1 WHERE id = '{burst}'"),
        );
    }
}

/// The way to find text that nothing points at any more.
#[test]
fn replaced_text_is_found_through_its_event() {
    let (_dir, _store, world, db) = seeded();
    let sql = "SELECT c.id FROM events AS e JOIN content AS c ON c.created_seq = e.seq
               WHERE e.entity_type = 'project' AND e.entity_id = ?1 ORDER BY e.seq";
    let project = [world.id("project").as_str()];
    let found: Vec<String> = db
        .prepare(sql)
        .expect("prepares")
        .query_map(project, |row| row.get(0))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    let names = world.contents(&["project first name", "project name"]);
    assert_eq!(
        found,
        names.iter().map(|id| id.as_str()).collect::<Vec<_>>()
    );
    let plan: Vec<String> = db
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .expect("prepares")
        .query_map(project, |row| row.get(3))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    assert!(
        plan.iter().any(|step| step.contains("content_created")),
        "{plan:?}"
    );
}

#[test]
fn a_message_takes_its_place_once() {
    let (_dir, _store, world, db) = seeded();
    let waiting = world.id("waiting message");
    let set = |value: &str| format!("UPDATE message SET {value} WHERE id = '{waiting}'");
    // Only a queued message may be without one.
    for state in ["streaming", "complete", "interrupted"] {
        refused(&db, "CHECK", &set(&format!("state = '{state}'")));
    }
    accepted(&db, &set("state = 'complete', placed_seq = 900"));
    for place in ["901", "899", "NULL"] {
        refused(
            &db,
            "messages are never changed",
            &set(&format!("placed_seq = {place}")),
        );
    }
    accepted(&db, &set("placed_seq = 900, state = 'interrupted'"));
}

#[test]
fn threads_and_messages_do_not_move() {
    let (_dir, _store, world, db) = seeded();
    let (thread, child) = (world.id("thread"), world.id("child thread"));
    refused(
        &db,
        "where a thread branched never changes",
        &format!("UPDATE thread SET parent_thread_id = '{child}' WHERE id = '{thread}'"),
    );
    accepted(&db, "UPDATE thread SET status = 'open', stack_pos = 3");
    refused(
        &db,
        "newer than its parent",
        &format!(
            "INSERT INTO thread (id, session_id, parent_thread_id, status, created_seq, updated_seq)
             SELECT 't1', session_id, id, 'open', created_seq, 1 FROM thread WHERE id = '{thread}'"
        ),
    );
    refused(
        &db,
        "messages are never changed",
        "UPDATE message SET body_content_id = 'other'",
    );
}
