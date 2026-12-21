//! The marks of files that the user has viewed.

mod common;

use common::{World, data_dir, raw, read_raw, seed};
use goober_store::{Actor, Id, NewEvent, RowChange, Store, StoreError, Value};

const PATH: &str = "src/quokka-ledger.rs";

fn mark(store: &Store, workspace: &Id, path: &'static str, content: &'static str) {
    let workspace = workspace.to_string();
    let marked = store.write(move |tx| tx.mark_viewed(&workspace, path, content));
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

    let workspace = here.to_string();
    let gone = store.write(move |tx| tx.unmark_viewed(&workspace, PATH));
    gone.expect("takes it away");
    assert_eq!(is_viewed(&store, here, PATH, "two"), None);
    assert_eq!(is_viewed(&store, there, PATH, "one"), Some(true));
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

#[test]
fn what_fails_leaves_no_mark() {
    let (_dir, store, world) = start();
    let here = world.id("workspace");
    let workspace = here.to_string();
    let failed = store.write(move |tx| {
        tx.mark_viewed(&workspace, PATH, "one")?;
        Err::<(), _>(StoreError::Corrupt)
    });
    assert!(matches!(failed, Err(StoreError::Corrupt)));
    assert_eq!(is_viewed(&store, here, PATH, "one"), None);
}
