//! How tabs are arranged, as far as the store looks after it.

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::{World, data_dir, raw, seed};
use goober_store::{Id, LayoutPlace, LayoutProgram, Store, StoreError};

fn start() -> (tempfile::TempDir, Store, World) {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let world = seed(&store);
    (dir, store, world)
}

/// Keep a layout that is nothing but an id.
fn set(store: &Store, place: &LayoutPlace, programs: &[LayoutProgram]) -> Result<i64, StoreError> {
    let (place, programs) = (place.clone(), programs.iter().cloned().collect());
    let layout = format!(r#"{{"stack":{{"id":"{}"}}}}"#, Id::new());
    let done = store.write(move |tx| tx.set_work_layout(&place, &layout, None, &programs));
    Ok(done?.value)
}

/// Every place and what is in it, and then where every program is.
fn all(dir: &Path) -> Vec<String> {
    let db = raw(dir);
    let mut found = Vec::new();
    for sql in [
        "SELECT place_kind || ' ' || place_id || ' ' || version || ' ' || coalesce(layout, '')
           || ' ' || coalesce(drawer, '') || ' ' || coalesce(shown, '') FROM work_layout",
        "SELECT kind || ' ' || ref || ' ' || place_kind || ' ' || place_id FROM work_layout_ref",
    ] {
        let mut query = db.prepare(sql).expect("prepares");
        let rows = query.query_map([], |row| row.get(0)).expect("runs");
        let mut rows: Vec<String> = rows.collect::<Result<_, _>>().expect("reads");
        rows.sort();
        found.extend(rows);
    }
    found
}

fn count(dir: &Path, sql: &str) -> i64 {
    let count = raw(dir).query_row(sql, [], |row| row.get(0));
    count.expect("counts")
}

#[test]
fn a_program_has_one_place() {
    let (dir, store, world) = start();
    let here = LayoutPlace::Session(world.id("session").clone());
    let there = LayoutPlace::New(world.id("project").clone());
    let run = LayoutProgram::CodingRun(world.id("run").clone());
    let others = [Id::new(), Id::new()].map(LayoutProgram::Terminal);

    set(&store, &here, &[run.clone(), others[0].clone()]).expect("keeps");
    let before = all(dir.path());
    let refused = set(&store, &there, &[others[1].clone(), run.clone()]);
    assert!(matches!(refused, Err(StoreError::Constraint(_))));
    assert_eq!(all(dir.path()), before, "nothing of it was kept");

    set(&store, &here, &[others[0].clone()]).expect("keeps");
    set(&store, &there, &[others[1].clone(), run]).expect("keeps");
    let where_is = "SELECT count(*) FROM work_layout_ref WHERE place_kind = ";
    assert_eq!(count(dir.path(), &format!("{where_is} 'session'")), 1);
    assert_eq!(count(dir.path(), &format!("{where_is} 'new'")), 2);

    // A terminal that a run started is the run.
    let its = LayoutProgram::Terminal(world.id("terminal").clone());
    let refused = set(&store, &LayoutPlace::Home, &[its]);
    assert!(matches!(refused, Err(StoreError::Constraint(_))));

    store
        .write(move |tx| tx.forget_work_layout(&there))
        .expect("forgets");
    assert_eq!(count(dir.path(), &format!("{where_is} 'new'")), 0);
    assert_eq!(count(dir.path(), &format!("{where_is} 'session'")), 1);
}

/// Also when a layout was taken away in between.
#[test]
fn no_number_comes_twice() {
    let (_dir, store, world) = start();
    let place = LayoutPlace::Session(world.id("session").clone());
    let mut numbers = BTreeSet::new();
    for turn in 0..40 {
        if turn % 8 == 7 {
            // The number is a time.
            std::thread::sleep(std::time::Duration::from_millis(20));
            let gone = place.clone();
            store
                .write(move |tx| tx.forget_work_layout(&gone))
                .expect("forgets");
        }
        assert!(numbers.insert(set(&store, &place, &[]).expect("keeps")));
    }
    assert!(!numbers.contains(&0));
}

#[test]
fn a_rebuild_leaves_layouts_alone() {
    let (dir, store, world) = start();
    let place = LayoutPlace::New(world.id("project").clone());
    set(&store, &place, &[LayoutProgram::Terminal(Id::new())]).expect("keeps");
    store
        .write(move |tx| tx.show_work_layout(&place))
        .expect("shows");
    let before = all(dir.path());
    assert_eq!(before.len(), 4);
    store.rebuild_projections().expect("rebuilds");
    assert_eq!(all(dir.path()), before);
    let files = "SELECT count(*) FROM work_layout_file";
    assert_eq!(count(dir.path(), files), 1, "this one is in the log");
}

#[test]
fn no_text_gets_into_a_layout() {
    let (dir, store, world) = start();
    let session = world.id("session").to_string();
    let run = world.id("run").to_string();
    let good = format!(r#"{{"a":[{{"kind":"plan","ref":"{run}"}}],"ratio":0.5,"preview":true}}"#);
    let keep = |layout: &str, drawer: Option<&str>| {
        let place = LayoutPlace::Session(Id::parse(&session).expect("an id"));
        let (layout, drawer) = (layout.to_owned(), drawer.map(str::to_owned));
        store.write(move |tx| {
            tx.set_work_layout(&place, &layout, drawer.as_deref(), &BTreeSet::new())
        })
    };
    keep(&good, Some(&good)).expect("keeps");
    for text in [
        "src/main.rs",
        "dev server",
        "Claude",
        "README",
        "",
        "Files",
        &run.to_lowercase(),
        &format!("{run}X"),
    ] {
        let bad = good.replace("plan", text);
        assert!(matches!(keep(&bad, None), Err(StoreError::Constraint(_))));
        assert!(matches!(
            keep(&good, Some(&bad)),
            Err(StoreError::Constraint(_))
        ));
        let new = raw(dir.path()).execute(
            "INSERT INTO work_layout (place_kind, place_id, version, layout)
             VALUES ('home', '', 1, ?1)",
            [&bad],
        );
        new.expect_err("only ids and known words get in");
    }
    keep("not json", None).expect_err("refused");
}
