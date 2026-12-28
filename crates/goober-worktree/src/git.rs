//! Running git. Every git command is built here.
//!
//! A repository can come from anybody, and its own settings can name programs
//! that git starts and files that git writes. What is done about each:
//!
//! | What | How |
//! |---|---|
//! | Hooks, in the repository or wherever `core.hooksPath` says | `core.hooksPath=/dev/null` |
//! | Hooks defined in the settings (`hook.<name>.command`) | Such a repository is refused |
//! | `core.fsmonitor`, a program or a daemon | Off |
//! | Fetching what a partial clone lacks, with `core.sshCommand`, `credential.helper`, `core.gitProxy` and other helpers | `GIT_NO_LAZY_FETCH`, and no protocol is allowed at all. A clone that lacks something is refused first |
//! | Submodules, with commands and addresses of their own | Refused, and `submodule.recurse` is off |
//! | `gc.auto` and `maintenance.auto` | Off |
//! | Settings that a command writes: `branch.*` for a branch made from a remote one, `extensions.relativeWorktrees` | The branch is made from the id of a commit. `worktree.useRelativePaths` is off. Only for a branch of a remote that the user wants to open does git write what the new branch follows |
//! | The index of the user's checkout, which even `status` rewrites | `GIT_OPTIONAL_LOCKS=0`, and no command here writes it |
//! | Names in a commit that macOS takes for `.git` | `core.protectHFS` and `core.protectNTFS` are on |
//! | A ref that looks like an option | Refused by its shape. Git gets full names and ids |
//! | File names that are patterns | `GIT_LITERAL_PATHSPECS`, wherever a command takes a name. For `check-ignore`, which does not know that, they are refused before or begin with `./` |
//! | Reaching a remote, when the user asks for what is new there | Only `https` and `ssh`, and only with programs that the user's own settings name: see `fetch` |
//! | Editors, pagers, aliases, signature checks | Nothing here uses them. An alias cannot replace a command |
//! | Diff drivers (`diff.external`, `diff.<name>.command`, `.textconv`) | `--no-ext-diff` and `--no-textconv` |
//! | Other contents in the place of a commit or a file (`refs/replace`, `info/grafts`), so that a change does not show | `GIT_NO_REPLACE_OBJECTS`, and there is no file of grafts |
//! | `GIT_DIR`, `GIT_TRACE` and others from the environment | None is passed on |
//! | Finding the repository of a folder further up | Looking stops at the folder. Later commands name the directory |
//! | Pipes in place of files, and repositories of any size | A time limit and a limit on the output |
//!
//! **Filters** (`filter.<name>.clean`, `.smudge`, `.process`) are programs too,
//! and a repository's own settings can name them. When Goober lists changes it
//! does so by itself, often, and next to an agent that can write to these
//! settings. So there the filters of the repository are off and only those of the
//! user run: see `filters`. The report about a worktree runs none at all: see
//! `report`.
//!
//! **Open:** they do run when a worktree is filled, which the user asks for,
//! because without them its files would be wrong. And a program can change the
//! settings between the look at them and the command.

use std::borrow::Cow;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::OnceCell;

use crate::error::{DISK_FULL, Refused};
use crate::runner::{End, Job, Runner};

/// Where git is looked for, the likeliest one first: the one that people
/// install is the one that they work with. `/usr/bin/git` is not among them. It
/// only starts one of the others, and opens a window when there is none.
const PLACES: [&str; 4] = [
    "/opt/homebrew/bin/git",
    "/usr/local/bin/git",
    "/Library/Developer/CommandLineTools/usr/bin/git",
    "/Applications/Xcode.app/Contents/Developer/usr/bin/git",
];

/// The first version that has everything used here.
const OLDEST: (u32, u32) = (2, 36);

/// Where programs are that filters call, such as git-lfs. An app that was
/// started from the Dock has a `PATH` without most of them.
const MORE_PROGRAMS: &str = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

/// Nothing of these belongs to one repository, and none is a `GIT_` variable.
const INHERITED: [&str; 5] = ["HOME", "LOGNAME", "TMPDIR", "USER", "XDG_CONFIG_HOME"];

/// Where the agent of ssh is, which has the keys that are open. Only for a command
/// that reaches a remote.
const INHERITED_BY_FETCH: [&str; 6] = [
    "HOME",
    "LOGNAME",
    "SSH_AUTH_SOCK",
    "TMPDIR",
    "USER",
    "XDG_CONFIG_HOME",
];

/// What asks nobody. A question of git or ssh would come up in no window, and
/// whoever started the engine in a terminal would get it there.
const ASKS_NOBODY: &str = "/usr/bin/false";

/// Goes before every command. These win over the settings of the repository and
/// of the user, and reach the git commands that git starts.
const SETTINGS: [&str; 10] = [
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "core.protectHFS=true",
    "core.protectNTFS=true",
    "gc.auto=0",
    "maintenance.auto=false",
    "submodule.recurse=false",
    "worktree.guessRemote=false",
    "worktree.useRelativePaths=false",
    // The empty file of grafts is from here. What git advises about it would hide
    // what it has to say.
    "advice.graftFileDeprecated=false",
];

/// So much of what git printed is kept when something failed.
const SAID_BYTES: usize = 16 * 1024;

pub(crate) const TOO_LARGE: Refused = Refused::new(
    "repository_too_large",
    "this repository has more in it than Goober can read",
);

/// Not "nothing has changed": nobody knows.
pub const TOO_SLOW: Refused = Refused::new(
    "diff_timeout",
    "git took too long to look at this workspace and was stopped; a pipe or a very large file in \
     it can do that",
);

#[derive(Debug, Clone, Copy)]
pub struct GitLimits {
    /// For a command that only looks something up.
    pub look: Duration,
    /// For one that can read a whole repository or write a whole checkout.
    pub work: Duration,
    /// For everything together that is needed to say what has changed in a
    /// checkout, or in one of its files.
    pub changes: Duration,
    /// For the marks beside the names of one folder, and for what git ignores.
    /// Somebody waits for these, and can do without them.
    pub marks: Duration,
    /// For what is new at one remote.
    pub fetch: Duration,
    /// For the list of all files that git does not ignore. It goes into every
    /// folder, and at first the drive has to look each of them up.
    pub list: Duration,
    /// What a command that looks something up may print. That list and the others
    /// may be eight times as much.
    pub output: usize,
}

impl Default for GitLimits {
    fn default() -> Self {
        Self {
            look: Duration::from_secs(30),
            work: Duration::from_secs(15 * 60),
            changes: Duration::from_secs(10),
            marks: Duration::from_secs(3),
            fetch: Duration::from_secs(3 * 60),
            list: Duration::from_secs(10),
            output: 8 * 1024 * 1024,
        }
    }
}

/// Git, run by somebody's [`Runner`]. Copies are the same.
#[derive(Clone)]
pub struct Git {
    runner: Arc<dyn Runner>,
    limits: GitLimits,
    program: Arc<OnceCell<PathBuf>>,
}

/// Which repository a command is about.
#[derive(Debug, Clone, Copy)]
pub(crate) enum About<'a> {
    /// The one that this folder is the top of, or none.
    Folder(&'a Path),
    /// This one, whatever the files in `work_tree` say about it.
    Pinned {
        git_dir: &'a Path,
        work_tree: &'a Path,
    },
}

/// How long a command may take, and how much it may print.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Takes {
    Look,
    Work,
    /// For a command that reaches a remote. No other can.
    Fetch,
    /// This long, and this many bytes. What it has printed by then is kept.
    UpTo(Duration, usize),
}

/// What git is asked, and what goes with it.
#[derive(Default)]
pub(crate) struct Question<'a> {
    pub(crate) args: &'a [&'a str],
    pub(crate) input: Vec<u8>,
    /// Settings that win over all others. In a name, `=` does not work.
    pub(crate) settings: &'a [String],
    /// More variables. Settings with any name can go in here.
    pub(crate) variables: Vec<Variable>,
}

pub(crate) type Variable = (Cow<'static, str>, OsString);

pub(crate) struct Answer {
    /// None when a signal ended it.
    pub(crate) code: Option<i32>,
    pub(crate) output: Vec<u8>,
    /// It had more to print and was stopped. Only for [`Takes::UpTo`].
    pub(crate) cut: bool,
    errors: Vec<u8>,
}

impl Answer {
    /// An answer that worked, for the tests of what reads one.
    #[cfg(test)]
    pub(crate) fn of(output: &[u8]) -> Self {
        Self {
            code: Some(0),
            output: output.to_vec(),
            cut: false,
            errors: Vec::new(),
        }
    }

    pub(crate) fn worked(&self) -> bool {
        self.code == Some(0)
    }

    /// Whether one of these is in what it printed about an error.
    pub(crate) fn says(&self, any: &[&str]) -> bool {
        let has = |words: &[u8]| self.errors.windows(words.len()).any(|it| it == words);
        any.iter().any(|words| has(words.as_bytes()))
    }

    /// It printed a warning or an error, whatever its code says.
    pub(crate) fn complained(&self) -> bool {
        !self.errors.is_empty()
    }

    /// The output as lines of text. None when it is not text.
    pub(crate) fn lines(&self) -> Option<Vec<&str>> {
        let text = std::str::from_utf8(&self.output).ok()?;
        Some(text.lines().collect())
    }

    /// Why it failed, as far as that can be said without repeating what git
    /// printed.
    pub(crate) fn failure(&self, otherwise: Refused) -> Refused {
        let has = |words: &[u8]| self.errors.windows(words.len()).any(|it| it == words);
        // The second is all it says when the disk fills up within a file.
        if has(b"No space left on device") || has(b"unable to write file") {
            DISK_FULL
        // The last is all that git before 2.55 says when the program of a filter
        // isn't there, or ends before it has said who it is. It means the program
        // by that. No command here reaches another computer, so nobody else can be
        // meant. Later ones name the filter, and which way the file went.
        } else if has(b"smudge filter")
            || has(b" clean filter")
            || has(b"external filter")
            || has(b"the remote end hung up unexpectedly")
        {
            Refused::new(
                "checkout_filter_failed",
                "a filter that this repository uses for its files failed, for example Git LFS",
            )
        } else {
            otherwise
        }
    }

    /// The same, and what git printed, for the user to read. See
    /// [`crate::Failure`] for where that may go.
    pub(crate) fn failed(&self, otherwise: Refused) -> (Refused, String) {
        // Git comes to the point at the end, after what a filter has printed.
        let from = self.errors.len().saturating_sub(SAID_BYTES);
        let said = String::from_utf8_lossy(&self.errors[from..]).into_owned();
        (self.failure(otherwise), said)
    }
}

impl Git {
    pub fn new(runner: Arc<dyn Runner>, limits: GitLimits) -> Self {
        Self {
            runner,
            limits,
            program: Arc::default(),
        }
    }

    /// Ask `git` with `args`. An error says that there is no answer. An answer
    /// can still be that it did not work.
    pub(crate) async fn ask(
        &self,
        about: About<'_>,
        takes: Takes,
        args: &[&str],
        input: Vec<u8>,
    ) -> Result<Answer, Refused> {
        let command = Question {
            args,
            input,
            ..Question::default()
        };
        self.ask_with(about, takes, command).await
    }

    /// The same for a command that needs more than arguments and input.
    pub(crate) async fn ask_with(
        &self,
        about: About<'_>,
        takes: Takes,
        command: Question<'_>,
    ) -> Result<Answer, Refused> {
        let program = self.program.get_or_try_init(|| self.find()).await?;
        self.run(program, about, takes, command).await
    }

    pub(crate) fn limits(&self) -> GitLimits {
        self.limits
    }

    async fn run(
        &self,
        program: &Path,
        about: About<'_>,
        takes: Takes,
        command: Question<'_>,
    ) -> Result<Answer, Refused> {
        let Question {
            args,
            input,
            settings,
            variables,
        } = command;
        let mut all: Vec<OsString> = vec!["--no-pager".into()];
        for setting in SETTINGS
            .iter()
            .copied()
            .chain(settings.iter().map(String::as_str))
        {
            all.extend(["-c".into(), setting.into()]);
        }
        let is_fetch = takes == Takes::Fetch;
        let mut set: Vec<Variable> = vec![
            ("GIT_OPTIONAL_LOCKS".into(), "0".into()),
            ("GIT_NO_LAZY_FETCH".into(), "1".into()),
            // Every protocol that is in this list is allowed, and no other. None is
            // for a command that has no business with a remote.
            (
                "GIT_ALLOW_PROTOCOL".into(),
                if is_fetch { "https:ssh" } else { "" }.into(),
            ),
            // An id stands for what was stored under it, and for nothing else.
            ("GIT_NO_REPLACE_OBJECTS".into(), "1".into()),
            ("GIT_GRAFT_FILE".into(), "/dev/null".into()),
            ("GIT_TERMINAL_PROMPT".into(), "0".into()),
            // Messages that can be told apart, and names that are UTF-8.
            ("LC_ALL".into(), "en_US.UTF-8".into()),
            ("PATH".into(), programs()),
        ];
        if is_fetch {
            set.extend([
                ("GIT_ASKPASS".into(), ASKS_NOBODY.into()),
                ("SSH_ASKPASS".into(), ASKS_NOBODY.into()),
                ("SSH_ASKPASS_REQUIRE".into(), "force".into()),
                // What is in the log of a branch then has nobody's words in it.
                ("GIT_COMMITTER_NAME".into(), "Goober".into()),
                ("GIT_COMMITTER_EMAIL".into(), "goober@localhost".into()),
                ("GIT_REFLOG_ACTION".into(), "goober".into()),
            ]);
        }
        set.extend(variables);
        let dir = match about {
            About::Folder(dir) => {
                let above = dir.parent().unwrap_or(dir);
                set.push(("GIT_CEILING_DIRECTORIES".into(), above.into()));
                dir
            }
            About::Pinned { git_dir, work_tree } => {
                let option = |name: &str, path: &Path| {
                    let mut option = OsString::from(name);
                    option.push(path);
                    option
                };
                all.push(option("--git-dir=", git_dir));
                all.push(option("--work-tree=", work_tree));
                work_tree
            }
        };
        all.extend(args.iter().map(OsString::from));
        let job = Job {
            label: "git",
            program: program.to_owned(),
            args: all,
            inherit: if is_fetch {
                &INHERITED_BY_FETCH
            } else {
                &INHERITED
            },
            set,
            dir: dir.to_owned(),
            input,
            most: match takes {
                Takes::Look | Takes::Fetch => self.limits.output,
                // A line for each file of a checkout.
                Takes::Work => self.limits.output.saturating_mul(8),
                Takes::UpTo(_, most) => most,
            },
            time: match takes {
                Takes::Look => self.limits.look,
                Takes::Work => self.limits.work,
                Takes::Fetch => self.limits.fetch,
                Takes::UpTo(time, _) => time,
            },
            long: takes != Takes::Look,
        };
        let done = self.runner.run(job).await.map_err(|_| {
            Refused::new(
                "git_not_started",
                "git could not be started, or the folder it was for is gone",
            )
        })?;
        match done.end {
            End::Exited(code) => Ok(Answer {
                code,
                output: done.output,
                cut: false,
                errors: done.errors,
            }),
            End::TooMuchOutput if matches!(takes, Takes::UpTo(..)) => Ok(Answer {
                code: None,
                output: done.output,
                cut: true,
                errors: done.errors,
            }),
            End::TooMuchOutput => Err(TOO_LARGE),
            End::TimedOut if matches!(takes, Takes::UpTo(..)) => Err(TOO_SLOW),
            End::TimedOut => Err(Refused::new(
                "git_timed_out",
                "git took too long and was stopped",
            )),
            End::Stopped => Err(Refused::new(
                "engine_stopping",
                "the engine is ending; try again when it runs",
            )),
        }
    }

    /// Find a git that is new enough.
    async fn find(&self) -> Result<PathBuf, Refused> {
        let mut found = false;
        for place in PLACES.map(Path::new).into_iter().filter(|it| it.is_file()) {
            found = true;
            let about = About::Folder(Path::new("/"));
            let version_of = Question {
                args: &["version"],
                ..Question::default()
            };
            let asked = self.run(place, about, Takes::Look, version_of);
            if let Ok(answer) = asked.await
                && version(&answer.output).is_some_and(|version| version >= OLDEST)
            {
                return Ok(place.to_owned());
            }
        }
        Err(if found {
            Refused::new("git_too_old", "Goober needs git 2.36 or newer")
        } else {
            Refused::new(
                "git_missing",
                "there is no git on this Mac; `xcode-select --install` installs one",
            )
        })
    }
}

/// The two numbers in `git version 2.50.1 (Apple Git-155)`.
fn version(output: &[u8]) -> Option<(u32, u32)> {
    let text = std::str::from_utf8(output).ok()?;
    let mut numbers = text.split_whitespace().nth(2)?.split('.');
    Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
}

fn programs() -> OsString {
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    if !path.is_empty() {
        path.push(":");
    }
    path.push(MORE_PROGRAMS);
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(
            version(b"git version 2.50.1 (Apple Git-155)\n"),
            Some((2, 50))
        );
        assert_eq!(version(b"git version 2.36.0\n"), Some((2, 36)));
        assert_eq!(version(b"git version 3\n"), None);
        assert_eq!(version(b"\xff"), None);
        assert!((2, 5) < OLDEST && (3, 0) > OLDEST);
    }

    /// Whichever version of git the computer has.
    #[test]
    fn a_filter_that_failed_is_told_by_every_git() {
        let otherwise = Refused::new("other", "something else");
        let code = |errors: &str| {
            let mut answer = Answer::of(b"");
            answer.errors = errors.as_bytes().to_vec();
            answer.failure(otherwise).code
        };
        for errors in [
            "fatal: the remote end hung up unexpectedly\n",
            "error: external filter 'x smudge' failed 127\n",
            "fatal: picture.bin: smudge filter lfs failed\n",
            "fatal: picture.bin: clean filter 'lfs' failed\n",
        ] {
            assert_eq!(code(errors), "checkout_filter_failed", "{errors}");
        }
        assert_eq!(code("fatal: bad object HEAD\n"), "other");
    }

    #[test]
    fn no_git_variable_is_passed_on() {
        assert!(INHERITED.iter().all(|name| !name.starts_with("GIT")));
    }
}
