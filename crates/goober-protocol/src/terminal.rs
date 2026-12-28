//! Terminals: starting them, typing into them and looking at them.
//!
//! Requests and answers travel on the control connection. What a terminal shows
//! travels on the stream connection, in frames that carry the number of a view.

use std::fmt;

use serde::de::{Deserializer, Error, Visitor};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use ts_rs::TS;
use zeroize::Zeroizing;

use crate::handshake::Token;
use crate::workspace::StoredText;

/// The answer to `terminal.bind_stream`.
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct StreamBinding {
    /// Goes into the `Hello` of the stream connection. Good for one attempt by
    /// the process that asked for it.
    #[cfg_attr(test, ts(type = "string"))]
    pub binding: Token,
    pub expires_in_ms: u64,
}

/// Parameters of `terminal.spawn`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "terminal.ts", optional_fields)
)]
pub struct SpawnTerminal {
    /// The program and its arguments, passed on exactly as given. It is found
    /// with the `PATH` that the user's login shell sets up. Empty for that
    /// shell itself.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Vec<String>>"))]
    pub argv: Vec<String>,
    /// Where to start it. The folder of the project when left out, and the
    /// home folder without one.
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    /// Names of variables to pass on from the engine's own environment, beside
    /// those that every terminal gets.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Vec<String>>"))]
    pub env_allowlist: Vec<String>,
    /// A shell whose program has ended and that this one comes in the place of.
    /// It takes over its name and its number, if they are of the same project.
    #[serde(default)]
    pub in_place_of: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

/// Leaves out what the user wrote.
impl fmt::Debug for SpawnTerminal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpawnTerminal")
            .field("argv", &self.argv.len())
            .field("project_id", &self.project_id)
            .field("cols", &self.cols)
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

/// A terminal, running or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct Terminal {
    pub id: String,
    pub project_id: Option<String>,
    /// The coding run it belongs to, when its owner is one.
    pub coding_run_id: Option<String>,
    /// `shell` or `coding_run`.
    pub owner: String,
    /// What the user has called it. Null when they have not, and then it goes by
    /// its number. A program cannot set it.
    pub name: Option<StoredText>,
    /// The smallest that was free in its project when it started, or among the
    /// terminals of no project. It never changes. One that still runs or has a
    /// tab keeps its number from others. Null for that of a coding run.
    pub number: Option<u32>,
    /// The folder it was started in.
    pub cwd: StoredText,
    /// `running`, `exited`, or `lost` when the engine ended before it did.
    pub state: String,
    /// Null while it runs, and when a signal ended it.
    pub exit_code: Option<i32>,
    /// Milliseconds since 1970, UTC.
    pub created_at: i64,
    /// Null once the terminal was closed or lost. Until then it can be
    /// attached to, also after its program has ended.
    pub screen: Option<TerminalScreen>,
}

/// The part of a [`Terminal`] that is true only at this moment. No event tells
/// of changes to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct TerminalScreen {
    pub cols: u16,
    pub rows: u16,
    /// The program has finished, and waits for the rest of its output to be
    /// taken: a view has no credit left, or Ctrl-S has stopped the output.
    pub finishing: bool,
    /// Only `terminal.get` finds it out. Null in every other answer, after the
    /// program has ended, and for a coding run, which says itself what it does.
    pub activity: Option<TerminalActivity>,
    /// What a coding tool says that it works on, with the title that it asks for.
    /// Null when it says nothing, and for every other program. It is one line of
    /// at most [`TerminalLimits::TITLE`] characters, and signs that are not seen
    /// are written out. The program can say anything, so it is text to be shown
    /// and nothing else. No event and no log has it, and the last one stays with its run: `terminal.titled` tells
    /// that it is another one.
    pub title: Option<String>,
}

/// Whether anything would be lost with a terminal that ends now, as far as the
/// system can tell without a look at what runs or at what is on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub enum TerminalActivity {
    /// The user's shell waits for a command, and nothing else runs in it.
    Idle,
    /// Something runs besides the shell, in the foreground, in the background or
    /// stopped. Or the terminal was started for one program, which runs.
    Busy,
    /// Neither can be said. The shell may be reading its startup files, or
    /// something was typed at its prompt and not sent.
    Unknown,
}

/// Parameters of `terminal.close`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "terminal.ts", optional_fields)
)]
pub struct CloseTerminal {
    pub id: String,
    /// Close it only if nothing would be lost. Otherwise nothing is done, and
    /// the answer says so in `refused`. Without this the program is ended,
    /// whatever it is.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<bool>"))]
    pub only_if_idle: bool,
}

/// The answer to `terminal.close`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct ClosedTerminal {
    /// Why it was not closed: `busy` or `unknown`, and only for a request with
    /// `only_if_idle`. Null once it is closed. Not an error, because those are
    /// written into the log, and what goes on in a terminal is not.
    pub refused: Option<TerminalActivity>,
}

/// The payload of the live message `terminal.screen_ready`: the terminal can be
/// attached to now. It is sent once, when its program has started. It names the
/// terminal and holds nothing else, so nothing of what it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct TerminalScreenReady {
    pub id: String,
}

/// The payload of the live message `terminal.titled`: the `title` in the
/// [`TerminalScreen`] is another one now. It names the terminal and holds nothing
/// else, so nothing of what a program says. At most five in a second for each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct TerminalTitled {
    pub id: String,
}

/// Parameters of `terminal.list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(
    test,
    derive(TS),
    ts(export, export_to = "terminal.ts", optional_fields)
)]
pub struct ListTerminals {
    /// Only those that belong to this project.
    pub project_id: Option<String>,
    /// The `next` of the page before this one.
    pub after: Option<u64>,
    /// At most and by default `Limits::PAGE`.
    pub limit: Option<u32>,
}

/// Parameters of `terminal.rename`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct RenameTerminal {
    pub id: String,
    /// At most `LIMITS.name` characters, with hidden ones written out. An empty
    /// name takes the name away.
    pub name: String,
}

/// Leaves out what the user wrote.
impl fmt::Debug for RenameTerminal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenameTerminal")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Parameters of `terminal.attach`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct AttachTerminal {
    pub id: String,
    /// The number that the frames of this view carry. The client chooses it, so
    /// that it knows the frames however early they come. Each has to be larger
    /// than the last one of this connection.
    pub view: u32,
    /// Bytes of live output the client takes to begin with. The snapshot needs
    /// none.
    pub credit: u32,
}

/// The answer to `terminal.attach`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct Attached {
    /// The size the snapshot is made for.
    pub cols: u16,
    pub rows: u16,
    /// The first so many bytes of the view are the snapshot. What follows is
    /// live output and uses up credit.
    pub snapshot_bytes: u32,
}

/// Parameters of `terminal.detach`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct DetachTerminal {
    pub view: u32,
}

/// Parameters of `terminal.input`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct TerminalInput {
    pub id: String,
    /// Reaches the program exactly as it is, as UTF-8.
    #[cfg_attr(test, ts(type = "string"))]
    pub data: Typed,
}

/// Parameters of `terminal.resize`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(TS), ts(export, export_to = "terminal.ts"))]
pub struct ResizeTerminal {
    pub id: String,
    pub cols: u16,
    pub rows: u16,
}

/// What somebody typed, which can be a password. Prints as `[redacted]`, cannot
/// be cloned or sent, and overwrites its memory when it is dropped.
pub struct Typed(Zeroizing<String>);

impl Typed {
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for Typed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl<'de> Deserialize<'de> for Typed {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Take;
        impl Visitor<'_> for Take {
            type Value = Typed;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("text")
            }

            /// Takes the request's own string over.
            fn visit_string<E: Error>(self, text: String) -> Result<Typed, E> {
                Ok(Typed(Zeroizing::new(text)))
            }

            fn visit_str<E: Error>(self, text: &str) -> Result<Typed, E> {
                self.visit_string(text.to_owned())
            }
        }
        deserializer.deserialize_string(Take)
    }
}

/// The most that terminals take. `Limits` is for texts that are kept.
pub struct TerminalLimits;

impl TerminalLimits {
    /// Terminals there can be at once, those that have ended and were not
    /// closed included. macOS has 511 for everybody.
    pub const TERMINALS: usize = 400;
    /// Views that one connection can have at once.
    pub const VIEWS: usize = 400;
    pub const COLS: u16 = 1_000;
    pub const ROWS: u16 = 500;
    /// Arguments of a program, and how long all of them are together.
    pub const ARGS: usize = 1_000;
    pub const ARGS_BYTES: usize = 256 * 1024;
    /// Names in `env_allowlist`, and how long all variables are together.
    pub const VARIABLES: usize = 100;
    pub const VARIABLES_BYTES: usize = 128 * 1024;
    /// What one `terminal.input` may hold.
    pub const INPUT_BYTES: usize = 1024 * 1024;
    /// Characters of a title, once it can be shown.
    pub const TITLE: usize = 200;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn most_of_a_spawn_can_be_left_out() {
        let spawn: SpawnTerminal =
            serde_json::from_value(json!({"cols": 80, "rows": 24})).expect("parse");
        assert!(spawn.argv.is_empty() && spawn.env_allowlist.is_empty());
        assert_eq!((spawn.cwd, spawn.project_id), (None, None));
        for wrong in [
            json!({"cols": 80}),
            json!({"cols": -1, "rows": 24}),
            json!({"cols": 65_536, "rows": 24}),
            json!({"cols": 80, "rows": 24, "shell": "sh -c x"}),
            json!({"cols": 80, "rows": 24, "argv": "sh -c x"}),
        ] {
            let refused = serde_json::from_value::<SpawnTerminal>(wrong.clone());
            assert!(refused.is_err(), "{wrong}");
        }
    }

    #[test]
    fn whoever_closes_without_a_condition_ends_what_runs() {
        let close = |params| serde_json::from_value::<CloseTerminal>(params);
        assert!(!close(json!({"id": "x"})).expect("parse").only_if_idle);
        let careful = json!({"id": "x", "only_if_idle": true});
        assert!(close(careful).expect("parse").only_if_idle);
        // A condition that is not understood must not count as none.
        for wrong in [
            json!({"id": "x", "only_if_idel": true}),
            json!({"id": "x", "only_if_idle": "true"}),
            json!({"id": "x", "only_if_idle": null}),
        ] {
            close(wrong.clone()).expect_err(&wrong.to_string());
        }
    }

    #[test]
    fn credit_to_begin_with_is_a_number_of_bytes() {
        for credit in [json!(-1), json!(1.5), json!(4_294_967_296_u64), json!("1")] {
            let attach = json!({"id": "x", "view": 1, "credit": credit});
            let refused = serde_json::from_value::<AttachTerminal>(attach);
            assert!(refused.is_err(), "{credit}");
        }
    }

    #[test]
    fn printing_shows_nothing_the_user_wrote() {
        let spawn = SpawnTerminal {
            argv: vec!["canary".to_owned()],
            cwd: Some("/canary".to_owned()),
            project_id: None,
            env_allowlist: vec!["canary".to_owned()],
            in_place_of: None,
            cols: 80,
            rows: 24,
        };
        let input: TerminalInput =
            serde_json::from_value(json!({"id": "x", "data": "canary"})).expect("parse");
        assert_eq!(input.data.as_bytes(), b"canary");
        let rename = RenameTerminal {
            id: "x".to_owned(),
            name: "canary".to_owned(),
        };
        for printed in [
            format!("{spawn:?}"),
            format!("{input:?}"),
            format!("{rename:?}"),
        ] {
            assert!(!printed.contains("canary"), "{printed}");
        }
    }
}
