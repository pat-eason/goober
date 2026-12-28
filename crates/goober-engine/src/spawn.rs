//! Starting processes. Everything the engine starts is started here, which
//! `scripts/check-spawn-helper.sh` enforces.
//!
//! **Descriptors.** A child gets its standard input, output and error, and no
//! other descriptor. The engine does not have to mark its own for that. macOS
//! cannot accept a connection, or open a pipe or a pseudo-terminal, and mark
//! the new descriptor close-on-exec in one step. So between two steps there is
//! always an unmarked one, and any thread could be starting a process just
//! then. `POSIX_SPAWN_CLOEXEC_DEFAULT` turns the rule around: the kernel closes
//! every descriptor in the child that this module did not name, marked or not,
//! before the program runs. There is no moment to protect, so nobody takes a
//! lock, and code that opens files need not know about this at all.
//!
//! **Terminals.** A program on a terminal has to take it by itself, which
//! `posix_spawn` cannot do for it. For those a copy of the engine does it, and
//! then becomes the program with that same call; see
//! [`Setup::start_in_terminal`].
//!
//! **Environment.** A child inherits none of the engine's. See [`Environment`].
//!
//! **Processes.** A child leads a process group of its own, so that it can be
//! stopped with everything it started. The group ends when its leader does, or
//! when the [`Child`] is dropped, and the leader is always reaped.
//!
//! **File modes.** A child inherits the engine's file mode mask, and macOS has
//! no way to give it another one. So the engine keeps the mask it was started
//! with, which is the user's own, and what a child creates is as open or as
//! private as the user wants it. In return the engine has to name the mode of
//! everything it creates itself: 0600 for a file, 0700 for a directory.
//!
//! A child also inherits the engine's limit on open files, which is higher than
//! the usual one.
#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, OsStr, OsString, c_char, c_int, c_short};
use std::io::Read;
use std::mem::{MaybeUninit, zeroed};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{error, fmt, io, ptr};

use goober_pty::{End, GridMode, Process, Pty, PtyError, Terminal};
use nix::sys::signal::{SigSet, SigmaskHow, Signal, killpg};
use nix::unistd::Pid;
use tokio::net::unix::pipe;
use tokio::signal::unix::{SignalKind, signal};

use crate::process::{Kernel, Processes, Ticks};

/// "Become the controlling tty": `_IO('t', 97)` in `sys/ttycom.h`. The `libc`
/// crate does not have it for macOS.
const TIOCSCTTY: libc::c_ulong = 0x2000_7461;

/// How often [`Child::stop`] looks whether the group has ended.
const STOP_POLL: Duration = Duration::from_millis(10);

/// The one secret that may be in a child's environment: a token that lets a
/// terminal's hooks report status, and is worth nothing once it has closed.
const HOOK_TOKEN: &str = "GOOBER_HOOK_TOKEN";

/// Parts of names that people give to variables with secrets in them.
const SECRET_NAMES: [&str; 8] = [
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "PASSPHRASE",
    "CREDENTIAL",
    "API_KEY",
    "PRIVATE_KEY",
];

/// Why a process was not started.
#[derive(Debug)]
pub enum SpawnError {
    /// The program is not named by an absolute path. Looking it up would let
    /// the environment decide what runs.
    NotAbsolute(PathBuf),
    /// The working directory is not a directory. Which one is for the caller to
    /// say: a user's path does not belong in a log.
    Directory,
    /// An argument, a path or a variable that cannot be passed on: it has a
    /// zero byte in it, or is the name of a variable and empty or with a "=".
    Malformed(&'static str),
    /// A variable with this name would hold a secret.
    SecretName(String),
    /// The system refused, for example because the program does not exist.
    System(PathBuf, io::Error),
}

impl SpawnError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAbsolute(_) => "program_not_absolute",
            Self::Directory => "working_directory_missing",
            Self::Malformed(_) => "malformed_argument",
            Self::SecretName(_) => "secret_in_environment",
            Self::System(..) => "spawn_failed",
        }
    }
}

impl fmt::Display for SpawnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.code())?;
        match self {
            Self::NotAbsolute(path) => write!(f, "{} is not an absolute path", path.display()),
            Self::Directory => f.write_str("the working directory is not there"),
            Self::Malformed(what) => write!(f, "{what} cannot be passed to a program"),
            Self::SecretName(name) => write!(f, "{name} may not be given to a program"),
            Self::System(program, err) => write!(f, "{}: {err}", program.display()),
        }
    }
}

impl error::Error for SpawnError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::System(_, err) => Some(err),
            _ => None,
        }
    }
}

/// The whole environment of a child. It starts empty, and nothing gets into it
/// without being named.
///
/// Every process of the same user can read it, so a secret must not be in it.
/// Names that sound like one are refused. That catches a mistake, not somebody
/// who gives a key another name.
#[derive(Clone, Default)]
pub struct Environment(BTreeMap<OsString, OsString>);

impl Environment {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(mut self, name: &str, value: impl AsRef<OsStr>) -> Result<Self, SpawnError> {
        if name.is_empty() || name.contains('=') {
            return Err(SpawnError::Malformed("the name of a variable"));
        }
        let upper = name.to_ascii_uppercase();
        if name != HOOK_TOKEN && SECRET_NAMES.iter().any(|part| upper.contains(part)) {
            return Err(SpawnError::SecretName(name.to_owned()));
        }
        self.0.insert(name.into(), value.as_ref().to_owned());
        Ok(self)
    }

    /// Copy these from the engine's own environment, where they are set.
    pub fn inherit<'a>(
        mut self,
        names: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self, SpawnError> {
        for name in names {
            if let Some(value) = std::env::var_os(name) {
                self = self.set(name, value)?;
            }
        }
        Ok(self)
    }

    /// How many bytes it takes up in the child.
    pub fn size(&self) -> usize {
        let pairs = self.0.iter();
        // With the "=" between them and the zero behind them.
        pairs
            .map(|(name, value)| name.len() + value.len() + 2)
            .sum()
    }
}

/// Shows names only.
impl fmt::Debug for Environment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

/// What a standard descriptor of a child is.
#[derive(Debug, Default)]
pub enum Stream {
    /// Nothing to read, and what is written is gone.
    #[default]
    Null,
    /// The other end is in [`Child`].
    Pipe,
    /// An open file or anything else with a descriptor.
    File(OwnedFd),
}

/// A program to start.
///
/// Arguments go to the program exactly as given; no shell looks at them. They
/// are visible to every user in the list of processes.
///
/// ```no_run
/// # use goober_engine::spawn::{Environment, Program, SpawnError, Stream};
/// # async fn run() -> Result<(), Box<dyn std::error::Error>> {
/// let env = Environment::new().inherit(["HOME", "PATH"])?;
/// let mut git = Program::new("/usr/bin/git", env)
///     .args(["status", "--porcelain"])
///     .dir("/tmp")
///     .stdout(Stream::Pipe)
///     .spawn()?;
/// let output = git.stdout.take();
/// // Read `output` to its end, and then:
/// let status = git.wait().await?;
/// # Ok(())
/// # }
/// ```
pub struct Program {
    path: PathBuf,
    args: Vec<OsString>,
    env: Environment,
    dir: Dir,
    stdio: Stdio,
}

enum Dir {
    Path(PathBuf),
    Open(OwnedFd),
}

enum Stdio {
    Streams([Stream; 3]),
    Terminal(PathBuf),
}

/// Leaves out the arguments and the directory, which can be what a user wrote.
impl fmt::Debug for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Program")
            .field("path", &self.path)
            .field("args", &self.args.len())
            .field("env", &self.env)
            .finish_non_exhaustive()
    }
}

impl Program {
    /// `path` must be absolute. The working directory is `/` unless set.
    pub fn new(path: impl Into<PathBuf>, env: Environment) -> Self {
        Self {
            path: path.into(),
            args: Vec::new(),
            env,
            dir: Dir::Path(PathBuf::from("/")),
            stdio: Stdio::Streams(Default::default()),
        }
    }

    pub fn args(mut self, args: impl IntoIterator<Item = impl Into<OsString>>) -> Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.dir = Dir::Path(dir.into());
        self
    }

    /// Start in this directory, whatever its path leads to by then. For one
    /// that was looked at before.
    pub fn open_dir(mut self, dir: OwnedFd) -> Self {
        self.dir = Dir::Open(dir);
        self
    }

    pub fn stdin(self, stream: Stream) -> Self {
        self.stream(0, stream)
    }

    pub fn stdout(self, stream: Stream) -> Self {
        self.stream(1, stream)
    }

    pub fn stderr(self, stream: Stream) -> Self {
        self.stream(2, stream)
    }

    fn stream(mut self, number: usize, stream: Stream) -> Self {
        let mut streams = match self.stdio {
            Stdio::Streams(streams) => streams,
            Stdio::Terminal(_) => Default::default(),
        };
        streams[number] = stream;
        self.stdio = Stdio::Streams(streams);
        self
    }

    /// Run in the terminal with this path (`/dev/ttys...`), in a session of its
    /// own that the terminal controls. Takes the place of all three streams.
    pub fn terminal(mut self, device: impl Into<PathBuf>) -> Self {
        self.stdio = Stdio::Terminal(device.into());
        self
    }

    /// Start it on `pty` and let a [`Terminal`] look after it.
    ///
    /// The terminal decides when the program is signalled and collected, and
    /// this module does it, so there is one owner of the process as with any
    /// other child.
    pub fn host(self, pty: Pty, grid: GridMode) -> Result<Terminal, HostError> {
        let child = self.terminal(pty.device()).spawn()?;
        let hosted = Hosted {
            pid: child.pid,
            child: Mutex::new(child),
        };
        Ok(Terminal::host(pty, Box::new(hosted), grid)?)
    }

    /// Start it. With a [`Stream::Pipe`] this must be called inside the engine's
    /// async runtime.
    pub fn spawn(self) -> Result<Child, SpawnError> {
        if !self.path.is_absolute() {
            return Err(SpawnError::NotAbsolute(self.path));
        }
        let path = c_string(self.path.as_os_str(), "the program's path")?;
        let mut argv = vec![path.clone()];
        for arg in &self.args {
            argv.push(c_string(arg, "an argument")?);
        }
        let mut envp = Vec::new();
        for (name, value) in &self.env.0 {
            let pair = [name.as_os_str(), value.as_os_str()].join(OsStr::new("="));
            envp.push(c_string(&pair, "a variable")?);
        }
        let failed = |err| SpawnError::System(self.path.clone(), err);

        let mut setup = Setup::new().map_err(failed)?;
        match &self.dir {
            Dir::Path(dir) => {
                // The system would report this like a program that does not
                // exist.
                if !dir.is_dir() {
                    return Err(SpawnError::Directory);
                }
                let dir = c_string(dir.as_os_str(), "the working directory")?;
                setup.change_dir(&dir).map_err(failed)?;
            }
            Dir::Open(dir) => setup.change_dir_to(dir.as_raw_fd()).map_err(failed)?,
        }
        let mut child = Child {
            pid: Pid::from_raw(0),
            status: None,
            stdin: None,
            stdout: None,
            stderr: None,
        };
        // The child's ends of the pipes. Closed here once it has them.
        let mut theirs = Vec::new();
        let terminal = match self.stdio {
            Stdio::Terminal(device) => {
                let device = c_string(device.as_os_str(), "the terminal's path")?;
                setup.open(0, &device).map_err(failed)?;
                setup.duplicate(0, 1).map_err(failed)?;
                setup.duplicate(0, 2).map_err(failed)?;
                Some(device)
            }
            Stdio::Streams(streams) => {
                for (number, stream) in (0..).zip(streams) {
                    let end = match stream {
                        Stream::Null => {
                            setup.open(number, c"/dev/null").map_err(failed)?;
                            continue;
                        }
                        Stream::File(file) => file,
                        Stream::Pipe => child.pipe(number).map_err(failed)?,
                    };
                    // Above the standard ones, or an earlier line of the setup
                    // would have replaced it by the time it is duplicated.
                    let end = if end.as_raw_fd() > 2 {
                        end
                    } else {
                        end.try_clone().map_err(failed)?
                    };
                    setup.duplicate(end.as_raw_fd(), number).map_err(failed)?;
                    theirs.push(end);
                }
                None
            }
        };
        let started = match &terminal {
            None => setup.start(&path, &argv, &envp),
            Some(device) => setup.start_in_terminal(&path, &argv, &envp, device),
        };
        child.pid = started.map_err(failed)?;
        drop(theirs);
        Ok(child)
    }
}

fn c_string(text: &OsStr, what: &'static str) -> Result<CString, SpawnError> {
    CString::new(text.as_bytes()).map_err(|_| SpawnError::Malformed(what))
}

/// A process the engine started, and the group it leads.
///
/// Dropping it kills the group. Processes that left the group, as daemons and
/// the jobs of an interactive shell do, are not found this way.
#[derive(Debug)]
pub struct Child {
    /// Also the number of the group. 0 until the child has started.
    ///
    /// The leader is reaped last. Until then its number, and so the group's,
    /// cannot belong to anybody else, and a signal cannot go astray.
    pid: Pid,
    /// Set once the leader has been reaped.
    status: Option<ExitStatus>,
    pub stdin: Option<pipe::Sender>,
    pub stdout: Option<pipe::Receiver>,
    pub stderr: Option<pipe::Receiver>,
}

impl Child {
    pub fn id(&self) -> i32 {
        self.pid.as_raw()
    }

    /// Wait until the program has ended, end what is left of its group, and
    /// reap it. It can be given up and called again.
    ///
    /// Read the pipes to their end first, or at the same time: a program that
    /// cannot write does not end.
    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        if let Some(status) = self.status {
            return Ok(status);
        }
        // Before the first look, so that no news is missed. It does not say
        // who ended, so everybody who waits looks again.
        let mut news = signal(SignalKind::child())?;
        while !has_ended(self.pid, libc::WNOHANG)? {
            news.recv().await;
        }
        self.collect()
    }

    /// The program has ended. End what is left of its group and reap it.
    fn collect(&mut self) -> io::Result<ExitStatus> {
        self.signal(Signal::SIGKILL);
        let status = reap(self.pid, 0)?.ok_or_else(|| io::Error::other("no status"))?;
        self.status = Some(status);
        Ok(status)
    }

    /// Send `signal` to the group, give all of it `grace` to end, and then kill
    /// what is left. Returns how the program itself ended.
    pub async fn stop(&mut self, signal: Signal, grace: Duration) -> io::Result<ExitStatus> {
        self.signal(signal);
        // One that is suspended would not notice.
        self.signal(Signal::SIGCONT);
        let started = Instant::now();
        while self.is_running() && started.elapsed() < grace {
            tokio::time::sleep(STOP_POLL).await;
        }
        self.signal(Signal::SIGKILL);
        self.wait().await
    }

    /// Send `signal` to every process of the group. Does nothing once the
    /// program has been waited for.
    pub fn signal(&self, signal: Signal) {
        if self.is_held() {
            // Fails for a process that is not a child of this one, or no
            // longer. Every test of the engine runs with this.
            debug_assert!(
                has_ended(self.pid, libc::WNOHANG).is_ok(),
                "a signal for a process that was given back"
            );
            // Fails when all of them have ended.
            let _ = killpg(self.pid, signal);
        }
    }

    /// Tell the jobs of a shell that its terminal is going away. The shell does
    /// that itself when it is hung up, but not when it is killed, and once it is
    /// gone nobody knows which jobs were on its terminal.
    fn hang_up_jobs(&self) {
        if self.is_held() {
            for job in Kernel.jobs(self.pid) {
                // Fails when all of it has ended.
                let _ = killpg(job, Signal::SIGHUP);
                let _ = killpg(job, Signal::SIGCONT);
            }
        }
    }

    /// Whether any process of the group is still running.
    fn is_running(&self) -> bool {
        // The leader counts as a member until it is reaped, but macOS refuses
        // to signal a group in which every process has ended.
        self.is_held() && killpg(self.pid, None).is_ok()
    }

    /// Whether the number still stands for this child.
    fn is_held(&self) -> bool {
        self.pid.as_raw() > 0 && self.status.is_none()
    }

    /// Make a pipe for descriptor `number`, keep one end and return the other.
    fn pipe(&mut self, number: RawFd) -> io::Result<OwnedFd> {
        let (reader, writer) = io::pipe()?;
        Ok(match number {
            0 => {
                self.stdin = Some(pipe::Sender::from_owned_fd(writer.into())?);
                reader.into()
            }
            number => {
                let ours = Some(pipe::Receiver::from_owned_fd(reader.into())?);
                match number {
                    1 => self.stdout = ours,
                    _ => self.stderr = ours,
                }
                writer.into()
            }
        })
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        if !self.is_held() {
            return;
        }
        self.signal(Signal::SIGKILL);
        let pid = self.pid;
        if let Ok(None) = reap(pid, libc::WNOHANG) {
            // It is ending. A thread can wait for it even while the engine's
            // runtime is being shut down.
            let reaper = std::thread::Builder::new().name("goober-reap".to_owned());
            let _ = reaper.spawn(move || reap(pid, 0));
        }
    }
}

/// A child that a terminal looks after.
///
/// The terminal's thread waits in [`Process::wait`] while any other may call
/// [`Process::end`]. Whoever signals and whoever reaps holds the lock, and the
/// [`Child`] knows whether it was reaped. So a signal either comes first, when
/// the number still belongs to the child even if it has ended, or not at all.
struct Hosted {
    pid: Pid,
    child: Mutex<Child>,
}

impl Hosted {
    fn child(&self) -> MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Process for Hosted {
    fn id(&self) -> i32 {
        self.pid.as_raw()
    }

    fn end(&self, how: End) {
        let child = self.child();
        match how {
            End::HangUp => {
                child.signal(Signal::SIGHUP);
                // One that is suspended would not notice.
                child.signal(Signal::SIGCONT);
            }
            End::Kill => {
                child.hang_up_jobs();
                child.signal(Signal::SIGKILL);
            }
        }
    }

    fn wait(&self) -> goober_pty::ExitStatus {
        // Not under the lock, because it can take a long time. It leaves the
        // child to be reaped, so nobody else can get the number meanwhile.
        let ended = has_ended(self.pid, 0);
        let status = ended.and_then(|_| self.child().collect());
        match status.map(|status| (status.code(), status.signal())) {
            Ok((Some(code), _)) => goober_pty::ExitStatus::Code(code.unsigned_abs()),
            Ok((_, Some(number))) => {
                goober_pty::ExitStatus::Signal(match Signal::try_from(number) {
                    Ok(signal) => signal.as_str().to_owned(),
                    Err(_) => number.to_string(),
                })
            }
            _ => goober_pty::ExitStatus::Unknown,
        }
    }
}

/// Why there is no terminal with the program.
#[derive(Debug)]
pub enum HostError {
    Spawn(SpawnError),
    Pty(PtyError),
}

impl HostError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Spawn(err) => err.code(),
            Self::Pty(err) => err.code(),
        }
    }
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(err) => err.fmt(f),
            Self::Pty(err) => err.fmt(f),
        }
    }
}

impl error::Error for HostError {}

impl From<SpawnError> for HostError {
    fn from(err: SpawnError) -> Self {
        Self::Spawn(err)
    }
}

impl From<PtyError> for HostError {
    fn from(err: PtyError) -> Self {
        Self::Pty(err)
    }
}

/// End a group that an earlier engine started and did not get to end. Its number
/// can stand for somebody else by now, so nothing is done unless the program that
/// leads it started just then. Returns whether something was ended.
pub(crate) fn end_left(pid: i32, started: Ticks) -> bool {
    // 0 and 1 stand for the engine's own group and for everything.
    pid > 1
        && Kernel.started(pid) == Some(started)
        && killpg(Pid::from_raw(pid), Signal::SIGKILL).is_ok()
}

/// Whether the process has ended. Leaves it to be reaped. Waits for it unless
/// `flags` is `WNOHANG`.
fn has_ended(pid: Pid, flags: c_int) -> io::Result<bool> {
    loop {
        // SAFETY: a record of plain integers and pointers, for which zeros are
        // valid. The call is given a valid place for it.
        let (result, info) = unsafe {
            let mut info: libc::siginfo_t = zeroed();
            let flags = libc::WEXITED | libc::WNOWAIT | flags;
            let id = pid.as_raw() as libc::id_t;
            (libc::waitid(libc::P_PID, id, &mut info, flags), info)
        };
        if result == 0 {
            return Ok(info.si_pid != 0);
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

/// Take the exit status of a child. `None` when it is still running, which is
/// possible only with `WNOHANG`.
fn reap(pid: Pid, flags: c_int) -> io::Result<Option<ExitStatus>> {
    loop {
        let mut status = 0;
        // SAFETY: the call is given a valid place for one integer.
        match unsafe { libc::waitpid(pid.as_raw(), &mut status, flags) } {
            0 => return Ok(None),
            -1 => {
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::Interrupted {
                    return Err(err);
                }
            }
            _ => return Ok(Some(ExitStatus::from_raw(status))),
        }
    }
}

/// What the kernel does in the child before the program runs.
struct Setup {
    attributes: libc::posix_spawnattr_t,
    actions: libc::posix_spawn_file_actions_t,
}

impl Setup {
    fn new() -> io::Result<Self> {
        let mut attributes = MaybeUninit::uninit();
        let mut actions = MaybeUninit::uninit();
        // SAFETY: both calls fill the place they are given, and each value is
        // used only after its call succeeded. When the second one fails the
        // first value is destroyed once and never used again.
        unsafe {
            check(libc::posix_spawnattr_init(attributes.as_mut_ptr()))?;
            if let Err(err) = check(libc::posix_spawn_file_actions_init(actions.as_mut_ptr())) {
                libc::posix_spawnattr_destroy(attributes.as_mut_ptr());
                return Err(err);
            }
            Ok(Self {
                attributes: attributes.assume_init(),
                actions: actions.assume_init(),
            })
        }
    }

    fn change_dir(&mut self, dir: &CStr) -> io::Result<()> {
        // SAFETY: the actions are initialized, and the path is copied.
        check(unsafe {
            libc::posix_spawn_file_actions_addchdir_np(&mut self.actions, dir.as_ptr())
        })
    }

    fn change_dir_to(&mut self, dir: RawFd) -> io::Result<()> {
        // SAFETY: the actions are initialized. A number that is not an open
        // directory makes the start fail and nothing worse.
        check(unsafe { libc::posix_spawn_file_actions_addfchdir_np(&mut self.actions, dir) })
    }

    /// Open `path` for reading and writing as descriptor `number`.
    fn open(&mut self, number: RawFd, path: &CStr) -> io::Result<()> {
        // SAFETY: the actions are initialized, and the path is copied.
        check(unsafe {
            libc::posix_spawn_file_actions_addopen(
                &mut self.actions,
                number,
                path.as_ptr(),
                libc::O_RDWR,
                0,
            )
        })
    }

    /// Make descriptor `number` a copy of `from`.
    fn duplicate(&mut self, from: RawFd, number: RawFd) -> io::Result<()> {
        // SAFETY: the actions are initialized. Numbers that are not open make
        // the start fail and nothing worse.
        check(unsafe { libc::posix_spawn_file_actions_adddup2(&mut self.actions, from, number) })
    }

    /// What every program starts with, whoever its leader is: no descriptors but
    /// the named ones, and signals as if nothing had ever touched them.
    fn prepare(&mut self, more: c_int) -> io::Result<()> {
        let flags = libc::POSIX_SPAWN_CLOEXEC_DEFAULT
            | libc::POSIX_SPAWN_SETSIGDEF
            | libc::POSIX_SPAWN_SETSIGMASK
            | more;
        let attributes = &mut self.attributes;
        // SAFETY: the attributes are initialized, and the sets are copied.
        unsafe {
            check(libc::posix_spawnattr_setflags(attributes, flags as c_short))?;
            // Rust programs ignore SIGPIPE, and a child would inherit that.
            let all = SigSet::all();
            check(libc::posix_spawnattr_setsigdefault(
                attributes,
                all.as_ref(),
            ))?;
            let none = SigSet::empty();
            check(libc::posix_spawnattr_setsigmask(attributes, none.as_ref()))?;
            // 0 is a new group with the child's own number.
            check(libc::posix_spawnattr_setpgroup(attributes, 0))
        }
    }

    /// Start the program as the leader of a process group.
    fn start(mut self, path: &CStr, argv: &[CString], envp: &[CString]) -> io::Result<Pid> {
        self.prepare(libc::POSIX_SPAWN_SETPGROUP)?;
        let mut pid = 0;
        check(self.spawn(&mut pid, path, &pointers(argv), &pointers(envp)))?;
        Ok(Pid::from_raw(pid))
    }

    /// Only system calls, and nothing that could take a lock.
    fn spawn(
        &self,
        pid: &mut libc::pid_t,
        path: &CStr,
        argv: &[*mut c_char],
        envp: &[*mut c_char],
    ) -> c_int {
        // SAFETY: the attributes and actions are initialized. Both lists come
        // from `pointers`: they end with a null pointer, and their strings
        // outlive the call, which does not change them.
        unsafe {
            libc::posix_spawn(
                pid,
                path.as_ptr(),
                &self.actions,
                &self.attributes,
                argv.as_ptr(),
                envp.as_ptr(),
            )
        }
    }

    /// Start the program as the leader of a session that the terminal `device`
    /// controls.
    ///
    /// macOS lets only a process itself take a terminal, and `posix_spawn` has
    /// nothing to ask for that. So this makes a copy of the engine, which takes
    /// the terminal and then turns into the program. It does so by
    /// `posix_spawn` with the same rules as everything else here, so the
    /// program gets no more of the engine than any other child.
    fn start_in_terminal(
        mut self,
        path: &CStr,
        argv: &[CString],
        envp: &[CString],
        device: &CStr,
    ) -> io::Result<Pid> {
        self.prepare(libc::POSIX_SPAWN_SETEXEC)?;
        let (argv, envp) = (pointers(argv), pointers(envp));
        let (mut failure, report) = io::pipe()?;
        // The copy must not run the engine's signal handlers.
        let before = SigSet::all().thread_swap_mask(SigmaskHow::SIG_SETMASK)?;
        // SAFETY: the copy has one thread, and whatever lock another one held
        // stays held in it. So until it is the program it only makes system
        // calls, on memory that was made ready before, and never returns.
        let pid = unsafe {
            let pid = libc::fork();
            if pid == 0 {
                let code = self.become_program(path, &argv, &envp, device);
                let code = code.to_ne_bytes();
                libc::write(report.as_raw_fd(), code.as_ptr().cast(), code.len());
                libc::_exit(127);
            }
            pid
        };
        let forked = match pid {
            -1 => Err(io::Error::last_os_error()),
            pid => Ok(Pid::from_raw(pid)),
        };
        // Cannot fail: it was the mask a moment ago.
        let _ = before.thread_set_mask();
        drop(report);
        let pid = forked?;

        // The pipe closes when the copy has become the program, or brings the
        // reason why it could not.
        let mut code = [0; size_of::<c_int>()];
        match failure.read_exact(&mut code) {
            Ok(()) => {
                let _ = reap(pid, 0);
                Err(io::Error::from_raw_os_error(c_int::from_ne_bytes(code)))
            }
            Err(_) => Ok(pid),
        }
    }

    /// In the copy of the engine. Returns only when something fails, and then
    /// the error.
    fn become_program(
        &self,
        path: &CStr,
        argv: &[*mut c_char],
        envp: &[*mut c_char],
        device: &CStr,
    ) -> c_int {
        // SAFETY: plain system calls. The path ends with a zero.
        unsafe {
            if libc::setsid() == -1 {
                return errno();
            }
            let terminal = libc::open(device.as_ptr(), libc::O_RDWR);
            if terminal == -1 || libc::ioctl(terminal, TIOCSCTTY, 0) == -1 {
                return errno();
            }
        }
        // The program opens the terminal once more as its standard input, and
        // this descriptor is closed with all the others.
        let mut unused = 0;
        self.spawn(&mut unused, path, argv, envp)
    }
}

/// The error of the last system call. Takes no lock and no memory.
fn errno() -> c_int {
    // SAFETY: the pointer is always valid for the calling thread.
    unsafe { *libc::__error() }
}

impl Drop for Setup {
    fn drop(&mut self) {
        // SAFETY: both are initialized and not used after this.
        unsafe {
            libc::posix_spawn_file_actions_destroy(&mut self.actions);
            libc::posix_spawnattr_destroy(&mut self.attributes);
        }
    }
}

fn pointers(strings: &[CString]) -> Vec<*mut c_char> {
    let strings = strings.iter().map(|string| string.as_ptr().cast_mut());
    strings.chain([ptr::null_mut()]).collect()
}

/// These functions return the error instead of setting `errno`.
fn check(result: c_int) -> io::Result<()> {
    match result {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code)),
    }
}

// Passed between threads with everything else a task owns.
const _: () = {
    const fn sendable<T: Send + Sync>() {}
    sendable::<Child>();
    sendable::<Program>();
};
