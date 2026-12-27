//! The tasks of a build: which, in which version, in which order, and the text
//! that they make.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use goober_protocol::handoff::HandoffTask;
use goober_protocol::tasks_confirm::{TaskChange, TaskChangeKind};
use goober_protocol::workspace::StoredText;
use goober_store::{Id, StoreError};
use goober_tasks::envelope::{self, Form, Item, Mentions, Part};
use goober_text::visible;
use serde_json::json;

use super::tools::Tool;
use crate::services::tasks::TaskError;
use crate::services::tasks::rows::{check_project_open, open_plan};
use crate::services::workspace::Rows;

/// Whose tasks they are: those in the plan of one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Plan {
    pub project: Id,
    pub session: Id,
}

impl Plan {
    /// One that can be built now, because its project and its session are open.
    pub(super) fn open(db: &impl Rows, project: &str, session: &str) -> Result<Self, TaskError> {
        check_project_open(db, project)?;
        Ok(Self {
            session: open_plan(db, project, session)?,
            project: Id::parse(project)?,
        })
    }

    /// Whether that is still so.
    pub(super) fn check_open(&self, db: &impl Rows) -> Result<(), TaskError> {
        Self::open(db, self.project.as_str(), self.session.as_str()).map(drop)
    }
}

/// One of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub id: String,
    pub number: u32,
    pub revision: u32,
    /// The ids of those in the same build that it comes after, in their order.
    pub after: Vec<String>,
    /// Those of the others that it comes after, wherever they are. The coding tool
    /// is not told of them, and the user is.
    pub after_outside: BTreeSet<String>,
    /// None where the text was deleted.
    title: Option<String>,
    details: Option<Option<String>>,
    done_when: Option<Option<String>>,
}

pub(super) struct Set {
    /// None for a set that only says what was confirmed once.
    plan: Option<Plan>,
    /// The coding tool that they are for. At the start it has to be the same one.
    /// It is not stored with a confirmation, because the run says which it was.
    pub tool: Tool,
    pub items: Vec<Entry>,
    /// What the user left out, as far as it is still open.
    pub left_out: BTreeSet<String>,
    /// The same with the version.
    pub left_out_now: BTreeMap<String, u32>,
    pub text: String,
}

/// What a version says, beside `t.id`, `t.number` and `v.revision`.
const ENTRY: &str = "
    t.id, t.number, v.revision, title.body, v.details_content_id IS NOT NULL, details.body,
    v.acceptance_content_id IS NOT NULL, acceptance.body";

const TEXTS: &str = "
    LEFT JOIN content AS title ON title.id = v.title_content_id
    LEFT JOIN content AS details ON details.id = v.details_content_id
    LEFT JOIN content AS acceptance ON acceptance.id = v.acceptance_content_id";

fn entry(row: &goober_store::Row<'_>) -> rusqlite::Result<Entry> {
    let part = |column: usize| {
        let there: bool = row.get(column)?;
        let body: Option<String> = row.get(column + 1)?;
        Ok::<_, rusqlite::Error>(there.then_some(body))
    };
    Ok(Entry {
        id: row.get(0)?,
        number: row.get(1)?,
        revision: row.get(2)?,
        after: Vec::new(),
        after_outside: BTreeSet::new(),
        title: row.get(3)?,
        details: part(4)?,
        done_when: part(6)?,
    })
}

impl Entry {
    /// The title, the details and the check, as they are shown.
    pub(super) fn shown(&self) -> [Option<StoredText>; 3] {
        let shown = |text: &Option<String>, keep| match text {
            Some(text) => StoredText::Text(visible(text, keep).into_owned()),
            None => StoredText::Purged,
        };
        let some = |part: &Option<Option<String>>| part.as_ref().map(|it| shown(it, "\n\t"));
        [
            Some(shown(&self.title, "")),
            some(&self.details),
            some(&self.done_when),
        ]
    }

    /// Only what it is called.
    pub(super) fn named(&self) -> HandoffTask {
        let [title, ..] = self.shown();
        HandoffTask {
            task_id: self.id.clone(),
            number: self.number,
            revision: self.revision,
            title: title.unwrap_or(StoredText::Purged),
        }
    }
}

impl Set {
    pub(super) fn empty() -> Self {
        Self::new(None, no_tool(), Vec::new(), BTreeMap::new())
    }

    fn new(
        plan: Option<Plan>,
        tool: Tool,
        items: Vec<Entry>,
        left_out_now: BTreeMap<String, u32>,
    ) -> Self {
        let form = Form::new(tool.mentions);
        let mut set = Self {
            plan,
            tool,
            items,
            left_out: left_out_now.keys().cloned().collect(),
            left_out_now,
            text: String::new(),
        };
        // This build knows its own template.
        set.text = envelope::block(form, &set.envelope_items()).unwrap_or_default();
        set
    }

    /// The open tasks of a plan as they are now, without those of `left_out` and
    /// those whose thread was let go. Only those that the user has in this plan:
    /// where a task came up does not matter here.
    pub(super) fn read(
        db: &impl Rows,
        plan: &Plan,
        tool: &Tool,
        left_out: &BTreeSet<String>,
    ) -> Result<Self, TaskError> {
        let open = db.rows(
            &format!(
                "SELECT {ENTRY} FROM task AS t
                   JOIN task_version AS v ON v.task_id = t.id AND v.revision = t.current_revision
                   {TEXTS}
                 WHERE t.project_id = ?1 AND t.plan_session_id = ?2 AND t.state = 'open'
                   AND t.set_aside_seq IS NULL
                 ORDER BY t.position"
            ),
            [plan.project.as_str(), plan.session.as_str()],
            entry,
        )?;
        let (out, mut items): (Vec<_>, Vec<_>) =
            open.into_iter().partition(|it| left_out.contains(&it.id));
        let deps = db.rows(
            "SELECT d.task_id, d.depends_on_task_id FROM task_dep AS d
               JOIN task AS t ON t.id = d.depends_on_task_id
             WHERE t.project_id = ?1 ORDER BY t.position",
            [plan.project.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        add_deps(&mut items, deps);
        let out = out.into_iter().map(|it| (it.id, it.revision)).collect();
        Ok(Self::new(Some(plan.clone()), tool.clone(), items, out))
    }

    /// The open tasks of a plan, for whoever only wants to know which there are.
    pub(super) fn of_no_tool(db: &impl Rows, plan: &Plan) -> Result<Self, TaskError> {
        Self::read(db, plan, &no_tool(), &BTreeSet::new())
    }

    /// Whose it is.
    pub(super) fn plan(&self) -> Result<&Plan, TaskError> {
        let plan = self.plan.as_ref();
        Ok(plan.ok_or_else(|| StoreError::Invalid("this was read from no plan".to_owned()))?)
    }

    /// What was confirmed, as it was then. What was deleted since is missing.
    pub(super) fn confirmed(db: &impl Rows, confirmation: &str) -> Result<Self, StoreError> {
        let mut items = db.rows(
            &format!(
                "SELECT {ENTRY} FROM task_confirmation_item AS i JOIN task AS t ON t.id = i.task_id
                   JOIN task_version AS v ON v.task_id = i.task_id AND v.revision = i.revision
                   {TEXTS}
                 WHERE i.confirmation_id = ?1 ORDER BY i.place"
            ),
            [confirmation],
            entry,
        )?;
        let deps = db.rows(
            "SELECT a.task_id, a.after_task_id FROM task_confirmation_after AS a
               JOIN task_confirmation_item AS i ON i.confirmation_id = a.confirmation_id
                 AND i.task_id = a.after_task_id
             WHERE a.confirmation_id = ?1 ORDER BY i.place",
            [confirmation],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        add_deps(&mut items, deps);
        Ok(Self::new(None, no_tool(), items, BTreeMap::new()))
    }

    pub(super) fn envelope_items(&self) -> Vec<Item<'_>> {
        let places = self.items.iter().enumerate();
        let places: HashMap<&str, usize> = places.map(|(at, it)| (&*it.id, at + 1)).collect();
        let items = self.items.iter().map(|it| Item {
            id: &it.id,
            after: it
                .after
                .iter()
                .filter_map(|id| places.get(&**id).copied())
                .collect(),
            title: part_of(&it.title),
            details: it.details.as_ref().map(part_of),
            done_when: it.done_when.as_ref().map(part_of),
        });
        items.collect()
    }

    /// Everything that the user agrees to, in one form: whose plan it is, for which
    /// tool, the tasks in their order, each with its version and what it comes
    /// after, what is left out, and the text. Two sets with the same bytes are the
    /// same to the letter.
    ///
    /// Not in it is what the user was told beside that: what else the project has,
    /// and what has become of a task that is not in the build. Work on another
    /// plan does not end this one.
    pub(super) fn bytes(&self) -> Vec<u8> {
        let plan = self.plan.as_ref();
        let plan = plan.map(|it| [it.project.as_str(), it.session.as_str()]);
        let items = self.items.iter();
        let items = items.map(|it| (&it.id, it.revision, &it.after, &it.after_outside));
        let items: Vec<_> = items.collect();
        // No text can look like the end of one part and the start of the next.
        json!([plan, self.tool.id, items, self.left_out, self.text])
            .to_string()
            .into_bytes()
    }

    pub(super) fn problem(&self) -> Option<&'static str> {
        if self.items.is_empty() && self.left_out.is_empty() {
            Some("no_tasks")
        } else if self.is_purged() {
            // Nobody can say yes to what is not there any more.
            Some("task_text_deleted")
        } else if self.items.len() > envelope::TASKS {
            Some("too_many_tasks")
        } else if self.text.len() > envelope::BYTES {
            Some("handoff_too_large")
        } else {
            None
        }
    }

    /// Something in it can only be shown with a placeholder.
    pub(super) fn is_purged(&self) -> bool {
        self.items
            .iter()
            .any(|it| it.title.is_none() || it.details == Some(None) || it.done_when == Some(None))
    }

    pub(super) fn revision_of(&self, task: &str) -> Option<u32> {
        let item = self.items.iter().find(|it| it.id == task);
        item.map(|it| it.revision)
    }
}

/// For a set that only says what was confirmed, and is compared with nothing.
fn no_tool() -> Tool {
    Tool {
        id: String::new(),
        mentions: Mentions::WrittenOut,
    }
}

fn part_of(text: &Option<String>) -> Part<'_> {
    text.as_deref().map_or(Part::Purged, Part::Text)
}

/// Each with the task that it comes after.
fn add_deps(items: &mut [Entry], deps: Vec<(String, String)>) {
    let ids: BTreeSet<String> = items.iter().map(|it| it.id.clone()).collect();
    for (task, after) in deps {
        let Some(item) = items.iter_mut().find(|it| it.id == task) else {
            continue;
        };
        match ids.contains(&after) {
            true => item.after.push(after),
            false => drop(item.after_outside.insert(after)),
        }
    }
}

/// What is different in `now` from what the user has seen. `is_elsewhere` says
/// whether a task that is not in it is in another plan.
pub(super) fn differences(
    before: &Set,
    now: &Set,
    is_elsewhere: impl Fn(&str) -> bool,
) -> Vec<TaskChange> {
    let mut changes = Vec::new();
    let mut add = |id: &str, number: u32, what| {
        changes.push(TaskChange {
            task_id: id.to_owned(),
            number,
            what,
        });
    };
    for old in &before.items {
        if now.revision_of(&old.id).is_none() {
            let what = match is_elsewhere(&old.id) {
                true => TaskChangeKind::MovedOut,
                false => TaskChangeKind::Removed,
            };
            add(&old.id, old.number, what);
        }
    }
    // The order of those that are in both. The fewest that one would have to move
    // are not looked for: a task counts as moved when another one is before it now.
    let both = |one: &Set, other: &Set| -> Vec<String> {
        let ids = one.items.iter().map(|it| it.id.clone());
        ids.filter(|id| other.revision_of(id).is_some()).collect()
    };
    let (was, is) = (both(before, now), both(now, before));
    for item in &now.items {
        let Some(old) = before.items.iter().find(|it| it.id == item.id) else {
            add(&item.id, item.number, TaskChangeKind::Added);
            continue;
        };
        if old.revision != item.revision {
            add(&item.id, item.number, TaskChangeKind::Text);
        }
        let ahead = |order: &[String]| -> BTreeSet<String> {
            let ahead = order.iter().take_while(|id| **id != item.id);
            ahead.cloned().collect()
        };
        if ahead(&was) != ahead(&is) {
            add(&item.id, item.number, TaskChangeKind::Order);
        }
        // What was confirmed once is stored without those outside of the build.
        let outside = before.plan.is_some() && old.after_outside != item.after_outside;
        if old.after.iter().collect::<BTreeSet<_>>() != item.after.iter().collect() || outside {
            add(&item.id, item.number, TaskChangeKind::Dependencies);
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing that the user agrees to can be different without a trace, whatever
    /// else is the same.
    #[test]
    fn everything_is_in_the_bytes() {
        let ids: Vec<Id> = (0..5).map(|_| Id::new()).collect();
        let set = |change: &dyn Fn(&mut Set)| {
            let plan = Plan {
                project: ids[0].clone(),
                session: ids[1].clone(),
            };
            let item = |id: &Id| Entry {
                id: id.to_string(),
                number: 1,
                revision: 1,
                after: Vec::new(),
                after_outside: BTreeSet::new(),
                title: Some("The same".to_owned()),
                details: None,
                done_when: None,
            };
            let items = vec![item(&ids[2]), item(&ids[3])];
            let mut set = Set::new(Some(plan), no_tool(), items, BTreeMap::new());
            change(&mut set);
            set.bytes()
        };
        let other = &ids[4];
        let plan = |change: fn(&mut Plan, &Id)| {
            move |set: &mut Set| change(set.plan.as_mut().expect("a plan"), other)
        };
        let changes: [&dyn Fn(&mut Set); 10] = [
            &|_| (),
            &plan(|plan, other| plan.session = other.clone()),
            &plan(|plan, other| plan.project = other.clone()),
            &|set| set.tool.id = "another".to_owned(),
            &|set| set.items.swap(0, 1),
            &|set| set.items[1].revision = 2,
            &|set| set.items[1].after.push(other.to_string()),
            &|set| set.items[1].after_outside.extend([other.to_string()]),
            &|set| set.left_out.extend([other.to_string()]),
            &|set| set.text.push(' '),
        ];
        let all: BTreeSet<_> = changes.iter().map(|change| set(change)).collect();
        assert_eq!(all.len(), changes.len());
        assert_eq!(set(&|_| ()), set(&|set| set.items[0].number = 7));
    }
}
