//! Making the index again gives the same index, whatever happens meanwhile.

mod common;

use common::{
    Canary, Desk, Dice, To, crash_copy, data_dir, expected, group, lines, open, postings, raw,
    replace_files, seed,
};
use goober_protocol::search::SearchKind;
use goober_search::{FileStep, Query, Reason, Rebuild, Scope, SearchError, needed, search};
use goober_store::{Actor, ContentKind, Id, NewEvent, Store, StoreError, Value};

fn begin(store: &Store) -> Rebuild {
    Rebuild::begin(store, Actor::User, Reason::Requested).expect("begins")
}

fn rebuild(store: &Store) {
    begin(store).finish(store).expect("makes the index again");
}

const WORDS: [&str; 16] = [
    "payment", "step", "cart", "card", "checkout", "branch", "review", "token", "price", "limit",
    "rate", "retry", "queue", "copy", "draft", "plan",
];

fn text(dice: &mut Dice, words: usize) -> String {
    let words = (0..=dice.below(words)).map(|_| *dice.pick(&WORDS));
    words.collect::<Vec<_>>().join(" ")
}

/// A desk with some hundred things that were renamed and purged now and then.
fn used() -> (Desk, Vec<Id>, Id) {
    let desk = Desk::new();
    let mut dice = Dice(7);
    let channel = desk.channel("Growth", "checkout and cart");
    let (project, workspace) = desk.project(&channel, "shop", "payment and price");
    let mut sessions = Vec::new();
    let mut messages = Vec::new();
    for _ in 0..40 {
        let session = desk.session(&project, &text(&mut dice, 5));
        desk.thread(&session, &text(&mut dice, 5));
        for _ in 0..6 {
            messages.push(desk.message(&session, &text(&mut dice, 40)));
        }
        sessions.push(session);
    }
    for session in sessions.iter().step_by(4) {
        let title = text(&mut dice, 4);
        let title = To::Text(ContentKind::TITLE, &title);
        desk.change("session", session, vec![("title_content_id", title)]);
    }
    for message in messages.iter().step_by(40) {
        desk.purge("message", "body_content_id", message);
    }
    let paths: Vec<_> = (0..80)
        .map(|number| {
            format!(
                "src/{}/{}{number}.rs",
                text(&mut dice, 1),
                text(&mut dice, 1)
            )
        })
        .collect();
    let paths: Vec<_> = paths.iter().map(String::as_str).collect();
    desk.files(&workspace, &paths);
    (desk, sessions, workspace)
}

/// What somebody could type, from one letter to three words.
fn queries() -> Vec<String> {
    let mut dice = Dice(11);
    let mut queries = Vec::new();
    while queries.len() < 50 {
        let words: Vec<_> = (0..1 + dice.below(3)).map(|_| *dice.pick(&WORDS)).collect();
        let query = words.join(" ");
        let last = words.last().map_or(0, |last| last.len());
        let query = &query[..query.len() - dice.below(last)];
        if !queries.iter().any(|it| it == query) {
            queries.push(query.to_owned());
        }
    }
    queries
}

#[test]
fn search_rebuild() {
    let (desk, ..) = used();
    let followed = postings(desk.path());
    let answers: Vec<_> = queries().iter().map(|query| desk.find(query)).collect();
    let some = answers
        .iter()
        .filter(|found| !found.groups.is_empty())
        .count();
    assert!(some > 40, "{some}");

    rebuild(&desk.store);
    assert!(postings(desk.path()) == followed);
    for (query, mut before) in queries().iter().zip(answers) {
        // The two events of the rebuild itself.
        before.seq += 2;
        assert_eq!(desk.find(query), before, "{query}");
    }

    // The documents that have words and a row.
    let numbers = || -> std::collections::BTreeSet<i64> {
        let db = raw(desk.path());
        let mut numbers = db
            .prepare(
                "SELECT id FROM search_doc WHERE ref_id <> 'nothing'
                 INTERSECT SELECT id FROM search_fts_docsize",
            )
            .expect("prepares");
        let numbers = numbers.query_map([], |row| row.get(0)).expect("runs");
        numbers.collect::<Result<_, _>>().expect("reads")
    };
    // Whole documents can be missing, and then only these are written. Words
    // without a text and a text without words cannot be put right.
    let without_words = |which: &str| {
        format!(
            "INSERT INTO search_fts (search_fts, rowid, title, body)
             SELECT 'delete', id, title, body FROM search_text WHERE {which};"
        )
    };
    for (damage, reason, what) in [
        (
            without_words("id % 3 = 0")
                + "DELETE FROM search_text WHERE id % 3 = 0;
                   DELETE FROM search_doc WHERE id % 3 = 0;",
            Reason::Differs,
            "documents",
        ),
        (without_words("id % 5 = 0"), Reason::Damaged, "words"),
        (
            "INSERT INTO search_doc (kind, ref_id, title_content_id, updated_seq)
             VALUES ('thread', 'nothing', 'nothing', 1),
                    ('unheard of', 'nothing', 'nothing', 1)"
                .to_owned(),
            Reason::Differs,
            "a document of nothing",
        ),
    ] {
        assert_eq!(needed(&desk.store).expect("looks"), None, "before {what}");
        raw(desk.path()).execute_batch(&damage).expect("damages");
        assert_eq!(needed(&desk.store).expect("looks"), Some(reason), "{what}");
        let good = numbers();
        Rebuild::begin(&desk.store, Actor::System, reason)
            .and_then(|rebuild| rebuild.finish(&desk.store))
            .expect("makes the index again");
        assert!(
            what != "documents" || numbers().is_superset(&good),
            "what was good was left alone"
        );
        let now: Vec<_> = postings(desk.path())
            .into_iter()
            .filter(|it| it.0 != "file")
            .collect();
        let should: Vec<_> = expected(desk.path()).into_iter().collect();
        assert!(now == should, "{what}");
    }
    assert_eq!(needed(&desk.store).expect("looks"), None);
}

/// While it is under way others write, also the rows it is about to come to and
/// those it has done. A step is one transaction and takes a limited number of
/// rows, so nobody waits for more than that.
#[test]
fn a_rebuild_goes_on_beside_other_commands() {
    let (desk, sessions, workspace) = used();
    let mut dice = Dice(13);
    let mut rebuild = begin(&desk.store);
    let mut steps = 0;
    let mut written = 0;
    while !rebuild.is_done() {
        let db = raw(desk.path());
        let newest: i64 = db
            .query_row("SELECT max(seq) FROM events", [], |row| row.get(0))
            .expect("reads");
        let of_step = |sql: &str| -> i64 {
            let sql = format!(
                "SELECT {sql} FROM search_doc AS d JOIN search_text AS t ON t.id = d.id
                 WHERE updated_seq = ?1"
            );
            db.query_row(&sql, [newest], |row| row.get(0))
                .expect("reads")
        };
        let before = of_step("count(*)");
        rebuild.step(&desk.store).expect("does a part");
        let documents = of_step("count(*)") - before;
        let bytes = of_step("coalesce(sum(octet_length(title) + octet_length(body)), 0)");
        // A little more than it aims for, because it does not cut a text.
        assert!(
            documents <= 256 && bytes < 30_000,
            "{documents}, {bytes} bytes"
        );
        written += documents;
        steps += 1;
        let session = dice.pick(&sessions).clone();
        let title = text(&mut dice, 4);
        let title = To::Text(ContentKind::TITLE, &title);
        desk.change("session", &session, vec![("title_content_id", title)]);
        desk.message(&session, &text(&mut dice, 20));
        desk.message(&session, "to be purged quokka");
        let quokka = desk.find("quokka");
        let quokka = Id::parse(&group(&quokka, SearchKind::Message)[0].id).expect("an id");
        desk.purge("message", "body_content_id", &quokka);
        desk.files(&workspace, &[&format!("src/{steps}.rs"), "src/kept.rs"]);
    }
    assert!(steps >= 8, "{steps}");
    assert!(written > 300, "{written}");
    let now: Vec<_> = postings(desk.path()).into_iter().collect();
    let (files, rest): (Vec<_>, Vec<_>) = now.into_iter().partition(|it| it.0 == "file");
    let should: Vec<_> = expected(desk.path()).into_iter().collect();
    assert!(rest == should);
    let files: std::collections::BTreeSet<_> = files.iter().map(|it| it.1.clone()).collect();
    assert_eq!(files.len(), 2);
    assert_eq!(needed(&desk.store).expect("looks"), None);
}

/// After a crash at any step the next start begins again, and a text that was
/// purged on the way is in no file then and afterwards.
#[test]
fn a_rebuild_survives_a_crash_and_a_purge() {
    let (desk, sessions, _) = used();
    let canary = Canary::with_words(40);
    let early = desk.message(&sessions[0], &canary.text);
    let late_canary = Canary::with_words(40);
    let late = desk.message(&sessions[0], &late_canary.text);

    let mut rebuild = begin(&desk.store);
    let mut steps = 0;
    while !rebuild.is_done() {
        // How many steps there are depends on the machine, and each crash is
        // followed by a whole rebuild.
        if steps > 3 && steps % 10 != 0 {
            rebuild.step(&desk.store).expect("does a part");
            steps += 1;
            continue;
        }
        let dir = data_dir();
        crash_copy(desk.path(), dir.path());
        let store = open(dir.path());
        // Its reason still stands.
        assert_eq!(
            needed(&store).expect("looks"),
            Some(Reason::Requested),
            "{steps}"
        );
        let mut again = begin(&store);
        for _ in 0..steps.min(3) {
            again.step(&store).expect("does a part");
        }
        // A purge in the middle of it, and another crash after that.
        if steps < 2 {
            let purge = |id: &Id| {
                let sql = "SELECT body_content_id FROM message WHERE id = ?1";
                let body = store.read(|r| r.query(sql, [id.as_str()], |row| row.get(0)));
                let body: String = body.expect("reads").remove(0);
                let body = goober_store::ContentId::parse(&body).expect("an id");
                let outcome = store.purge(Actor::User, &[body]).expect("purges");
                assert_eq!(outcome, goober_store::PurgeOutcome::Finished);
            };
            purge(&early);
            assert_eq!(canary.files(dir.path()), []);
            again.step(&store).expect("does a part");
            let crashed = data_dir();
            crash_copy(dir.path(), crashed.path());
            let store = open(crashed.path());
            assert_eq!(needed(&store).expect("looks"), Some(Reason::Requested));
            begin(&store).finish(&store).expect("makes the index again");
            assert_eq!(canary.files(crashed.path()), [], "it did not come back");
            assert!(!late_canary.files(crashed.path()).is_empty());
        }
        again.finish(&store).expect("makes the index again");
        assert_eq!(needed(&store).expect("looks"), None);
        rebuild.step(&desk.store).expect("does a part");
        steps += 1;
    }
    desk.purge("message", "body_content_id", &late);
    assert_eq!(late_canary.files(desk.path()), []);
    desk.store.close().expect("closes");
    assert_eq!(late_canary.files(desk.path()), []);
}

/// A damaged index is emptied and made again, also when the damage is found
/// while it is being made. Nothing that was purged meanwhile comes back.
#[test]
fn a_damaged_index_is_made_again() {
    let damage = "UPDATE search_fts_data SET block = x'ffffffffffffffffffff' WHERE id > 1000";
    let (desk, sessions, workspace) = used();
    let canary = Canary::with_words(40);
    let message = desk.message(&sessions[0], &canary.text);
    let files_before: Vec<_> = postings(desk.path())
        .into_iter()
        .filter(|it| it.0 == "file")
        .collect();
    assert!(!files_before.is_empty());
    raw(desk.path()).execute_batch(damage).expect("breaks it");
    let query = Query {
        text: "payment".to_owned(),
        kinds: SearchKind::ALL.to_vec(),
        scope: Scope::Everything,
        limit: 20,
        near: None,
    };
    let corrupt = |err: SearchError| matches!(err, SearchError::Store(StoreError::Corrupt));
    assert!(search(&desk.store, &query).is_err_and(corrupt));
    desk.store.give_up_index().expect("writes it down");
    assert!(search(&desk.store, &query).is_err_and(corrupt));

    // Everything else goes on.
    desk.message(&sessions[0], "a late payment");
    let late = vec!["src/late.rs".to_owned()];
    let (step, ..) = replace_files(&desk.store, &workspace, late);
    assert_eq!(step, FileStep::Damaged);
    let reason = needed(&desk.store).expect("looks");
    assert_eq!(reason, Some(Reason::Damaged));

    let again = || Rebuild::begin(&desk.store, Actor::System, Reason::Damaged).expect("begins");
    let mut rebuild = again();
    rebuild.step(&desk.store).expect("does a part");
    // The list of its parts, which is read whenever something is added. What is
    // wrong with a page is noticed when it is searched or merged.
    raw(desk.path())
        .execute_batch(
            "UPDATE search_fts_data SET block = x'00000001ffffffffffffffff' WHERE id = 10",
        )
        .expect("breaks it");
    let failed = loop {
        if let Err(err) = rebuild.step(&desk.store) {
            break err;
        }
        assert!(
            !rebuild.is_done(),
            "it is noticed before it says it is done"
        );
    };
    assert!(matches!(failed, StoreError::Corrupt));
    assert_eq!(
        needed(&desk.store).expect("looks"),
        Some(Reason::Damaged),
        "and the next start would know"
    );
    desk.purge("message", "body_content_id", &message);
    assert_eq!(canary.files(desk.path()), []);

    again().finish(&desk.store).expect("makes the index again");
    let is = postings(desk.path());
    let (files, rest): (Vec<_>, Vec<_>) = is.into_iter().partition(|it| it.0 == "file");
    assert!(rest == expected(desk.path()).into_iter().collect::<Vec<_>>());
    assert_eq!(files, files_before, "files are in no other place");
    assert_eq!(needed(&desk.store).expect("looks"), None);
    assert!(search(&desk.store, &query).is_ok_and(|found| !found.groups.is_empty()));
    assert_eq!(canary.files(desk.path()), []);
    assert_eq!(desk.files(&workspace, &["src/late.rs"]), (1, 0));
}

/// An index that the store has given up on can still be readable. It is not
/// searched, because nothing that was written since is in it.
#[test]
fn an_index_that_was_given_up_is_not_searched() {
    let (desk, ..) = used();
    let query = Query {
        text: "payment".to_owned(),
        kinds: SearchKind::ALL.to_vec(),
        scope: Scope::Everything,
        limit: 20,
        near: None,
    };
    assert!(search(&desk.store, &query).is_ok_and(|found| !found.groups.is_empty()));
    desk.store.give_up_index().expect("writes it down");
    let refused = search(&desk.store, &query);
    assert!(matches!(
        refused,
        Err(SearchError::Store(StoreError::Corrupt))
    ));
}

/// When the next start has to make the index again.
#[test]
fn a_start_knows_whether_the_index_is_good() {
    // A new database, also after its first events.
    let desk = Desk::new();
    assert_eq!(needed(&desk.store).expect("looks"), None);
    desk.channel("quokka", "");
    let desk = desk.reopen();
    assert_eq!(needed(&desk.store).expect("looks"), None);

    // One that was filled before there was an index.
    let dir = data_dir();
    let store = Store::open(dir.path()).expect("opens");
    seed(&store);
    store.close().expect("closes");
    let store = open(dir.path());
    assert_eq!(needed(&store).expect("looks"), Some(Reason::Differs));
    rebuild(&store);
    assert_eq!(needed(&store).expect("looks"), None);
    assert!(postings(dir.path()) == expected(dir.path()));

    // One that this start has migrated, for as long as it runs.
    store.close().expect("closes");
    raw(dir.path())
        .execute_batch(
            "PRAGMA foreign_keys = OFF;
             DROP TRIGGER unsent_goes_with_a_purge;
             DROP TABLE unsent;
             ALTER TABLE coding_run DROP COLUMN title_content_id;
             DROP INDEX review_comment_client;
             ALTER TABLE review_comment DROP COLUMN client_id;
             ALTER TABLE review_comment DROP COLUMN updated_seq;
             ALTER TABLE review_comment DROP COLUMN before_done;
             DROP TABLE decision_asked;
             DROP TABLE task_asked;
             DROP TABLE task_kickoff;
             DROP TABLE review_send;
             CREATE TABLE review_send (
               id TEXT PRIMARY KEY NOT NULL, source TEXT, target_kind TEXT, sent_via TEXT,
               session_id TEXT, thread_id TEXT, run_id TEXT, state TEXT,
               rendered_content_id TEXT, message_content_id TEXT, brief_content_id TEXT,
               created_seq INTEGER, sent_seq INTEGER) STRICT;
             DROP TABLE message_read_document;
             ALTER TABLE agent DROP COLUMN plan_documents;
             DROP TABLE message_read;
             DROP TABLE model_tools;
             ALTER TABLE burst DROP COLUMN question_message_id;
             ALTER TABLE burst DROP COLUMN question_files;
             ALTER TABLE burst DROP COLUMN question_answer;
             ALTER TABLE project DROP COLUMN agent_reading;
             ALTER TABLE burst DROP COLUMN question_requests;
             ALTER TABLE burst DROP COLUMN question_requests_limit;
             ALTER TABLE burst DROP COLUMN question_requests_more;
             ALTER TABLE burst DROP COLUMN question_resets_at;
             DROP TABLE plan_document_seen;
             DROP TABLE plan_document_run;
             DROP TABLE plan_document_proposal;
             DROP TABLE plan_document_version;
             DROP TABLE plan_document;
             DROP TABLE decision_told;
             DROP TABLE decision_block;
             DROP TABLE decision_option;
             DROP TABLE decision_version;
             DROP TABLE decision;
             ALTER TABLE project DROP COLUMN decisions_suggest;
             DROP TRIGGER terminal_number_stays;
             DROP INDEX terminal_number;
             ALTER TABLE terminal DROP COLUMN number;
             DROP TABLE inbox_start;
             DROP TABLE inbox_later;
             DROP TABLE work_layout_ref;
             DROP TABLE work_layout;
             DROP TABLE work_layout_file;
             ALTER TABLE terminal DROP COLUMN name_content_id;
             DROP TRIGGER workspace_viewed_goes;
             DROP TRIGGER build_worktree_viewed_goes;
             DROP TABLE file_viewed;
             ALTER TABLE coding_run DROP COLUMN tool_session_changed;
             DROP INDEX message_client;
             ALTER TABLE message DROP COLUMN client_id;
             DROP TABLE task_confirmation_left_out;
             DROP TABLE task_confirmation_after;
             DROP TABLE task_confirmation_item;
             DROP TABLE task_confirmation;
             DROP TABLE task_block;
             DROP TABLE task_dep;
             DROP TABLE task_version;
             DROP TABLE task;
             ALTER TABLE project DROP COLUMN pr_status;
             ALTER TABLE project DROP COLUMN tasks_suggest;
             DROP TRIGGER content_goes_after_its_document;
             DROP TRIGGER search_doc_leaves_its_text;
             DROP TRIGGER search_doc_keeps_its_number;
             DROP TABLE search_gone;
             DROP TABLE search_text;
             DROP TABLE search_state;
             DELETE FROM schema_version WHERE version > 2;",
        )
        .expect("goes back to before there was an index");
    let store = open(dir.path());
    assert_eq!(needed(&store).expect("looks"), Some(Reason::Migrated));
    Rebuild::begin(&store, Actor::System, Reason::Migrated)
        .and_then(|rebuild| rebuild.finish(&store))
        .expect("makes the index again");
    assert!(postings(dir.path()) == expected(dir.path()));
    store.close().expect("closes");
    let store = open(dir.path());
    assert_eq!(needed(&store).expect("looks"), None);

    // One that another build has made.
    let other = store.write(|tx| {
        tx.append(
            NewEvent::new(
                Actor::System,
                "search.rebuilt",
                "search_index",
                "search_index",
            )
            .data("version", Value::from(0)),
        )
    });
    other.expect("writes");
    assert_eq!(needed(&store).expect("looks"), Some(Reason::OtherVersion));
    rebuild(&store);
    assert_eq!(needed(&store).expect("looks"), None);
}

/// A step that fails changes nothing and can be tried again.
#[test]
fn a_step_can_be_tried_again() {
    let (desk, ..) = used();
    let before = postings(desk.path());
    let mut rebuild = begin(&desk.store);
    rebuild.step(&desk.store).expect("does a part");
    let fault = "CREATE TRIGGER fault BEFORE INSERT ON search_text
                 WHEN (SELECT kind FROM search_doc WHERE id = NEW.id) = 'message'
                 BEGIN SELECT RAISE(ABORT, 'injected'); END";
    raw(desk.path()).execute_batch(fault).expect("creates");
    let failed = loop {
        if let Err(err) = rebuild.step(&desk.store) {
            break err;
        }
        assert!(!rebuild.is_done());
    };
    assert!(matches!(failed, StoreError::Constraint(_)));
    let so_far = || -> (i64, i64) {
        let sql = "SELECT (SELECT count(*) FROM search_doc),
                     (SELECT count(*) FROM search_fts_docsize)";
        let counts = raw(desk.path()).query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?)));
        counts.expect("counts")
    };
    let after_one = so_far();
    assert!(rebuild.step(&desk.store).is_err());
    assert_eq!(so_far(), after_one);
    raw(desk.path())
        .execute_batch("DROP TRIGGER fault")
        .expect("drops");
    rebuild.finish(&desk.store).expect("goes on");
    assert!(postings(desk.path()) == before);
    assert!(!lines(&desk.find("payment")).is_empty());
}
