//! Taking words out of a search index that is large enough to need several steps.
//!
//! The texts are random letters of Korean, so two letters in a row that only one
//! text has are there for every few bytes of it, and a file can be searched for
//! all of them at once.

use std::collections::{BTreeSet, HashMap};
use std::hash::{BuildHasher, RandomState};
use std::path::Path;

use rusqlite::Connection;
use tempfile::TempDir;

use super::*;
use crate::event::{ContentKind, Id, NewEvent, RowChange, Value};
use crate::testing::{crash_copy, data_dir, read_raw};
use crate::write::SearchDoc;

const TEXTS: usize = 1_500;
/// How many texts are indexed by one command, and so are in one part of the
/// index until parts are merged.
const PART: usize = 250;

/// Two letters of three bytes each.
type Pair = [u8; 6];

struct Shelf {
    dir: TempDir,
    store: Store,
    texts: Vec<ContentId>,
    /// The only text that has these two letters in a row.
    only_in: HashMap<Pair, usize>,
}

fn pairs(bytes: &[u8]) -> impl Iterator<Item = Pair> {
    bytes
        .windows(6)
        // Where the two letters begin.
        .filter(|at| at[0] >= 0xE0 && at[3] >= 0xE0)
        .map(|at| at.try_into().expect("six bytes"))
}

fn random_text(words: usize) -> String {
    let random = RandomState::new();
    let mut text = String::new();
    for word in 0..words {
        for letter in 0..6 {
            // So few that many words begin with the same letter. The index
            // keeps only as much of a word as tells it from the one before.
            let pick = random.hash_one((word, letter)) % 600;
            text.push(char::from_u32(0xAC00 + pick as u32).expect("a letter"));
        }
        text.push(' ');
    }
    text
}

impl Shelf {
    fn new() -> Self {
        Self::with(StoreOptions::default())
    }

    fn with(options: StoreOptions) -> Self {
        Self::of_parts(options, &[PART; TEXTS / PART], |_, _| ())
    }

    /// Index that many texts with each command, and do something after it.
    fn of_parts(options: StoreOptions, parts: &[usize], then: impl Fn(&Self, usize)) -> Self {
        let dir = data_dir();
        let store = Store::open_with(dir.path(), options).expect("opens");
        // Nothing here is about how long this machine takes.
        let patient = store.run(|writer| {
            writer.wait = Duration::from_secs(3600);
            Ok::<_, StoreError>(())
        });
        patient.expect("runs");
        let mut shelf = Self {
            dir,
            store,
            texts: Vec::new(),
            only_in: HashMap::new(),
        };
        let mut owners: HashMap<Pair, Option<usize>> = HashMap::new();
        for (part, size) in parts.iter().enumerate() {
            let texts: Vec<String> = (0..*size).map(|_| random_text(12)).collect();
            for (at, text) in texts.iter().enumerate() {
                let at = shelf.texts.len() + at;
                for pair in pairs(text.as_bytes()) {
                    owners
                        .entry(pair)
                        .and_modify(|owner| *owner = owner.filter(|it| *it == at))
                        .or_insert(Some(at));
                }
            }
            shelf.texts.extend(shelf.add(texts));
            then(&shelf, part);
        }
        let only = owners
            .into_iter()
            .filter_map(|(pair, at)| Some((pair, at?)));
        shelf.only_in = only.collect();
        shelf
    }

    fn add(&self, texts: Vec<String>) -> Vec<ContentId> {
        let added = self.store.write(move |tx| add(tx, &texts));
        added.expect("writes").value
    }

    /// Bring SQLite into the middle of merging the parts of the index, where it
    /// is now and then after any write.
    fn begin_merging(&self) {
        self.raw()
            .execute_batch("INSERT INTO search_fts (search_fts, rank) VALUES ('merge', -60)")
            .expect("merges some pages");
        assert!(is_merging(&self.raw()));
    }

    fn raw(&self) -> Connection {
        raw(self.dir.path())
    }

    /// Which of the texts with these numbers left something in `bytes`.
    fn traces(&self, bytes: &[u8], of: &[usize]) -> BTreeSet<usize> {
        pairs(bytes)
            .filter_map(|pair| self.only_in.get(&pair))
            .filter(|at| of.contains(at))
            .copied()
            .collect()
    }

    fn assert_gone(&self, dir: &Path, gone: &[usize], when: &str) {
        for file in std::fs::read_dir(dir).expect("lists") {
            let path = file.expect("an entry").path();
            if path.is_file() {
                let left = self.traces(&read_raw(&path), gone);
                assert!(left.is_empty(), "{when}: {left:?} in {}", path.display());
            }
        }
    }

    fn ids(&self, of: &[usize]) -> Vec<ContentId> {
        of.iter().map(|at| self.texts[*at].clone()).collect()
    }
}

fn add(tx: &mut WriteTx<'_>, texts: &[String]) -> Result<Vec<ContentId>> {
    let mut ids = Vec::new();
    for text in texts {
        let id = Id::new();
        let about = tx.text(ContentKind::PROFILE, text.clone());
        let row = RowChange::insert(
            "profile",
            [("id", (&id).into())],
            [
                ("about_content_id", (&about).into()),
                ("updated_seq", Value::SEQ),
            ],
        );
        tx.append(NewEvent::new(Actor::User, "profile.created", "profile", &id).row(row))?;
        ids.push((id, about));
    }
    tx.indexing(|tx| {
        for ((id, about), text) in ids.iter().zip(texts) {
            tx.index(&SearchDoc {
                kind: "message",
                ref_id: id.as_str(),
                scope_id: None,
                title_content_id: None,
                title: "",
                body_content_id: Some(about),
                body: text,
            })?;
        }
        Ok(())
    })?;
    Ok(ids.into_iter().map(|(_, about)| about).collect())
}

fn raw(dir: &Path) -> Connection {
    let db = Connection::open(dir.join("goober.db")).expect("opens");
    // As the store has it, or what these tests do would leave traces itself.
    db.pragma_update(None, "secure_delete", 1).expect("sets");
    db
}

/// Read the record in which FTS5 says which parts there are. It is not
/// documented outside of SQLite's source, so only a test may look at it.
fn is_merging(db: &Connection) -> bool {
    let record: Vec<u8> = db
        .query_row("SELECT block FROM search_fts_data WHERE id = 10", [], |r| {
            r.get(0)
        })
        .expect("reads");
    // Four bytes of a counter, then numbers of seven bits a byte.
    let mut at = 4;
    let mut next = || {
        let mut value = 0u64;
        loop {
            let byte = record[at];
            at += 1;
            value = value << 7 | u64::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                return value;
            }
        }
    };
    let levels = next();
    let _parts = next();
    let _writes = next();
    for _ in 0..levels {
        let merging = next();
        if merging > 0 {
            return true;
        }
        for _ in 0..next() * 3 {
            next();
        }
    }
    false
}

/// What is in the index is what the kept texts say, and nothing else.
fn assert_sound(db: &Connection, when: &str) {
    db.execute_batch(
        "INSERT INTO search_fts (search_fts) VALUES ('integrity-check');
         CREATE VIRTUAL TABLE temp.word USING fts5vocab (main, search_fts, instance);
         CREATE VIRTUAL TABLE temp.again USING fts5 (
           title, body, tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3 4', content = '');
         INSERT INTO temp.again (rowid, title, body) SELECT id, title, body FROM search_text;
         CREATE VIRTUAL TABLE temp.again_word USING fts5vocab (temp, again, instance);",
    )
    .unwrap_or_else(|err| panic!("{when}: {err}"));
    let sql = "SELECT
        (SELECT count(*) FROM (SELECT * FROM temp.word EXCEPT SELECT * FROM temp.again_word)),
        (SELECT count(*) FROM (SELECT * FROM temp.again_word EXCEPT SELECT * FROM temp.word)),
        (SELECT count(*) FROM (SELECT id FROM search_doc EXCEPT SELECT id FROM search_text)),
        (SELECT count(*) FROM (SELECT id FROM search_text EXCEPT SELECT id FROM search_doc))";
    let wrong: (i64, i64, i64, i64) = db
        .query_row(sql, [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .expect("compares");
    assert_eq!(wrong, (0, 0, 0, 0), "{when}");
    db.execute_batch("DROP TABLE temp.word; DROP TABLE temp.again_word; DROP TABLE temp.again")
        .expect("drops");
}

/// One in so many of the texts, from all parts of the index.
fn every(nth: usize) -> Vec<usize> {
    let texts: Vec<usize> = (0..TEXTS).filter(|at| at % nth == nth / 2).collect();
    assert!(texts.len() > 5);
    texts
}

/// Nothing is wrong with the index after the words were taken out, and yet
/// beginnings of some are still in it, because a merge is half done. Only the
/// steps after it reach those.
#[test]
fn a_merge_that_is_half_done_keeps_beginnings_of_words() {
    let shelf = Shelf::new();
    shelf.begin_merging();
    // More new parts than there are in the merge. SQLite turns to those first,
    // and must not stop there.
    for _ in 0..TEXTS / PART + 2 {
        shelf.add(vec!["a late message".to_owned()]);
    }
    assert!(is_merging(&shelf.raw()));
    let gone = every(4);
    let in_index = |gone: &[usize]| {
        let sql = "SELECT block FROM search_fts_data
                   UNION ALL SELECT CAST(term AS BLOB) FROM search_fts_idx";
        let db = shelf.raw();
        let mut rows = db.prepare(sql).expect("prepares");
        let rows = rows.query_map([], |row| row.get::<_, Vec<u8>>(0));
        let bytes = rows.expect("runs").map(|row| row.expect("reads"));
        shelf.traces(&bytes.collect::<Vec<_>>().concat(), gone)
    };
    assert_eq!(in_index(&gone).len(), gone.len(), "the scan finds them all");

    // Word by word, as a small purge does it.
    for part in gone.chunks(10) {
        let ids = shelf.ids(part);
        let done = shelf.store.run(move |writer| {
            words::alone(&writer.db, |db| {
                for id in ids {
                    let sql = "SELECT id FROM search_doc WHERE body_content_id = ?1";
                    let id: i64 = db.query_row(sql, [id.as_str()], |row| row.get(0))?;
                    words::take_out(db, id)?;
                    db.execute("DELETE FROM search_doc WHERE id = ?1", [id])?;
                }
                Ok(())
            })
        });
        done.expect("removes");
    }
    assert_sound(&shelf.raw(), "after the removal");
    assert!(is_merging(&shelf.raw()));
    assert!(
        !in_index(&gone).is_empty(),
        "this is why there are more steps"
    );

    let cleaned = shelf.store.run(|writer| {
        words::alone(&writer.db, words::finish_merges)?;
        let mut steps = 0;
        while !words::clean_alone(&writer.db, Duration::ZERO, || ())? {
            steps += 1;
        }
        Ok::<_, StoreError>(steps)
    });
    assert!(cleaned.expect("cleans") > 2);
    assert!(!is_merging(&shelf.raw()));
    assert_eq!(in_index(&gone), BTreeSet::new());
    assert_sound(&shelf.raw(), "after the cleaning");
}

/// A small index that was merged a few times, and then grew. From then on SQLite
/// does not know which part is the oldest, and keeps marks of documents that were
/// removed, words and all, even when it merges everything. So there must not be
/// any marks.
#[test]
fn a_large_purge_from_an_index_that_grew_after_some_merges() {
    const PARTS: [usize; 6] = [200, 50, 50, 50, 50, 260];
    let purge = |shelf: &Shelf, gone: &[usize]| {
        let outcome = shelf.store.purge(Actor::User, &shelf.ids(gone));
        assert_eq!(outcome.expect("purges"), PurgeOutcome::Finished);
    };
    // The first part stays, and each of the others goes as a whole. Those after
    // it are smaller, and the last one is larger.
    let shelf = Shelf::of_parts(StoreOptions::default(), &PARTS, |shelf, part| {
        if part > 0 {
            let from = PARTS[..part].iter().sum::<usize>();
            let gone: Vec<usize> = (from..from + PARTS[part]).collect();
            purge(shelf, &gone);
        }
    });
    let gone: Vec<usize> = (PARTS[0]..PARTS.iter().sum()).collect();
    shelf.assert_gone(shelf.dir.path(), &gone, "after the purges");
    assert_sound(&shelf.raw(), "after the purge");
}

/// What a command removed without a purge goes by itself, also after a crash.
#[test]
fn words_that_were_left_go_without_a_purge() {
    let shelf = Shelf::new();
    // Also the last one, whose number would be the next if it were forgotten.
    let mut gone = every(4);
    gone.push(TEXTS - 1);
    let ids = shelf.ids(&gone);
    let left = shelf.store.run(move |writer| {
        writer.step = Duration::ZERO;
        let done = writer.command(move |tx| {
            for id in &ids {
                let sql = "SELECT ref_id FROM search_doc WHERE body_content_id = ?1";
                let document: Vec<String> = tx.query(sql, [id.as_str()], |row| row.get(0))?;
                tx.unindex("message", &document[0])?;
            }
            Ok::<_, StoreError>(())
        });
        done?;
        let text = ["another message".to_owned()];
        writer.command(move |tx| add(tx, &text))?;
        words::has_gone(&writer.db)
    });
    assert!(left.expect("runs"), "so many are not taken out at once");
    let copy = data_dir();
    crash_copy(shelf.dir.path(), copy.path());

    let again = Store::open(copy.path()).expect("opens");
    for store in [&shelf.store, &again] {
        let deadline = Instant::now() + Duration::from_secs(60);
        while store
            .run(|writer| words::has_gone(&writer.db))
            .expect("reads")
        {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let index = |dir: &Path| {
        let db = raw(dir);
        let mut rows = db
            .prepare("SELECT block FROM search_fts_data")
            .expect("prepares");
        let rows = rows.query_map([], |row| row.get::<_, Vec<u8>>(0));
        let bytes = rows.expect("runs").map(|row| row.expect("reads"));
        bytes.collect::<Vec<_>>().concat()
    };
    for dir in [shelf.dir.path(), copy.path()] {
        assert!(shelf.traces(&index(dir), &gone).is_empty());
        assert_sound(&raw(dir), "after that");
    }
}

/// A crash copies the files as they are. Whatever the moment, the next start
/// either has the texts and their words, or neither is in any file.
#[test]
fn purging_indexed_texts_survives_a_crash_at_every_step() {
    // The words of a few go with the command, and those of many after it.
    for (how, gone) in [("few", every(TEXTS / 8)), ("many", every(8))] {
        let shelf = Shelf::new();
        shelf.begin_merging();
        let store = &shelf.store;
        let crash = || {
            let to = data_dir();
            crash_copy(shelf.dir.path(), to.path());
            to
        };

        let open = shelf.dir.path().join("open-transaction");
        let (ids, to) = (shelf.ids(&gone), open.clone());
        let before = store.run(move |writer| {
            writer.db.execute_batch("BEGIN IMMEDIATE")?;
            let mut tx = WriteTx::new(&writer.db, &writer.guard, &writer.catalog);
            tx.purge(Actor::User, &ids)?;
            tx.finish(&mut [])?;
            writer.db.cache_flush()?;
            std::fs::create_dir(&to)?;
            let from = writer.files.database();
            crash_copy(from.parent().expect("a directory"), &to);
            Ok::<_, StoreError>(())
        });
        before.expect("runs");
        let again = Store::open(&open).expect("opens");
        for id in shelf.ids(&gone) {
            assert!(again.read(|r| r.content(&id)).expect("reads").is_some());
        }
        assert_sound(&raw(&open), "with its transaction open");
        again.close().expect("closes");
        std::fs::remove_dir_all(&open).expect("removes");

        let ids = shelf.ids(&gone);
        let committed = store.run(move |writer| {
            writer.db.execute_batch("BEGIN IMMEDIATE")?;
            let mut tx = WriteTx::new(&writer.db, &writer.guard, &writer.catalog);
            tx.purge(Actor::User, &ids)?;
            tx.finish(&mut [])?;
            Ok::<_, StoreError>(writer.db.execute_batch("COMMIT")?)
        });
        committed.expect("commits");
        // Whoever asks now is told, and what is pending stays pending.
        let asked = store.run(|writer| {
            let clean = words::is_clean(&writer.db)?;
            let outcome = purge::finish(&writer.db, &writer.files, None, Duration::ZERO);
            Ok::<_, StoreError>((clean, outcome, purge::pending(&writer.db)?.is_some()))
        });
        let blocked = PurgeOutcome::NotFinished(PurgeBlock::Index);
        assert_eq!(asked.expect("asks"), (false, blocked, true), "{how}");
        let mut copies = vec![("after the commit".to_owned(), crash())];
        let mut steps = 0;
        loop {
            let step = store.run(|writer| words::clean_alone(&writer.db, Duration::ZERO, || ()));
            let done = step.expect("a step");
            steps += 1;
            // There are many, and each copy is opened and searched.
            if steps < 3 || steps % 12 == 0 || done {
                copies.push((format!("after step {steps}"), crash()));
            }
            if done {
                break;
            }
        }
        assert!(copies.len() > 3, "{how}: {steps} steps");
        let last = store.run(|writer| Ok::<_, StoreError>(writer.finish_files()));
        assert_eq!(last.expect("runs"), PurgeOutcome::Finished);
        shelf.assert_gone(shelf.dir.path(), &gone, how);

        let kept = shelf.texts.len() - gone.len();
        for (when, dir) in &copies {
            let when = format!("{how}, {when}");
            let store = Store::open(dir.path()).expect("opens");
            assert_eq!(store.opened().purge, PurgeOutcome::Finished, "{when}");
            for id in shelf.ids(&gone) {
                let text = store.read(|r| r.content(&id)).expect("reads");
                assert_eq!(text, None, "{when}");
            }
            shelf.assert_gone(dir.path(), &gone, &when);
            let db = raw(dir.path());
            assert_sound(&db, &when);
            let documents: i64 = db
                .query_row("SELECT count(*) FROM search_doc", [], |row| row.get(0))
                .expect("reads");
            assert_eq!(documents, kept as i64, "{when}");
        }
    }
}

/// Other commands go on while a large purge is being finished, and it is not
/// called finished before it is.
#[test]
fn others_go_on_while_a_large_purge_is_finished() {
    let shelf = Shelf::new();
    let gone = every(3);
    let ids = shelf.ids(&gone);
    let queue = shelf.store.jobs.clone();
    let (tell, told) = mpsc::channel();
    let purging = shelf.store.run(move |writer| {
        // So that the number of steps does not depend on this machine.
        writer.step = Duration::ZERO;
        // These come next, whatever the purge leaves to be done.
        for _ in 0..3 {
            let tell = tell.clone();
            let job = move |writer: &mut Writer| {
                let text = ["another message".to_owned()];
                let done = writer.command(|tx| add(tx, &text));
                let clean = words::is_clean(&writer.db);
                let _ = tell.send((done.is_ok(), clean.expect("reads")));
            };
            let sent = queue.send(Message::Run(Box::new(job)));
            assert!(sent.is_ok());
        }
        writer.command(|tx| tx.purge(Actor::User, &ids))
    });
    let purging = purging.expect("purges").purging.expect("is a purge");
    let Purging::Later(answer) = purging else {
        panic!("so much takes more than one transaction");
    };
    assert_eq!(answer.recv(), Ok(PurgeOutcome::Finished));
    shelf.assert_gone(shelf.dir.path(), &gone, "when it says finished");
    let others: Vec<_> = told.try_iter().collect();
    assert_eq!(others, [(true, false); 3], "they went in between");
    assert_sound(&shelf.raw(), "after all of it");
}

/// Nobody waits for ever. The answer is the truth, and the work goes on.
#[test]
fn a_very_large_purge_is_not_waited_for() {
    let shelf = Shelf::new();
    let gone = every(3);
    let ids = shelf.ids(&gone);
    let purging = shelf.store.run(move |writer| {
        writer.wait = Duration::ZERO;
        writer.step = Duration::ZERO;
        writer.command(|tx| tx.purge(Actor::User, &ids))
    });
    let purging = purging.expect("purges").purging.expect("is a purge");
    let blocked = PurgeOutcome::NotFinished(PurgeBlock::Index);
    assert_eq!(purging.wait(), blocked);
    let deadline = Instant::now() + Duration::from_secs(60);
    while shelf
        .store
        .run(|writer| purge::pending(&writer.db))
        .expect("reads")
        .is_some()
    {
        assert!(Instant::now() < deadline, "nobody has to ask again");
        std::thread::sleep(Duration::from_millis(5));
    }
    shelf.assert_gone(shelf.dir.path(), &gone, "when nothing is pending");
    let outcome = shelf.store.finish_purges().expect("asks");
    assert_eq!(outcome, PurgeOutcome::Finished);
}

/// Quitting does not wait until a large index is clean, and does not say so.
#[test]
fn a_large_purge_goes_on_at_the_next_start() {
    let shelf = Shelf::with(StoreOptions {
        purge_patience: Duration::ZERO,
        ..StoreOptions::default()
    });
    let gone = every(3);
    let ids = shelf.ids(&gone);
    let queue = shelf.store.jobs.clone();
    let purging = shelf.store.run(move |writer| {
        assert!(queue.send(Message::Stop).is_ok());
        writer.command(|tx| tx.purge(Actor::User, &ids))
    });
    let purging = purging.expect("purges").purging.expect("is a purge");
    let blocked = PurgeOutcome::NotFinished(PurgeBlock::Index);
    assert_eq!(purging.wait(), blocked);
    shelf.store.close().expect("closes");
    let bytes = read_raw(&shelf.dir.path().join("goober.db"));
    assert!(!shelf.traces(&bytes, &gone).is_empty(), "it is the truth");

    let store = Store::open(shelf.dir.path()).expect("opens");
    assert_eq!(store.opened().purge, PurgeOutcome::Finished);
    shelf.assert_gone(shelf.dir.path(), &gone, "after the start");
}
