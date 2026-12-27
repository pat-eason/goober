//! Starting `gh`, reading what it prints, and ending it.
//!
//! It is the user's own program and nothing keeps it in a box: it does what it
//! does in a terminal of theirs, with their sign-in. What Goober can do is to
//! start it like nothing else: only with the arguments that `goober-pr` makes,
//! only while it is still the file that was looked at, in a new and empty
//! folder, and with an environment that is written down here.
//!
//! What it says about errors is not read. It can have names, addresses and
//! worse in it, and its wording says nothing for certain.

use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use goober_pr::{Args, Ended};
use goober_store::Id;
use nix::sys::signal::Signal;
use nix::unistd::{Uid, User};
use tokio::io::AsyncReadExt;
use tokio::net::unix::pipe::Receiver;
use tokio::time::timeout;

use super::find::Program;
use super::lock;
use crate::login::Login;
use crate::spawn::{self, Child, Environment, SpawnError, Stream};

/// Passed on from the environment of the engine, where they are set.
const INHERITED: [&str; 3] = ["TMPDIR", "LANG", "LC_ALL"];

/// The same for everybody. `gh help environment` explains those of `gh`.
const FIXED: [(&str, &str); 14] = [
    ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"),
    // It asks nothing, opens nothing and looks for no update.
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
    ("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1"),
    ("GH_SPINNER_DISABLED", "1"),
    ("GH_BROWSER", "/usr/bin/false"),
    ("BROWSER", "/usr/bin/false"),
    ("GH_PAGER", "/bin/cat"),
    ("PAGER", "/bin/cat"),
    ("NO_COLOR", "1"),
    ("CLICOLOR", "0"),
    // It tells nobody that it was used.
    ("GH_TELEMETRY", "false"),
    ("DO_NOT_TRACK", "1"),
    ("GH_HOST", "github.com"),
];

/// How long things may take, and how much is read.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// For one run of `gh`.
    pub call: Duration,
    /// Between asking it to end and killing it.
    pub grace: Duration,
    /// How long to go on reading once it has ended. Something that it has
    /// started can keep the pipe open.
    pub linger: Duration,
    /// Bytes that it may print.
    pub output: usize,
    /// For the user's login shell, which says where `gh` is.
    pub shell: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            call: Duration::from_secs(15),
            grace: Duration::from_secs(2),
            linger: Duration::from_secs(1),
            output: 1024 * 1024,
            shell: Duration::from_secs(20),
        }
    }
}

/// Whether anybody still wants what is being done. Copies are the same.
#[derive(Debug, Clone)]
pub(super) struct Wanted(Arc<Mutex<bool>>);

impl Wanted {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(true)))
    }

    /// Nothing begins any more once this has returned. It waits for a start that
    /// goes on, which is over at once.
    pub(super) fn end(&self) {
        *lock(&self.0) = false;
    }

    /// Do it, unless nobody wants it any more.
    fn begin<T>(&self, job: impl FnOnce() -> T) -> Option<T> {
        let is_so = lock(&self.0);
        is_so.then(job)
    }
}

/// Why it did not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotRun {
    /// It is not the file any more that was looked at.
    Changed,
    /// Nobody wants to know any more.
    NotWanted,
    /// The system refused.
    Failed,
}

/// Run it to its end. Whoever stops waiting for this ends it. `folders` is where
/// the folder is made that it runs in, and only one may run there at a time.
pub(super) async fn run(
    program: Program,
    args: Args,
    folders: PathBuf,
    limits: Limits,
    wanted: &Wanted,
) -> Result<(Ended, Vec<u8>), NotRun> {
    let wanted = wanted.clone();
    // When nobody waits for it any more, what has started is dropped, which
    // ends it.
    let starting = tokio::task::spawn_blocking(move || start(&program, args, &folders, &wanted));
    let (mut child, _folder) = starting.await.map_err(|_| NotRun::Failed)??;
    let (ended, output) = printed(&mut child, limits).await;
    tracing::debug!(?ended, "gh has ended");
    Ok((ended, output))
}

/// The code with which a program that is not `gh` has ended, and what it printed.
/// None when it had to be ended.
pub(in crate::services) async fn answer(
    child: &mut Child,
    limits: Limits,
) -> Option<(i32, Vec<u8>)> {
    match printed(child, limits).await {
        (Ended::Exit(code), output) => Some((code, output)),
        _ => None,
    }
}

/// What a program prints, and how it ended. One that takes too long or prints too
/// much is ended, and then nothing of it is kept.
async fn printed(child: &mut Child, limits: Limits) -> (Ended, Vec<u8>) {
    let mut output = Vec::new();
    let mut pipe = child.stdout.take();
    let whole = to_its_end(child, pipe.as_mut(), &mut output, limits);
    let ended = timeout(limits.call, whole).await;
    let ended = ended.unwrap_or(Ended::TimedOut);
    if matches!(ended, Ended::TimedOut | Ended::TooMuch) {
        // One that is just writing hears about it in this way as well.
        drop(pipe);
        if let Err(err) = child.stop(Signal::SIGTERM, limits.grace).await {
            tracing::warn!(%err, "could not wait for a program that was stopped");
        }
        output = Vec::new();
    }
    (ended, output)
}

fn start(
    program: &Program,
    args: Args,
    folders: &Path,
    wanted: &Wanted,
) -> Result<(Child, Folder), NotRun> {
    let failed = |why: &'static str| {
        tracing::warn!(why, "gh did not start");
        NotRun::Failed
    };
    let folder = Folder::new(folders).map_err(|_| failed("working_directory_not_made"))?;
    let env = environment(folders).map_err(|err| failed(err.code()))?;
    let gh = spawn::Program::new(program.path(), env)
        .args(args.into_list())
        .dir(&folder.0)
        .stdout(Stream::Pipe);
    let started = wanted.begin(|| {
        // As late as can be. The system opens the file by its name after this,
        // and what happens in between goes unnoticed.
        if !program.is_same() {
            return Err(NotRun::Changed);
        }
        gh.spawn().map_err(|err| failed(err.code()))
    });
    let child = started.unwrap_or(Err(NotRun::NotWanted))?;
    Ok((child, folder))
}

async fn to_its_end(
    child: &mut Child,
    pipe: Option<&mut Receiver>,
    output: &mut Vec<u8>,
    limits: Limits,
) -> Ended {
    let mut reading = pin!(read(pipe, output, limits.output));
    let status = tokio::select! {
        biased;
        is_all = &mut reading => {
            if !is_all {
                return Ended::TooMuch;
            }
            child.wait().await
        }
        status = child.wait() => {
            // What it has printed is in the pipe by now.
            if let Ok(false) = timeout(limits.linger, reading).await {
                return Ended::TooMuch;
            }
            status
        }
    };
    match status.ok().and_then(|it| it.code()) {
        Some(code) => Ended::Exit(code),
        None => Ended::Signal,
    }
}

/// Read to the end. Returns false when there is more than this.
async fn read(pipe: Option<&mut Receiver>, output: &mut Vec<u8>, most: usize) -> bool {
    let Some(pipe) = pipe else {
        return true;
    };
    let mut part = vec![0; 16 * 1024];
    loop {
        match pipe.read(&mut part).await {
            Ok(0) | Err(_) => return true,
            Ok(length) if output.len() + length > most => return false,
            Ok(length) => output.extend_from_slice(&part[..length]),
        }
    }
}

/// Everything that `gh` gets to know. Not where a token could be, not how git is
/// set up, and nothing of the engine's own. `folders` is where the folder is that
/// it runs in: a git that it starts does not look for a repository from there up.
fn environment(folders: &Path) -> Result<Environment, SpawnError> {
    let user = User::from_uid(Uid::effective()).ok().flatten();
    let name = user.map(|it| it.name).unwrap_or_default();
    let mut env = Environment::new()
        .set("HOME", Login::current().home())?
        .set("USER", &name)?
        .set("LOGNAME", &name)?
        .set("GIT_CEILING_DIRECTORIES", folders)?
        .inherit(INHERITED)?;
    for (name, value) in FIXED {
        env = env.set(name, value)?;
    }
    Ok(env)
}

/// A new and empty folder, for one run. There is no repository in it, and `gh`
/// is told by its arguments which one it is about.
struct Folder(PathBuf);

impl Folder {
    fn new(folders: &Path) -> io::Result<Self> {
        let mut builder = DirBuilder::new();
        builder.recursive(true).mode(0o700).create(folders)?;
        // Those that an engine left which was killed. One with something in it
        // stays.
        for left in fs::read_dir(folders)?.flatten() {
            let _ = fs::remove_dir(left.path());
        }
        let folder = folders.join(Id::new().as_str());
        builder.recursive(false).create(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::thread;

    use super::*;

    /// Whoever has turned it off can be sure that nothing starts after that.
    #[test]
    fn the_end_waits_for_a_start() {
        let wanted = Wanted::new();
        let (begins, began) = channel();
        let (go, goes) = channel::<()>();
        let (ends, ended) = channel();
        thread::scope(|scope| {
            let starting = wanted.clone();
            let of_start = ends.clone();
            scope.spawn(move || {
                starting.begin(|| {
                    begins.send(()).expect("is waited for");
                    goes.recv().expect("is told to go on");
                    of_start.send("the start").expect("is waited for");
                })
            });
            began.recv().expect("begins");
            let ending = wanted.clone();
            scope.spawn(move || {
                ending.end();
                ends.send("the end").expect("is waited for");
            });
            go.send(()).expect("is waited for");
            assert_eq!(ended.recv(), Ok("the start"));
            assert_eq!(ended.recv(), Ok("the end"));
        });
        assert_eq!(wanted.begin(|| "it began"), None);
    }
}
