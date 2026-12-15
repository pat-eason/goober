//! What a start has to put right after the last engine stopped.

use crate::error::Result;
use crate::event::{Actor, Id, NewEvent, RowChange, Value};
use crate::store::Store;
use crate::write::WriteTx;

/// How many rows [`Store::recover_orphans`] marked lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recovered {
    pub terminals: usize,
    pub coding_runs: usize,
}

impl Store {
    /// Mark terminals and coding runs `lost` that the last engine left running.
    /// They were its children and died with it.
    ///
    /// For the engine to call once at start, before it starts anything itself.
    pub fn recover_orphans(&self) -> Result<Recovered> {
        let done = self.write(|tx| {
            let terminals = lose(
                tx,
                "SELECT id FROM terminal WHERE state = 'running' ORDER BY created_seq, id",
                |id| {
                    NewEvent::new(Actor::System, "terminal.lost", "terminal", id).row(
                        RowChange::update(
                            "terminal",
                            [("id", id.into())],
                            [("state", "lost".into()), ("ended_seq", Value::SEQ)],
                        ),
                    )
                },
            )?;
            // A parked run has no process. Every other state means there was one.
            let coding_runs = lose(
                tx,
                "SELECT id FROM coding_run WHERE state NOT IN ('parked', 'ended', 'lost')
                 ORDER BY created_seq, id",
                |id| {
                    NewEvent::new(Actor::System, "coding_run.lost", "coding_run", id).row(
                        RowChange::update(
                            "coding_run",
                            [("id", id.into())],
                            [("state", "lost".into()), ("updated_seq", Value::SEQ)],
                        ),
                    )
                },
            )?;
            Ok::<_, crate::StoreError>(Recovered {
                terminals,
                coding_runs,
            })
        })?;
        Ok(done.value)
    }
}

fn lose(tx: &mut WriteTx<'_>, sql: &str, event: impl Fn(&Id) -> NewEvent) -> Result<usize> {
    let ids = tx.query(sql, [], |row| row.get::<_, String>(0))?;
    for id in &ids {
        tx.append(event(&Id::parse(id)?))?;
    }
    Ok(ids.len())
}
