//! What the user has put off in the decision inbox.
//!
//! Nothing but the functions here writes this table. No event tells of what they
//! do, so a rebuild does not touch it. They take ids, numbers and words of the
//! source, so no other text can get in, and the schema looks at that again.

use std::fmt::{self, Write as _};

use crate::error::Result;
use crate::event::Id;
use crate::write::WriteTx;

/// Which item of the inbox: what kind of thing, and which one of them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InboxKey {
    pub kind: &'static str,
    /// None for something that is about all of Goober.
    pub about: Option<Id>,
}

impl InboxKey {
    /// As in the column `about`.
    pub fn about(&self) -> &str {
        self.about.as_ref().map_or("", Id::as_str)
    }
}

/// Something that was put off, as it is stored. Both times are milliseconds since
/// 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PutOff {
    pub kind: String,
    /// Empty for something that is about all of Goober.
    pub about: String,
    pub since: i64,
    pub until: Option<i64>,
}

/// What an item was when somebody saw it: ids and numbers, in a fixed order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct InboxVersion(String);

impl InboxVersion {
    #[must_use]
    pub fn id(self, id: &Id) -> Self {
        self.part(id.as_str())
    }

    #[must_use]
    pub fn number(self, number: u64) -> Self {
        self.part(number)
    }

    fn part(mut self, part: impl fmt::Display) -> Self {
        let dot = if self.0.is_empty() { "" } else { "." };
        // A string takes everything.
        let _ = write!(self.0, "{dot}{part}");
        self
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl WriteTx<'_> {
    /// Put an item off until a time, or until it is another one. Both times are
    /// milliseconds since 1970.
    pub fn put_off(
        &mut self,
        key: &InboxKey,
        version: &InboxVersion,
        now: i64,
        until: Option<i64>,
    ) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT INTO inbox_later (kind, about, version, put_off_ts, until_ts)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT DO UPDATE SET version = excluded.version,
                   put_off_ts = excluded.put_off_ts, until_ts = excluded.until_ts",
            )?
            .execute((key.kind, key.about(), version.as_str(), now, until))?;
        Ok(())
    }

    /// Do not put an item off any more. Nothing happens if it is not.
    pub fn stop_putting_off(&mut self, key: &InboxKey) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM inbox_later WHERE kind = ?1 AND about = ?2")?
            .execute([key.kind, key.about()])?;
        Ok(())
    }

    /// Forget what `keep` says no to.
    pub fn keep_put_off(&mut self, keep: impl Fn(&PutOff) -> bool) -> Result<()> {
        let all = "SELECT kind, about, put_off_ts, until_ts FROM inbox_later";
        let all = self.query(all, [], |row| {
            Ok(PutOff {
                kind: row.get(0)?,
                about: row.get(1)?,
                since: row.get(2)?,
                until: row.get(3)?,
            })
        })?;
        for it in all.into_iter().filter(|it| !keep(it)) {
            self.db
                .prepare_cached("DELETE FROM inbox_later WHERE kind = ?1 AND about = ?2")?
                .execute([it.kind, it.about])?;
        }
        Ok(())
    }
}
