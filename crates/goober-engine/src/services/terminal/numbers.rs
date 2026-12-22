//! The number that a shell goes by until the user gives it a name.
//!
//! It is chosen once, in the write that enters the terminal, and never changes.
//! There is one write at a time, so two that start at once get two numbers.

use std::collections::BTreeSet;

use goober_store::{ContentId, Id, StoreError};

use crate::services::workspace::{Rows, rows::content_id};

/// The numbers in a project, or among the shells of none, that a new one has to
/// leave alone: of those that run, and of those that have ended and still have a
/// tab. `?2` is one that gives its number away.
const HELD: &str = "
    SELECT t.number FROM terminal AS t
    WHERE t.project_id IS ?1 AND t.number IS NOT NULL AND t.id IS NOT ?2
      AND (t.state = 'running' OR EXISTS (
        SELECT 1 FROM work_layout_ref AS r WHERE r.kind = 'terminal' AND r.ref = t.id))";

/// A shell of the project that has ended, which another one can take the place
/// of.
const BEFORE: &str = "
    FROM terminal AS t LEFT JOIN content AS c ON c.id = t.name_content_id
    WHERE t.id = ?1 AND t.project_id IS ?2 AND t.owner = 'shell' AND t.state <> 'running'";

/// What a new shell is called.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Called {
    pub(super) number: u32,
    /// Only if the one before it had a name from the user.
    pub(super) name: Option<ContentId>,
}

/// What to call a shell that starts in `project` now.
///
/// `in_place_of` another one it is called what that one was, because for the
/// user it is the same terminal.
pub(super) fn next(
    db: &impl Rows,
    project: Option<&Id>,
    in_place_of: Option<&str>,
) -> Result<Called, StoreError> {
    let project = project.map(Id::as_str);
    let of_before = (in_place_of, project);
    let before = db.one(&format!("SELECT t.number {BEFORE}"), of_before, |row| {
        row.get::<_, Option<u32>>(0)
    })?;
    let name = content_id(db, &format!("SELECT c.id {BEFORE}"), of_before)?;
    let gives = in_place_of.filter(|_| before.is_some());
    let held = db.rows(HELD, (project, gives), |row| row.get(0))?;
    let held = BTreeSet::from_iter(held);
    Ok(Called {
        number: choose(&held, before.flatten()),
        name,
    })
}

/// The one that is given, or the smallest there is. Not one that is held.
fn choose(held: &BTreeSet<u32>, given: Option<u32>) -> u32 {
    let mut all = given.into_iter().chain(1..);
    // There are fewer terminals than numbers.
    all.find(|number| !held.contains(number)).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smallest_that_nobody_has() {
        for (held, given, chosen) in [
            (&[][..], None, 1),
            (&[1, 2, 3], None, 4),
            (&[1, 3], None, 2),
            (&[2, 3], None, 1),
            // It is taken over, though there is a smaller one.
            (&[1], Some(7), 7),
            // Somebody else has it by now.
            (&[1, 7], Some(7), 2),
        ] {
            let held = BTreeSet::from_iter(held.iter().copied());
            assert_eq!(choose(&held, given), chosen, "{held:?}, {given:?}");
        }
    }
}
