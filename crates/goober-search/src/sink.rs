//! Keeping the index up to date with every command.

use std::collections::BTreeSet;

use goober_store::{Change, SearchDoc, Sink, StoreError, WriteTx};

use crate::Rows;
use crate::docs::{Again, Source, refresh};
use crate::files;

/// Give it to the store in `StoreOptions::sinks`.
///
/// It runs inside each command's transaction and goes by the rows the command
/// changed, whatever the command was. So a command that nobody has thought of
/// yet is followed as well, as long as it changes a table that can be searched.
///
/// Parts of a reply that is still being written change no row and cost nothing
/// here. The reply is indexed once, when it is done.
pub struct IndexSink;

impl Sink for IndexSink {
    fn changed(&mut self, tx: &mut WriteTx<'_>, changes: &[Change]) -> Result<(), StoreError> {
        // A command can change one row several times.
        let mut rows = BTreeSet::new();
        let mut trees = BTreeSet::new();
        for change in changes {
            let table = change.table.as_str();
            let key = |name: &str| change.key.get(name).and_then(|value| value.as_str());
            let only_id = key("id").filter(|_| change.key.len() == 1);
            if table == "search_doc" {
                // A purge took a text from it, and it may have had another.
                if let Some((kind, id)) = key("kind").zip(key("ref_id"))
                    && let Some(source) = Source::of_kind(kind)
                {
                    rows.insert((source.table, id.to_owned()));
                }
            } else if files::TREES.contains(&table) {
                match only_id {
                    Some(id) => {
                        trees.insert(id.to_owned());
                    }
                    None => trees.extend(files::all(tx)?),
                }
            } else if let Some(source) = Source::of_table(table) {
                match only_id {
                    Some(id) => {
                        rows.insert((source.table, id.to_owned()));
                    }
                    None => {
                        let ids = by_other_key(tx, source, change)?;
                        rows.extend(ids.into_iter().map(|id| (source.table, id)));
                    }
                }
            }
        }
        for (table, id) in &rows {
            if let Some(source) = Source::of_table(table) {
                refresh(tx, source, id, Again::IfOther)?;
            }
        }
        for tree in &trees {
            if !files::is_kept(tx, tree)? {
                tx.unindex_scope(SearchDoc::FILE, tree)?;
            }
        }
        Ok(())
    }
}

/// The rows that a change was about which does not say so by their ids: those
/// that are there, and those that were and still have a document.
fn by_other_key(
    tx: &WriteTx<'_>,
    source: &Source,
    change: &Change,
) -> Result<Vec<String>, StoreError> {
    let table = source.table;
    // The store has checked that these are columns of the table.
    let names = change.key.keys().enumerate();
    let names = names.map(|(at, name)| format!("\"{name}\" IS json_extract(?1, '$[{at}]')"));
    let names = names.collect::<Vec<_>>().join(" AND ");
    let values = serde_json::Value::from_iter(change.key.values().cloned());
    let mut ids = tx.rows(
        &format!("SELECT id FROM {table} WHERE {names}"),
        [values.to_string()],
        |row| row.get(0),
    )?;
    ids.extend(tx.rows(
        &format!(
            "SELECT ref_id FROM search_doc WHERE kind = ?1 AND ref_id NOT IN (SELECT id FROM {table})"
        ),
        [source.kind.as_str()],
        |row| row.get::<_, String>(0),
    )?);
    Ok(ids)
}
