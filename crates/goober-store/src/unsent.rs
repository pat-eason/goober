//! What the user is still writing and has given to nobody yet.
//!
//! Nothing but the functions here writes this table. No event tells of what they
//! do, so a rebuild does not touch it. What a purge takes away of it is said in the
//! schema: everything that names what is purged.

use crate::error::Result;
use crate::readers::Reader;
use crate::write::WriteTx;

/// A text and what it is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsent {
    pub name: String,
    pub text: String,
}

impl Reader<'_> {
    pub fn unsent(&self) -> Result<Vec<Unsent>> {
        self.query("SELECT name, text FROM unsent ORDER BY name", [], |row| {
            Ok(Unsent {
                name: row.get(0)?,
                text: row.get(1)?,
            })
        })
    }
}

impl WriteTx<'_> {
    /// Keep a text in the place of the one with this name. `size` is what counts
    /// toward `most`, for all of them together. False, and nothing has changed, when
    /// there would be more than that.
    pub fn keep_unsent(&mut self, it: &Unsent, size: usize, most: usize) -> Result<bool> {
        let sum = "SELECT coalesce(sum(size), 0) FROM unsent WHERE name <> ?1";
        let others: i64 = self
            .db
            .prepare_cached(sum)?
            .query_row([&it.name], |row| row.get(0))?;
        let (size, most) = (i64::try_from(size), i64::try_from(most));
        let (size, most) = (size.unwrap_or(i64::MAX), most.unwrap_or(i64::MAX));
        if others.saturating_add(size) > most {
            return Ok(false);
        }
        self.db
            .prepare_cached(
                "INSERT INTO unsent (name, text, size) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO UPDATE SET text = excluded.text, size = excluded.size",
            )?
            .execute((&it.name, &it.text, size))?;
        Ok(true)
    }

    /// Nothing happens if there is none with this name.
    pub fn forget_unsent(&mut self, name: &str) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM unsent WHERE name = ?1")?
            .execute([name])?;
        Ok(())
    }
}
