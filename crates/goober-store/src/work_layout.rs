//! How the tabs of a place are arranged.
//!
//! Nothing but the functions here writes these two tables. No event tells of
//! what they do, so nobody hears of it and a rebuild does not touch it. They
//! take ids and what the engine has made of ids, and the schema refuses a
//! layout with any other text in it.
//!
//! Which place a program has its tab in is kept beside the layouts, with a key
//! that allows one. So a command that would put a program into a second place
//! fails here, whoever forgot to look.

use std::collections::BTreeSet;

use crate::error::{Result, StoreError};
use crate::event::{Id, now_ms};
use crate::write::WriteTx;

/// What an arrangement belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LayoutPlace {
    Session(Id),
    /// The session that this project does not have yet.
    New(Id),
    /// The terminals that belong to no project.
    Home,
}

impl LayoutPlace {
    /// As in the column `place_kind`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Session(_) => "session",
            Self::New(_) => "new",
            Self::Home => "home",
        }
    }

    /// As in the column `place_id`.
    pub fn id(&self) -> &str {
        match self {
            Self::Session(id) | Self::New(id) => id.as_str(),
            Self::Home => "",
        }
    }

    /// From these two columns.
    pub fn from_columns(kind: &str, id: &str) -> Result<Self> {
        match kind {
            "session" => Ok(Self::Session(Id::parse(id)?)),
            "new" => Ok(Self::New(Id::parse(id)?)),
            "home" if id.is_empty() => Ok(Self::Home),
            _ => Err(StoreError::invalid("not a place")),
        }
    }
}

/// A program that has a tab.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LayoutProgram {
    /// One that no coding run started.
    Terminal(Id),
    CodingRun(Id),
}

impl LayoutProgram {
    /// As in the column `kind`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Terminal(_) => "terminal",
            Self::CodingRun(_) => "coding_run",
        }
    }

    pub fn id(&self) -> &Id {
        match self {
            Self::Terminal(id) | Self::CodingRun(id) => id,
        }
    }
}

impl WriteTx<'_> {
    /// Keep the layout of a place, and the drawer beside it. `programs` are all
    /// that have a tab in it. Returns the number of this version.
    ///
    /// Call it only for a session or project that is there: nothing would ever
    /// take the layout away.
    pub fn set_work_layout(
        &mut self,
        place: &LayoutPlace,
        layout: &str,
        drawer: Option<&str>,
        programs: &BTreeSet<LayoutProgram>,
    ) -> Result<i64> {
        let (kind, id) = (place.kind(), place.id());
        // The time and not a count: a layout that was taken away and made again
        // must not have a number that a window still knows from before.
        let version = self.query(
            "SELECT version FROM work_layout WHERE place_kind = ?1 AND place_id = ?2",
            [kind, id],
            |row| row.get::<_, i64>(0),
        )?;
        let version = version.first().copied();
        let next = now_ms().max(version.unwrap_or(0) + 1);
        let sql = match version {
            Some(_) => {
                "UPDATE work_layout SET version = ?3, layout = ?4, drawer = ?5
                 WHERE place_kind = ?1 AND place_id = ?2"
            }
            None => {
                "INSERT INTO work_layout (place_kind, place_id, version, layout, drawer)
                 VALUES (?1, ?2, ?3, ?4, ?5)"
            }
        };
        self.db
            .prepare_cached(sql)?
            .execute((kind, id, next, layout, drawer))?;

        let mut there = BTreeSet::new();
        for (what, of) in self.query(
            "SELECT kind, ref FROM work_layout_ref WHERE place_kind = ?1 AND place_id = ?2",
            [kind, id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )? {
            let of = Id::parse(&of)?;
            there.insert(match what.as_str() {
                "terminal" => LayoutProgram::Terminal(of),
                _ => LayoutProgram::CodingRun(of),
            });
        }
        for gone in there.difference(programs) {
            self.db
                .prepare_cached("DELETE FROM work_layout_ref WHERE kind = ?1 AND ref = ?2")?
                .execute([gone.kind(), gone.id().as_str()])?;
        }
        for new in programs.difference(&there) {
            self.db
                .prepare_cached(
                    "INSERT INTO work_layout_ref (kind, ref, place_kind, place_id)
                     VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute([new.kind(), new.id().as_str(), kind, id])?;
        }
        Ok(next)
    }

    /// Take the layout of a place away. Its programs have no tab then.
    pub fn forget_work_layout(&mut self, place: &LayoutPlace) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM work_layout WHERE place_kind = ?1 AND place_id = ?2")?
            .execute([place.kind(), place.id()])?;
        Ok(())
    }

    /// Remember that this place is the one that was shown last.
    pub fn show_work_layout(&mut self, place: &LayoutPlace) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT INTO work_layout (place_kind, place_id, shown)
                 VALUES (?1, ?2, (SELECT coalesce(max(shown), 0) + 1 FROM work_layout))
                 ON CONFLICT DO UPDATE SET shown = excluded.shown",
            )?
            .execute([place.kind(), place.id()])?;
        Ok(())
    }
}
