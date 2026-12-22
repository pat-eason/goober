//! What goes on in the places of a project, in numbers, for the sidebar and for
//! the tabs.
//!
//! No layout is read for it. Which place a program is in stands in a table, and
//! a chat or thread belongs to its session. So this takes as many queries for
//! two hundred sessions as for one.

use std::collections::{BTreeMap, HashSet};

use goober_protocol::work_layout::{PlaceMarks, TabMark, WaitingMark};
use goober_store::{Id, LayoutPlace, Row, StoreError};

use super::wire;
use crate::services::agents::{Agents, GOES_ON};
use crate::services::waiting::{Item, items};
use crate::services::workspace::Rows;

/// None for what has no tab anywhere.
type Where = Option<LayoutPlace>;

pub(super) fn of(
    db: &impl Rows,
    agents: &Agents,
    project: &str,
    now: i64,
) -> Result<Vec<PlaceMarks>, StoreError> {
    let mut items = items(db, agents, Some(project), now)?;
    // Whoever has put something off has decided that it doesn't wait now.
    items.retain(|it| it.later.is_none());

    let runs = db.rows(
        &format!(
            "SELECT w.place_kind, w.place_id, r.id,
               r.state IN ('starting', 'working', 'working_background')
             FROM coding_run AS r
               LEFT JOIN work_layout_ref AS w ON w.kind = 'coding_run' AND w.ref = r.id
             WHERE r.project_id = ?1 AND {GOES_ON}"
        ),
        [project],
        |row| {
            Ok((
                place(row)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        },
    )?;
    let terminals = db.rows(
        "SELECT w.place_kind, w.place_id, count(*)
         FROM terminal AS t
           LEFT JOIN work_layout_ref AS w ON w.kind = 'terminal' AND w.ref = t.id
         WHERE t.project_id = ?1 AND t.state = 'running' AND t.coding_run_id IS NULL
         GROUP BY 1, 2",
        [project],
        |row| Ok((place(row)?, row.get::<_, u32>(2)?)),
    )?;

    let mut all = All::default();
    for (at, count) in terminals {
        all.at(at?).terminals_running = count;
    }
    // One that nobody can tell of is not said to work either.
    let unsure = items.iter().filter(|it| !it.waits());
    let unsure = unsure.filter_map(|it| it.tab.as_ref());
    let unsure: HashSet<_> = unsure.map(|(_, id)| id.clone()).collect();
    let mut run_is_in = BTreeMap::new();
    for (at, run, works) in runs {
        let at = at?;
        if works && !unsure.contains(&run) {
            all.at(at.clone()).runs_working += 1;
        }
        run_is_in.insert(run, at);
    }
    for item in items {
        let at = match (&item.session, &item.tab) {
            (Some(session), _) => Some(LayoutPlace::Session(Id::parse(session)?)),
            // It was there when the items were read, and this is the same read.
            (None, Some((_, run))) => run_is_in.get(run).cloned().flatten(),
            (None, None) => None,
        };
        all.at(at).add(item);
    }
    Ok(all.0.into_values().collect())
}

fn place(row: &Row<'_>) -> rusqlite::Result<Result<Where, StoreError>> {
    let (kind, id): (Option<String>, Option<String>) = (row.get(0)?, row.get(1)?);
    Ok(kind
        .zip(id)
        .map(|(kind, id)| LayoutPlace::from_columns(&kind, &id))
        .transpose())
}

#[derive(Default)]
struct All(BTreeMap<Where, PlaceMarks>);

impl All {
    fn at(&mut self, at: Where) -> &mut PlaceMarks {
        let place = at.as_ref().map(wire);
        self.0.entry(at).or_insert_with(|| PlaceMarks {
            place,
            terminals_running: 0,
            runs_working: 0,
            waiting: 0,
            tabs: Vec::new(),
        })
    }
}

trait Add {
    fn add(&mut self, item: Item);
}

impl Add for PlaceMarks {
    fn add(&mut self, item: Item) {
        self.waiting += u32::from(item.waits());
        let Some((kind, id)) = item.tab else {
            return;
        };
        let same = |tab: &&mut TabMark| tab.kind == kind && tab.r#ref == id;
        let Some(tab) = self.tabs.iter_mut().find(same) else {
            self.tabs.push(TabMark {
                kind,
                r#ref: id,
                mark: item.mark,
            });
            return;
        };
        // Several can wait in one chat. The mark is for the first of them, and
        // agents that are held come before an open decision.
        if let (WaitingMark::Waiting(now), WaitingMark::Waiting(new)) = (&mut tab.mark, item.mark)
            && now.why == new.why
        {
            now.since = now.since.min(new.since);
        }
    }
}
