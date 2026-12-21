//! The commands that say what has changed in a checkout. All of them go through
//! here, so that none forgets what they have in common:
//!
//! - Git is told which repository it is about. See `checkout`.
//! - No program runs that the repository names. See `filters`.
//! - All commands of one answer have one time limit together.
//! - Settings that hide a change, or change how the answer looks, do not count.
//! - Nothing is written. `git diff` writes the index when it finds out that a
//!   file is the same after all, and `GIT_OPTIONAL_LOCKS` does not stop it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::task::spawn_blocking;
use tokio::time::timeout;

use crate::checkout::Checkout;
use crate::error::Refused;
use crate::filters::{self, Filters};
use crate::git::{Answer, Git, Question, TOO_LARGE, TOO_SLOW, Takes, Variable};
use crate::repository::UNREADABLE;

/// Settings that could hide a change, for every command that looks for some.
pub(crate) const HONEST: [&str; 4] = [
    "core.checkStat=default",
    "core.trustctime=true",
    "core.untrackedCache=false",
    "core.ignoreStat=false",
];

/// More of them, and settings that make an answer look another way. Where there
/// is an option for it, the commands have that.
const STEADY: [&str; 5] = [
    // Whether a file can be run is a part of what has changed.
    "core.fileMode=true",
    "diff.autoRefreshIndex=false",
    // `git status` goes by it too, has no option against it, and gives up when
    // the file is not there.
    "diff.orderFile=/dev/null",
    "diff.suppressBlankEmpty=false",
    "status.submoduleSummary=false",
];

/// For every command that has no use for what is ignored. Git opens the user's
/// file about that all the same, and a repository can name a pipe for it.
pub(crate) const NONE_IGNORED: &str = "core.excludesFile=/dev/null";

/// What every `git diff` and its like gets.
pub(crate) const DIFF: [&str; 10] = [
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-relative",
    "--ignore-submodules=dirty",
    "--submodule=short",
    "--diff-algorithm=default",
    // More files than this are not compared with each other for a new name.
    "-l1000",
    // No order but the usual one.
    "-O/dev/null",
    "--full-index",
];

/// One look at a checkout, with one or more commands.
pub(crate) struct Look<'a> {
    git: &'a Git,
    pub(crate) checkout: &'a Arc<Checkout>,
    until: Instant,
}

impl<'a> Look<'a> {
    pub(crate) fn new(git: &'a Git, checkout: &'a Arc<Checkout>, time: Duration) -> Self {
        Self {
            git,
            checkout,
            until: Instant::now() + time,
        }
    }

    /// How much time there still is.
    pub(crate) fn left(&self) -> Result<Duration, Refused> {
        let left = self.until.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left).ok_or(TOO_SLOW)
    }

    /// What one command may print.
    pub(crate) fn output(&self) -> usize {
        self.git.limits().output
    }

    /// For a command that reads what git has stored, and no file of the
    /// checkout.
    pub(crate) async fn ask(&self, args: &[&str]) -> Result<Answer, Refused> {
        self.ask_for(self.left()?, self.output(), args).await
    }

    /// The same with other limits: a time, and what it may print.
    pub(crate) async fn ask_for(
        &self,
        time: Duration,
        most: usize,
        args: &[&str],
    ) -> Result<Answer, Refused> {
        debug_assert!(
            !matches!(args, ["status" | "diff", ..]),
            "these read files, and start filters"
        );
        let command = Question {
            args,
            settings: &[NONE_IGNORED.to_owned()],
            variables: vec![self.shared_part(), literal()],
            ..Question::default()
        };
        let time = time.min(self.left()?);
        self.run(Takes::UpTo(time, most), command).await
    }

    /// Which of these paths git ignores. They are paths for git, and need not
    /// exist.
    pub(crate) async fn check_ignore(&self, paths: &[String]) -> Result<Answer, Refused> {
        let mut input = Vec::new();
        for path in paths {
            // This way none is taken for a pattern. This command does not know
            // `GIT_LITERAL_PATHSPECS`.
            input.extend(b"./");
            input.extend(path.bytes());
            input.push(0);
        }
        let command = Question {
            args: &["check-ignore", "--stdin", "-z"],
            input,
            variables: vec![self.shared_part()],
            ..Question::default()
        };
        self.run(Takes::UpTo(self.left()?, self.output()), command)
            .await
    }

    /// For a command that reads files of the checkout, and so could start a
    /// filter. Also says whether filters of the repository are off. It gets no
    /// more than `time`.
    pub(crate) async fn read_files(
        &self,
        time: Duration,
        most: usize,
        settings: &[&str],
        args: &[&str],
    ) -> Result<(Answer, bool), Refused> {
        let filters = self.filters().await?;
        let settings = HONEST.iter().chain(&STEADY).chain(settings);
        let settings: Vec<_> = settings.map(|it| (*it).to_owned()).collect();
        let mut variables = filters.variables;
        variables.extend([self.shared_part(), literal()]);
        let command = Question {
            args,
            settings: &settings,
            variables,
            ..Question::default()
        };
        let time = time.min(self.left()?);
        let answer = self.run(Takes::UpTo(time, most), command).await?;
        Ok((answer, filters.are_off))
    }

    async fn filters(&self) -> Result<Filters, Refused> {
        let answer = self.ask(&filters::QUESTION).await?;
        if answer.cut {
            return Err(TOO_LARGE);
        }
        if !answer.worked() {
            return Err(answer.failure(UNREADABLE));
        }
        let places = self.checkout.places();
        let read = move || Filters::read(&answer.output, &places);
        self.on_drive(read).await
    }

    /// Do something that waits for a drive, for as long as there is time. One on
    /// a network can take for ever.
    pub(crate) async fn on_drive<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> Result<T, Refused> + Send + 'static,
    ) -> Result<T, Refused> {
        let job = timeout(self.left()?, spawn_blocking(job)).await;
        job.map_err(|_| TOO_SLOW)?.map_err(|_| UNREADABLE)?
    }

    /// Whether what was looked at is still what the path of the workspace leads
    /// to.
    pub(crate) async fn check_in_place(&self) -> Result<(), Refused> {
        let checkout = Arc::clone(self.checkout);
        self.on_drive(move || checkout.check_in_place()).await
    }

    async fn run(&self, takes: Takes, command: Question<'_>) -> Result<Answer, Refused> {
        self.git
            .ask_with(self.checkout.about(), takes, command)
            .await
    }

    /// Where the part of the repository is that all its worktrees share. Without
    /// this git would believe a file in its record.
    fn shared_part(&self) -> Variable {
        let place = self.checkout.common_dir().as_os_str();
        ("GIT_COMMON_DIR".into(), place.to_owned())
    }
}

/// No path is a pattern.
fn literal() -> Variable {
    ("GIT_LITERAL_PATHSPECS".into(), "1".into())
}
