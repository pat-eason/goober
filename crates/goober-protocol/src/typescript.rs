//! Constants for TypeScript clients. `ts-rs` writes types only.
//!
//! The test is named like the ones `ts-rs` generates, so one filter runs all.

use std::fs;

use goober_files::limits;
use goober_worktree::{changes, diff};
use ts_rs::Config;

use crate::chat::ChatLimits;
use crate::claude_plan::SIGN_IN;
use crate::files::FileLimits;
use crate::frame::{Credit, FrameKind, HEADER_LEN, MAX_CONTROL, MAX_TERMINAL};
use crate::handshake::PROTOCOL_VERSION;
use crate::inbox::InboxLimits;
use crate::plan_documents::PlanDocumentLimits;
use crate::project_workspace::WorkspaceLimits;
use crate::review::ReviewLimits;
use crate::search::SearchLimits;
use crate::terminal::TerminalLimits;
use crate::threads::ThreadLimits;
use crate::unsent::UnsentLimits;
use crate::work_layout::LayoutLimits;
use crate::workspace::{Color, Icon, Limits};

#[test]
fn export_bindings_constants() {
    let version = PROTOCOL_VERSION;
    let quoted = |names: Vec<&str>| format!("{names:?}");
    let colors = quoted(Color::ALL.iter().map(|it| it.as_str()).collect());
    let icons = quoted(Icon::ALL.iter().map(|it| it.as_str()).collect());
    let sign_in = quoted(SIGN_IN.into());
    let limits = [
        ("name", Limits::NAME),
        ("title", Limits::TITLE),
        ("purpose", Limits::PURPOSE),
        ("persona", Limits::PERSONA),
        ("about", Limits::ABOUT),
        ("model", Limits::MODEL),
        ("pathBytes", Limits::PATH_BYTES),
        ("secretBytes", Limits::SECRET_BYTES),
        ("agents", Limits::AGENTS),
        ("page", Limits::PAGE as usize),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let chat_limits = [
        ("message", ChatLimits::MESSAGE as u64),
        ("microUsd", ChatLimits::MICRO_USD),
        ("planRequests", ChatLimits::PLAN_REQUESTS),
        ("rate", ChatLimits::RATE),
        ("page", u64::from(ChatLimits::PAGE)),
        ("clientId", ChatLimits::CLIENT_ID as u64),
        ("threadDepth", ThreadLimits::DEPTH.into()),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let workspace_limits = [
        ("setup", WorkspaceLimits::SETUP as u64),
        ("copyFiles", WorkspaceLimits::COPY_FILES as u64),
        ("copyFileBytes", WorkspaceLimits::COPY_FILE_BYTES),
        ("copyAllBytes", WorkspaceLimits::COPY_ALL_BYTES),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let terminals = [
        ("terminals", TerminalLimits::TERMINALS),
        ("views", TerminalLimits::VIEWS),
        ("cols", TerminalLimits::COLS.into()),
        ("rows", TerminalLimits::ROWS.into()),
        ("args", TerminalLimits::ARGS),
        ("argsBytes", TerminalLimits::ARGS_BYTES),
        ("variables", TerminalLimits::VARIABLES),
        ("variablesBytes", TerminalLimits::VARIABLES_BYTES),
        ("inputBytes", TerminalLimits::INPUT_BYTES),
        ("title", TerminalLimits::TITLE),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let search = [
        ("text", SearchLimits::TEXT),
        ("terms", SearchLimits::TERMS),
        ("hits", SearchLimits::HITS as usize),
        ("usualHits", SearchLimits::USUAL_HITS as usize),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let files = [
        ("bytes", limits::FILE_BYTES),
        ("lines", limits::LINES as u64),
        ("longLine", limits::LONG_LINE as u64),
        ("entries", limits::ENTRIES as u64),
        ("watches", FileLimits::WATCHES as u64),
        ("found", FileLimits::FOUND as u64),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let skills = [
        ("bytes", limits::SKILL_BYTES),
        ("filled", limits::SKILL_FILLED as u64),
        ("listed", limits::SKILLS as u64),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let changes = [
        ("files", changes::FILES as u64),
        ("lines", diff::LINES as u64),
        ("bytes", diff::BYTES as u64),
        ("mostBytes", diff::MOST_BYTES as u64),
        ("fileBytes", diff::FILE_BYTES),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let tasks = [
        ("title", goober_tasks::limits::TITLE),
        ("details", goober_tasks::limits::DETAILS),
        ("doneWhen", goober_tasks::limits::DONE_WHEN),
        ("live", goober_tasks::limits::LIVE),
        ("waiting", goober_tasks::limits::WAITING),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let decisions = [
        ("question", goober_tasks::limits::QUESTION),
        ("answer", goober_tasks::limits::ANSWER),
        ("answers", goober_tasks::limits::ANSWERS),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let layouts = [
        ("depth", LayoutLimits::DEPTH),
        ("tabs", LayoutLimits::TABS),
        ("programs", LayoutLimits::PROGRAMS),
        ("pathBytes", LayoutLimits::PATH_BYTES),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let (least, most) = LayoutLimits::RATIO;
    let (narrow, wide) = LayoutLimits::DRAWER;
    let layouts = format!("{layouts}, ratio: [{least}, {most}], drawer: [{narrow}, {wide}]");
    let inbox = [
        ("items", InboxLimits::ITEMS as u64),
        ("laterDays", InboxLimits::LATER_DAYS.unsigned_abs()),
        ("quotes", InboxLimits::QUOTES.into()),
        ("quote", InboxLimits::QUOTE as u64),
        ("tasks", InboxLimits::TASKS.into()),
        ("decision", InboxLimits::DECISION as u64),
        ("news", InboxLimits::NEWS.into()),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let unsent = [
        ("name", UnsentLimits::NAME),
        ("text", UnsentLimits::TEXT),
        ("all", UnsentLimits::ALL),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let documents = [
        ("bytes", PlanDocumentLimits::BYTES),
        ("lines", PlanDocumentLimits::LINES),
        ("title", PlanDocumentLimits::TITLE),
        ("documents", PlanDocumentLimits::DOCUMENTS),
        ("byOthers", PlanDocumentLimits::BY_OTHERS),
        ("edits", PlanDocumentLimits::EDITS),
        ("editsBytes", PlanDocumentLimits::EDITS_BYTES),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let review = [
        ("body", ReviewLimits::BODY),
        ("lines", ReviewLimits::LINES as usize),
        ("comments", ReviewLimits::COMMENTS),
    ]
    .map(|(name, value)| format!("{name}: {value}"))
    .join(", ");
    let ranges = |list: &[goober_text::Range]| {
        let ranges = list.iter().map(|(first, last)| {
            let (first, last) = (u32::from(*first), u32::from(*last));
            format!("[{first:#06x}, {last:#06x}]")
        });
        format!("[{}]", ranges.collect::<Vec<_>>().join(", "))
    };
    let hidden = ranges(goober_text::HIDDEN);
    let joiners = ranges(goober_text::JOINERS);
    let selectors = ranges(goober_text::SELECTORS);
    let constants = format!(
        "// This file was generated from the Rust crate goober-protocol. Do not edit it.\n\
         import type {{ ProtocolVersion }} from \"./handshake.js\";\n\
         import type {{ Color, Icon }} from \"./workspace.js\";\n\n\
         export const PROTOCOL_VERSION: ProtocolVersion = {{ major: {}, minor: {} }};\n\n\
         /** The byte after a frame's length. */\n\
         export const FRAME_TYPE = {{ control: {}, output: {}, credit: {} }} as const;\n\n\
         /** Bytes before a frame's payload. */\n\
         export const FRAME_HEADER_LENGTH = {HEADER_LEN};\n\n\
         /** Largest payload of each frame type, in bytes. */\n\
         export const MAX_PAYLOAD = {{ control: {MAX_CONTROL}, output: {MAX_TERMINAL}, credit: {} }} as const;\n\n\
         /** The colours of channels and projects, in the order they are given out. */\n\
         export const COLORS: readonly Color[] = {colors};\n\n\
         /** The icons of channels and projects, in the order they are given out. */\n\
         export const ICONS: readonly Icon[] = {icons};\n\n\
         /** The most a client may send. Lengths count code points, as `[...text].length` does. */\n\
         export const LIMITS = {{ {limits} }} as const;\n\n\
         /** The same for the chat. `microUsd` and `planRequests` are the largest limits, `rate` the highest price. */\n\
         export const CHAT_LIMITS = {{ {chat_limits} }} as const;\n\n\
         /** What signs the user's Claude program in, for `terminal.spawn`. Nothing reads what it prints. */\n\
         export const CLAUDE_SIGN_IN: readonly string[] = {sign_in};\n\n\
         /** The same for repositories. `setup` is the length of the command. */\n\
         export const WORKSPACE_LIMITS = {{ {workspace_limits} }} as const;\n\n\
         /** The most that terminals take. Sizes of text are in bytes, as UTF-8. */\n\
         export const TERMINAL_LIMITS = {{ {terminals} }} as const;\n\n\
         /** What a search looks at and gives. `hits` is for each kind. */\n\
         export const SEARCH_LIMITS = {{ {search} }} as const;\n\n\
         /** The most that is shown of a file or a folder, and the workspaces that can be watched at once. */\n\
         export const FILE_LIMITS = {{ {files} }} as const;\n\n\
         /** The longest file of a skill, the longest text that it can become with what the user wrote, and how many files one list looks into. */\n\
         export const SKILL_LIMITS = {{ {skills} }} as const;\n\n\
         /** The same for what has changed. `lines` and `bytes` are what a diff has before somebody has to ask twice. */\n\
         export const CHANGE_LIMITS = {{ {changes} }} as const;\n\n\
         /** The same for tasks. `live` is how many there can be to do, `waiting` how many suggestions. */\n\
         export const TASK_LIMITS = {{ {tasks} }} as const;\n\n\
         /** The same for decisions. `answers` is how many a question can have at most. */\n\
         export const DECISION_LIMITS = {{ {decisions} }} as const;\n\n\
         /** The same for the tabs of a session. `programs` are terminals and coding runs together. `ratio` and `drawer` are from the least to the most. */\n\
         export const LAYOUT_LIMITS = {{ {layouts} }} as const;\n\n\
         /** What the decision inbox gives at once. `laterDays` is how far ahead something can be put off. */\n\
         export const INBOX_LIMITS = {{ {inbox} }} as const;\n\n\
         /** The most that a plan document has, and a project of them. `byOthers` is how many of those anybody but the user can make. `edits` are for one call. */\n\
         export const PLAN_DOCUMENT_LIMITS = {{ {documents} }} as const;\n\n\
         /** The same for the comments on a file. `lines` is how many one of them is about, `comments` how many of a folder are not done. */\n\
         export const REVIEW_LIMITS = {{ {review} }} as const;\n\n\
         /** The most that is kept of what the user is still writing. `text` and `all` are bytes, as they stand in an answer. */\n\
         export const UNSENT_LIMITS = {{ {unsent} }} as const;\n\n\
         /** From the first character to the second, with both, as code points. */\n\
         export type CharacterRange = readonly [first: number, last: number];\n\n\
         /**\n\
         \x20* Characters that show nothing where they stand, or reorder the text around them. Show each\n\
         \x20* as `<U+202E>`. Control characters are not in it. Those of the next two lists are.\n\
         \x20*/\n\
         export const HIDDEN_CHARACTERS: readonly CharacterRange[] = {hidden};\n\n\
         /** Fine between two visible characters outside of ASCII, one at a time. Otherwise they hide. */\n\
         export const JOINERS: readonly CharacterRange[] = {joiners};\n\n\
         /** Fine right after a visible character, one at a time. Otherwise they hide. */\n\
         export const VARIATION_SELECTORS: readonly CharacterRange[] = {selectors};\n",
        version.major,
        version.minor,
        FrameKind::Control as u8,
        FrameKind::Output as u8,
        FrameKind::Credit as u8,
        Credit::LEN,
    );
    let config = Config::from_env();
    fs::create_dir_all(config.out_dir()).expect("create the output directory");
    fs::write(config.out_dir().join("constants.ts"), constants).expect("write constants.ts");
}
