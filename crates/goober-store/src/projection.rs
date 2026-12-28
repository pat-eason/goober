//! Turning events into rows.
//!
//! An event says which rows it changes, and [`apply`] is the only code that
//! writes a projection table. Appending an event and replaying the log both go
//! through it with the same bytes, which is why a rebuild gives the same rows.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params_from_iter};
use serde_json::{Map, Value as Json};
use sha2::{Digest, Sha256};

use crate::error::{Result, StoreError};
use crate::event::PAYLOAD_VERSION;

/// The event a purge appends. Its data lists the ids of the purged text.
pub(crate) const PURGED: &str = "content.purged";
pub(crate) const PURGED_IDS: &str = "content_ids";

/// Tables that are not written by applying events. Any other table is a
/// projection, so a table added by a later migration is rebuilt by default.
const NOT_PROJECTIONS: [&str; 16] = [
    "events",
    "content",
    "content_copy",
    "purge_pending",
    "schema_version",
    // No event tells of these marks. See `viewed`.
    "file_viewed",
    // Kept by triggers on the tables that own the paths.
    "path_claim",
    "search_doc",
    "search_gone",
    "search_state",
    "search_text",
    // Nor of how tabs are arranged. See `work_layout`.
    "work_layout",
    "work_layout_ref",
    // Nor of what was put off. See `inbox`.
    "inbox_later",
    "inbox_start",
    // Nor of what the user is still writing. See `unsent`.
    "unsent",
];

/// The projection tables of the open database, read from its schema.
pub(crate) struct Catalog {
    tables: BTreeMap<String, Table>,
}

#[derive(Default)]
struct Table {
    columns: BTreeSet<String>,
    copies: Vec<CopyColumn>,
}

/// A column derived from a content row. See `content_copy` in the schema.
struct CopyColumn {
    column: String,
    content_column: String,
    form: Form,
}

#[derive(Clone, Copy)]
enum Form {
    Text,
    Sha256,
    Purged,
}

impl Catalog {
    pub(crate) fn load(db: &Connection) -> Result<Self> {
        let mut tables = BTreeMap::new();
        let mut names = db.prepare(
            "SELECT m.name, c.name FROM sqlite_schema AS m, pragma_table_info(m.name) AS c
             WHERE m.type = 'table'",
        )?;
        let mut rows = names.query([])?;
        while let Some(row) = rows.next()? {
            let (table, column): (String, String) = (row.get(0)?, row.get(1)?);
            let excluded = NOT_PROJECTIONS.contains(&table.as_str())
                || table.starts_with("search_fts")
                || table.starts_with("sqlite_");
            if !excluded {
                let table: &mut Table = tables.entry(table).or_default();
                table.columns.insert(column);
            }
        }
        let mut copies = db.prepare(
            "SELECT table_name, column_name, content_column, form FROM content_copy
             ORDER BY table_name, column_name",
        )?;
        let mut rows = copies.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            let copy = CopyColumn {
                column: row.get(1)?,
                content_column: row.get(2)?,
                form: match row.get::<_, String>(3)?.as_str() {
                    "text" => Form::Text,
                    "sha256" => Form::Sha256,
                    _ => Form::Purged,
                },
            };
            // A purge that cannot reach a copy must not look like it did.
            let table = tables
                .get_mut(&name)
                .filter(|table: &&mut Table| {
                    table.columns.contains(&copy.column)
                        && table.columns.contains(&copy.content_column)
                })
                .ok_or_else(|| {
                    StoreError::invalid(format!("content_copy names {name}.{}", copy.column))
                })?;
            table.copies.push(copy);
        }
        Ok(Self { tables })
    }

    /// The names of all projection tables.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.tables.keys().map(String::as_str)
    }
}

/// The event being applied.
#[derive(Clone, Copy)]
pub(crate) struct At {
    pub(crate) seq: i64,
    pub(crate) ts: i64,
    /// Replaying the log, where text an event refers to may have been purged.
    pub(crate) replay: bool,
}

/// A row that an event changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub table: String,
    pub key: BTreeMap<String, Json>,
}

/// Write the rows that an event's payload describes.
pub(crate) fn apply(
    db: &Connection,
    catalog: &Catalog,
    at: At,
    payload: &str,
) -> Result<Vec<Change>> {
    let payload: Json =
        serde_json::from_str(payload).map_err(|_| StoreError::invalid("payload is not JSON"))?;
    let Some(rows) = payload.get("rows").and_then(Json::as_array) else {
        return Err(StoreError::invalid("payload has no rows"));
    };
    rows.iter()
        .map(|row| apply_row(db, catalog, at, row))
        .collect()
}

fn apply_row(db: &Connection, catalog: &Catalog, at: At, row: &Json) -> Result<Change> {
    let text = |name: &str| row.get(name).and_then(Json::as_str).unwrap_or_default();
    let empty = Map::new();
    let map = |name: &str| row.get(name).and_then(Json::as_object).unwrap_or(&empty);
    let (op, name, key, set) = (text("op"), text("table"), map("key"), map("set"));

    // Names go into the statement as they are, so only known ones may pass.
    let table = catalog
        .tables
        .get(name)
        .ok_or_else(|| StoreError::invalid(format!("{name} is not a projection")))?;
    for column in key.keys().chain(set.keys()) {
        if !table.columns.contains(column) {
            return Err(StoreError::invalid(format!("{name} has no {column}")));
        }
        if table.copies.iter().any(|copy| copy.column == *column) {
            return Err(StoreError::invalid(format!(
                "{name}.{column} is filled by the store"
            )));
        }
    }
    if key.is_empty() {
        return Err(StoreError::invalid(format!("no key for {name}")));
    }

    let keys = bind(db, name, at, key)?;
    let mut sets = bind(db, name, at, set)?;
    for (column, value) in copies(db, table, key)?
        .into_iter()
        .chain(copies(db, table, set)?)
    {
        sets.push((column, value));
    }

    let (sql, values) = statement(op, name, &keys, &sets)?;
    let changed = db
        .prepare_cached(&sql)?
        .execute(params_from_iter(values.iter()))?;
    if op != "delete" && changed != 1 {
        return Err(StoreError::invalid(format!("no such row in {name}")));
    }
    Ok(Change {
        table: name.to_owned(),
        key: key.clone().into_iter().collect(),
    })
}

type Bound = Vec<(String, Sql)>;

fn bind(db: &Connection, table: &str, at: At, columns: &Map<String, Json>) -> Result<Bound> {
    columns
        .iter()
        .map(|(name, value)| {
            let value = match value {
                Json::Null => Sql::Null,
                Json::Bool(value) => Sql::Integer(i64::from(*value)),
                Json::Number(number) => match (number.as_i64(), number.as_f64()) {
                    (Some(value), _) => Sql::Integer(value),
                    (None, Some(value)) => Sql::Real(value),
                    _ => return Err(StoreError::invalid(format!("{name} is out of range"))),
                },
                Json::String(value) => Sql::Text(value.clone()),
                Json::Object(this) => match this.get("this").and_then(Json::as_str) {
                    Some("seq") => Sql::Integer(at.seq),
                    Some("ts") => Sql::Integer(at.ts),
                    _ => return Err(StoreError::invalid(format!("{name} is not a value"))),
                },
                Json::Array(_) => {
                    return Err(StoreError::invalid(format!("{name} holds a list")));
                }
            };
            // There is no foreign key to rely on: ids outlive purged text.
            if let (Sql::Text(id), true, false) = (&value, name.ends_with("_content_id"), at.replay)
                && body(db, id)?.is_none()
            {
                return Err(StoreError::invalid(format!(
                    "{table}.{name} names text that does not exist"
                )));
            }
            Ok((name.clone(), value))
        })
        .collect()
}

/// The derived columns that follow from the content ids in `columns`.
fn copies(db: &Connection, table: &Table, columns: &Map<String, Json>) -> Result<Bound> {
    let mut derived = Vec::new();
    for copy in &table.copies {
        let Some(id) = columns.get(&copy.content_column) else {
            continue;
        };
        let text = match id.as_str() {
            Some(id) => body(db, id)?,
            None => None,
        };
        let value = match (copy.form, text) {
            (Form::Text, Some(text)) => Sql::Text(text),
            (Form::Sha256, Some(text)) => Sql::Text(hex(&Sha256::digest(text))),
            (Form::Text | Form::Sha256, None) => Sql::Null,
            (Form::Purged, text) => Sql::Integer(i64::from(id.is_string() && text.is_none())),
        };
        derived.push((copy.column.clone(), value));
    }
    Ok(derived)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn body(db: &Connection, id: &str) -> Result<Option<String>> {
    Ok(db
        .prepare_cached("SELECT body FROM content WHERE id = ?1")?
        .query_row([id], |row| row.get(0))
        .optional()?)
}

fn statement<'a>(
    op: &str,
    table: &str,
    keys: &'a Bound,
    sets: &'a Bound,
) -> Result<(String, Vec<&'a Sql>)> {
    let list = |columns: &Bound, each: &dyn Fn(&str) -> String, by: &str| {
        let parts: Vec<String> = columns.iter().map(|(name, _)| each(name)).collect();
        parts.join(by)
    };
    let name = |name: &str| format!("\"{name}\"");
    let equals = |name: &str| format!("\"{name}\" = ?");
    let matches = |name: &str| format!("\"{name}\" IS ?");
    let values = |first: &'a Bound, second: &'a Bound| {
        first.iter().chain(second).map(|(_, value)| value).collect()
    };
    if op != "delete" && op != "insert" && sets.is_empty() {
        return Err(StoreError::invalid(format!("nothing to set in {table}")));
    }
    Ok(match op {
        "insert" | "upsert" => {
            let columns = keys.iter().chain(sets).map(|(column, _)| name(column));
            let columns = columns.collect::<Vec<_>>().join(", ");
            let marks = vec!["?"; keys.len() + sets.len()].join(", ");
            let mut sql = format!("INSERT INTO \"{table}\" ({columns}) VALUES ({marks})");
            if op == "upsert" {
                let excluded = |name: &str| format!("\"{name}\" = excluded.\"{name}\"");
                sql.push_str(&format!(
                    " ON CONFLICT ({}) DO UPDATE SET {}",
                    list(keys, &name, ", "),
                    list(sets, &excluded, ", ")
                ));
            }
            (sql, values(keys, sets))
        }
        "update" => (
            format!(
                "UPDATE \"{table}\" SET {} WHERE {}",
                list(sets, &equals, ", "),
                list(keys, &matches, " AND ")
            ),
            values(sets, keys),
        ),
        "delete" => (
            format!(
                "DELETE FROM \"{table}\" WHERE {}",
                list(keys, &matches, " AND ")
            ),
            keys.iter().map(|(_, value)| value).collect(),
        ),
        _ => return Err(StoreError::invalid("unknown row change")),
    })
}

/// Clear every copy of the given texts. `ids` is a JSON array.
pub(crate) fn forget(db: &Connection, catalog: &Catalog, ids: &str) -> Result<()> {
    for (name, table) in &catalog.tables {
        for copy in &table.copies {
            let cleared = match copy.form {
                Form::Text | Form::Sha256 => "NULL",
                Form::Purged => "1",
            };
            db.prepare_cached(&format!(
                "UPDATE \"{name}\" SET \"{}\" = {cleared}
                 WHERE \"{}\" IN (SELECT value FROM json_each(?1))",
                copy.column, copy.content_column
            ))?
            .execute([ids])?;
        }
    }
    Ok(())
}

/// Empty every projection and fill it again from the log. Runs in the caller's
/// transaction.
pub(crate) fn rebuild(db: &Connection, catalog: &Catalog) -> Result<()> {
    // Until the commit, so that tables can be emptied in any order.
    db.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    // Normally the triggers of the tables below do this. But a migration that
    // has just recreated one of them dropped it without firing a trigger, and
    // the claims it left would refuse the same paths again.
    db.execute("DELETE FROM path_claim", [])?;
    for name in catalog.names() {
        db.execute(&format!("DELETE FROM \"{name}\""), [])?;
    }
    let mut events = db.prepare("SELECT seq, ts, kind, payload, v FROM events ORDER BY seq")?;
    let mut rows = events.query([])?;
    while let Some(row) = rows.next()? {
        let at = At {
            seq: row.get(0)?,
            ts: row.get(1)?,
            replay: true,
        };
        let version: i64 = row.get(4)?;
        if version != PAYLOAD_VERSION {
            return Err(StoreError::invalid(format!(
                "event {} has payload version {version}",
                at.seq
            )));
        }
        let payload: String = row.get(3)?;
        apply(db, catalog, at, &payload)?;
        if row.get_ref(2)?.as_str().is_ok_and(|kind| kind == PURGED) {
            forget(db, catalog, &purged_ids(&payload)?)?;
        }
    }
    Ok(())
}

fn purged_ids(payload: &str) -> Result<String> {
    serde_json::from_str::<Json>(payload)
        .ok()
        .and_then(|payload| payload.get("data")?.get(PURGED_IDS).map(Json::to_string))
        .ok_or_else(|| StoreError::invalid("a purge without ids"))
}
