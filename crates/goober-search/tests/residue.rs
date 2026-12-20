//! After any purge, no two letters in a row of what was deleted are in any file.
//!
//! Every text has words of random Korean letters in it, of so few different ones
//! that many words begin alike and so many that most pairs of letters are in one
//! text only. After each purge all files are searched for every pair that no
//! text has any more. That is a few thousand at a time, so something that goes
//! wrong once in a thousand removals is seen.

mod common;

use std::collections::{BTreeMap, HashMap};

use common::{Desk, Dice, To, expected, postings, raw, read_raw, replace_files};
use goober_protocol::search::SearchKind;
use goober_search::{FileStep, Reason, Rebuild};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, PurgeBlock, PurgeOutcome, RowChange, StoreError,
    Value,
};

type Pair = [u8; 6];

fn pairs(bytes: &[u8]) -> impl Iterator<Item = Pair> {
    bytes
        .windows(6)
        .filter(|at| at[0] >= 0xE0 && at[3] >= 0xE0)
        .map(|at| at.try_into().expect("six bytes"))
}

/// Which pairs of letters may be in the files.
#[derive(Default)]
struct Ledger {
    /// In how many texts that still exist, for every pair there ever was.
    texts: HashMap<Pair, i64>,
}

impl Ledger {
    fn count(&mut self, text: &str, by: i64) {
        for pair in pairs(text.as_bytes()) {
            *self.texts.entry(pair).or_default() += by;
        }
    }

    /// The name of a file is indexed too, and stands right before its path.
    fn count_path(&mut self, path: &str, by: i64) {
        let seam: Vec<char> = path
            .chars()
            .rev()
            .take(1)
            .chain(path.chars().next())
            .collect();
        self.count(path, by);
        self.count(&String::from_iter(seam), by);
    }

    fn check(&self, desk: &Desk, when: &str) -> usize {
        for file in std::fs::read_dir(desk.path()).expect("lists") {
            let path = file.expect("an entry").path();
            let bytes = read_raw(&path);
            let left = pairs(&bytes).find(|pair| self.texts.get(pair) == Some(&0));
            assert_eq!(
                left.map(|pair| String::from_utf8_lossy(&pair).into_owned()),
                None,
                "{when}: in {}",
                path.display()
            );
        }
        self.texts.values().filter(|texts| **texts == 0).count()
    }
}

fn secret(dice: &mut Dice, words: usize, between: &str) -> String {
    let words = (0..words).map(|_| {
        (0..6)
            .map(|_| char::from_u32(0xAC00 + dice.below(600) as u32).expect("a letter"))
            .collect::<String>()
    });
    words.collect::<Vec<_>>().join(between)
}

/// Messages of a few words, some of a whole page, and one longer than what is
/// indexed of it, in one command.
fn messages(desk: &Desk, session: &Id, texts: Vec<String>) -> Vec<ContentId> {
    let session = session.clone();
    let done = desk.store.write(move |tx| {
        let mut ids = Vec::new();
        for text in texts {
            let id = Id::new();
            let body = tx.text(ContentKind::MESSAGE, text);
            let set = [
                ("session_id", (&session).into()),
                ("kind", "chat".into()),
                ("author", "user".into()),
                ("body_content_id", (&body).into()),
                ("state", "complete".into()),
                ("created_seq", Value::SEQ),
                ("placed_seq", Value::SEQ),
            ];
            let row = RowChange::insert("message", [("id", (&id).into())], set);
            tx.append(NewEvent::new(Actor::User, "test.wrote", "message", &id).row(row))?;
            ids.push(body);
        }
        Ok::<_, StoreError>(ids)
    });
    done.expect("writes").value
}

/// Until it says that it is finished. On a slow machine it can answer before
/// that, and only `search_index_not_clean` may be the reason.
fn purge(desk: &Desk, ids: &[ContentId]) {
    let mut outcome = desk.store.purge(Actor::User, ids).expect("purges");
    while outcome != PurgeOutcome::Finished {
        assert_eq!(outcome, PurgeOutcome::NotFinished(PurgeBlock::Index));
        outcome = desk.store.finish_purges().expect("goes on");
    }
}

#[test]
fn nothing_is_left_after_random_histories() {
    let (mut merging, mut rebuilding, mut many_at_once, mut checked) = (0, 0, 0, 0);
    for seed in 1..=2u64 {
        let desk = Desk::new();
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut ledger = Ledger::default();
        let channel = desk.channel("Somewhere", "");
        let (project, _) = desk.project(&channel, "Something", "");
        let session = desk.session(&project, "");
        // What can be purged: texts with their ids.
        let mut texts: Vec<(ContentId, String)> = Vec::new();
        let mut trees: Vec<(Id, Vec<String>)> = Vec::new();
        let mut gone_paths: Vec<String> = Vec::new();
        let mut rebuild: Option<Rebuild> = None;

        for turn in 0..120 {
            let when = format!("seed {seed}, turn {turn}");
            match dice.below(10) {
                0..=3 => {
                    let written: Vec<String> = (0..40)
                        .map(|number| match number {
                            0 => secret(&mut dice, 700, " "),
                            1..=3 => secret(&mut dice, 120, " "),
                            _ => secret(&mut dice, 8, " "),
                        })
                        .collect();
                    written.iter().for_each(|text| ledger.count(text, 1));
                    let ids = messages(&desk, &session, written.clone());
                    texts.extend(ids.into_iter().zip(written));
                }
                // The name that it had before stays, as a text of its own.
                4 => {
                    let title = secret(&mut dice, 3, " ");
                    ledger.count(&title, 1);
                    let to = To::Text(ContentKind::TITLE, &title);
                    desk.change("session", &session, vec![("title_content_id", to)]);
                    let id: String = raw(desk.path())
                        .query_row("SELECT title_content_id FROM session", [], |row| row.get(0))
                        .expect("reads");
                    texts.push((ContentId::parse(&id).expect("an id"), title));
                }
                5 => {
                    let (_, tree) = desk.project(&channel, "Something", "");
                    let paths: Vec<String> = (0..60).map(|_| secret(&mut dice, 3, "/")).collect();
                    paths.iter().for_each(|path| ledger.count_path(path, 1));
                    let (step, ..) = replace_files(&desk.store, &tree, paths.clone());
                    assert_eq!(step, FileStep::Done);
                    trees.push((tree, paths));
                }
                6 => {
                    if let Some((tree, paths)) = trees.pop() {
                        let to = To::Value("trashed".into());
                        desk.change("workspace", &tree, vec![("state", to)]);
                        gone_paths.extend(paths);
                    }
                }
                7 => {
                    let raw = raw(desk.path());
                    raw.execute_batch(
                        "PRAGMA secure_delete = 1;
                         INSERT INTO search_fts (search_fts, rank) VALUES ('merge', -30);",
                    )
                    .expect("SQLite begins to merge");
                    merging += 1;
                }
                8 => {
                    let running = rebuild.take().unwrap_or_else(|| {
                        Rebuild::begin(&desk.store, Actor::User, Reason::Requested).expect("begins")
                    });
                    let mut running = running;
                    for _ in 0..3 {
                        running.step(&desk.store).expect("does a part");
                    }
                    rebuild = Some(running).filter(|rebuild| !rebuild.is_done());
                }
                _ => {
                    let many = [1, 1, 2, 30][dice.below(4)].min(texts.len());
                    let purged: Vec<_> = (0..many)
                        .map(|_| texts.swap_remove(dice.below(texts.len())))
                        .collect();
                    let ids: Vec<_> = purged.iter().map(|(id, _)| id.clone()).collect();
                    many_at_once += usize::from(many > 20);
                    rebuilding += usize::from(rebuild.is_some());
                    purge(&desk, &ids);
                    for (_, text) in &purged {
                        ledger.count(text, -1);
                    }
                    // Not in any projection, so any purge finishes these too.
                    for path in gone_paths.drain(..) {
                        ledger.count_path(&path, -1);
                    }
                    checked += ledger.check(&desk, &when);
                }
            }
        }
        if let Some(rebuild) = rebuild {
            rebuild.finish(&desk.store).expect("makes the index again");
        }
        purge(&desk, &[]);
        for path in gone_paths.drain(..) {
            ledger.count_path(&path, -1);
        }
        checked += ledger.check(&desk, "at the end");
        let mut by_kind = BTreeMap::<String, Vec<_>>::new();
        for posting in postings(desk.path()) {
            by_kind.entry(posting.0.clone()).or_default().push(posting);
        }
        let files = by_kind.remove(SearchKind::File.as_str());
        assert_eq!(files.is_some(), !trees.is_empty());
        let is: Vec<_> = by_kind.into_values().flatten().collect();
        assert!(is == expected(desk.path()).into_iter().collect::<Vec<_>>());
    }
    // So that a change of the dice cannot make this pass by doing nothing.
    assert!(
        merging > 10 && rebuilding > 3 && many_at_once > 1,
        "{merging} {rebuilding} {many_at_once}"
    );
    assert!(checked > 100_000, "{checked}");
}
