//! A document that says something else in every place where a document can say
//! anything, and a look for that everywhere.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::delivery::Follower;
use crate::plan_documents::Write;
use crate::search::{Finds, files_with_letters, index, index_bytes};
use crate::workspace::App;

pub use index::Canary;

/// A document with every kind of text, each with a word of its own.
pub struct Full {
    pub document: Value,
    /// By where it is.
    pub words: Vec<(&'static str, Canary)>,
    /// The change that waits.
    pub waits: Value,
}

impl Full {
    /// Begun by this agent. Its last version is the fifth.
    pub fn new(app: &mut Follower, session: &str, by: &Value) -> Self {
        let names = [
            "first title",
            "first text",
            "second text",
            "title now",
            "text now",
            "change that was left",
            "change that was taken",
            "change that waits",
        ];
        let words: Vec<_> = names.into_iter().map(|it| (it, Canary::new())).collect();
        let word = |name: &str| {
            let found = words.iter().find(|it| it.0 == name);
            found.expect("a name").1.text.clone()
        };
        let new = json!({
            "by": by, "session": session, "title": word("first title"),
            "text": format!("{}\nPlain\n", word("first text")),
        });
        let document = app.value("test.docs_create", new);
        app.save(&document, &format!("{}\nPlain\n", word("second text")));
        let title = json!({"id": document["id"], "title": word("title now")});
        app.value("docs.rename", title);
        let change = |name: &str| json!([{"old": word("second text"), "new": word(name)}]);
        let left = app.propose(by, &document, change("change that was left"));
        app.value("docs.leave", left);
        let taken = app.propose(by, &document, change("change that was taken"));
        app.value("docs.take", taken);
        app.save(&document, &format!("{}\nPlain\n", word("text now")));
        let last = json!([{"old": word("text now"), "new": word("change that waits")}]);
        let waits = app.propose(by, &document, last);
        assert_eq!(app.document(&document)["version"], 5);
        Self {
            document,
            words,
            waits,
        }
    }

    pub fn canaries(&self) -> Vec<&Canary> {
        self.words.iter().map(|it| &it.1).collect()
    }

    /// As the search says it.
    pub fn found(&self) -> String {
        format!(
            "plan_document {}",
            self.document["id"].as_str().expect("an id")
        )
    }

    /// What it says now is found, and what it said before is not.
    pub fn check_found(&self, app: &mut Follower) {
        for (name, canary) in &self.words {
            let is_now = ["title now", "text now"].contains(name);
            let expected: &[String] = if is_now { &[self.found()] } else { &[] };
            assert_eq!(app.finds(first_word(canary)), expected, "{name}");
        }
    }
}

/// Tells the threads of a test that the text is gone, also when the test fails
/// before that. Otherwise they would write for ever.
pub struct GoneAtLast<'a>(pub &'a AtomicBool);

impl Drop for GoneAtLast<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

pub fn first_word(canary: &Canary) -> &str {
    canary.text.split(' ').next().expect("a word")
}

/// What a migration would have left beside the database. A purge reaches it too.
pub fn back_up(dir: &Path) {
    let copy = dir.join("goober.db.bak");
    index::raw(dir)
        .execute("VACUUM INTO ?1", [copy.to_str().expect("UTF-8")])
        .expect("copies");
}

/// Every column of every table that has a piece of this, as `table.column`,
/// whoever's table it is.
pub fn columns_with(dir: &Path, canary: &Canary) -> Vec<String> {
    let db = index::raw(dir);
    let names = |sql: &str, of: &[&str]| -> Vec<String> {
        let mut names = db.prepare(sql).expect("prepares");
        let names = names.query_map(rusqlite::params_from_iter(of), |row| row.get(0));
        let names = names.expect("runs").map(|name| name.expect("reads"));
        names.collect()
    };
    let mut found = Vec::new();
    let tables = names("SELECT name FROM sqlite_schema WHERE type = 'table'", &[]);
    assert!(tables.iter().any(|it| it == "content") && tables.len() > 40);
    for table in tables {
        for column in names("SELECT name FROM pragma_table_info(?1)", &[&table]) {
            let sql = format!(
                "SELECT CAST(\"{column}\" AS BLOB) FROM \"{table}\" WHERE \"{column}\" IS NOT NULL"
            );
            let mut rows = db.prepare(&sql).expect("prepares");
            let rows = rows.query_map([], |row| row.get::<_, Vec<u8>>(0));
            let mut rows = rows.expect("runs").map(|row| row.expect("reads"));
            if rows.any(|bytes| canary.pieces_in(&bytes) > 0) {
                found.push(format!("{table}.{column}"));
            }
        }
    }
    found
}

/// That each of these is somewhere: in the database and in the backup, and in a
/// column where a text belongs.
pub fn check_there(dir: &Path, canaries: &[&Canary]) {
    back_up(dir);
    for canary in canaries {
        let columns = columns_with(dir, canary);
        assert!(columns.contains(&"content.body".to_owned()), "{columns:?}");
        assert!(files_with_letters(dir, canary).len() >= 2);
        // Not one of them is in an event.
        assert!(
            columns.iter().all(|it| !it.starts_with("events.")),
            "{columns:?}"
        );
    }
}

/// That none of these is anywhere: in no column, no byte of the index, no file of
/// the engine's, and no result.
pub fn check_gone(app: &mut Follower, dir: &Path, canaries: &[&Canary]) {
    let all = Canary::any_of(canaries.iter().copied());
    assert_eq!(columns_with(dir, &all), [""; 0]);
    assert_eq!(all.pieces_in(&index_bytes(dir)), 0);
    assert_eq!(files_with_letters(dir, &all), [""; 0]);
    for canary in canaries {
        assert_eq!(app.finds(first_word(canary)), [""; 0]);
    }
}
