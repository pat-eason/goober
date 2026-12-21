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

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use tempfile::TempDir;

    use super::*;
    use crate::changes::{Changes, Compare};
    use crate::diff::{Diff, State, Wanted};
    use crate::git::GitLimits;
    use crate::repository::Base;
    use crate::runner::{End, Finished, Job, NotStarted, Pending, Runner};
    use crate::testing::{temp_dir, worktree, write};

    const ID: &str = "1234567890abcdef1234567890abcdef12345678";

    /// Says what git would, and remembers what it was asked.
    #[derive(Default)]
    struct Pretend {
        /// This command is stopped in the middle of what it prints.
        stopped: &'static str,
        asked: Mutex<Vec<Job>>,
    }

    /// The name of the command, after all options of git itself.
    fn command(job: &Job) -> &str {
        let mut args = job.args.iter().filter_map(|it| it.to_str());
        while let Some(arg) = args.next() {
            match arg {
                "-c" => drop(args.next()),
                option if option.starts_with("--") => {}
                command => return command,
            }
        }
        panic!("no command: {:?}", job.args);
    }

    impl Runner for Pretend {
        fn run(&self, job: Job) -> Pending<'_, Result<Finished, NotStarted>> {
            let output = match command(&job) {
                "version" => "git version 2.50.1\n".to_owned(),
                "rev-parse" | "merge-base" => format!("{ID}\n"),
                "config" => "worktree\0file:/x\0filter.x.clean\nprogram\0".to_owned(),
                "ls-files" => "H a\0".to_owned(),
                "status" => format!("1 .M N... 100644 100644 100644 {ID} {ID} a\0"),
                "ls-tree" => format!("100644 blob {ID}       4\ta\0"),
                "diff-index" | "diff" | "check-ignore" => String::new(),
                other => panic!("{other} is new here"),
            };
            let end = match command(&job) == self.stopped {
                true => End::TooMuchOutput,
                false => End::Exited(Some(0)),
            };
            self.asked.lock().expect("locks").push(job);
            Box::pin(async move {
                Ok(Finished {
                    end,
                    output: output.into_bytes(),
                    errors: Vec::new(),
                })
            })
        }
    }

    /// A worktree with one file, in a repository that nobody has made.
    struct Scene {
        _dir: TempDir,
        common: PathBuf,
        folder: PathBuf,
        record: PathBuf,
        checkout: Arc<Checkout>,
        pretend: Arc<Pretend>,
        git: Git,
    }

    impl Scene {
        fn new(stopped: &'static str) -> Self {
            let (dir, real) = temp_dir();
            let (common, folder) = (real.join("shop/.git"), real.join("one"));
            let record = worktree(&common, &folder);
            write(&folder.join("a"), "two\n");
            let checkout = Checkout::of_worktree(&common, &folder).expect("it is one");
            let pretend = Arc::new(Pretend {
                stopped,
                ..Pretend::default()
            });
            Self {
                _dir: dir,
                common,
                folder,
                record,
                checkout: Arc::new(checkout),
                git: Git::new(pretend.clone(), GitLimits::default()),
                pretend,
            }
        }

        fn base() -> Base {
            Base {
                name: "refs/heads/main".to_owned(),
                commit: ID.to_owned(),
            }
        }

        async fn changes(&self) -> Result<Changes, Refused> {
            let base = Self::base();
            let checkout = self.checkout.clone();
            let changes = self.git.changes(checkout, Compare::SinceBase, Some(&base));
            changes.await
        }

        async fn diff(&self) -> Result<Diff, Refused> {
            let base = Self::base();
            let wanted = Wanted {
                path: "a".to_owned(),
                ..Wanted::default()
            };
            let checkout = self.checkout.clone();
            let compare = Compare::SinceBase;
            let diff = self.git.diff(checkout, compare, Some(&base), wanted);
            diff.await
        }

        /// None when there is no answer.
        async fn marks(&self) -> Option<()> {
            self.git.marks(&self.checkout, "").await.ok().map(drop)
        }

        async fn ignored(&self) -> Option<Vec<bool>> {
            let paths = [":!a".to_owned()];
            self.git.ignored(&self.checkout, &paths).await.ok()
        }
    }

    /// `git check-ignore` gives up when one path of many looks like a pattern.
    #[tokio::test]
    async fn a_path_that_looks_like_a_pattern() {
        let scene = Scene::new("");
        scene.ignored().await.expect("answers");
        let jobs = scene.pretend.asked.lock().expect("locks");
        let asked = jobs.last().expect("there is one");
        assert_eq!(
            (command(asked), &asked.input[..]),
            ("check-ignore", &b"./:!a\0"[..])
        );
    }

    /// Goober looks at the files that lead to the repository before git runs and
    /// after it. If git went by them too, somebody could change them in between
    /// and change them back.
    #[tokio::test]
    async fn every_command_is_told_which_repository_it_is() {
        let scene = Scene::new("");
        assert_eq!(scene.changes().await.expect("answers").files.len(), 1);
        scene.diff().await.expect("answers");
        scene.marks().await.expect("answers");
        scene.ignored().await.expect("answers");

        // The first question is which git this is.
        let jobs = scene.pretend.asked.lock().expect("locks").split_off(1);
        let mut before = "";
        let mut asked = Vec::new();
        for job in &jobs {
            let name = command(job);
            for (option, path) in [
                ("--git-dir=", &scene.record),
                ("--work-tree=", &scene.folder),
            ] {
                let option = OsString::from(format!("{option}{}", path.display()));
                assert!(job.args.contains(&option), "{name}: {:?}", job.args);
            }
            let has = |name: &str| {
                let found = job.set.iter().find(|it| it.0 == name);
                found.and_then(|it| it.1.to_str())
            };
            assert_eq!(has("GIT_COMMON_DIR"), scene.common.to_str(), "{name}");
            assert_eq!(job.dir, scene.folder, "{name}");
            // Those that read files know which filters are off, from just before.
            if ["status", "diff"].contains(&name) {
                assert_eq!(before, "config", "{name}");
                assert_eq!(has("GIT_CONFIG_COUNT"), Some("4"), "{name}");
                assert_eq!(has("GIT_CONFIG_VALUE_0"), Some(""), "{name}");
            }
            before = name;
            asked.push(name);
        }
        asked.sort_unstable();
        asked.dedup();
        let all = [
            "check-ignore",
            "config",
            "diff",
            "diff-index",
            "ls-files",
            "ls-tree",
            "merge-base",
            "rev-parse",
            "status",
        ];
        assert_eq!(asked, all);
    }

    /// Whichever command prints more than Goober reads, no answer looks as if it
    /// were all there is.
    #[tokio::test]
    async fn half_an_answer_is_never_the_whole() {
        let whole = Scene::new("").changes().await.expect("answers");
        assert!(whole.complete && whole.paths.is_some());

        for stopped in ["status", "diff-index"] {
            let changes = Scene::new(stopped).changes().await.expect("answers");
            assert!(!changes.complete, "{stopped}");
            assert_eq!(changes.paths, None, "{stopped}");
        }
        for stopped in ["config", "ls-files"] {
            let changes = Scene::new(stopped).changes().await;
            assert_eq!(changes, Err(TOO_LARGE), "{stopped}");
        }
        let changes = Scene::new("diff").changes().await.expect("answers");
        assert_eq!(whole.files[0].lines, Some((0, 0)));
        assert_eq!(changes.files[0].lines, None);

        let state = |diff: Result<Diff, Refused>| diff.map(|it| it.state);
        assert_eq!(state(Scene::new("").diff().await), Ok(State::Same));
        let diff = Scene::new("diff").diff().await;
        assert_eq!(state(diff), Ok(State::TooLarge));
        for stopped in ["config", "ls-tree"] {
            Scene::new(stopped).diff().await.expect_err(stopped);
        }
        for stopped in ["config", "status"] {
            assert_eq!(Scene::new(stopped).marks().await, None, "{stopped}");
        }
        assert_eq!(Scene::new("").ignored().await, Some(vec![false]));
        assert_eq!(Scene::new("check-ignore").ignored().await, None);
    }
}
