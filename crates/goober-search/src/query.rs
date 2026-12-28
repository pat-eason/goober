//! Looking something up.
//!
//! What was typed becomes words first, and only these words go into the search
//! expression, each in quotes. So nothing that anybody types is an operator.
//!
//! Results come in three classes, and within a class the better score is first:
//!
//! 1. The title is exactly what was typed, apart from case, accents and the
//!    signs between words. For an agent its handle counts as a title too.
//! 2. All of it is in the title.
//! 3. All of it is somewhere.
//!
//! The score is SQLite's `bm25`, with a word in the title worth five elsewhere.
//! Where it is the same, the newer thing comes first. The order never depends on
//! when something was put into the index.
//!
//! Every copy of a repository has the same files. So within a class the files of
//! the project that the user is in come first, whatever their score is.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::slice;

use goober_protocol::search::{SearchGroup, SearchHit, SearchKind, SearchLimits};
use goober_store::{Id, Row, Store, StoreError};
use serde_json::json;

use crate::Rows;
use crate::docs::first;
use crate::files::path_in;
use crate::hits::{self, Raw};
use crate::lens::{Lens, Term};
use crate::marks;
use crate::rebuild::is_damaged;
use crate::spread::Spread;

/// Where to look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Everything,
    /// A channel, its projects and everything in them.
    Channel(Id),
    /// These projects and everything in them. One that does not exist is an
    /// error, so that nobody takes a wrong id for an empty project.
    Projects(Vec<Id>),
}

/// What to look for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// What somebody typed. Nothing in it has a special meaning.
    pub text: String,
    pub kinds: Vec<SearchKind>,
    pub scope: Scope,
    /// The most results of each kind.
    pub limit: usize,
    /// The project that the user is in. One that does not exist is near nothing.
    pub near: Option<Id>,
}

/// What was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The number of the last event that the search could see.
    pub seq: u64,
    /// The one with the best result first.
    pub groups: Vec<SearchGroup>,
}

/// Why nothing was looked up.
#[derive(Debug)]
pub enum SearchError {
    NoSuchChannel,
    NoSuchProject,
    Store(StoreError),
}

impl From<StoreError> for SearchError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// Titles are asked for first and by themselves. That finds the second class,
/// and is quick because few words are in titles.
const IN_TITLE: &str = "{title} : ";

/// The order of two classes of results, the better one first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    Exact,
    InTitle,
    Somewhere,
}

/// How good a document that matches is.
#[derive(Debug, Clone, Copy)]
struct Rank<'a> {
    class: Class,
    /// A file of the project that the user is in.
    is_near: bool,
    /// Smaller is better.
    score: f64,
    id: &'a str,
}

impl Rank<'_> {
    fn order(&self, kind: SearchKind, other: &Rank<'_>) -> Ordering {
        let by_id = match kind {
            SearchKind::File => self.id.cmp(other.id),
            // Ids of everything else begin with the time.
            _ => other.id.cmp(self.id),
        };
        self.class
            .cmp(&other.class)
            .then(other.is_near.cmp(&self.is_near))
            .then(self.score.total_cmp(&other.score))
            .then(by_id)
    }
}

/// A document that matches.
#[derive(Debug, Clone, PartialEq)]
struct Match {
    class: Class,
    is_near: bool,
    score: f64,
    id: String,
}

impl Match {
    fn rank(&self) -> Rank<'_> {
        Rank {
            class: self.class,
            is_near: self.is_near,
            score: self.score,
            id: &self.id,
        }
    }
}

/// The best matches of one kind.
#[derive(Default)]
struct Best {
    matches: Vec<Match>,
    total: u64,
}

impl Best {
    /// Nearly all documents that match are not among the best ones, so nothing
    /// is copied before that is known.
    fn add(&mut self, kind: SearchKind, limit: usize, rank: Rank<'_>) {
        self.total += 1;
        let place = self
            .matches
            .partition_point(|it| it.rank().order(kind, &rank) == Ordering::Less);
        if place < limit {
            self.matches.truncate(limit - 1);
            let new = Match {
                class: rank.class,
                is_near: rank.is_near,
                score: rank.score,
                id: rank.id.to_owned(),
            };
            self.matches.insert(place, new);
        }
    }
}

/// Look something up. It takes one read, and the index is not touched.
///
/// [`StoreError::Corrupt`] means that the index is damaged, as far as anybody
/// can tell from here. Tell the store with `Store::give_up_index` and make it
/// again.
pub fn search(store: &Store, query: &Query) -> Result<Found, SearchError> {
    let lens = Lens::new()?;
    let typed = first(query.text.trim(), SearchLimits::TEXT);
    let parts: Vec<&str> = typed.split_whitespace().collect();
    let terms = lens.terms(&parts, SearchLimits::TERMS)?;
    let limit = query.limit.clamp(1, SearchLimits::HITS as usize);

    // Only what has to come from one moment. Finding the marks takes as long
    // again, and by then the read has to be over: a purge waits for it.
    let (seq, found) = store.read(|r| {
        if is_damaged(r)? {
            return Err(StoreError::Corrupt.into());
        }
        let scopes = scopes(r, &query.scope)?;
        let newest = r.one("SELECT coalesce(max(seq), 0) FROM events", [], |row| {
            row.get::<_, i64>(0)
        })?;
        let near = match &query.near {
            Some(project) => trees(r, slice::from_ref(project))?,
            None => Vec::new(),
        };
        let mut found = Vec::new();
        if !terms.is_empty() {
            let search = Search {
                kinds: &query.kinds,
                scopes: scopes.as_deref(),
                limit,
                near: &near,
            };
            for (kind, best) in search.run(r, &terms, typed)? {
                let ids: Vec<_> = best.matches.iter().map(|it| it.id.clone()).collect();
                let first = best.matches.into_iter().next();
                found.push((kind, first, best.total, hits::read(r, kind, &ids)?));
            }
        }
        Ok::<_, SearchError>((newest.unwrap_or(0).unsigned_abs(), found))
    })?;

    let mut found: Vec<_> = found
        .into_iter()
        .filter_map(|(kind, best, total, raw)| Some((kind, best?, total, raw)))
        .filter(|(.., raw)| !raw.is_empty())
        .collect();
    found.sort_by(|(kind, a, ..), (other, b, ..)| {
        let better = a.class.cmp(&b.class).then(a.score.total_cmp(&b.score));
        better.then(kind.cmp(other))
    });
    let mut groups = Vec::new();
    for (kind, _, total, raw) in found {
        let hits = mark(&lens, &terms, kind, raw)?;
        groups.push(SearchGroup { kind, total, hits });
    }
    Ok(Found { seq, groups })
}

/// The scopes that documents may be in, or None for any.
fn scopes(db: &impl Rows, scope: &Scope) -> Result<Option<String>, SearchError> {
    let projects: Vec<Id> = match scope {
        Scope::Everything => return Ok(None),
        Scope::Channel(channel) => {
            let there = db.one(
                "SELECT 1 FROM channel WHERE id = ?1",
                [channel.as_str()],
                |_| Ok(()),
            )?;
            there.ok_or(SearchError::NoSuchChannel)?;
            let ids = db.rows(
                "SELECT id FROM project WHERE channel_id = ?1",
                [channel.as_str()],
                |row| row.get::<_, String>(0),
            )?;
            ids.iter().filter_map(|it| Id::parse(it).ok()).collect()
        }
        Scope::Projects(projects) => {
            for project in projects {
                let there = db.one(
                    "SELECT 1 FROM project WHERE id = ?1",
                    [project.as_str()],
                    |_| Ok(()),
                )?;
                there.ok_or(SearchError::NoSuchProject)?;
            }
            projects.clone()
        }
    };
    let mut scopes = trees(db, &projects)?;
    scopes.extend(projects.iter().map(Id::to_string));
    if let Scope::Channel(channel) = scope {
        scopes.push(channel.to_string());
    }
    Ok(Some(json!(scopes).to_string()))
}

/// The folders of these projects.
fn trees(db: &impl Rows, projects: &[Id]) -> Result<Vec<String>, StoreError> {
    let projects: Vec<&str> = projects.iter().map(Id::as_str).collect();
    db.rows(
        "SELECT id FROM workspace WHERE project_id IN (SELECT value FROM json_each(?1))
         UNION ALL
         SELECT id FROM build_worktree WHERE project_id IN (SELECT value FROM json_each(?1))",
        [json!(projects).to_string()],
        |row| row.get(0),
    )
}

struct Search<'a> {
    kinds: &'a [SearchKind],
    /// A JSON array of ids.
    scopes: Option<&'a str>,
    limit: usize,
    /// The folders of the project that the user is in.
    near: &'a [String],
}

impl Search<'_> {
    fn run(
        &self,
        db: &impl Rows,
        terms: &[Term],
        typed: &str,
    ) -> Result<BTreeMap<SearchKind, Best>, StoreError> {
        let expression = terms.iter().map(Term::expression);
        let expression = format!("({})", expression.collect::<Vec<_>>().join(" AND "));
        let words: Vec<&str> = terms
            .iter()
            .flat_map(|term| term.words.iter().map(String::as_str))
            .collect();
        let mut best = BTreeMap::<_, Best>::new();

        let mut exact = self.exact(db, &mut best, &words, typed)?;
        exact.sort_unstable();

        // Messages have no title.
        let mut in_title = Vec::new();
        let titled = self.kinds_but(&[SearchKind::Message]);
        self.each(db, &titled, &format!("{IN_TITLE}{expression}"), "", |row| {
            if exact.binary_search(&row.number).is_err() {
                in_title.push(row.number);
                let group = best.entry(row.kind).or_default();
                group.add(row.kind, self.limit, row.rank(Class::InTitle));
            }
        })?;
        in_title.sort_unstable();

        // Sessions and threads have nothing else.
        let with_body = self.kinds_but(&[SearchKind::Session, SearchKind::Thread]);
        self.each(db, &with_body, &expression, "", |row| {
            if exact.binary_search(&row.number).is_ok()
                || in_title.binary_search(&row.number).is_ok()
            {
                return;
            }
            let class = match row.kind {
                // Name and handle are all there is to find of an agent.
                SearchKind::Agent => Class::InTitle,
                _ => Class::Somewhere,
            };
            let group = best.entry(row.kind).or_default();
            group.add(row.kind, self.limit, row.rank(class));
        })?;
        Ok(best)
    }

    /// Titles that have these words and no others. Returns their numbers.
    fn exact(
        &self,
        db: &impl Rows,
        best: &mut BTreeMap<SearchKind, Best>,
        words: &[&str],
        typed: &str,
    ) -> Result<Vec<i64>, StoreError> {
        let mut numbers = Vec::new();
        let agents = self.kinds.contains(&SearchKind::Agent) && self.scopes.is_none();
        let handle = typed.strip_prefix('@').unwrap_or(typed);
        let mut with_handle = None;
        if agents && !handle.is_empty() {
            let found = db.one(
                "SELECT d.id, d.ref_id FROM agent AS a
                   JOIN search_doc AS d ON d.kind = 'agent' AND d.ref_id = a.id
                 WHERE a.handle = ?1 COLLATE NOCASE",
                [handle],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )?;
            if let Some((number, id)) = found {
                let group = best.entry(SearchKind::Agent).or_default();
                let rank = Rank {
                    class: Class::Exact,
                    is_near: false,
                    // Better than any name, because nothing else can have it.
                    score: f64::NEG_INFINITY,
                    id: &id,
                };
                group.add(SearchKind::Agent, self.limit, rank);
                numbers.push(number);
                with_handle = Some(number);
            }
        }

        // `sz` begins with the number of words in the title, as long as that is
        // less than 128. The store makes these rows and nobody else reads them
        // this way, so there is a test for it.
        let count = u8::try_from(words.len()).unwrap_or(0);
        let titled = self.kinds_but(&[SearchKind::Message]);
        self.each(
            db,
            &titled,
            &format!("{IN_TITLE}^\"{}\"", words.join(" ")),
            &format!(
                "AND (SELECT substr(sz, 1, 1) FROM search_fts_docsize WHERE id = f.rowid)
                   = x'{count:02x}'"
            ),
            |row| {
                if with_handle != Some(row.number) {
                    let group = best.entry(row.kind).or_default();
                    group.add(row.kind, self.limit, row.rank(Class::Exact));
                    numbers.push(row.number);
                }
            },
        )?;
        Ok(numbers)
    }

    fn kinds_but(&self, without: &[SearchKind]) -> Vec<&'static str> {
        let kinds = SearchKind::ALL.iter();
        let kinds = kinds.filter(|it| self.kinds.contains(it) && !without.contains(it));
        kinds.map(|it| it.as_str()).collect()
    }

    /// Every document of these kinds that matches. `and` is another condition,
    /// in SQL.
    fn each(
        &self,
        db: &impl Rows,
        kinds: &[&str],
        expression: &str,
        and: &str,
        mut each: impl FnMut(&Matched<'_>),
    ) -> Result<(), StoreError> {
        if kinds.is_empty() {
            return Ok(());
        }
        // `CROSS JOIN` fixes the order: the words first, and then the document
        // of each. With `ORDER BY rank` SQLite would do half of it twice.
        let sql = format!(
            "SELECT f.rowid, d.kind, d.ref_id, bm25(search_fts, 5.0, 1.0)
             FROM search_fts AS f CROSS JOIN search_doc AS d ON d.id = f.rowid
             WHERE f.search_fts MATCH ?1 AND d.kind IN ('{}')
               AND (?2 IS NULL OR d.scope_id IN (SELECT value FROM json_each(?2))) {and}",
            kinds.join("', '")
        );
        db.rows(&sql, (expression, self.scopes), |row| {
            if let Some(mut matched) = Matched::read(row)? {
                matched.is_near = matched.kind == SearchKind::File
                    && self.near.iter().any(|it| path_in(matched.id, it).is_some());
                each(&matched);
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// A document that matches, as it comes out of the index.
struct Matched<'a> {
    /// The number it has in the index for now.
    number: i64,
    kind: SearchKind,
    id: &'a str,
    score: f64,
    is_near: bool,
}

impl<'a> Matched<'a> {
    fn rank(&self, class: Class) -> Rank<'a> {
        Rank {
            class,
            is_near: self.is_near,
            score: self.score,
            id: self.id,
        }
    }

    fn read(row: &'a Row<'_>) -> rusqlite::Result<Option<Self>> {
        let Some(kind) = SearchKind::from_name(row.get_ref(1)?.as_str()?) else {
            return Ok(None);
        };
        Ok(Some(Self {
            number: row.get(0)?,
            kind,
            id: row.get_ref(2)?.as_str()?,
            score: row.get(3)?,
            is_near: false,
        }))
    }
}

/// Say which letters matched.
fn mark(
    lens: &Lens,
    terms: &[Term],
    kind: SearchKind,
    raw: Vec<Raw>,
) -> Result<Vec<SearchHit>, StoreError> {
    // Three for each result: the title, the body, and for a file the body again
    // with the words of its name apart.
    let texts = raw.iter().flat_map(|it| {
        let title = it.title.as_deref().unwrap_or_default();
        let body = it.body.as_deref().unwrap_or_default();
        let apart = match kind {
            SearchKind::File => Spread::words(body),
            _ => Spread::letters(""),
        };
        [Spread::letters(title), Spread::letters(body), apart]
    });
    let texts: Vec<_> = texts.collect();
    let found = lens.matches(&texts, terms)?;
    let hits = raw.into_iter().zip(found.chunks_exact(3));
    let hits = hits.map(|(Raw { hit, title, body }, found)| {
        let [in_title, in_body, apart] = found else {
            return hit;
        };
        let (mut in_title, mut in_body) = (in_title.clone(), in_body.clone());
        if kind == SearchKind::File {
            in_body.extend(apart.iter().cloned());
            marks::tidy(&mut in_body);
            // The name is the end of the path, so what matches there matches
            // here.
            let name = title.as_deref().map_or(0, str::len);
            let from = body.as_deref().map_or(0, str::len) - name;
            let in_name = in_body.iter().filter(|it| it.end > from);
            in_title.extend(in_name.map(|it| it.start.max(from) - from..it.end - from));
            marks::tidy(&mut in_title);
        }
        let excerpt = body.and_then(|body| match kind {
            SearchKind::Project | SearchKind::Channel | SearchKind::PlanDocument
                if in_body.is_empty() =>
            {
                None
            }
            SearchKind::Agent | SearchKind::File => Some(marks::whole(&body, &in_body)),
            _ => Some(marks::excerpt(&body, &in_body)),
        });
        SearchHit {
            title: title.map(|title| marks::whole(&title, &in_title)),
            excerpt,
            ..hit
        }
    });
    Ok(hits.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_come_first_and_the_rest_is_counted() {
        let mut best = Best::default();
        let kind = SearchKind::Session;
        let rank = |class, is_near, score, id| Rank {
            class,
            is_near,
            score,
            id,
        };
        for (class, score, id) in [
            (Class::Somewhere, -9.0, "a"),
            (Class::InTitle, -1.0, "b"),
            (Class::InTitle, -1.0, "c"),
            (Class::InTitle, -2.0, "d"),
            (Class::Exact, -0.5, "e"),
            (Class::InTitle, -0.1, "f"),
        ] {
            best.add(kind, 4, rank(class, false, score, id));
        }
        let ids: Vec<_> = best.matches.iter().map(|it| it.id.as_str()).collect();
        // Of two that are as good, the newer one.
        assert_eq!(ids, ["e", "d", "c", "b"]);
        assert_eq!(best.total, 6);

        // A file of this project before a better one of another, but not before one
        // whose name is what was typed.
        let mut best = Best::default();
        for (class, is_near, score, id) in [
            (Class::InTitle, false, -9.0, "there"),
            (Class::InTitle, true, -1.0, "here"),
            (Class::Somewhere, true, -9.0, "folder"),
            (Class::Exact, false, -0.5, "exact"),
        ] {
            best.add(SearchKind::File, 4, rank(class, is_near, score, id));
        }
        let ids: Vec<_> = best.matches.iter().map(|it| it.id.as_str()).collect();
        assert_eq!(ids, ["exact", "here", "there", "folder"]);
    }
}
