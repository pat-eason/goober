//! What the user is still writing.

mod common;

use common::{data_dir, projections, seed};
use goober_store::{Actor, Id, NewEvent, Store, Unsent};

fn keep(store: &Store, name: &str, text: &str, most: usize) -> bool {
    let it = Unsent {
        name: name.to_owned(),
        text: text.to_owned(),
    };
    let size = text.len();
    let kept = store.write(move |tx| tx.keep_unsent(&it, size, most));
    kept.expect("asks").value
}

fn all(store: &Store) -> Vec<String> {
    let all = store.read(|r| r.unsent()).expect("reads");
    all.into_iter()
        .map(|it| format!("{}: {}", it.name, it.text))
        .collect()
}

#[test]
fn one_text_for_each_name() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    assert!(keep(&store, "draft/B", "Water", 20));
    assert!(keep(&store, "draft/A", "Seeds", 20));
    // It takes the place of what was there, so that doesn't count.
    assert!(keep(&store, "draft/B", "Water the beds", 20));
    assert_eq!(all(&store), ["draft/A: Seeds", "draft/B: Water the beds"]);
    assert!(!keep(&store, "draft/A", "Seeds!!", 20));
    assert!(!keep(&store, "draft/C", "In June", 20));
    assert_eq!(all(&store), ["draft/A: Seeds", "draft/B: Water the beds"]);

    for _ in 0..2 {
        let done = store.write(|tx| tx.forget_unsent("draft/B"));
        done.expect("forgets");
        assert_eq!(all(&store), ["draft/A: Seeds"]);
    }
    for wrong in ["", "draft/\u{e4}", "draft/a b", "draft/'"] {
        let it = Unsent {
            name: wrong.to_owned(),
            text: "x".to_owned(),
        };
        let refused = store.write(move |tx| tx.keep_unsent(&it, 1, 20));
        assert!(refused.is_err(), "{wrong:?}");
    }
}

/// It is in no event, so a rebuild neither takes it away nor could make it again.
#[test]
fn a_rebuild_leaves_it_alone() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    seed(&store);
    let before = projections(dir.path());
    assert_eq!(before["unsent"].len(), 1);
    store.rebuild_projections().expect("rebuilds");
    assert!(projections(dir.path()) == before);
}

#[test]
fn it_goes_with_what_it_names() {
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    let (gone, other) = (Id::new(), Id::new());
    let there = [
        (format!("a.draft/{gone}"), "of it".to_owned()),
        (format!("b.draft/{other}/{gone}"), "in it".to_owned()),
        (format!("c.brief/{other}"), format!("from {gone}")),
        (format!("d.draft/{other}"), "of another one".to_owned()),
    ];
    for (name, text) in &there {
        assert!(keep(&store, name, text, 1_000));
    }
    let told = |kind: &'static str, id: Id| {
        let done = store.write(move |tx| {
            tx.append(NewEvent::new(Actor::User, kind, "session", &id))?;
            Ok::<_, goober_store::StoreError>(())
        });
        done.expect("appends");
    };
    // Only when it is deleted for good.
    told("session.archived", gone.clone());
    told("session.purged", Id::new());
    assert_eq!(all(&store).len(), there.len());
    told("session.purged", gone);
    let (name, text) = &there[3];
    assert_eq!(all(&store), [format!("{name}: {text}")]);
}
