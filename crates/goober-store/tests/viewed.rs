//! The marks of files that the user has viewed.

mod common;

use common::{World, data_dir, raw, read_raw, seed};
use goober_store::{Actor, Id, NewEvent, RowChange, Store, StoreError, Value};

const PATH: &str = "src/quokka-ledger.rs";
/// How many marks a workspace has here.
const MOST: usize = 3;

fn mark(store: &Store, workspace: &Id, path: &'static str, content: &'static str) {
    let workspace = workspace.to_string();
    let marked = store.write(move |tx| tx.mark_viewed(&workspace, path, content, MOST));
    marked.expect("marks");
}

/// None without a mark, and else whether it is for these contents.
fn is_viewed(store: &Store, workspace: &Id, path: &str, content: &str) -> Option<bool> {
    let marks = store.read(|r| r.viewed(workspace.as_str())).expect("reads");
    let mark = marks.of(path)?;
    Some(marks.is_for(mark, path, content))
}

fn move_to(store: &Store, table: &'static str, id: &Id, state: &'static str) {
    let row = RowChange::update(
        table,
        [("id", id.into())],
        [("state", state.into()), ("updated_seq", Value::SEQ)],
    );
    let event = NewEvent::new(Actor::User, "test.moved", table, id).row(row);
    let moved = store.write(move |tx| tx.append(event));
    moved.expect("appends");
}

fn start() -> (tempfile::TempDir, Store, World) {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    (dir, store, world)
}

#[test]
fn a_mark_is_for_the_contents_that_were_seen() {
    let (_dir, store, world) = start();
    let (here, there) = (world.id("workspace"), world.id("folder"));
    assert_eq!(is_viewed(&store, here, PATH, "one"), None);
    mark(&store, here, PATH, "one");
    assert_eq!(is_viewed(&store, here, PATH, "one"), Some(true));
    assert_eq!(is_viewed(&store, here, PATH, "two"), Some(false));
    assert_eq!(is_viewed(&store, here, "src", "one"), None);
    assert_eq!(is_viewed(&store, there, PATH, "one"), None);

    // The last one counts.
    mark(&store, here, PATH, "two");
    mark(&store, there, PATH, "one");
    assert_eq!(is_viewed(&store, here, PATH, "one"), Some(false));
    assert_eq!(is_viewed(&store, here, PATH, "two"), Some(true));

    // It says whether there was one.
    for was_there in [true, false] {
        let workspace = here.to_string();
        let gone = store.write(move |tx| tx.unmark_viewed(&workspace, PATH));
        assert_eq!(gone.expect("takes it away").value, was_there);
        assert_eq!(is_viewed(&store, here, PATH, "two"), None);
        assert_eq!(is_viewed(&store, there, PATH, "one"), Some(true));
    }
}

/// Which of these have a mark.
fn marked(store: &Store, workspace: &Id) -> Vec<&'static str> {
    let all = ["a", "b", "c", "d", "e", "f"];
    let has = |path: &&str| is_viewed(store, workspace, path, "x").is_some();
    all.into_iter().filter(has).collect()
}

#[test]
fn viewed_cap_replaces_the_oldest() {
    let (dir, store, world) = start();
    let (here, there) = (world.id("workspace"), world.id("folder"));
    mark(&store, there, "a", "x");
    for path in ["a", "b", "c"] {
        mark(&store, here, path, "x");
    }
    assert_eq!(marked(&store, here), ["a", "b", "c"]);
    // No event came in between. This one is the newest now, and not the oldest.
    mark(&store, here, "a", "y");
    assert_eq!(marked(&store, here), ["a", "b", "c"]);
    mark(&store, here, "d", "x");
    assert_eq!(marked(&store, here), ["a", "c", "d"]);
    move_to(&store, "workspace", here, "removing");
    mark(&store, here, "c", "x");
    mark(&store, here, "e", "x");
    assert_eq!(marked(&store, here), ["c", "d", "e"]);
    // Another folder has its own.
    assert_eq!(marked(&store, there), ["a"]);

    // Both happen, or none.
    let stays = |store: &Store| {
        assert_eq!(marked(store, here), ["c", "d", "e"]);
        assert_eq!(is_viewed(store, here, "d", "x"), Some(true));
    };
    let workspace = here.to_string();
    let failed = store.write(move |tx| {
        tx.mark_viewed(&workspace, "f", "x", MOST)?;
        tx.mark_viewed(&workspace, "d", "y", MOST)?;
        Err::<(), _>(StoreError::Corrupt)
    });
    failed.expect_err("it says so itself");
    stays(&store);
    // The old one cannot go, so the new one is not made either.
    store.close().expect("closes");
    let trigger = "CREATE TRIGGER stays BEFORE DELETE ON file_viewed
                   BEGIN SELECT RAISE(ABORT, 'it stays'); END";
    raw(dir.path()).execute(trigger, []).expect("creates");
    let store = Store::open(dir.path()).expect("opens");
    let workspace = here.to_string();
    let failed = store.write(move |tx| tx.mark_viewed(&workspace, "f", "x", MOST));
    failed.expect_err("nothing can go");
    stays(&store);
}

/// From when there was no limit yet.
#[test]
fn more_marks_than_there_may_be_are_cleared_with_the_next_one() {
    let (_dir, store, world) = start();
    let here = world.id("workspace");
    let workspace = here.to_string();
    let many = store.write(move |tx| {
        for path in ["a", "b", "c", "d", "e"] {
            tx.mark_viewed(&workspace, path, "x", 100)?;
        }
        Ok::<_, StoreError>(())
    });
    many.expect("marks");
    // Reading them takes none away.
    assert_eq!(marked(&store, here), ["a", "b", "c", "d", "e"]);
    mark(&store, here, "f", "x");
    assert_eq!(marked(&store, here), ["d", "e", "f"]);
}

#[test]
fn marks_go_with_the_folder() {
    let (dir, store, world) = start();
    let build: String = raw(dir.path())
        .query_row("SELECT id FROM build_worktree", [], |row| row.get(0))
        .expect("the history has one");
    let build = Id::parse(&build).expect("an id");
    for (table, id) in [
        ("workspace", world.id("workspace")),
        ("build_worktree", &build),
    ] {
        mark(&store, id, PATH, "one");
        for state in ["removing", "trashed", "ready", "missing", "ready"] {
            move_to(&store, table, id, state);
            assert_eq!(is_viewed(&store, id, PATH, "one"), Some(true), "{state}");
        }
        move_to(&store, table, id, "forgotten");
        assert_eq!(is_viewed(&store, id, PATH, "one"), None, "{table}");
    }
}

#[test]
fn a_rebuild_keeps_marks() {
    let (_dir, store, world) = start();
    let here = world.id("workspace");
    mark(&store, here, PATH, "one");
    store.rebuild_projections().expect("rebuilds");
    assert_eq!(is_viewed(&store, here, PATH, "one"), Some(true));
}

#[test]
fn no_path_is_stored() {
    let (dir, store, world) = start();
    mark(&store, world.id("workspace"), PATH, "platypus-contents");
    store.close().expect("closes");
    let has = |text: &str| {
        ["goober.db", "goober.db-wal"].iter().any(|file| {
            let bytes = read_raw(&dir.path().join(file));
            let text = text.as_bytes();
            bytes.windows(text.len()).any(|it| it == text)
        })
    };
    assert!(!has("quokka") && !has("platypus"));
    let refused = raw(dir.path()).execute(
        "INSERT INTO file_viewed VALUES ('workspace', 'src/main.rs', 'contents', 1)",
        [],
    );
    refused.expect_err("only digests get in");
    assert!(has("file_viewed"), "this finds what is there");
}

/// So nobody can tell from the table that two workspaces have the same file.
#[test]
fn the_same_file_in_two_workspaces_has_nothing_in_common() {
    let (dir, store, world) = start();
    for name in ["workspace", "folder"] {
        mark(&store, world.id(name), PATH, "one");
        mark(&store, world.id(name), "copy", "one");
    }
    let count = |column: &str| {
        let count = format!(
            "SELECT count(DISTINCT {column}) FROM file_viewed WHERE workspace_id IN (?1, ?2)"
        );
        let ids = ["workspace", "folder"].map(|name| world.id(name).to_string());
        let count = raw(dir.path()).query_row(&count, ids, |row| row.get(0));
        count.expect("counts")
    };
    let all: i64 = count("path_digest || content_digest");
    assert_eq!((count("path_digest"), count("content_digest")), (all, all));
    // One more was marked by the history.
    assert_eq!(all, 5);
}

#[test]
fn what_fails_leaves_no_mark() {
    let (_dir, store, world) = start();
    let here = world.id("workspace");
    let workspace = here.to_string();
    let failed = store.write(move |tx| {
        tx.mark_viewed(&workspace, PATH, "one", MOST)?;
        Err::<(), _>(StoreError::Corrupt)
    });
    assert!(matches!(failed, Err(StoreError::Corrupt)));
    assert_eq!(is_viewed(&store, here, PATH, "one"), None);
}
