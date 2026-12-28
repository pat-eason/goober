//! Starting the program that answers for the plan, and ending what a killed engine
//! left of it.
//!
//! [`Starter::start`] is the one way to start it, for a question about its sign-in
//! as much as for a reply. So what it says about the first is true for the second:
//! it gets the same environment, which is written down here and has nothing of the
//! user's shell in it, and works in the same folder. That one is empty, and nobody
//! can write to it. What it prints about errors is thrown away unread, because it
//! can have names, addresses and worse in it.
//!
//! Every program that is started ends when its [`Running`] is dropped. An engine
//! that is killed drops nothing. For that there is a note about each one, a file
//! whose name is its number and when it was started, and nothing else. The next
//! engine ends it if both are still true.
//!
//! The program takes its system text from a file only. That is there until it says
//! its first word, and no longer than the program itself. The next engine deletes
//! what a killed one left. The conversation is never in a file.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, PipeReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use goober_chat::provider::Order;
use goober_store::Id;
use nix::unistd::{Uid, User};
use tokio::net::unix::pipe::Sender;
use tokio::task::spawn_blocking;

use crate::login::Login;
use crate::process::{Kernel, Processes, Ticks};
use crate::services::pr_status::find::Program;
use crate::services::pr_status::run;
use crate::spawn::{self, Child, Environment, SpawnError, Stream};

/// Passed on from the environment of the engine, where they are set.
const INHERITED: [&str; 3] = ["TMPDIR", "LANG", "LC_ALL"];

/// The same for everybody.
const FIXED: [(&str, &str); 8] = [
    ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"),
    // `@` with a path in it would read that file without asking.
    ("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1"),
    // It keeps no list of what it was asked, and nothing that it would remember.
    ("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1"),
    ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
    // Nor does it read what the user has written for it.
    ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1"),
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    ("DISABLE_AUTOUPDATER", "1"),
    // It would make requests of its own for a summary, which nobody has counted, and
    // the agent would then answer something else than what Goober has told it.
    ("DISABLE_AUTO_COMPACT", "1"),
];

/// How much of a short answer is read.
const ANSWER: usize = 16 * 1024;

/// Between asking it to end and killing it.
pub(super) const GRACE: Duration = Duration::from_secs(2);

/// Everything that the program gets to know. Not where a key could be, and none
/// that Goober has, because no variable with such a name can be set here.
fn environment() -> Result<Environment, SpawnError> {
    let user = User::from_uid(Uid::effective()).ok().flatten();
    let name = user.map(|it| it.name).unwrap_or_default();
    let mut env = Environment::new()
        .set("HOME", Login::current().home())?
        .set("USER", &name)?
        .set("LOGNAME", &name)?
        .inherit(INHERITED)?;
    for (name, value) in FIXED {
        env = env.set(name, value)?;
    }
    Ok(env)
}

/// Why it did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotStarted {
    /// It is not the file any more that was looked at.
    Changed,
    /// The system refused.
    Failed,
}

/// The program for one reply. Dropping this ends it.
pub(super) struct Started {
    pub(super) running: Running,
    /// What it was started with. It has read this once it says anything.
    pub(super) text: TextFile,
    /// Where it reads the conversation.
    pub(super) stdin: Sender,
    /// The other end of that, to see how much of it was left.
    pub(super) unread: PipeReader,
}

/// The arguments for a reply. They belong to [`OLDEST`](super::tool::OLDEST) and
/// later: an option that the program does not know ends it, and nobody tries again
/// without that one.
///
/// It reads and prints one message in each line, asks nobody anything, has no tools
/// and no servers of its own, reads no settings but those of an organization, and is
/// asked to keep nothing. What Goober adds comes in the place of the three names.
const REPLY: [&str; 25] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--include-partial-messages",
    "--verbose",
    "--restricted",
    "--safe-mode",
    "--setting-sources",
    "",
    "--strict-mcp-config",
    "--tools",
    "",
    "--disable-slash-commands",
    "--no-chrome",
    "--permission-mode",
    "dontAsk",
    "--no-session-persistence",
    "--max-turns",
    TURNS,
    "--model",
    MODEL,
    "--system-prompt-file",
    SYSTEM,
];
const TURNS: &str = "<turns>";
const MODEL: &str = "<model>";
const SYSTEM: &str = "<file>";

/// What comes after that for an agent with tools of Goober's. The program asks whoever
/// has started it for them, over what it prints and reads, so nothing is started or
/// opened for this. None of its own come back, and `dontAsk` refuses every tool that
/// is not named here.
const TOOLS: [&str; 4] = ["--mcp-config", SERVERS, "--allowedTools", ALLOWED];
const SERVERS: &str = "<servers>";
const ALLOWED: &str = "<tools>";

fn reply(order: &Order, text: &Path) -> impl Iterator<Item = OsString> {
    let tools = order.tools.iter().flat_map(|offered| {
        TOOLS.map(|it| match it {
            SERVERS => offered.servers.clone().into(),
            ALLOWED => offered.allowed.clone().into(),
            other => other.into(),
        })
    });
    let all = REPLY.into_iter().map(|it| match it {
        TURNS => order.turns.to_string().into(),
        MODEL => order.model.clone().into(),
        SYSTEM => text.into(),
        other => other.into(),
    });
    all.chain(tools)
}

/// The program while it runs. Dropping this ends it and everything that it has
/// started.
#[derive(Debug)]
pub(super) struct Running {
    // Before the note: that is there as long as the program can be.
    pub(super) child: Child,
    _note: Option<Note>,
}

pub(super) struct Starter {
    /// Where it works.
    empty: PathBuf,
    /// Where the notes are.
    running: PathBuf,
    /// Where the system texts are.
    texts: PathBuf,
}

impl Starter {
    /// `folder` is Goober's own.
    pub(super) fn new(folder: &Path) -> Self {
        Self {
            empty: folder.join("empty"),
            running: folder.join("running"),
            texts: folder.join("texts"),
        }
    }

    /// Start it for one reply. When nobody waits for this any more it is ended, and
    /// its text is gone.
    pub(super) async fn reply(
        self: &Arc<Self>,
        program: &Program,
        order: &Order,
    ) -> Result<Started, NotStarted> {
        let (starter, program, order) = (Arc::clone(self), program.clone(), order.clone());
        let starting = spawn_blocking(move || starter.start_reply(&program, &order));
        starting.await.unwrap_or(Err(NotStarted::Failed))
    }

    fn start_reply(&self, program: &Program, order: &Order) -> Result<Started, NotStarted> {
        let failed = |err: io::Error| {
            tracing::warn!(kind = ?err.kind(), "could not get a reply of a plan ready");
            NotStarted::Failed
        };
        self.make_folders().map_err(failed)?;
        let text = TextFile::write(&self.texts, &order.system).map_err(failed)?;
        let (stdin, writer) = io::pipe().map_err(failed)?;
        // What is not read has to be looked at once the program is gone, and with
        // the program its end goes.
        let unread = stdin.try_clone().map_err(failed)?;
        let writer = Sender::from_owned_fd(writer.into()).map_err(failed)?;
        let stdin = Stream::File(stdin.into());
        let running = self.start(program, reply(order, &text.0), stdin)?;
        Ok(Started {
            running,
            text,
            stdin: writer,
            unread,
        })
    }

    /// Start it. This looks at files, so it is for a thread that may wait.
    pub(super) fn start(
        &self,
        program: &Program,
        args: impl IntoIterator<Item = impl Into<OsString>>,
        stdin: Stream,
    ) -> Result<Running, NotStarted> {
        let failed = |why: &'static str| {
            tracing::warn!(why, "the program of a plan did not start");
            NotStarted::Failed
        };
        self.make_folders().map_err(|_| failed("no_folder"))?;
        let env = environment().map_err(|err| failed(err.code()))?;
        let ready = spawn::Program::new(program.path(), env)
            .args(args)
            .dir(&self.empty)
            .stdin(stdin)
            .stdout(Stream::Pipe);
        // As late as can be. The system opens the file by its name after this, and
        // what happens in between goes unnoticed.
        if !program.is_same() {
            return Err(NotStarted::Changed);
        }
        let child = ready.spawn().map_err(|err| failed(err.code()))?;
        let note = Note::write(&self.running, child.id());
        Ok(Running { child, _note: note })
    }

    fn make_folders(&self) -> io::Result<()> {
        let mut builder = DirBuilder::new();
        builder.recursive(true).mode(0o700).create(&self.running)?;
        builder.create(&self.texts)?;
        builder.mode(0o500).create(&self.empty)?;
        // Also one that was there. Nobody but the user can have changed it.
        fs::set_permissions(&self.empty, Permissions::from_mode(0o500))?;
        match fs::read_dir(&self.empty)?.next() {
            None => Ok(()),
            Some(_) => Err(io::ErrorKind::DirectoryNotEmpty.into()),
        }
    }

    /// Ask it something that it answers at once: the code with which it ends, and
    /// what it has printed. None when it gave no answer: it did not start or end in
    /// time, or said more than this can be.
    pub(super) async fn ask(
        self: &Arc<Self>,
        program: &Program,
        question: &'static [&'static str],
        time: Duration,
    ) -> Result<Option<(i32, Vec<u8>)>, NotStarted> {
        let (starter, program) = (Arc::clone(self), program.clone());
        // When nobody waits for it any more, what has started is dropped, which
        // ends it.
        let starting =
            spawn_blocking(move || starter.start(&program, question.iter().copied(), Stream::Null));
        let mut running = match starting.await.unwrap_or(Err(NotStarted::Failed)) {
            Ok(running) => running,
            Err(NotStarted::Failed) => return Ok(None),
            Err(changed) => return Err(changed),
        };
        let limits = run::Limits {
            call: time,
            grace: GRACE,
            output: ANSWER,
            ..run::Limits::default()
        };
        let answer = run::answer(&mut running.child, limits).await;
        let code = answer.as_ref().map(|it| it.0);
        tracing::debug!(?question, code, "the program of a plan was asked something");
        Ok(answer)
    }

    /// End what an engine left that was killed. For the start, when none runs.
    pub(super) fn end_what_was_left(&self) {
        for note in fs::read_dir(&self.running).into_iter().flatten().flatten() {
            if let Some((pid, started)) = note.file_name().to_str().and_then(read_name)
                && spawn::end_left(pid, started)
            {
                tracing::warn!("ended a program that the last engine left");
            }
            let _ = fs::remove_file(note.path());
        }
        // Whatever is in it. It is made again for the next reply.
        if let Err(err) = fs::remove_dir_all(&self.texts)
            && err.kind() != io::ErrorKind::NotFound
        {
            tracing::error!(kind = ?err.kind(), "could not delete the texts of the last engine");
        }
    }
}

/// The system text of one reply, where only the user can read it. It goes when this
/// is dropped.
#[derive(Debug)]
pub(super) struct TextFile(PathBuf);

impl TextFile {
    fn write(folder: &Path, text: &str) -> io::Result<Self> {
        let path = folder.join(Id::new().as_str());
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        // From here on it goes also when not all of it can be written.
        let made = Self(path);
        file.write_all(text.as_bytes())?;
        Ok(made)
    }
}

impl Drop for TextFile {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_file(&self.0) {
            tracing::error!(kind = ?err.kind(), "could not delete the text of a reply");
        }
    }
}

/// Says that a program runs. It goes when this is dropped.
#[derive(Debug)]
struct Note(PathBuf);

impl Note {
    /// None when it has ended by now, and when it cannot be written. Then it is only
    /// missed if the engine is killed.
    fn write(folder: &Path, pid: i32) -> Option<Self> {
        let Ticks(started) = Kernel.started(pid)?;
        let path = folder.join(format!("{pid}-{started}"));
        let made = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path);
        match made {
            Ok(_) => Some(Self(path)),
            Err(err) => {
                tracing::warn!(kind = ?err.kind(), "no note about a program that runs");
                None
            }
        }
    }
}

impl Drop for Note {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn read_name(name: &str) -> Option<(i32, Ticks)> {
    let (pid, started) = name.split_once('-')?;
    Some((pid.parse().ok()?, Ticks(started.parse().ok()?)))
}

#[cfg(test)]
mod tests {
    use goober_chat::provider::Offered;
    use goober_chat::tools::ToolSet;

    use super::*;

    /// The one list for an agent with tools of Goober's. What it is without them, and
    /// that the program gets it so, is in `tests/claude_plan_replies.rs`.
    #[test]
    fn argv_with_tools_is_the_pinned_list() {
        let list = |tools: Option<ToolSet>| {
            let order = Order {
                model: "test-model".to_owned(),
                system: "canary".to_owned(),
                turns: 11,
                tools: tools.map(Offered::of),
            };
            let all = reply(&order, Path::new("<file>"));
            all.map(|it| format!("[{}]\n", it.to_str().expect("a text")))
                .collect::<Vec<_>>()
        };
        let files = list(Some(ToolSet::files()));
        let mut all = files.concat();
        // Only the last one is another for the other sets.
        for (name, set) in [
            ("plan documents", ToolSet::plan()),
            ("both", ToolSet::files_and_plan()),
        ] {
            let mut other = list(Some(set));
            let allowed = other.pop().expect("has one");
            assert_eq!(other, files[..files.len() - 1]);
            all.push_str(&format!("\nThe last one for {name}:\n{allowed}"));
        }
        let pinned = include_str!("../../../../tests/golden/claude_plan_reply_tools.txt");
        assert_eq!(all, pinned);
        // Nothing of the others changes, and without tools there is nothing more.
        assert_eq!(list(None), files[..REPLY.len()]);
    }

    #[test]
    fn a_note_has_two_numbers() {
        assert_eq!(read_name("12-345"), Some((12, Ticks(345))));
        for name in ["", "12", "12-", "-345", "a-1", "1-b", "1-2-3", "1 -2"] {
            assert_eq!(read_name(name), None, "{name:?}");
        }
    }
}
