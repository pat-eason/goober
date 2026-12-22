//! What was put off in the decision inbox.

mod common;

use common::{data_dir, projections, raw, seed};
use goober_store::{Id, InboxKey, InboxVersion, Store};

fn key(kind: &'static str, about: Option<&Id>) -> InboxKey {
    InboxKey {
        kind,
        about: about.cloned(),
    }
}

/// Every row, as text.
fn rows(store: &Store) -> Vec<String> {
    let sql = "SELECT kind || ' ' || about || ' ' || version || ' ' || put_off_ts || ' '
                 || coalesce(until_ts, '') FROM inbox_later ORDER BY put_off_ts";
    let rows = store.read(|r| r.query(sql, [], |row| row.get(0)));
    rows.expect("reads")
}

fn put_off(store: &Store, key: InboxKey, version: InboxVersion, now: i64, until: Option<i64>) {
    let done = store.write(move |tx| tx.put_off(&key, &version, now, until));
    done.expect("puts off");
}

#[test]
fn one_time_for_each_item() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let (run, other) = (Id::new(), Id::new());
    let version = |number| InboxVersion::default().id(&run).number(number);
    put_off(
        &store,
        key("run_asks", Some(&run)),
        version(1),
        10,
        Some(20),
    );
    put_off(&store, key("run_asks", Some(&other)), version(1), 11, None);
    put_off(&store, key("day", None), version(3), 12, Some(20));
    // The last one counts.
    put_off(
        &store,
        key("run_asks", Some(&run)),
        version(2),
        13,
        Some(30),
    );
    let here = format!("run_asks {run} {run}.2 13 30");
    let there = format!("run_asks {other} {run}.1 11 ");
    let day = format!("day  {run}.3 12 20");
    assert_eq!(rows(&store), [there.clone(), day.clone(), here.clone()]);

    let done = store.write(|tx| {
        tx.keep_put_off(|it| {
            assert!(it.about.is_empty() || it.kind == "run_asks");
            it.since > 11 && it.until > Some(19)
        })
    });
    done.expect("forgets the rest");
    assert_eq!(rows(&store), [day.clone(), here]);
    let gone = key("run_asks", Some(&run));
    let done = store.write(move |tx| tx.stop_putting_off(&gone));
    done.expect("takes it back");
    assert_eq!(rows(&store), [day]);
}

#[test]
fn inbox_later_has_no_text() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    seed(&store);
    let db = raw(dir.path());
    let id = Id::new();
    let id = id.as_str();
    let insert = |values: [&str; 5]| {
        let sql = "INSERT INTO inbox_later VALUES (?1, ?2, ?3, CAST(?4 AS INTEGER),
                     CAST(NULLIF(?5, '') AS INTEGER))";
        db.execute(sql, values).map_err(|err| err.to_string())
    };
    insert(["run_asks", id, "12.ABC", "1", "2"]).expect("ids and numbers");
    db.execute("DELETE FROM inbox_later WHERE about = ?1", [id])
        .expect("clears");
    for wrong in [
        ["Run asks", id, "12", "1", "2"],
        ["", id, "12", "1", "2"],
        ["run_asks", "Shall I delete it?", "12", "1", "2"],
        ["run_asks", "rm -rf build", "12", "1", "2"],
        ["run_asks", id, "", "1", "2"],
        ["run_asks", id, "npm install", "1", "2"],
        ["run_asks", id, "12", "2", "2"],
    ] {
        let refused = insert(wrong).expect_err("only ids, numbers and times");
        assert!(refused.contains("CHECK"), "{wrong:?}: {refused}");
    }
}

#[test]
fn a_rebuild_keeps_what_was_put_off() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    seed(&store);
    let before = projections(dir.path());
    assert_eq!(before["inbox_later"].len(), 1);
    assert_eq!(before["inbox_start"], ["Integer(1)|Integer(0)"]);
    store.rebuild_projections().expect("rebuilds");
    assert!(projections(dir.path()) == before);
}
