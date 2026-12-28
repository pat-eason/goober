//! What Goober knows about coding tools.
//!
//! A coding tool is a program of the user's that runs in a terminal, such as
//! Claude Code. Each has an adapter: what it is called, how it is started and
//! resumed, and what its hooks mean. [`status`] makes one state out of that,
//! and is the same for all of them.
//!
//! Goober uses what a tool documents and nothing else. It does not read or write
//! the settings, the credentials, the history or the transcripts of one. What it
//! wants for a run goes into arguments, variables and a settings file of its
//! own.

use std::fmt;
use std::path::Path;

pub use goober_hook::{About, Question, Report};

mod claude;
pub mod codex;
pub mod prompt;
pub mod registry;
pub mod status;

pub use claude::Claude;
pub use codex::Codex;

/// Something that happened in a coding session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A session began, or the tool went on with one.
    Started,
    /// The conversation was made shorter, which also happens in the middle of a
    /// turn.
    Compacted,
    /// The user, or the tool by itself, gave it something to do.
    Prompted,
    /// A tool of the session was used.
    ToolUsed(ToolUse),
    /// It wants an answer from the user.
    Asks(Asks),
    /// It still waits for an answer.
    StillAsks,
    /// The answer to a form was sent.
    Answered,
    TurnEnded(Background),
    /// The turn ended with an error of the provider.
    TurnFailed,
    Interrupted,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolUse {
    pub tool: Option<String>,
    pub step: Step,
    /// In an agent that the session started.
    pub in_subagent: bool,
    /// It goes on in the background.
    pub goes_on: bool,
}

/// What kind of thing a session did, in Goober's words. Not with what.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Step {
    /// It ran a command.
    Ran,
    /// It changed or made a file.
    Edited,
    Read,
    /// It looked for something in the project.
    Searched,
    /// It read or searched the web.
    Web,
    #[default]
    Other,
}

impl Step {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ran => "command",
            Self::Edited => "edit",
            Self::Read => "read",
            Self::Searched => "search",
            Self::Web => "web",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asks {
    pub tool: Option<String>,
    pub question: Option<Question>,
    pub in_subagent: bool,
}

/// What goes on after a turn has ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Background {
    /// Work that makes the session go on by itself when it is done, such as a
    /// subagent. None when the tool did not say.
    pub agents: Option<usize>,
    /// Other things that run, such as a server.
    pub others: usize,
    /// Times at which the session wakes up by itself.
    pub wakeups: usize,
}

/// Three numbers, the first one counting most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// How a run is to be started.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Launch<'a> {
    /// The name of the program, or its path.
    pub program: &'a str,
    /// The program that hooks run: an absolute path, in UTF-8.
    pub hook: &'a Path,
    /// The settings file that was written for this run, for a tool that has
    /// [`CodingAgentAdapter::settings`].
    pub settings: Option<&'a Path>,
    pub session: Session<'a>,
    /// Made by [`prompt::argument_for`] with the tool's guard, so it cannot be
    /// taken for anything else.
    pub prompt: Option<&'a prompt::Argument>,
}

/// Which conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session<'a> {
    /// A new one, with this id when the tool takes one (see
    /// [`CodingAgentAdapter::names_sessions`]).
    New(Option<&'a str>),
    /// The one that has this id.
    Resume(&'a str),
}

/// Leaves out the instructions and the paths.
impl fmt::Debug for Launch<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Launch")
            .field("session", &self.session)
            .field("prompt", &self.prompt.is_some())
            .finish_non_exhaustive()
    }
}

/// Hooks that a tool runs only once its user has said there that they trust
/// them. For showing to the user, and made from what is passed to the tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToTrust {
    /// Each event and its command, exactly as the tool gets it.
    pub commands: Vec<(&'static str, String)>,
    /// How each of the commands begins. The event follows, and nothing else.
    pub begins: String,
    /// The same hooks as lines at the end of the tool's own settings file.
    pub by_hand: String,
}

/// How the engine uses a coding tool.
pub trait CodingAgentAdapter: Send + Sync {
    /// As it is stored.
    fn name(&self) -> &'static str;

    /// What its maker calls it. For messages to the user.
    fn title(&self) -> &'static str;

    /// What to run when the user has not said anything else.
    fn program(&self) -> &'static str;

    /// Asks the program for its version and does nothing else.
    fn version_args(&self) -> &'static [&'static str];

    /// Find the version in what the program printed, which a login shell can
    /// have added something to.
    fn version(&self, output: &str) -> Option<Version>;

    /// The first version that has everything Goober uses.
    fn oldest(&self) -> Version;

    /// The user-only setting with the path of the program, for when the login
    /// shell does not find it.
    fn path_setting(&self) -> &'static str;

    /// More to ask the program, beside its version, before a run: such as its
    /// help, to see that it takes what Goober passes. Nothing else may be asked.
    fn probe_args(&self) -> Option<&'static [&'static str]> {
        None
    }

    /// Whether what [`probe_args`](Self::probe_args) printed shows a program that
    /// takes the arguments of [`launch`](Self::launch).
    fn supports(&self, _probe: &str) -> bool {
        true
    }

    /// The code of the error for a program that does not.
    fn unsupported(&self) -> &'static str {
        "coding_tool_unsupported"
    }

    /// The settings file for one run, for a tool that takes one. `hook` is the
    /// program that reports.
    fn settings(&self, hook: &Path) -> Option<String>;

    /// The program and its arguments.
    fn launch(&self, launch: &Launch<'_>) -> Vec<String>;

    /// Variables for the program, beside those that every terminal has.
    fn variables(&self, launch: &Launch<'_>) -> Vec<(&'static str, String)>;

    /// What in a text for the tool has to be written out, because the tool would
    /// act on it. A tool that is told with a variable has none.
    fn guard(&self) -> prompt::Guard {
        prompt::Guard::NONE
    }

    /// Whether Goober chooses the id of a new session. If not, the run is bound
    /// to the first one that a start reports, and another one later marks it
    /// as changed.
    fn names_sessions(&self) -> bool;

    /// Whether the tool reports a start as soon as its program runs. If not,
    /// silence says nothing, and the run is not taken to be asking something.
    fn reports_start(&self) -> bool;

    /// Whether the end of a turn says what still goes on beside it. If not, nobody
    /// knows what ending the program would end, and a run is never parked after a
    /// turn: see [`status::Status::may_park`].
    fn tells_background(&self) -> bool {
        true
    }

    /// What the user has to trust in the tool before it reports anything. None
    /// for a tool that runs Goober's hooks without asking.
    fn to_trust(&self, _hook: &Path) -> Option<ToTrust> {
        None
    }

    /// The folder in a project that has settings of the tool's own, which can
    /// add hooks. None when Goober does not look for one.
    fn project_folder(&self) -> Option<&'static str> {
        None
    }

    /// What a report means. None when it means nothing here.
    fn event(&self, report: &Report) -> Option<Event>;

    /// Whether a report says that a session began, with an id that the run has
    /// from then on.
    fn begins_session(&self, report: &Report) -> bool;

    /// Whether that session has nothing in it yet. A tool that keeps only those in
    /// which something was said cannot go on with such a one. False when nobody can
    /// say.
    fn begins_empty(&self, _report: &Report) -> bool {
        false
    }
}

/// Whether an id has the form of the ids that coding tools give to sessions. It
/// becomes an argument, so nothing else may pass.
pub fn is_session_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(byte),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_uuids_are_session_ids() {
        assert!(is_session_id("00893aaf-19fa-41d2-8238-13269b9b3ca0"));
        for bad in [
            "",
            "my-session",
            "/somewhere/00893aaf-19fa-41d2-8238-13269b9b3ca0.jsonl",
            "00893AAF-19FA-41D2-8238-13269B9B3CA0",
            "00893aaf-19fa-41d2-8238-13269b9b3ca0 ",
            "--893aaf-19fa-41d2-8238-13269b9b3ca0",
            "00893aaf019fa041d208238013269b9b3ca0",
        ] {
            assert!(!is_session_id(bad), "{bad:?}");
        }
    }
}
