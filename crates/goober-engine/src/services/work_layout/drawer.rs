//! What is beside the tabs of a session: its files, its changes and its pull
//! request.

use goober_protocol::changes::CompareWith;
use goober_protocol::work_layout::{Drawer, DrawerPart, LayoutLimits};
use goober_store::StoreError;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::folders;
use super::tree::Things;
use crate::services::workspace::{Rows, WorkspaceError};

/// Before anybody has touched it. Any folder can be compared with its last
/// commit, and not every one was made from a branch.
const FIRST: Drawer = Drawer {
    open: false,
    part: DrawerPart::Files,
    width: 340,
    selection: None,
    compare: CompareWith::Uncommitted,
    folder: None,
};

fn invalid(why: &'static str) -> WorkspaceError {
    WorkspaceError::refused(
        "drawer_invalid",
        format!("the drawer stays as it was, because {why}"),
    )
}

pub(super) fn has_none() -> WorkspaceError {
    invalid("only a session has one")
}

/// Refuse a drawer that shows what it cannot show.
pub(super) fn check(
    db: &impl Rows,
    project: &str,
    drawer: &Drawer,
    things: &Things,
) -> Result<(), WorkspaceError> {
    let (narrow, wide) = LayoutLimits::DRAWER;
    if !(narrow..=wide).contains(&drawer.width) {
        return Err(invalid("it cannot be as wide as that"));
    }
    if let Some(selection) = &drawer.selection
        && !things.files.contains_key(selection)
    {
        return Err(invalid("the file that is selected was not opened here"));
    }
    if let Some(folder) = &drawer.folder
        && !folders::has(db, project, folder)?
    {
        return Err(invalid("the project does not have this folder any more"));
    }
    Ok(())
}

/// Read a stored drawer. Each part that cannot be read is as at first.
pub(super) fn salvage(stored: Option<&str>) -> Drawer {
    fn read<T: DeserializeOwned>(from: &Value, field: &str) -> Option<T> {
        serde_json::from_value(from.get(field)?.clone()).ok()
    }
    let value = stored.and_then(|text| serde_json::from_str(text).ok());
    let value: Value = value.unwrap_or_default();
    let (narrow, wide) = LayoutLimits::DRAWER;
    Drawer {
        open: read(&value, "open").unwrap_or(FIRST.open),
        part: read(&value, "part").unwrap_or(FIRST.part),
        width: read(&value, "width").map_or(FIRST.width, |width: u32| width.clamp(narrow, wide)),
        selection: read(&value, "selection"),
        compare: read(&value, "compare").unwrap_or(FIRST.compare),
        folder: read(&value, "folder"),
    }
}

/// Let go of what is not there any more.
pub(super) fn settle(
    db: &impl Rows,
    project: &str,
    mut drawer: Drawer,
    things: &Things,
) -> Result<Drawer, StoreError> {
    drawer.selection = drawer.selection.filter(|it| things.files.contains_key(it));
    if let Some(folder) = &drawer.folder
        && !folders::has(db, project, folder)?
    {
        drawer.folder = None;
    }
    Ok(drawer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_be_read_stays() {
        assert_eq!(salvage(None), FIRST);
        for nothing in ["", "null", "[]", "7", "{\"width\": \"wide\"}"] {
            assert_eq!(salvage(Some(nothing)), FIRST, "{nothing}");
        }
        let id = "01K0000000000000000000000A";
        let text = format!(
            r#"{{"open": true, "part": "blame", "width": 9000, "selection": "{id}",
                "compare": "since_base", "folder": 5}}"#
        );
        let drawer = Drawer {
            open: true,
            width: 640,
            selection: Some(id.to_owned()),
            compare: CompareWith::SinceBase,
            ..FIRST
        };
        assert_eq!(salvage(Some(&text)), drawer);
    }
}
