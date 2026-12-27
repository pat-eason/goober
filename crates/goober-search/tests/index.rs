//! What gets into the index, what never does, and that it is never behind.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Canary, Desk, Dice, To, expected, postings, raw, read_raw, seed};
use goober_protocol::search::SearchKind;
use goober_search::{MESSAGE_CHARS, MESSAGE_KINDS, SESSION_KINDS, TEXTS, Use};
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

#[test]
fn fts5_in_bundled_build() {
    let desk = Desk::new();
    let db = raw(desk.path());
    let (fts5, version): (i64, String) = db
        .query_row(
            "SELECT sqlite_compileoption_used('ENABLE_FTS5'), sqlite_version()",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("reads");
    assert_eq!(fts5, 1);
    let mut parts = version
        .split('.')
        .map(|part| part.parse::<u32>().expect("a number"));
    let version = (parts.next(), parts.next());
    assert!(version >= (Some(3), Some(43)), "{version:?}");
}

/// A later unit that adds a text, a kind of message or a kind of session fails
/// here until it has said whether that can be found.
#[test]
fn every_text_is_decided_on() {
    let desk = Desk::new();
    let db = raw(desk.path());
    let mut columns = db
        .prepare(
            "SELECT m.name, c.name FROM sqlite_schema AS m, pragma_table_info(m.name) AS c
             WHERE m.type = 'table' AND m.name NOT LIKE 'search_%'
               AND c.name LIKE '%\\_content\\_id' ESCAPE '\\'",
        )
        .expect("prepares");
    let columns: BTreeSet<(String, String)> = columns
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    let decided: BTreeSet<_> = TEXTS
        .iter()
        .map(|(table, column, _)| ((*table).to_owned(), (*column).to_owned()))
        .collect();
    assert_eq!(decided.len(), TEXTS.len(), "one of them is listed twice");
    assert_eq!(
        columns, decided,
        "decide in goober-search/src/catalog.rs whether each of these can be found"
    );

    for (table, kinds) in [("message", MESSAGE_KINDS), ("session", SESSION_KINDS)] {
        let sql: String = db
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .expect("reads");
        let (_, list) = sql.split_once("(kind IN (").expect("a list of kinds");
        let (list, _) = list.split_once(')').expect("an end");
        let list: BTreeSet<_> = list
            .split(',')
            .map(|kind| kind.trim().trim_matches('\''))
            .collect();
        let decided: BTreeSet<_> = kinds.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(list, decided, "decide in catalog.rs about each {table}");
    }
}

/// The words of the history's texts are in the index, or they are in no table
/// of it, just as the list says.
#[test]
fn every_text_is_where_the_list_says() {
    let desk = Desk::new();
    let world = seed(&desk.store);
    let db = raw(desk.path());
    // Which texts each column has now.
    let mut used = BTreeMap::<String, Vec<Use>>::new();
    for (table, column, what) in TEXTS {
        let mut ids = db
            .prepare(&format!(
                "SELECT {column} FROM {table} WHERE {column} IS NOT NULL"
            ))
            .expect("prepares");
        let ids = ids.query_map([], |row| row.get::<_, String>(0));
        for id in ids.expect("runs") {
            used.entry(id.expect("reads")).or_default().push(*what);
        }
    }
    let index = [
        "SELECT block FROM search_fts_data",
        "SELECT CAST(term AS BLOB) FROM search_fts_idx",
        "SELECT sz FROM search_fts_docsize",
        "SELECT CAST(concat(k, v) AS BLOB) FROM search_fts_config",
        "SELECT CAST(concat_ws('|', kind, ref_id, scope_id) AS BLOB) FROM search_doc",
        "SELECT CAST(concat_ws('|', title, body) AS BLOB) FROM search_text",
    ];
    let index: Vec<u8> = index
        .iter()
        .flat_map(|sql| {
            let mut rows = db.prepare(sql).expect("prepares");
            let rows = rows.query_map([], |row| row.get::<_, Vec<u8>>(0));
            rows.expect("runs")
                .flat_map(|row| row.expect("reads"))
                .collect::<Vec<_>>()
        })
        .collect();
    let (mut found, mut kept_out) = (0, 0);
    for (name, id, canary) in world.texts() {
        // Not a use of a column, but of two kinds of message, of a name that was
        // replaced, and of what a document said before.
        const NOT_FOUND: [&str; 5] = [
            "notice",
            "told",
            "document first title",
            "document first text",
            "document text",
        ];
        let uses = used.get(id.as_str()).map_or(&[][..], Vec::as_slice);
        let finds =
            uses.iter().any(|what| !matches!(what, Use::Never(_))) && !NOT_FOUND.contains(&name);
        let pieces = canary.pieces_in(&index);
        if finds {
            let typed = canary.text.split(' ').next().expect("a word");
            assert_eq!(desk.find(typed).groups.len(), 1, "{name}");
            assert!(pieces > 0, "{name}");
            found += 1;
        } else {
            assert_eq!(pieces, 0, "{name} is in the index");
            let typed = canary.text.split(' ').next().expect("a word");
            assert_eq!(desk.find(typed).groups, [], "{name}");
            kept_out += 1;
        }
    }
    assert!(found >= 20 && kept_out >= 35, "{found} and {kept_out}");
}

#[test]
fn index_incremental() {
    let desk = Desk::new();
    let channel = desk.channel("Growth", "everything about signing up");
    let (project, _) = desk.project(&channel, "checkout", "the way to pay");
    let agent = desk.agent("margo", "Margo Plans");
    let session = desk.session(&project, "Payment step");
    let thread = desk.thread(&session, "Older phones");
    let message = desk.message(&session, "Give saved cards their own table");
    assert_eq!(postings(desk.path()), expected(desk.path()));

    for (typed, found) in [
        ("growth", "channel: [Growth]"),
        ("signing", "channel: Growth | everything about [signing] up"),
        ("checkout", "project: [checkout]"),
        ("pay", "project: checkout | the way to [pay]"),
        ("plans", "agent: Margo [Plans] | margo"),
        ("older", "thread: [Older] phones"),
        ("cards", "message: | Give saved [cards] their own table"),
    ] {
        assert!(desk.lines(typed).contains(&found.to_owned()), "{typed}");
    }

    // Each gets another name. The old words are gone with the same command.
    let rows: [(&str, &Id, &str, ContentKind); 5] = [
        ("channel", &channel, "name_content_id", ContentKind::NAME),
        ("project", &project, "name_content_id", ContentKind::NAME),
        ("agent", &agent, "handle_content_id", ContentKind::HANDLE),
        ("session", &session, "title_content_id", ContentKind::TITLE),
        ("thread", &thread, "title_content_id", ContentKind::TITLE),
    ];
    for (table, id, column, kind) in rows {
        desk.change(table, id, vec![(column, To::Text(kind, "quokka"))]);
        assert_eq!(postings(desk.path()), expected(desk.path()), "{table}");
    }
    assert_eq!(desk.find("quokka").groups.len(), 5);
    for old in ["growth", "checkout", "payment", "older"] {
        assert_eq!(desk.lines(old), [""; 0], "{old}");
    }
    // A change that has nothing to do with words writes nothing.
    let numbers = || -> Vec<(i64, i64)> {
        let db = raw(desk.path());
        let mut rows = db
            .prepare("SELECT id, updated_seq FROM search_doc ORDER BY id")
            .expect("prepares");
        let rows = rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)));
        rows.expect("runs")
            .collect::<Result<_, _>>()
            .expect("reads")
    };
    let before = numbers();
    desk.change(
        "session",
        &session,
        vec![("state", To::Value("closed".into()))],
    );
    desk.change("agent", &agent, vec![("archived", To::Value(true.into()))]);
    assert_eq!(numbers(), before);

    // A purge takes one text, and the rest of the document stays.
    desk.purge("project", "name_content_id", &project);
    assert_eq!(postings(desk.path()), expected(desk.path()));
    let left = &desk.find("pay").groups[0].hits[0];
    assert_eq!((left.id.as_str(), &left.title), (project.as_str(), &None));
    desk.purge("project", "purpose_content_id", &project);
    for (table, id, column, _) in rows.into_iter().filter(|it| it.0 != "project") {
        desk.purge(table, column, id);
        assert_eq!(postings(desk.path()), expected(desk.path()), "{table}");
    }
    desk.purge("message", "body_content_id", &message);
    assert_eq!(postings(desk.path()), expected(desk.path()));
    assert_eq!(desk.lines("quokka"), [""; 0]);
    assert_eq!(desk.lines("margo plans").len(), 1, "the name is left");
    assert_eq!(desk.find("cards").groups, []);

    // What a command has written so far goes when the index cannot follow, and
    // the other way round.
    let before = (postings(desk.path()), events(&desk));
    for (fault, what) in [
        ("search_doc", "the index fails after the projection"),
        ("purge_pending", "the command fails after the index"),
    ] {
        raw(desk.path())
            .execute_batch(&format!(
                "CREATE TRIGGER fault BEFORE INSERT ON {fault}
                 BEGIN SELECT RAISE(ABORT, 'injected'); END"
            ))
            .expect("creates");
        let of = session.clone();
        let failed = desk.store.write(move |tx| {
            let title = tx.text(ContentKind::TITLE, "Never to be seen");
            let row = RowChange::update(
                "session",
                [("id", (&of).into())],
                [("title_content_id", (&title).into())],
            );
            tx.append(NewEvent::new(Actor::User, "test.wrote", "session", &of).row(row))?;
            tx.purge(Actor::User, [])?;
            Ok::<_, StoreError>(())
        });
        assert!(matches!(failed, Err(StoreError::Constraint(_))), "{what}");
        raw(desk.path())
            .execute_batch("DROP TRIGGER fault")
            .expect("drops");
        assert!((postings(desk.path()), events(&desk)) == before, "{what}");
        assert_eq!(desk.lines("never"), [""; 0]);
    }
}

fn events(desk: &Desk) -> i64 {
    raw(desk.path())
        .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
        .expect("counts")
}

/// A row can go away, and a command can name it by something else than its id.
#[test]
fn a_row_that_goes_takes_its_document_along() {
    let desk = Desk::new();
    let channel = desk.channel("Growth", "");
    let (one, kept) = desk.project(&channel, "quokka", "");
    let (two, gone) = desk.project(&channel, "wombat", "");
    desk.files(&kept, &["quokka.rs"]);
    desk.files(&gone, &["wombat.rs"]);
    assert_eq!(desk.lines("wombat").len(), 2);
    let project = two.clone();
    let write = move |tx: &mut WriteTx<'_>| {
        let event = NewEvent::new(Actor::System, "test.taken_back", "project", &project);
        tx.append(
            event
                .row(RowChange::delete(
                    "workspace",
                    [("project_id", (&project).into())],
                ))
                .row(RowChange::delete(
                    "project",
                    [("channel_id", (&channel).into()), ("id", (&project).into())],
                )),
        )?;
        Ok::<_, StoreError>(())
    };
    desk.store.write(write).expect("writes");
    assert_eq!(desk.lines("wombat"), [""; 0]);
    assert_eq!(desk.lines("quokka").len(), 2, "and only its own");

    // The same for a change.
    let project = one.clone();
    let write = move |tx: &mut WriteTx<'_>| {
        let name = tx.text(ContentKind::NAME, "numbat");
        let event = NewEvent::new(Actor::System, "test.renamed", "project", &project);
        let row = RowChange::update(
            "project",
            [("id", (&project).into()), ("state", "open".into())],
            [("name_content_id", (&name).into())],
        );
        tx.append(event.row(row))
    };
    desk.store.write(write).expect("writes");
    assert_eq!(desk.lines("numbat"), ["project: [numbat]"]);
}

/// Only what a document says now, and all of that, however far down it is.
#[test]
fn a_document_is_found_by_its_newest_version() {
    let desk = Desk::new();
    let project = desk.place();
    let long = "filler\n".repeat(MESSAGE_CHARS);
    let first = format!("{long}bilby\n");
    let document = desk.plan_document(&project, "Quokka plan", &first);
    let found = desk.find("bilby");
    let hit = &found.groups[0].hits[0];
    assert_eq!((&*hit.id, &*hit.state), (document.as_str(), "active"));
    assert_eq!(hit.project_id.as_deref(), Some(project.as_str()));
    let excerpt = hit.excerpt.as_ref().expect("the part that matches");
    let shown = common::marked(excerpt);
    assert!(shown.starts_with("\u{2026}filler "), "{shown}");
    assert!(shown.ends_with(" [bilby] "), "{shown}");
    // By its title it is found without a part of its text.
    assert_eq!(desk.lines("quokka"), ["plan_document: [Quokka] plan"]);

    desk.plan_version(&document, "Numbat plan", "wombat\n");
    for old in ["bilby", "filler", "quokka"] {
        assert_eq!(desk.lines(old), [""; 0], "{old}");
    }
    assert_eq!(
        desk.lines("wombat"),
        ["plan_document: Numbat plan | [wombat] "]
    );
    assert_eq!(postings(desk.path()), expected(desk.path()));
}

#[test]
fn search_message_cap() {
    let desk = Desk::new();
    let project = desk.place();
    let session = desk.session(&project, "");
    // Letters of two and of three bytes, so that bytes are no measure.
    for letter in ["\u{e9}", "\u{ac00}", "x"] {
        let filler = format!("{letter} ").repeat((MESSAGE_CHARS - 6) / 2);
        assert_eq!(filler.chars().count(), MESSAGE_CHARS - 6);
        // The last word that is in, the first that is out, and one across.
        let text = format!("{filler}inside outside");
        let message = desk.message(&session, &text);
        assert_eq!(desk.find("inside").groups[0].hits[0].id, message.as_str());
        assert_eq!(desk.find("outside").groups, []);
        desk.purge("message", "body_content_id", &message);
        let message = desk.message(&session, &format!("{filler}across"));
        assert_eq!(desk.find("across").groups.len(), 1);
        desk.purge("message", "body_content_id", &message);
        let message = desk.message(&session, &format!("{filler}acrossed"));
        assert_eq!(desk.find("acrossed").groups, []);
        assert_eq!(desk.find("across").groups.len(), 1, "as far as it goes");
        desk.purge("message", "body_content_id", &message);
    }

    // Kinds that are never found, and a session that nothing is found in.
    for (kind, _) in MESSAGE_KINDS {
        let message = desk.message_of_kind(&session, kind, "quokka");
        let found = ["chat", "merge", "recap", "handoff", "review"].contains(kind);
        assert_eq!(
            desk.find("quokka").groups.len(),
            usize::from(found),
            "{kind}"
        );
        desk.purge("message", "body_content_id", &message);
    }
    let own = desk.add(
        "session",
        vec![
            ("kind", To::Value("assistant".into())),
            ("title_content_id", To::Text(ContentKind::TITLE, "quokka")),
        ],
    );
    desk.thread(&own, "quokka");
    for (kind, _) in MESSAGE_KINDS {
        desk.message_of_kind(&own, kind, "quokka");
    }
    assert_eq!(desk.find("quokka").groups, []);
    let file = read_raw(&common::database(desk.path()));
    let wal = read_raw(&desk.path().join("goober.db-wal"));
    let is_in = |file: &[u8]| file.windows(6).any(|part| part == b"quokka");
    assert!(
        is_in(&file) || is_in(&wal),
        "it is somewhere, only not found"
    );
    assert!(
        !postings(desk.path())
            .iter()
            .any(|it| it.5.starts_with("quo"))
    );
}

/// A reply is written in pieces and indexed once.
#[test]
fn a_reply_is_indexed_when_it_is_done() {
    let desk = Desk::new();
    let project = desk.place();
    let session = desk.session(&project, "");
    let agent = desk.agent("ana", "Ana");
    let reply = desk.add(
        "message",
        vec![
            ("session_id", To::Value((&session).into())),
            ("kind", To::Value("chat".into())),
            ("author", To::Value("agent".into())),
            ("agent_id", To::Value((&agent).into())),
            ("state", To::Value("streaming".into())),
            ("placed_seq", To::Value(Value::SEQ)),
        ],
    );
    let index = || -> (i64, i64) {
        raw(desk.path())
            .query_row(
                "SELECT (SELECT max(id) FROM search_doc), (SELECT sum(length(block)) FROM search_fts_data)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("reads")
    };
    let before = index();
    for part in ["One quokka ", "two quokkas "] {
        let of = reply.clone();
        let write = move |tx: &mut WriteTx<'_>| {
            let part = tx.text(ContentKind::MESSAGE, part);
            let event = NewEvent::new(Actor::Agent, "message.part_saved", "message", &of);
            tx.append(event.data("content_id", &part))
        };
        desk.store.write(write).expect("writes");
    }
    assert_eq!(index(), before, "parts leave the index alone");
    assert_eq!(desk.find("quokka").groups, []);
    desk.change(
        "message",
        &reply,
        vec![
            (
                "body_content_id",
                To::Text(ContentKind::MESSAGE, "One quokka two quokkas"),
            ),
            ("state", To::Value("complete".into())),
        ],
    );
    assert_eq!(index().0, before.0 + 1);
    assert_eq!(
        desk.lines("quokkas"),
        ["message: | One quokka two [quokkas]"]
    );
}

/// Whatever somebody writes, the command goes through and the text is found by
/// what there is to find in it.
#[test]
fn no_text_can_make_a_command_fail() {
    let desk = Desk::new();
    let project = desk.place();
    let session = desk.session(&project, "");
    let long_word = "w".repeat(100_000);
    let accents = format!("a{}", "\u{301}".repeat(50_000));
    let all: String = (0..0x1_1000).filter_map(char::from_u32).collect();
    let marks: String = (0xFDD0..=0xFDEF).filter_map(char::from_u32).collect();
    for (text, typed) in [
        ("", ""),
        (" \n\t ", ""),
        ("\0", ""),
        ("before\0after", "after"),
        (&long_word, "www"),
        (&accents, "a"),
        (&all, "abcdefghijklmnopqrstuvwxyz"),
        (&marks, ""),
        ("\u{FDD0}x\u{FDD1}", "x"),
        ("\u{FFFF}y", "y"),
        // Private use counts as letters.
        ("\u{10FFFF}y", "\u{10FFFF}"),
        ("\"quoted\" OR NEAR(a, b) * ^ title:", "near"),
        ("'); DROP TABLE search_doc; --", "drop table"),
        ("\u{202E}gnitfil", "gnitfil"),
        (
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} family",
            "family",
        ),
        (&"付".repeat(50_000), "付付"),
        (&"a ".repeat(50_000), "a a a"),
        (&"\u{e9}\u{301}".repeat(20_000), "eee"),
    ] {
        let message = desk.message(&session, text);
        let thread = desk.thread(&session, text);
        let shown: String = text.chars().take(20).collect();
        if !typed.is_empty() {
            let found = desk.find(typed);
            let has = |kind, id: &Id| {
                let hits = common::group(&found, kind);
                hits.iter().any(|hit| hit.id == id.as_str())
            };
            assert!(has(SearchKind::Message, &message), "{shown:?}");
            assert!(has(SearchKind::Thread, &thread), "{shown:?}");
        }
        desk.purge("message", "body_content_id", &message);
        desk.purge("thread", "title_content_id", &thread);
    }
    let documents: i64 = raw(desk.path())
        .query_row(
            "SELECT count(*) FROM search_doc WHERE kind = 'message'",
            [],
            |row| row.get(0),
        )
        .expect("counts");
    assert_eq!(documents, 0);
}

/// Commands of every sort in an order that nobody has thought of, and after
/// each few of them the index is compared with one that is worked out from the
/// projections by the test, and at the end with one that was made again.
#[test]
fn index_after_random_histories() {
    const WORDS: [&str; 12] = [
        "quokka",
        "wombat",
        "numbat",
        "quoll",
        "Caf\u{e9}",
        "cafe",
        "a-b",
        "src/x.rs",
        "42",
        "QUOKKA",
        "wo",
        "\u{1F600}",
    ];
    for seed in 1..=6u64 {
        let desk = Desk::new();
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut rows: BTreeMap<&str, Vec<Id>> = BTreeMap::new();
        rows.insert("channel", vec![desk.channel("first", "")]);
        for turn in 0..160 {
            let text = (0..dice.below(4))
                .map(|_| *dice.pick(&WORDS))
                .collect::<Vec<_>>()
                .join(" ");
            let some = |dice: &mut Dice, rows: &BTreeMap<&str, Vec<Id>>, table: &str| {
                let rows = rows.get(table).filter(|rows| !rows.is_empty())?;
                Some(dice.pick(rows).clone())
            };
            let column = |table: &str| match table {
                "session" | "thread" => ("title_content_id", ContentKind::TITLE),
                "message" => ("body_content_id", ContentKind::MESSAGE),
                _ => ("name_content_id", ContentKind::NAME),
            };
            match dice.below(14) {
                12 => {
                    if let Some(project) = some(&mut dice, &rows, "project") {
                        let document = desk.plan_document(&project, &text, "numbat");
                        rows.entry("plan_document").or_default().push(document);
                    }
                }
                13 => {
                    if let Some(document) = some(&mut dice, &rows, "plan_document") {
                        match dice.below(4) {
                            0 => desk.purge("plan_document_version", "body_content_id", &{
                                let sql = "SELECT id FROM plan_document_version
                                   WHERE document_id = ?1 ORDER BY version DESC LIMIT 1";
                                let newest: String = raw(desk.path())
                                    .query_row(sql, [document.as_str()], |row| row.get(0))
                                    .expect("reads");
                                Id::parse(&newest).expect("an id")
                            }),
                            _ => desk.plan_version(&document, "wombat", &text),
                        }
                    }
                }
                0 => rows.entry("agent").or_default().push({
                    let handle = format!("a{turn}");
                    desk.agent(&handle, &text)
                }),
                1 => rows
                    .entry("channel")
                    .or_default()
                    .push(desk.channel(&text, "wombat")),
                2 => {
                    let channel = some(&mut dice, &rows, "channel").expect("the first");
                    let project = desk.project(&channel, &text, "quoll").0;
                    rows.entry("project").or_default().push(project);
                }
                3 | 4 => {
                    if let Some(project) = some(&mut dice, &rows, "project") {
                        let session = desk.session(&project, &text);
                        rows.entry("session").or_default().push(session);
                    }
                }
                5 => {
                    if let Some(session) = some(&mut dice, &rows, "session") {
                        let thread = desk.thread(&session, &text);
                        rows.entry("thread").or_default().push(thread);
                    }
                }
                6 | 7 => {
                    if let Some(session) = some(&mut dice, &rows, "session") {
                        let kind = dice.pick(MESSAGE_KINDS).0;
                        let message = desk.message_of_kind(&session, kind, &text);
                        rows.entry("message").or_default().push(message);
                    }
                }
                // Another name, or none.
                8 | 9 => {
                    let table = *dice.pick(&["agent", "channel", "project", "session", "thread"]);
                    let (name, kind) = column(table);
                    if let Some(id) = some(&mut dice, &rows, table) {
                        let to = match table {
                            "session" | "thread" if dice.below(4) == 0 => To::Value(Value::NULL),
                            _ => To::Text(kind, &text),
                        };
                        desk.change(table, &id, vec![(name, to)]);
                    }
                }
                10 => {
                    if let Some(id) = some(&mut dice, &rows, "session") {
                        desk.change("session", &id, vec![("state", To::Value("closed".into()))]);
                    }
                }
                _ => {
                    let table = *dice.pick(&["agent", "project", "session", "thread", "message"]);
                    let (name, _) = column(table);
                    let sql = format!("SELECT {name} IS NOT NULL FROM {table} WHERE id = ?1");
                    if let Some(id) = some(&mut dice, &rows, table) {
                        let has_text: bool = raw(desk.path())
                            .query_row(&sql, [id.as_str()], |row| row.get(0))
                            .expect("reads");
                        if has_text {
                            desk.purge(table, name, &id);
                        }
                    }
                }
            }
            if turn % 8 == 0 {
                let (is, should) = (postings(desk.path()), expected(desk.path()));
                assert!(is == should, "seed {seed}, turn {turn}");
            }
        }
        let followed = postings(desk.path());
        assert!(followed == expected(desk.path()), "seed {seed}");
        assert!(followed.len() > 100, "seed {seed}: {}", followed.len());
        assert_eq!(goober_search::needed(&desk.store).expect("looks"), None);
        common::history::projections(desk.path());
        desk.store.rebuild_projections().expect("rebuilds");
        goober_search::Rebuild::begin(&desk.store, Actor::User, goober_search::Reason::Requested)
            .and_then(|rebuild| rebuild.finish(&desk.store))
            .expect("makes the index again");
        assert!(postings(desk.path()) == followed, "seed {seed}");
    }
}

/// Words of a name that was replaced are in the index's files until a purge,
/// and a purge of anything else takes them away as well.
#[test]
fn a_purge_also_removes_words_that_were_replaced() {
    let desk = Desk::new();
    let project = desk.place();
    let session = desk.session(&project, "");
    let (old, other) = (Canary::new(), Canary::new());
    let rename = |canary: &Canary| {
        let title = To::Text(ContentKind::TITLE, &canary.text);
        desk.change("session", &session, vec![("title_content_id", title)]);
    };
    rename(&old);
    let old_id: String = raw(desk.path())
        .query_row("SELECT title_content_id FROM session", [], |row| row.get(0))
        .expect("reads");
    rename(&other);
    assert!(!old.files(desk.path()).is_empty());
    // The title itself is still in the store, as every replaced text is. This
    // deletes it, and no document points at it any more.
    let old_id = goober_store::ContentId::parse(&old_id).expect("an id");
    let outcome = desk.store.purge(Actor::User, &[old_id]).expect("purges");
    assert_eq!(outcome, goober_store::PurgeOutcome::Finished);
    assert_eq!(old.files(desk.path()), []);
    assert_eq!(
        desk.find(other.text.split(' ').next().expect("a word"))
            .groups
            .len(),
        1
    );
    // And it does not come back with the next start.
    let desk = desk.reopen();
    assert_eq!(old.files(desk.path()), []);
}
