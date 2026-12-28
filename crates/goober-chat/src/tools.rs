//! The tools that an agent can be given: all of them, and how much it may use
//! them in one reply.
//!
//! A tool is something that a model asks for in a field of its own, apart from
//! its words. Here is only what a tool is called, what it takes and what it can
//! do at most. The engine does the work: this crate knows no files and no
//! documents.
//!
//! A new tool is a new value of [`Tool`]. It does not compile before it has an
//! answer to each question here, the ones about what it reads and where that
//! goes among them. Nothing else has to change: not the requests, not how
//! replies are read, not what is reserved.
//!
//! None of them starts a program, changes a file or sends anything to anybody
//! but the agent's own provider (see docs/SECURITY.md, I3). Those that write
//! change plan documents, which Goober keeps, and nothing else.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::rounds::{Asked, Round};
use crate::speaker::{app_tag, tagged};
use crate::tokens::length;

/// How often an agent can use tools for one reply. Each time it reads all of the
/// conversation again, so this is mostly about money. Three or four are enough
/// for most questions about code.
pub const ROUNDS_PER_REPLY: usize = 10;
/// How many calls of one round run. A model that wants several things at once
/// saves a round for each of them.
pub const CALLS_PER_ROUND: usize = 4;
/// For all agents that answer one message together. After that they answer
/// without tools.
pub const ROUNDS_PER_BURST: usize = 24;
/// The most text that tools can bring into one reply, in bytes. About 40,000
/// tokens, which leaves room in the smallest model of the price table.
pub const TEXT_PER_REPLY: usize = 128 * 1024;
/// The same for a model of which nobody knows how much it can read.
pub const TEXT_PER_REPLY_OF_UNKNOWN_SIZE: usize = 64 * 1024;
/// The most text that one call brings back, in bytes: some 300 lines of code.
pub const TEXT_PER_CALL: usize = 16 * 1024;
/// The most that one round brings, however many calls it has.
pub const TEXT_PER_ROUND: usize = CALLS_PER_ROUND * TEXT_PER_CALL;
/// With less room than this for a call it is not worth a request.
const LEAST_PER_CALL: usize = 1024;

/// How many calls of one round are read at all. Those that do not run are
/// answered with a sentence.
pub(crate) const MOST_CALLS: usize = 16;

/// The end of a request that allows no more calls.
const LAST: &str = "No tool can be used any more for this reply. Answer now with what you have, \
     and say what you did not get to.";

/// The same as the agent gets it, from the app.
pub(crate) fn last() -> String {
    tagged(&app_tag(), LAST)
}

/// Something that an agent can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    ListFiles,
    ReadFile,
    SearchFiles,
    ListDocuments,
    ReadDocument,
    CreateDocument,
    EditDocument,
}

impl Tool {
    /// What models call it. The same letters in the same case, or it is
    /// something else.
    pub fn name(self) -> &'static str {
        match self {
            Self::ListFiles => "list_files",
            Self::ReadFile => "read_file",
            Self::SearchFiles => "search_files",
            Self::ListDocuments => "list_documents",
            Self::ReadDocument => "read_document",
            Self::CreateDocument => "create_document",
            Self::EditDocument => "edit_document",
        }
    }

    /// How long its arguments can be, in bytes. A path or an id, a few words and
    /// a few numbers, or the text that goes into a document.
    pub fn argument_limit(self) -> usize {
        match self {
            Self::ListFiles
            | Self::ReadFile
            | Self::SearchFiles
            | Self::ListDocuments
            | Self::ReadDocument => 2 * 1024,
            Self::CreateDocument | Self::EditDocument => 12 * 1024,
        }
    }

    /// Whether it opens files of the user, which takes their yes to that.
    pub fn reads_files(self) -> bool {
        match self {
            Self::ListFiles | Self::ReadFile | Self::SearchFiles => true,
            Self::ListDocuments
            | Self::ReadDocument
            | Self::CreateDocument
            | Self::EditDocument => false,
        }
    }

    /// Whether it is about plan documents, which takes the user's yes to that.
    pub fn is_of_documents(self) -> bool {
        match self {
            Self::ListFiles | Self::ReadFile | Self::SearchFiles => false,
            Self::ListDocuments
            | Self::ReadDocument
            | Self::CreateDocument
            | Self::EditDocument => true,
        }
    }

    /// Whether it brings back something that only the user has.
    pub fn reads_private(self) -> bool {
        match self {
            Self::ListFiles
            | Self::ReadFile
            | Self::SearchFiles
            | Self::ListDocuments
            | Self::ReadDocument => true,
            Self::CreateDocument | Self::EditDocument => false,
        }
    }

    /// Whether it brings back what strangers wrote, such as a web page.
    pub fn reads_strangers(self) -> bool {
        match self {
            Self::ListFiles
            | Self::ReadFile
            | Self::SearchFiles
            | Self::ListDocuments
            | Self::ReadDocument
            | Self::CreateDocument
            | Self::EditDocument => false,
        }
    }

    /// Whether anything of it goes to anybody but the agent's own provider.
    /// Together with [`reads_private`](Self::reads_private) that would be a way
    /// out for the user's files.
    pub fn sends_out(self) -> bool {
        match self {
            Self::ListFiles
            | Self::ReadFile
            | Self::SearchFiles
            | Self::ListDocuments
            | Self::ReadDocument
            | Self::CreateDocument
            | Self::EditDocument => false,
        }
    }

    /// Whether it changes something that Goober keeps.
    pub fn writes_in_goober(self) -> bool {
        match self {
            Self::ListFiles
            | Self::ReadFile
            | Self::SearchFiles
            | Self::ListDocuments
            | Self::ReadDocument => false,
            Self::CreateDocument | Self::EditDocument => true,
        }
    }

    /// What models are told that it does.
    pub fn description(self) -> &'static str {
        match self {
            Self::ListFiles => {
                "Lists what is in one folder of this project: the names, which of them are \
                 folders, and how large the files are. A long list is cut, and says so."
            }
            Self::ReadFile => {
                "Reads a text file of this project and gives its lines with their numbers. A \
                 long file is cut, and the answer says where, so that from_line can go on from \
                 there."
            }
            Self::SearchFiles => {
                "Looks for a text in the files of this project and gives the lines that have it, \
                 with their files and numbers. That is the quickest way to find out where \
                 something is. It takes a text as it is and no pattern, and capitals do not \
                 matter. At most 50 lines are given and 100,000 files searched, and the answer \
                 says if there is more."
            }
            Self::ListDocuments => {
                "Lists the plan documents of this session: their ids and titles, how long they \
                 are, who wrote in them last, and how many changes wait for the user."
            }
            Self::ReadDocument => {
                "Reads a plan document of this session and gives its lines with their numbers and \
                 with who wrote them. A long document is cut, and the answer says where, so that \
                 from_line can go on from there."
            }
            Self::CreateDocument => {
                "Begins a plan document in this session. To change one that is there already, use \
                 edit_document. Write a long one in several steps: begin it here, and add the \
                 rest with edit_document."
            }
            Self::EditDocument => {
                "Changes a plan document of this session, by replacing passages or by adding to \
                 the end. All the edits of a call are done, or none. If one of them changes \
                 something that the user wrote or took, all of them wait for the user."
            }
        }
    }

    /// What it takes, as JSON Schema.
    fn parameters(self) -> Value {
        let text = |about: &str| json!({"type": "string", "description": about});
        let number = |about: &str| json!({"type": "integer", "minimum": 1, "description": about});
        let document =
            text("The id of the document. Goober lists it at the end of the conversation.");
        let repository = text(
            "Which folder of the project, by its name. Only needed if the project has more than \
             one.",
        );
        let (properties, required) = match self {
            Self::ListFiles => (
                json!({
                    "repository": repository,
                    "path": text(
                        "The folder, such as src/components. Left out, it is the top folder.",
                    ),
                }),
                json!([]),
            ),
            Self::ReadFile => (
                json!({
                    "repository": repository,
                    "path": text(
                        "The file, from the top folder on, such as src/main.rs. Never with .. or \
                         a slash at the start.",
                    ),
                    "from_line": number("The first line to give. Left out, it is line 1."),
                    "lines": number("How many lines to give."),
                }),
                json!(["path"]),
            ),
            Self::SearchFiles => (
                json!({
                    "repository": repository,
                    "query": text(
                        "The text to look for, all of it in one line, such as fn main. At most \
                         200 characters.",
                    ),
                    "path": text(
                        "The folder or the file to search in, such as src/components. Left out, \
                         it is the whole project.",
                    ),
                }),
                json!(["query"]),
            ),
            Self::ListDocuments => (json!({}), json!([])),
            Self::ReadDocument => (
                json!({
                    "id": document,
                    "from_line": number("The first line to give. Left out, it is line 1."),
                    "lines": number("How many lines to give."),
                }),
                json!(["id"]),
            ),
            Self::CreateDocument => (
                json!({
                    "title": text("One line of at most 120 characters."),
                    "text": text("How the document begins, as Markdown."),
                }),
                json!(["title", "text"]),
            ),
            Self::EditDocument => (
                json!({
                    "id": document,
                    "base_version": number(
                        "The version that you have read. If there is a newer one, nothing is \
                         changed.",
                    ),
                    "edits": {
                        "type": "array",
                        "minItems": 1,
                        "description": "Each has either old and new, or append.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "old": text(
                                    "The passage to replace, letter for letter and without the \
                                     line numbers. It has to be there exactly once, so name \
                                     enough of it.",
                                ),
                                "new": text(
                                    "What stands there instead. Empty to take the passage out.",
                                ),
                                "append": text("What to add at the end, on a line of its own."),
                            },
                            "additionalProperties": false,
                        },
                    },
                }),
                json!(["id", "base_version", "edits"]),
            ),
        };
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        })
    }

    /// Reads what a model wrote as the arguments. Nothing at all stands for no
    /// arguments, as some models have it.
    pub(crate) fn arguments(self, text: &str) -> Option<Arguments> {
        let text = if text.trim().is_empty() { "{}" } else { text };
        // The parser would take a list as well, by the order of the fields.
        if !text.trim_start().starts_with('{') {
            return None;
        }
        match self {
            Self::ListFiles => serde_json::from_str(text).ok().map(Arguments::ListFiles),
            Self::ReadFile => serde_json::from_str(text).ok().map(Arguments::ReadFile),
            Self::SearchFiles => serde_json::from_str(text).ok().map(Arguments::SearchFiles),
            Self::ListDocuments => serde_json::from_str(text)
                .ok()
                .map(Arguments::ListDocuments),
            Self::ReadDocument => serde_json::from_str(text).ok().map(Arguments::ReadDocument),
            Self::CreateDocument => serde_json::from_str(text)
                .ok()
                .map(Arguments::CreateDocument),
            Self::EditDocument => serde_json::from_str(text).ok().map(Arguments::EditDocument),
        }
    }
}

/// What a model asks for, read and checked. The names of what it takes are those
/// in the description that the model got.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(untagged)]
pub enum Arguments {
    ListFiles(ListFiles),
    ReadFile(ReadFile),
    SearchFiles(SearchFiles),
    ListDocuments(ListDocuments),
    ReadDocument(ReadDocument),
    CreateDocument(CreateDocument),
    EditDocument(EditDocument),
}

impl Arguments {
    /// Whose they are.
    pub fn tool(&self) -> Tool {
        match self {
            Self::ListFiles(_) => Tool::ListFiles,
            Self::ReadFile(_) => Tool::ReadFile,
            Self::SearchFiles(_) => Tool::SearchFiles,
            Self::ListDocuments(_) => Tool::ListDocuments,
            Self::ReadDocument(_) => Tool::ReadDocument,
            Self::CreateDocument(_) => Tool::CreateDocument,
            Self::EditDocument(_) => Tool::EditDocument,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListFiles {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The top folder if there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchFiles {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub query: String,
    /// A folder or a file. All of the project if there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Nothing: there is one plan, that of the agent's own session.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListDocuments {}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadDocument {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDocument {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditDocument {
    pub id: String,
    pub base_version: u32,
    pub edits: Vec<DocumentEdit>,
}

/// One change of a document.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged, try_from = "AnyEdit")]
pub enum DocumentEdit {
    Replace { old: String, new: String },
    Append { append: String },
}

impl DocumentEdit {
    /// How much text it puts into the document, in bytes.
    pub fn written(&self) -> usize {
        match self {
            Self::Replace { new, .. } => new.len(),
            Self::Append { append } => append.len(),
        }
    }
}

/// An edit as models write it. Some fill in every field and leave those empty
/// that they don't mean.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnyEdit {
    old: Option<String>,
    new: Option<String>,
    append: Option<String>,
}

impl TryFrom<AnyEdit> for DocumentEdit {
    type Error = &'static str;

    fn try_from(edit: AnyEdit) -> Result<Self, Self::Error> {
        let is_empty = |text: &Option<String>| text.as_deref().is_none_or(str::is_empty);
        match edit {
            // An empty `new` takes the passage out, so it is not left out.
            AnyEdit {
                old: Some(old),
                new: Some(new),
                append,
            } if !old.is_empty() && is_empty(&append) => Ok(Self::Replace { old, new }),
            AnyEdit {
                old,
                new,
                append: Some(append),
            } if !append.is_empty() && is_empty(&old) && is_empty(&new) => {
                Ok(Self::Append { append })
            }
            _ => Err("an edit has either old and new, or append"),
        }
    }
}

/// Tools that go together. There is one constructor for each set, and no way to
/// put another one together or to add a tool to one:
///
/// ```compile_fail,E0423
/// use goober_chat::tools::{Tool, ToolSet};
/// let mine = ToolSet(vec![Tool::ReadFile]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToolSet(Which);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Which {
    Files,
    Plan,
    FilesAndPlan,
}

impl ToolSet {
    /// To look at the files of the project and at nothing else.
    pub fn files() -> Self {
        Self(Which::Files)
    }

    /// To read and write the plan documents of the session and nothing else. It
    /// opens no file, so it takes no yes to that.
    pub fn plan() -> Self {
        Self(Which::Plan)
    }

    /// Both: to look at the files and to write down what follows from them.
    pub fn files_and_plan() -> Self {
        Self(Which::FilesAndPlan)
    }

    pub fn tools(self) -> &'static [Tool] {
        match self.0 {
            Which::Files => &[Tool::ListFiles, Tool::ReadFile, Tool::SearchFiles],
            Which::Plan => &[
                Tool::ListDocuments,
                Tool::ReadDocument,
                Tool::CreateDocument,
                Tool::EditDocument,
            ],
            Which::FilesAndPlan => &[
                Tool::ListFiles,
                Tool::ReadFile,
                Tool::SearchFiles,
                Tool::ListDocuments,
                Tool::ReadDocument,
                Tool::CreateDocument,
                Tool::EditDocument,
            ],
        }
    }

    /// Whether an agent with these can look at files.
    pub fn has_files(self) -> bool {
        self.tools().iter().any(|it| it.reads_files())
    }

    /// Whether an agent with these can open a plan document. Only then is it told
    /// which there are.
    pub fn has_documents(self) -> bool {
        self.tools().iter().any(|it| it.is_of_documents())
    }

    /// Whether an agent with these may use this one.
    pub fn has(self, tool: Tool) -> bool {
        self.tools().contains(&tool)
    }

    pub(crate) fn find(self, name: &str) -> Option<Tool> {
        self.tools().iter().copied().find(|it| it.name() == name)
    }

    /// The tools for a request, each with its name, what it does and what it
    /// takes.
    pub(crate) fn definitions(self) -> impl Iterator<Item = (&'static str, &'static str, Value)> {
        let tools = self.tools().iter();
        tools.map(|it| (it.name(), it.description(), it.parameters()))
    }

    /// How long all of that is in a request, with something for the words
    /// around it.
    pub(crate) fn size(self) -> u64 {
        const AROUND: u64 = 100;
        let sizes = self.definitions().map(|(name, about, takes)| {
            length(name) + length(about) + length(&takes.to_string()) + AROUND
        });
        sizes.sum()
    }
}

/// What a request says about tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) set: ToolSet,
    /// No more calls. The tools are still named, because the calls before this
    /// one refer to them.
    pub(crate) closed: bool,
}

/// Whether a model can be given tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Support {
    Yes,
    No,
    /// It is given tools, and does without them if it refuses.
    #[default]
    Unknown,
}

impl Support {
    /// `happened` is what the last reply showed, and nothing goes before it.
    /// `listed` is what the price table says. `said` is what a proxy says about
    /// its model: it can be wrong, so a no is taken as a hint and a yes still has
    /// to be tried.
    pub fn of(happened: Option<bool>, listed: Self, said: Option<bool>) -> Self {
        match (happened, listed, said) {
            (Some(true), ..) => Self::Yes,
            (Some(false), ..) => Self::No,
            (None, Self::Unknown, Some(false)) => Self::No,
            (None, listed, _) => listed,
        }
    }
}

/// What one reply may still do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    /// How many more requests can allow calls.
    pub rounds: usize,
    /// How many bytes more the answers can have.
    pub text: usize,
}

impl Room {
    /// For a new reply of a model that can read this many tokens.
    pub fn new(window: Option<u64>) -> Self {
        Self {
            rounds: ROUNDS_PER_REPLY,
            text: match window {
                Some(_) => TEXT_PER_REPLY,
                None => TEXT_PER_REPLY_OF_UNKNOWN_SIZE,
            },
        }
    }

    /// How many bytes each answer to these calls can have. None if there is no
    /// room for another round, and then it is time for the
    /// [last request](crate::provider::ProviderRequest::last).
    pub fn per_call(self, asked: &Asked) -> Option<usize> {
        let calls = asked.calls().count();
        let text = self
            .text
            .min(TEXT_PER_ROUND)
            .checked_sub(asked.overhead())?;
        if self.rounds == 0 {
            return None;
        }
        // Without calls there are only the answers that are given here.
        let each = text.checked_div(calls).unwrap_or(TEXT_PER_CALL);
        (each >= LEAST_PER_CALL).then_some(each.min(TEXT_PER_CALL))
    }

    /// Whether [`Room::per_call`] would say no to every call. A request that
    /// allows calls would be paid for nothing then.
    pub fn is_used_up(self) -> bool {
        self.rounds == 0 || self.text <= LEAST_PER_CALL
    }

    /// What is left after a round. None if the round is too large, and then it
    /// must not be sent.
    pub fn after(self, round: &Round) -> Option<Self> {
        let text = round.text();
        let fits = text <= TEXT_PER_ROUND;
        Some(Self {
            rounds: self.rounds.checked_sub(1)?,
            text: self.text.checked_sub(text).filter(|_| fits)?,
        })
    }
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
