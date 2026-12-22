//! What a layout may look like, and what becomes of one that is not like that.
//!
//! Nothing here asks the database. Two ways lead to a layout:
//!
//! - [`check`] is for one that the app sends. It refuses what is wrong with it,
//!   so that a mistake in the app is noticed.
//! - [`salvage`] and [`settle`] are for one that was stored. They refuse
//!   nothing, whatever is there: a session has to open. What they return passes
//!   [`check`], so the app can always send back what it got.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use goober_protocol::work_layout::{
    FileFlags, FileView, LayoutFile, LayoutLimits, LayoutNode, LayoutSplit, LayoutStack, LayoutTab,
    SplitDirection, TabKind,
};
use goober_store::{Id, LayoutPlace, LayoutProgram};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::services::workspace::WorkspaceError;

/// What the database knows about the things in a layout.
#[derive(Debug, Default)]
pub(super) struct Things {
    /// The threads of the session.
    pub(super) threads: HashSet<String>,
    /// The files that were opened in the session, by the ids of their paths.
    pub(super) files: BTreeMap<String, LayoutFile>,
    /// The programs that have their tab in this place. The second one is what
    /// the tab has to show: the run, for a terminal that one started.
    pub(super) here: BTreeMap<LayoutProgram, LayoutProgram>,
}

/// The program that a tab shows, if it is one.
pub(super) fn program(tab: &LayoutTab) -> Option<LayoutProgram> {
    let id = Id::parse(tab.r#ref.as_deref()?).ok()?;
    match tab.kind {
        TabKind::Terminal => Some(LayoutProgram::Terminal(id)),
        TabKind::CodingRun => Some(LayoutProgram::CodingRun(id)),
        TabKind::Session | TabKind::Thread | TabKind::Plan | TabKind::File => None,
    }
}

/// All tabs, from the left and from the top.
pub(super) fn tabs(layout: &LayoutNode) -> Vec<&LayoutTab> {
    match layout {
        LayoutNode::Stack(stack) => stack.tabs.iter().collect(),
        LayoutNode::Split(split) => {
            let mut all = tabs(&split.a);
            all.extend(tabs(&split.b));
            all
        }
    }
}

pub(super) fn programs(layout: &LayoutNode) -> BTreeSet<LayoutProgram> {
    tabs(layout).into_iter().filter_map(program).collect()
}

/// Put a program into one of the stacks, as the last tab and the one that is
/// shown. False when there is no such stack.
pub(super) fn add(layout: &mut LayoutNode, stack: &str, program: &LayoutProgram) -> bool {
    let mut names = Names::of(layout, program.id());
    let Some(stack) = find_stack(layout, stack) else {
        return false;
    };
    let tab = tab_for(program, &mut names);
    stack.active = Some(tab.id.clone());
    stack.tabs.push(tab);
    true
}

/// Take the tab of a program out. A stack that has none left goes too.
pub(super) fn remove(
    mut layout: LayoutNode,
    place: &LayoutPlace,
    program: &LayoutProgram,
) -> LayoutNode {
    each_stack(&mut layout, &mut |stack| {
        stack
            .tabs
            .retain(|tab| self::program(tab).as_ref() != Some(program));
    });
    finish(layout, place)
}

/// Make the layout of the place `new` that of the session that came of it.
pub(super) fn adopt(mut layout: LayoutNode, session: &Id) -> LayoutNode {
    each_stack(&mut layout, &mut |stack| {
        for tab in &mut stack.tabs {
            if tab.kind == TabKind::Session {
                tab.r#ref = Some(session.to_string());
            }
        }
    });
    layout
}

fn empty_stack(place: &LayoutPlace) -> LayoutStack {
    LayoutStack {
        id: Names::new(place).new_name(),
        tabs: Vec::new(),
        active: None,
    }
}

// Checking

/// Refuse a layout that breaks a rule, as far as it can be told from the layout
/// alone. A chat that has no tab gets it back.
pub(super) fn check(
    mut layout: LayoutNode,
    place: &LayoutPlace,
) -> Result<LayoutNode, WorkspaceError> {
    let mut seen = Seen::default();
    look(&mut layout, place, 1, &mut seen)?;
    put_chat_back(&mut layout, place);
    let all = tabs(&layout);
    if all.len() > LayoutLimits::TABS {
        return Err(WorkspaceError::refused(
            "layout_too_many_tabs",
            format!(
                "there is room for {} tabs; close one that you do not need",
                LayoutLimits::TABS
            ),
        ));
    }
    if programs(&layout).len() > LayoutLimits::PROGRAMS {
        return Err(WorkspaceError::refused(
            "layout_too_many_programs",
            format!(
                "there is room for {} terminals and coding agents side by side; close one of \
                 these tabs, or use another session",
                LayoutLimits::PROGRAMS
            ),
        ));
    }
    Ok(layout)
}

#[derive(Default)]
struct Seen {
    ids: HashSet<String>,
    things: HashSet<(TabKind, Option<String>)>,
    preview: bool,
}

fn invalid(why: &'static str) -> WorkspaceError {
    WorkspaceError::refused(
        "layout_invalid",
        format!("the tabs stay as they were, because {why}"),
    )
}

fn look(
    node: &mut LayoutNode,
    place: &LayoutPlace,
    depth: usize,
    seen: &mut Seen,
) -> Result<(), WorkspaceError> {
    if depth > LayoutLimits::DEPTH {
        return Err(WorkspaceError::refused(
            "layout_too_deep",
            "this pane cannot be split any further; put the tab into a pane that is there, or \
             close one",
        ));
    }
    let id = match &*node {
        LayoutNode::Split(split) => &split.id,
        LayoutNode::Stack(stack) => &stack.id,
    };
    check_id(id, seen)?;
    match node {
        LayoutNode::Split(split) => {
            let (least, most) = LayoutLimits::RATIO;
            // Not a number is outside too.
            if !(least..=most).contains(&split.ratio) {
                return Err(invalid("a pane would be too small to be seen"));
            }
            split.ratio = rounded(split.ratio);
            look(&mut split.a, place, depth + 1, seen)?;
            look(&mut split.b, place, depth + 1, seen)
        }
        LayoutNode::Stack(stack) => {
            if stack.tabs.is_empty() && depth > 1 {
                return Err(invalid("one of the panes is empty"));
            }
            for tab in &stack.tabs {
                check_tab(tab, place, seen)?;
            }
            let shown = stack.active.as_deref();
            if shown.is_none() != stack.tabs.is_empty()
                || shown.is_some_and(|id| stack.tabs.iter().all(|tab| tab.id != id))
            {
                return Err(invalid("a pane does not say which of its tabs it shows"));
            }
            Ok(())
        }
    }
}

fn check_id(id: &str, seen: &mut Seen) -> Result<(), WorkspaceError> {
    if Id::parse(id).is_err() || !seen.ids.insert(id.to_owned()) {
        return Err(invalid("a part of them has no id of its own"));
    }
    Ok(())
}

fn check_tab(tab: &LayoutTab, place: &LayoutPlace, seen: &mut Seen) -> Result<(), WorkspaceError> {
    check_id(&tab.id, seen)?;
    let allowed = match place {
        LayoutPlace::Session(_) => true,
        LayoutPlace::New(_) => matches!(
            tab.kind,
            TabKind::Session | TabKind::Terminal | TabKind::CodingRun
        ),
        LayoutPlace::Home => tab.kind == TabKind::Terminal,
    };
    if !allowed {
        return Err(WorkspaceError::refused(
            "tab_not_allowed",
            match place {
                LayoutPlace::Home => "only a terminal can be opened here; open a project first",
                _ => "this can be opened as soon as the session has its first message",
            },
        ));
    }
    // The chat of a session that there is, and its plan, are those of this one.
    let own = match (tab.kind, place) {
        (TabKind::Session | TabKind::Plan, LayoutPlace::Session(session)) => {
            tab.r#ref.as_deref() == Some(session.as_str())
        }
        (TabKind::Session, _) => tab.r#ref.is_none(),
        _ => tab.r#ref.as_deref().is_some_and(|it| Id::parse(it).is_ok()),
    };
    if !own {
        return Err(not_found());
    }
    match (&tab.flags, tab.kind) {
        (Some(flags), TabKind::File) => {
            if flags.preview && std::mem::replace(&mut seen.preview, true) {
                return Err(invalid("there would be two previews"));
            }
        }
        (None, TabKind::File) | (Some(_), _) => {
            return Err(invalid("a tab does not say what it shows"));
        }
        (None, _) => {}
    }
    // The same file can be looked at twice, such as next to its diff.
    if tab.kind != TabKind::File && !seen.things.insert((tab.kind, tab.r#ref.clone())) {
        return Err(invalid("something would have two tabs"));
    }
    Ok(())
}

/// Something in a layout is not there, or is not for this place.
pub(super) fn not_found() -> WorkspaceError {
    WorkspaceError::refused(
        "tab_not_found",
        "one of the tabs shows something that was deleted or that belongs elsewhere; the tabs \
         stay as they were",
    )
}

/// Four digits are finer than a pixel of any screen.
fn rounded(ratio: f64) -> f64 {
    (ratio * 10_000.0).round() / 10_000.0
}

// Mending

/// Read a stored layout. What cannot be read is left out, and what is around it
/// stays.
pub(super) fn salvage(stored: Option<&str>, place: &LayoutPlace) -> LayoutNode {
    let value = stored.and_then(|text| serde_json::from_str::<Value>(text).ok());
    let mut names = Names::new(place);
    value
        .and_then(|value| read_node(&value, 1, &mut names))
        .unwrap_or_else(|| LayoutNode::Stack(empty_stack(place)))
}

fn read<T: DeserializeOwned>(of: &Value, field: &str) -> Option<T> {
    serde_json::from_value(of.get(field)?.clone()).ok()
}

fn read_node(value: &Value, depth: usize, names: &mut Names) -> Option<LayoutNode> {
    let Some(split) = value.get("split") else {
        let stack = value.get("stack")?;
        return Some(LayoutNode::Stack(LayoutStack {
            id: names.keep_or_new(read(stack, "id")),
            tabs: read_tabs(stack, names),
            active: read(stack, "active"),
        }));
    };
    let id = names.keep_or_new(read(split, "id"));
    if depth == LayoutLimits::DEPTH {
        // Too deep for another one. All that is in it gets one stack.
        let mut tabs = Vec::new();
        read_all_tabs(value, names, &mut tabs);
        return Some(LayoutNode::Stack(LayoutStack {
            id,
            tabs,
            active: None,
        }));
    }
    let mut half = |side| read_node(split.get(side)?, depth + 1, names);
    match (half("a"), half("b")) {
        (Some(a), Some(b)) => {
            let (least, most) = LayoutLimits::RATIO;
            let ratio = read::<f64>(split, "ratio").filter(|it| it.is_finite());
            Some(LayoutNode::Split(LayoutSplit {
                id,
                direction: read(split, "direction").unwrap_or(SplitDirection::Row),
                ratio: rounded(ratio.unwrap_or(0.5).clamp(least, most)),
                a: Box::new(a),
                b: Box::new(b),
            }))
        }
        (a, b) => a.or(b),
    }
}

fn read_all_tabs(value: &Value, names: &mut Names, into: &mut Vec<LayoutTab>) {
    if let Some(split) = value.get("split") {
        for side in ["a", "b"] {
            if let Some(half) = split.get(side) {
                read_all_tabs(half, names, into);
            }
        }
    } else if let Some(stack) = value.get("stack") {
        into.extend(read_tabs(stack, names));
    }
}

fn read_tabs(stack: &Value, names: &mut Names) -> Vec<LayoutTab> {
    let tabs = stack.get("tabs").and_then(Value::as_array);
    let tabs = tabs.into_iter().flatten().filter_map(|tab| {
        let kind: TabKind = read(tab, "kind")?;
        let flags = tab.get("flags").unwrap_or(&Value::Null);
        // Its folder is known from the file.
        let flags = (kind == TabKind::File).then(|| FileFlags {
            folder: String::new(),
            preview: read(flags, "preview").unwrap_or(false),
            view: read(flags, "view").unwrap_or(FileView::Whole),
        });
        Some(LayoutTab {
            id: names.keep_or_new(read(tab, "id")),
            kind,
            r#ref: read(tab, "ref"),
            flags,
        })
    });
    tabs.collect()
}

/// Leave out what is gone, and put back what has to be there. Every program
/// that has its tab here is in the layout after this, whatever was in it.
pub(super) fn settle(mut layout: LayoutNode, place: &LayoutPlace, things: &Things) -> LayoutNode {
    let session = match place {
        LayoutPlace::Session(id) => Some(id.as_str()),
        LayoutPlace::New(_) | LayoutPlace::Home => None,
    };
    let mut left: BTreeSet<_> = things.here.values().cloned().collect();
    let mut seen = HashSet::new();
    let mut preview = false;
    each_stack(&mut layout, &mut |stack| {
        stack.tabs.retain_mut(|tab| {
            match tab.kind {
                TabKind::Session if *place == LayoutPlace::Home => return false,
                TabKind::Session => tab.r#ref = session.map(str::to_owned),
                TabKind::Plan | TabKind::Thread | TabKind::File if session.is_none() => {
                    return false;
                }
                TabKind::Plan if tab.r#ref.as_deref() != session => return false,
                TabKind::Plan => {}
                TabKind::Thread => {
                    let id = tab.r#ref.as_deref().unwrap_or_default();
                    if !things.threads.contains(id) {
                        return false;
                    }
                }
                TabKind::Terminal | TabKind::CodingRun => {
                    let shows = program(tab).and_then(|it| things.here.get(&it));
                    return shows.is_some_and(|shows| {
                        show(tab, shows);
                        left.remove(shows)
                    });
                }
                TabKind::File => {
                    let file = tab.r#ref.as_ref().and_then(|it| things.files.get(it));
                    let (Some(file), Some(flags)) = (file, &mut tab.flags) else {
                        return false;
                    };
                    flags.folder.clone_from(&file.folder_id);
                    if flags.preview {
                        flags.preview = !preview;
                        preview = true;
                    }
                    return true;
                }
            }
            seen.insert((tab.kind, tab.r#ref.clone()))
        });
    });
    let mut layout = finish(layout, place);
    for program in &left {
        let mut names = Names::of(&layout, program.id());
        let tab = tab_for(program, &mut names);
        let stack = top_stack(&mut layout);
        stack.active.get_or_insert_with(|| tab.id.clone());
        stack.tabs.push(tab);
    }
    shorten(layout, place)
}

/// Files and threads can be opened again, so they are what goes when there are
/// too many tabs.
fn shorten(mut layout: LayoutNode, place: &LayoutPlace) -> LayoutNode {
    let all = tabs(&layout);
    let excess = all.len().saturating_sub(LayoutLimits::TABS);
    if excess == 0 {
        return layout;
    }
    let can_go = |tab: &&&LayoutTab| matches!(tab.kind, TabKind::File | TabKind::Thread);
    let last = all.iter().rev().filter(can_go).take(excess);
    let gone: HashSet<_> = last.map(|tab| tab.id.clone()).collect();
    each_stack(&mut layout, &mut |stack| {
        stack.tabs.retain(|tab| !gone.contains(&tab.id));
    });
    finish(layout, place)
}

/// Take empty stacks away, put the chat back, and let every stack show one of
/// its tabs.
fn finish(layout: LayoutNode, place: &LayoutPlace) -> LayoutNode {
    let mut layout = match layout {
        LayoutNode::Stack(_) => layout,
        LayoutNode::Split(_) => {
            without_empty(layout).unwrap_or_else(|| LayoutNode::Stack(empty_stack(place)))
        }
    };
    put_chat_back(&mut layout, place);
    each_stack(&mut layout, &mut |stack| {
        let is_there = |id: &String| stack.tabs.iter().any(|tab| tab.id == *id);
        if !stack.active.as_ref().is_some_and(is_there) {
            stack.active = match &*stack.tabs {
                [tab, ..] => Some(tab.id.clone()),
                [] => None,
            };
        }
    });
    layout
}

fn without_empty(node: LayoutNode) -> Option<LayoutNode> {
    match node {
        LayoutNode::Stack(stack) => (!stack.tabs.is_empty()).then_some(LayoutNode::Stack(stack)),
        LayoutNode::Split(split) => {
            let LayoutSplit {
                id,
                direction,
                ratio,
                a,
                b,
            } = split;
            match (without_empty(*a), without_empty(*b)) {
                (Some(a), Some(b)) => Some(LayoutNode::Split(LayoutSplit {
                    id,
                    direction,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                })),
                (a, b) => a.or(b),
            }
        }
    }
}

/// The chat is the first tab of the first stack, unless it has another place.
fn put_chat_back(layout: &mut LayoutNode, place: &LayoutPlace) {
    let (LayoutPlace::Session(id) | LayoutPlace::New(id)) = place else {
        return;
    };
    if tabs(layout).iter().any(|tab| tab.kind == TabKind::Session) {
        return;
    }
    let mut names = Names::of(layout, id);
    let tab = LayoutTab {
        id: names.keep_or_new(Some(id.to_string())),
        kind: TabKind::Session,
        r#ref: matches!(place, LayoutPlace::Session(_)).then(|| id.to_string()),
        flags: None,
    };
    let stack = top_stack(layout);
    stack.active.get_or_insert_with(|| tab.id.clone());
    stack.tabs.insert(0, tab);
}

fn tab_for(program: &LayoutProgram, names: &mut Names) -> LayoutTab {
    let mut tab = LayoutTab {
        id: names.keep_or_new(Some(program.id().to_string())),
        kind: TabKind::Terminal,
        r#ref: None,
        flags: None,
    };
    show(&mut tab, program);
    tab
}

fn show(tab: &mut LayoutTab, program: &LayoutProgram) {
    tab.kind = match program {
        LayoutProgram::Terminal(_) => TabKind::Terminal,
        LayoutProgram::CodingRun(_) => TabKind::CodingRun,
    };
    tab.r#ref = Some(program.id().to_string());
}

fn each_stack(node: &mut LayoutNode, job: &mut impl FnMut(&mut LayoutStack)) {
    match node {
        LayoutNode::Stack(stack) => job(stack),
        LayoutNode::Split(split) => {
            each_stack(&mut split.a, job);
            each_stack(&mut split.b, job);
        }
    }
}

fn find_stack<'a>(node: &'a mut LayoutNode, id: &str) -> Option<&'a mut LayoutStack> {
    match node {
        LayoutNode::Stack(stack) => (stack.id == id).then_some(stack),
        LayoutNode::Split(split) => {
            find_stack(&mut split.a, id).or_else(|| find_stack(&mut split.b, id))
        }
    }
}

/// The one at the top left.
fn top_stack(node: &mut LayoutNode) -> &mut LayoutStack {
    match node {
        LayoutNode::Stack(stack) => stack,
        LayoutNode::Split(split) => top_stack(&mut split.a),
    }
}

/// The ids in a layout, for parts that the engine puts into it. Reading a layout
/// stores nothing, so a part has to get the same id each time.
struct Names {
    used: HashSet<String>,
    from: String,
    made: usize,
}

impl Names {
    fn new(place: &LayoutPlace) -> Self {
        let from = match place {
            LayoutPlace::Session(id) | LayoutPlace::New(id) => id.to_string(),
            LayoutPlace::Home => "0".repeat(26),
        };
        Self {
            used: HashSet::new(),
            from,
            made: 0,
        }
    }

    /// Every id that is in this layout is used.
    fn of(layout: &LayoutNode, from: &Id) -> Self {
        fn all(node: &LayoutNode, into: &mut HashSet<String>) {
            match node {
                LayoutNode::Stack(stack) => {
                    into.insert(stack.id.clone());
                    into.extend(stack.tabs.iter().map(|tab| tab.id.clone()));
                }
                LayoutNode::Split(split) => {
                    into.insert(split.id.clone());
                    all(&split.a, into);
                    all(&split.b, into);
                }
            }
        }
        let mut used = HashSet::new();
        all(layout, &mut used);
        Self {
            used,
            from: from.to_string(),
            made: 0,
        }
    }

    /// This id, if it is one and nothing else has it.
    fn keep_or_new(&mut self, id: Option<String>) -> String {
        match id {
            Some(id) if Id::parse(&id).is_ok() && self.take(&id) => id,
            _ => self.new_name(),
        }
    }

    fn take(&mut self, id: &str) -> bool {
        self.used.insert(id.to_owned())
    }

    fn new_name(&mut self) -> String {
        const DIGITS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
        loop {
            self.made += 1;
            let mut id = self.from[..22].to_owned();
            id.extend(
                (0..4)
                    .rev()
                    .map(|at| char::from(DIGITS[(self.made >> (at * 5)) & 31])),
            );
            if self.take(&id) {
                return id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn session() -> LayoutPlace {
        LayoutPlace::Session(Id::new())
    }

    fn tab(kind: TabKind, of: &str) -> LayoutTab {
        LayoutTab {
            id: Id::new().to_string(),
            kind,
            r#ref: Some(of.to_owned()),
            flags: None,
        }
    }

    fn terminal() -> LayoutTab {
        tab(TabKind::Terminal, Id::new().as_str())
    }

    fn file(of: &str, preview: bool) -> LayoutTab {
        let flags = FileFlags {
            folder: Id::new().to_string(),
            preview,
            view: FileView::Whole,
        };
        LayoutTab {
            flags: Some(flags),
            ..tab(TabKind::File, of)
        }
    }

    /// What a place has before anybody has arranged it.
    fn first_layout(place: &LayoutPlace) -> LayoutNode {
        settle(salvage(None, place), place, &Things::default())
    }

    fn chat(place: &LayoutPlace) -> LayoutTab {
        tab(TabKind::Session, place.id())
    }

    fn stack(tabs: Vec<LayoutTab>) -> LayoutNode {
        LayoutNode::Stack(LayoutStack {
            id: Id::new().to_string(),
            active: tabs.last().map(|tab| tab.id.clone()),
            tabs,
        })
    }

    fn split(a: LayoutNode, b: LayoutNode) -> LayoutNode {
        LayoutNode::Split(LayoutSplit {
            id: Id::new().to_string(),
            direction: SplitDirection::Column,
            ratio: 0.3,
            a: Box::new(a),
            b: Box::new(b),
        })
    }

    /// Splits inside of each other, and the stack in the last one.
    fn deep(place: &LayoutPlace, nodes: usize) -> LayoutNode {
        let inner = stack(vec![chat(place)]);
        (1..nodes).fold(inner, |inner, _| split(stack(vec![terminal()]), inner))
    }

    /// Everything in this layout is there and has its place here.
    fn all_there(layout: &LayoutNode) -> Things {
        let mut things = Things::default();
        for tab in tabs(layout) {
            let id = tab.r#ref.clone().unwrap_or_default();
            match (tab.kind, &tab.flags) {
                (TabKind::Thread, _) => {
                    things.threads.insert(id);
                }
                (TabKind::File, Some(flags)) => {
                    let file = LayoutFile {
                        r#ref: id.clone(),
                        folder_id: flags.folder.clone(),
                        path: goober_protocol::workspace::StoredText::Purged,
                    };
                    things.files.insert(id, file);
                }
                _ => {}
            }
            if let Some(program) = program(tab) {
                things.here.insert(program.clone(), program);
            }
        }
        things
    }

    fn code(layout: LayoutNode, place: &LayoutPlace) -> String {
        let refused = check(layout, place).expect_err("is refused");
        assert!(refused.to_string().len() < 300);
        refused.code().to_owned()
    }

    #[test]
    fn a_good_layout_stays_as_it_is() {
        let place = session();
        let layout = split(
            stack(vec![chat(&place), tab(TabKind::Plan, place.id())]),
            split(
                stack(vec![terminal(), terminal()]),
                stack(vec![
                    tab(TabKind::Thread, Id::new().as_str()),
                    file(Id::new().as_str(), true),
                    file(Id::new().as_str(), false),
                ]),
            ),
        );
        let kept = check(layout.clone(), &place).expect("is good");
        assert_eq!(kept, layout);
        let text = serde_json::to_string(&kept).expect("serialize");
        let read = settle(salvage(Some(&text), &place), &place, &all_there(&layout));
        assert_eq!(read, layout);
    }

    #[test]
    fn limits() {
        let place = session();
        check(deep(&place, LayoutLimits::DEPTH), &place).expect("fits");
        assert_eq!(
            code(deep(&place, LayoutLimits::DEPTH + 1), &place),
            "layout_too_deep"
        );

        let many = |count, kind| {
            let tabs = (0..count).map(|_| tab(kind, Id::new().as_str()));
            tabs.chain([chat(&place)]).collect()
        };
        let threads = |count| stack(many(count, TabKind::Thread));
        check(threads(LayoutLimits::TABS - 1), &place).expect("fits");
        assert_eq!(
            code(threads(LayoutLimits::TABS), &place),
            "layout_too_many_tabs"
        );
        // The chat needs room too, when it comes back.
        let LayoutNode::Stack(mut full) = threads(LayoutLimits::TABS) else {
            unreachable!()
        };
        full.active = full.tabs.first().map(|tab| tab.id.clone());
        full.tabs.pop();
        assert_eq!(
            code(LayoutNode::Stack(full), &place),
            "layout_too_many_tabs"
        );

        let mut mixed = many(LayoutLimits::PROGRAMS - 1, TabKind::Terminal);
        mixed.push(tab(TabKind::CodingRun, Id::new().as_str()));
        check(stack(mixed.clone()), &place).expect("fits");
        mixed.push(terminal());
        assert_eq!(code(stack(mixed), &place), "layout_too_many_programs");

        for (ratio, fits) in [
            (0.05, true),
            (0.95, true),
            (0.0499, false),
            (0.96, false),
            (-0.5, false),
            (f64::NAN, false),
            (f64::INFINITY, false),
        ] {
            let LayoutNode::Split(mut both) = deep(&place, 2) else {
                unreachable!()
            };
            both.ratio = ratio;
            let checked = check(LayoutNode::Split(both), &place);
            assert_eq!(checked.is_ok(), fits, "{ratio}");
        }
    }

    #[test]
    fn what_a_place_can_have() {
        let project = LayoutPlace::New(Id::new());
        let to_come = || LayoutTab {
            r#ref: None,
            ..chat(&project)
        };
        check(stack(vec![to_come(), terminal()]), &project).expect("is good");
        check(stack(vec![terminal()]), &LayoutPlace::Home).expect("is good");
        check(stack(vec![]), &LayoutPlace::Home).expect("nothing is open");

        let own = session();
        let plan = |of: &LayoutPlace| tab(TabKind::Plan, of.id());
        let thread = || tab(TabKind::Thread, Id::new().as_str());
        let path = || file(Id::new().as_str(), false);
        let many: [(&LayoutPlace, LayoutTab, &str); 11] = [
            (&project, thread(), "tab_not_allowed"),
            (&project, plan(&own), "tab_not_allowed"),
            (&project, path(), "tab_not_allowed"),
            (&LayoutPlace::Home, to_come(), "tab_not_allowed"),
            (&LayoutPlace::Home, chat(&own), "tab_not_allowed"),
            (&LayoutPlace::Home, plan(&own), "tab_not_allowed"),
            (&LayoutPlace::Home, thread(), "tab_not_allowed"),
            (&LayoutPlace::Home, path(), "tab_not_allowed"),
            (&own, plan(&session()), "tab_not_found"),
            (&own, chat(&session()), "tab_not_found"),
            (&own, to_come(), "tab_not_found"),
        ];
        for (place, tab, why) in many {
            assert_eq!(code(stack(vec![tab.clone()]), place), why, "{tab:?}");
        }
        // Of another session, or of one that is still to come.
        assert_eq!(code(stack(vec![chat(&own)]), &project), "tab_not_found");
    }

    #[test]
    fn mistakes_are_refused() {
        let place = session();
        let bad = |tabs| code(stack(tabs), &place);
        assert_eq!(bad(vec![chat(&place), chat(&place)]), "layout_invalid");
        let plan = || tab(TabKind::Plan, place.id());
        assert_eq!(bad(vec![plan(), plan()]), "layout_invalid");
        let twice = terminal();
        let again = LayoutTab {
            id: Id::new().to_string(),
            ..twice.clone()
        };
        assert_eq!(bad(vec![twice, again]), "layout_invalid");
        let one = Id::new();
        let previews = vec![file(one.as_str(), true), file(one.as_str(), true)];
        assert_eq!(bad(previews), "layout_invalid");
        let views = vec![file(one.as_str(), true), file(one.as_str(), false)];
        check(stack(views), &place).expect("a file can be open twice");

        let mut no_flags = file(one.as_str(), false);
        no_flags.flags = None;
        assert_eq!(bad(vec![no_flags]), "layout_invalid");
        let mut flags = terminal();
        flags.flags = file(one.as_str(), false).flags;
        assert_eq!(bad(vec![flags]), "layout_invalid");
        for id in ["", "x", "../../etc/passwd", "claude"] {
            let named = LayoutTab {
                id: id.to_owned(),
                ..terminal()
            };
            assert_eq!(bad(vec![named]), "layout_invalid");
            assert_eq!(bad(vec![tab(TabKind::Terminal, id)]), "tab_not_found");
        }
        let half = split(stack(vec![chat(&place)]), stack(vec![]));
        assert_eq!(code(half, &place), "layout_invalid");
        for active in [None, Some(Id::new().to_string())] {
            let tabs = vec![chat(&place)];
            let id = Id::new().to_string();
            let hidden = LayoutNode::Stack(LayoutStack { id, tabs, active });
            assert_eq!(code(hidden, &place), "layout_invalid");
        }
    }

    #[test]
    fn the_chat_comes_back() {
        let place = session();
        let layout = check(
            split(stack(vec![terminal()]), stack(vec![terminal()])),
            &place,
        );
        let layout = layout.expect("is good");
        let LayoutNode::Split(both) = &layout else {
            panic!("it was split");
        };
        let LayoutNode::Stack(first) = &*both.a else {
            panic!("a stack");
        };
        assert_eq!(first.tabs.len(), 2);
        assert_eq!(first.tabs[0].kind, TabKind::Session);
        assert_eq!(first.tabs[0].r#ref.as_deref(), Some(place.id()));
        // What was shown still is.
        assert_eq!(first.active.as_ref(), Some(&first.tabs[1].id));

        let all_closed = check(stack(vec![]), &place).expect("is good");
        assert_eq!(tabs(&all_closed).len(), 1);
        check(all_closed, &place).expect("and can come again");
    }

    #[test]
    fn what_is_gone_goes_and_the_rest_stays() {
        let place = session();
        let (kept, gone) = (terminal(), terminal());
        let (thread, no_thread) = (Id::new(), Id::new());
        let layout = split(
            stack(vec![gone.clone()]),
            split(
                stack(vec![chat(&place), tab(TabKind::Thread, thread.as_str())]),
                stack(vec![
                    kept.clone(),
                    tab(TabKind::Thread, no_thread.as_str()),
                    file(Id::new().as_str(), false),
                ]),
            ),
        );
        let mut things = Things::default();
        things.threads.insert(thread.to_string());
        let program = program(&kept).expect("a terminal");
        things.here.insert(program.clone(), program);

        let text = json!(layout).to_string();
        let left = settle(salvage(Some(&text), &place), &place, &things);
        let kinds: Vec<_> = tabs(&left).iter().map(|tab| tab.kind).collect();
        assert_eq!(
            kinds,
            [TabKind::Session, TabKind::Thread, TabKind::Terminal]
        );
        let LayoutNode::Split(both) = &left else {
            panic!("the other two are still beside each other");
        };
        assert!(
            matches!((&*both.a, &*both.b), (LayoutNode::Stack(_), LayoutNode::Stack(shown))
            if shown.active.as_ref() == Some(&kept.id))
        );
        check(left, &place).expect("can be sent back");
    }

    #[test]
    fn a_program_that_is_here_has_a_tab_whatever_was_stored() {
        let place = session();
        let programs = [
            LayoutProgram::Terminal(Id::new()),
            LayoutProgram::CodingRun(Id::new()),
        ];
        let mut things = Things::default();
        for program in &programs {
            things.here.insert(program.clone(), program.clone());
        }
        let deeper = json!(deep(&place, 40)).to_string();
        for stored in [
            None,
            Some(""),
            Some("{\"stack\":7}"),
            Some("[]"),
            Some(&*deeper),
        ] {
            let layout = settle(salvage(stored, &place), &place, &things);
            assert_eq!(super::programs(&layout), programs.iter().cloned().collect());
            assert!(tabs(&layout).iter().any(|tab| tab.kind == TabKind::Session));
            check(layout, &place).expect("can be sent back");
        }
    }

    #[test]
    fn a_terminal_of_a_run_is_shown_as_the_run() {
        let place = session();
        let (terminal, run) = (terminal(), LayoutProgram::CodingRun(Id::new()));
        let mut things = Things::default();
        let program = program(&terminal).expect("a terminal");
        things.here.insert(program, run.clone());
        let text = json!(stack(vec![chat(&place), terminal.clone()])).to_string();
        let layout = settle(salvage(Some(&text), &place), &place, &things);
        let shown = tabs(&layout)[1];
        assert_eq!(shown.id, terminal.id);
        assert_eq!(super::program(shown), Some(run));
    }

    #[test]
    fn moving_a_program() {
        let place = session();
        let program = LayoutProgram::Terminal(Id::new());
        let mut layout = first_layout(&place);
        let LayoutNode::Stack(only) = &layout else {
            panic!("one stack");
        };
        let id = only.id.clone();
        assert!(!add(&mut layout, Id::new().as_str(), &program));
        assert!(add(&mut layout, &id, &program));
        let LayoutNode::Stack(only) = &layout else {
            panic!("one stack");
        };
        assert_eq!(only.active.as_deref(), Some(program.id().as_str()));
        let layout = check(layout, &place).expect("is good");
        assert_eq!(remove(layout, &place, &program), first_layout(&place));
    }

    /// Reading the same again gives the same, also the ids that were made up.
    #[test]
    fn reading_is_the_same_each_time() {
        for place in [session(), LayoutPlace::New(Id::new()), LayoutPlace::Home] {
            for stored in [
                None,
                Some(r#"{"split":{"id":"x","a":{"stack":{"tabs":[]}},"b":{"stack":{}}}}"#),
            ] {
                let read = || settle(salvage(stored, &place), &place, &Things::default());
                assert_eq!(read(), read());
                check(read(), &place).expect("can be sent back");
            }
        }
    }

    /// Whatever the database holds, what is read can be sent back.
    #[test]
    fn nothing_that_was_stored_keeps_a_session_from_opening() {
        let mut dice = Dice(0x2545_F491_4F6C_DD1D);
        for _ in 0..3_000 {
            let place = match dice.roll(4) {
                0 => LayoutPlace::Home,
                1 => LayoutPlace::New(Id::new()),
                _ => session(),
            };
            let ids: Vec<_> = (0..12).map(|_| Id::new().to_string()).collect();
            let stored = dice.node(&place, &ids, 0);
            let mut things = Things::default();
            for (at, id) in ids.iter().enumerate() {
                let parsed = Id::parse(id).expect("an id");
                match at % 4 {
                    0 => {
                        things.threads.insert(id.clone());
                    }
                    1 if place != LayoutPlace::Home => {
                        let run = LayoutProgram::CodingRun(parsed);
                        things.here.insert(run.clone(), run);
                    }
                    2 => {
                        let terminal = LayoutProgram::Terminal(parsed);
                        things.here.insert(terminal.clone(), terminal);
                    }
                    _ => {
                        let file = LayoutFile {
                            r#ref: id.clone(),
                            folder_id: Id::new().to_string(),
                            path: goober_protocol::workspace::StoredText::Purged,
                        };
                        things.files.insert(id.clone(), file);
                    }
                }
            }
            let text = stored.to_string();
            let layout = settle(salvage(Some(&text), &place), &place, &things);
            let here: BTreeSet<_> = things.here.keys().cloned().collect();
            assert_eq!(programs(&layout), here, "{text}");
            let again = check(layout.clone(), &place);
            let again = again.unwrap_or_else(|why| panic!("{why}: {text}"));
            assert_eq!(again, layout, "{text}");
        }
    }

    /// The same numbers each time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 >> 33).expect("fits") % sides
        }

        fn one_of(&mut self, of: &[Value]) -> Value {
            of[self.roll(of.len())].clone()
        }

        fn node(&mut self, place: &LayoutPlace, ids: &[String], depth: usize) -> Value {
            let id = self.id(ids);
            if self.roll(12) == 0 {
                return self.one_of(&[json!(null), json!({"tree": 1}), json!("stack"), json!([])]);
            }
            if depth < 9 && self.roll(5) < 3 {
                let direction = self.one_of(&[json!("row"), json!("column"), json!("up")]);
                let ratio = self.one_of(&[json!(0.5), json!(7), json!(-1), json!("0.5")]);
                let a = self.node(place, ids, depth + 1);
                let b = self.node(place, ids, depth + 1);
                return json!({"split": {
                    "id": id, "direction": direction, "ratio": ratio, "a": a, "b": b,
                }});
            }
            let tabs: Vec<_> = (0..self.roll(9)).map(|_| self.tab(place, ids)).collect();
            json!({"stack": {"id": id, "tabs": tabs, "active": self.id(ids)}})
        }

        fn id(&mut self, ids: &[String]) -> Value {
            match self.roll(4) {
                0 => json!(ids[self.roll(ids.len())]),
                1 => self.one_of(&[json!(null), json!(""), json!("claude"), json!(5)]),
                _ => json!(Id::new().to_string()),
            }
        }

        fn tab(&mut self, place: &LayoutPlace, ids: &[String]) -> Value {
            let kinds = [
                "session",
                "thread",
                "plan",
                "coding_run",
                "terminal",
                "file",
                "browser",
            ];
            let kind = kinds[self.roll(kinds.len())];
            let of = match self.roll(3) {
                0 => json!(place.id()),
                1 => json!(ids[self.roll(ids.len())]),
                _ => self.id(ids),
            };
            let flags = self.one_of(&[
                json!(null),
                json!({"preview": true, "view": "diff"}),
                json!({"preview": true, "folder": "x"}),
                json!({"view": "blame"}),
            ]);
            json!({"id": self.id(ids), "kind": kind, "ref": of, "flags": flags})
        }
    }
}
