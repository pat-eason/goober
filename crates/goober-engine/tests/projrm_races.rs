//! What somebody else does between two steps of Goober's. Git is run by the
//! engine's own runner, and something happens just before one of its commands.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use goober_engine::project_workspace_runner::ChildRunner;
use goober_worktree::{
    Cleared, Finished, Git, GitLimits, Job, NotStarted, Pending, Repository, Runner, Seen,
    has_record, look_at,
};
use projws::{commit, git, repository, write};
use tokio::sync::watch;

type Before = Box<dyn FnMut() + Send>;

/// Runs programs, and does something once before the first one that has this
/// word among its arguments.
struct Meddler {
    runner: ChildRunner,
    before: Mutex<Option<(&'static str, Before)>>,
    ran: Arc<Mutex<Vec<String>>>,
}

impl Runner for Meddler {
    fn run(&self, job: Job) -> Pending<'_, Result<Finished, NotStarted>> {
        let args: Vec<_> = job.args.iter().map(|it| it.to_string_lossy()).collect();
        let mut before = self.before.lock().expect("a lock");
        if before
            .as_ref()
            .is_some_and(|(word, _)| args.iter().any(|it| it == word))
            && let Some((_, mut meddle)) = before.take()
        {
            meddle();
        }
        self.ran.lock().expect("a lock").push(args.join(" "));
        self.runner.run(job)
    }
}

struct Scene {
    _dir: tempfile::TempDir,
    main: std::path::PathBuf,
    tree: std::path::PathBuf,
    ran: Arc<Mutex<Vec<String>>>,
}

/// A repository with a worktree that has an ignored file, and git with somebody
/// who meddles.
fn scene() -> Scene {
    let (dir, real) = workspace::folders();
    let main = repository(&real.join("shop"));
    let tree = real.join("trees/one");
    let at = tree.to_str().expect("text");
    git(&main, &["worktree", "add", "-q", "-b", "goober/one", at]);
    write(&tree.join(".env"), "SECRET=1\n");
    Scene {
        _dir: dir,
        main,
        tree,
        ran: Arc::default(),
    }
}

impl Scene {
    fn git(&self, word: &'static str, before: impl FnMut() + Send + 'static) -> Git {
        let (_, stopping) = watch::channel(false);
        let meddler = Meddler {
            runner: ChildRunner::new(stopping),
            before: Mutex::new(Some((word, Box::new(before)))),
            ran: Arc::clone(&self.ran),
        };
        Git::new(Arc::new(meddler), GitLimits::default())
    }

    async fn repository(&self, git: &Git) -> Repository {
        git.inspect(&self.main).await.expect("a repository")
    }
}

/// `git worktree remove` deletes a folder that it finds, ignored files and all.
/// The user puts the folder back at just that moment.
#[tokio::test]
async fn git_never_finds_the_folder() {
    for word in ["remove", "rev-list", "rev-parse", "symbolic-ref"] {
        let scene = scene();
        let away = scene.tree.with_file_name("away");
        fs::rename(&scene.tree, &away).expect("rename");
        let (from, to) = (away.clone(), scene.tree.clone());
        let git_tool = scene.git(word, move || {
            fs::rename(&from, &to).expect("rename");
        });
        let repository = scene.repository(&git_tool).await;
        // `inspect` asks some of the same things, so put it away again.
        if scene.tree.exists() {
            fs::rename(&scene.tree, &away).expect("rename");
        }
        let cleared = git_tool
            .clear_record(&repository, &scene.tree, "goober/rescued/x")
            .await;
        assert_eq!(cleared, Ok((Cleared::Gone, None)), "{word}");
        let place = if scene.tree.exists() {
            &scene.tree
        } else {
            &away
        };
        let env = fs::read_to_string(place.join(".env"));
        assert_eq!(env.expect("nothing was deleted"), "SECRET=1\n", "{word}");
        assert!(place.join("src/main.txt").exists(), "{word}");
        let ran = scene.ran.lock().expect("a lock").join("\n");
        let path = scene.tree.to_str().expect("text");
        for line in ran.lines().filter(|it| it.contains("worktree remove")) {
            assert!(!line.ends_with(path), "git was told the path: {line}");
        }
        assert!(!ran.contains("--force") && !ran.contains(" -f"), "{ran}");
        assert!(!has_record(&repository.common_dir, &scene.tree).expect("reads"));
    }
}

/// A folder that is there keeps its record, whoever asks.
#[tokio::test]
async fn a_record_that_is_needed_stays() {
    let scene = scene();
    let git_tool = scene.git("nothing", || {});
    let repository = scene.repository(&git_tool).await;
    let cleared = git_tool
        .clear_record(&repository, &scene.tree, "goober/rescued/x")
        .await;
    assert_eq!(cleared, Ok((Cleared::Kept, None)));
    let seen = look_at(&repository.common_dir, &scene.tree).expect("looks");
    assert!(matches!(seen, Seen::Linked(_)));
}

/// A commit lands on the branch between the proof that it is merged and the
/// moment it is deleted.
#[tokio::test]
async fn a_branch_that_moves_after_the_proof() {
    let scene = scene();
    let at = scene.tree.to_str().expect("text");
    fs::remove_file(scene.tree.join(".env")).expect("remove");
    git(&scene.main, &["worktree", "remove", at]);
    let main = scene.main.clone();
    let git_tool = scene.git("-d", move || {
        git(&main, &["checkout", "-q", "goober/one"]);
        write(&main.join("late"), "x");
        commit(&main, "late");
        git(&main, &["checkout", "-q", "main"]);
    });
    let repository = scene.repository(&git_tool).await;
    let deleted = git_tool
        .delete_merged_branch(&repository, "goober/one", "refs/heads/main")
        .await;
    assert_eq!(deleted.expect_err("it stays").code, "branch_moved");
    let last = git(&scene.main, &["log", "-1", "--format=%s", "goober/one"]);
    assert_eq!(last, "late");
}

/// Somebody makes a repository of their own in a folder while it gets its new
/// record.
#[tokio::test]
async fn a_folder_that_becomes_something_else() {
    let scene = scene();
    let away = scene.tree.with_file_name("away");
    fs::rename(&scene.tree, &away).expect("rename");
    let plain = scene.git("nothing", || {});
    let repository = scene.repository(&plain).await;
    let cleared = plain.clear_record(&repository, &scene.tree, "x").await;
    assert_eq!(cleared.expect("clears").0, Cleared::Gone);
    fs::rename(&away, &scene.tree).expect("rename");
    let tree = scene.tree.clone();
    let git_tool = scene.git("read-tree", move || {
        fs::remove_file(tree.join(".git")).expect("remove");
        // With a file that says where it is. A move could replace that.
        let separate = format!(
            "--separate-git-dir={}",
            tree.with_extension("git").display()
        );
        git(&tree, &["init", "-q", &separate]);
    });
    let seen = look_at(&repository.common_dir, &scene.tree).expect("looks");
    let Seen::Loose(loose) = seen else {
        panic!("{seen:?}");
    };
    let head = goober_worktree::Head {
        branch: Some("goober/one".to_owned()),
        commit: None,
    };
    let attached = git_tool.attach(&repository, &loose, &head).await;
    let code = attached.expect_err("it is another one now").code;
    assert_eq!(code, "reattach_unavailable");
    let file = fs::read_to_string(scene.tree.join(".git")).expect("reads");
    assert!(file.contains("one.git"), "theirs is still there: {file}");
    assert!(scene.tree.join(".env").exists());
}

/// Not a test of Goober: that git does what the rule against it is for.
#[test]
fn git_would_delete_the_folder() {
    let scene = scene();
    let at = scene.tree.to_str().expect("text");
    git(&scene.main, &["worktree", "remove", at]);
    assert!(
        !Path::new(at).join(".env").exists(),
        "with the ignored file"
    );
}
