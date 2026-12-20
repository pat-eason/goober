//! Starting programs the way the user's own shell would.
//!
//! The engine is started by the app or by the system, so its environment is a
//! poor one: the `PATH` with the user's tools in it is set up by the start-up
//! files of their shell. So what the user runs is started through that shell,
//! as a login shell that is also interactive, because people put such things in
//! either kind of file.
//!
//! Nothing that anybody typed is ever part of what the shell reads. The text it
//! gets to run is always [`EXEC`], and the program and its arguments follow as
//! arguments.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use nix::unistd::{AccessFlags, Uid, User, access};

use crate::spawn::{Environment, Program, SpawnError};

/// Become the program given in the arguments.
const EXEC: &str = r#"exec "$@""#;

/// What the shell calls itself when it has to say that it cannot run something.
const NAME: &str = "goober";

/// Shells that understand [`EXEC`].
const POSIX_SHELLS: [&str; 5] = ["zsh", "bash", "sh", "ksh", "dash"];

/// The one that macOS gives to new users.
const FALLBACK: &str = "/bin/zsh";

/// Where programs are found before the start-up files have said anything.
const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// Passed on from the engine's environment. None of them is a secret:
/// `SSH_AUTH_SOCK` is the path of a socket.
const INHERITED: [&str; 6] = [
    "TMPDIR",
    "SSH_AUTH_SOCK",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "__CF_USER_TEXT_ENCODING",
];

/// The user, as far as a shell of theirs has to know.
#[derive(Debug, Clone)]
pub struct Login {
    name: String,
    home: PathBuf,
    shell: PathBuf,
}

impl Login {
    /// The user this engine runs as. `HOME` and `SHELL` count before what the
    /// system has on record, as they do everywhere else.
    pub fn current() -> Self {
        let user = User::from_uid(Uid::effective()).ok().flatten();
        let (name, home, shell) = user.map_or_else(
            || (String::new(), PathBuf::from("/"), PathBuf::from(FALLBACK)),
            |user| (user.name, user.dir, user.shell),
        );
        let given = |name: &str| {
            let path = std::env::var_os(name).map(PathBuf::from);
            path.filter(|path| path.is_absolute())
        };
        let usable = |shell: &PathBuf| shell.is_file() && access(shell, AccessFlags::X_OK).is_ok();
        let shells = [given("SHELL"), Some(shell)].into_iter().flatten();
        Self {
            name,
            home: given("HOME").unwrap_or(home),
            shell: shells
                .into_iter()
                .find(usable)
                .unwrap_or_else(|| FALLBACK.into()),
        }
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// What every program of the user starts with: who they are, the text
    /// encoding, and nothing else that the engine knows.
    pub fn environment(&self) -> Result<Environment, SpawnError> {
        let mut env = Environment::new()
            .set("HOME", &self.home)?
            .set("USER", &self.name)?
            .set("LOGNAME", &self.name)?
            .set("SHELL", &self.shell)?
            .set("PATH", PATH)?
            .inherit(INHERITED)?;
        // Without any of these, programs print question marks for every letter
        // that is not English.
        if ["LANG", "LC_ALL", "LC_CTYPE"]
            .iter()
            .all(|name| std::env::var_os(name).is_none())
        {
            env = env.set("LANG", "en_US.UTF-8")?;
        }
        Ok(env)
    }

    /// The shell itself, as a login shell.
    pub fn shell(&self, env: Environment) -> Program {
        Program::new(&self.shell, env).args(["-l"])
    }

    /// `argv`, found and run by the shell after its start-up files.
    ///
    /// Those files run on whatever the program is started on. They can print,
    /// ask, fail or never end, and then that is what the user sees.
    pub fn run(
        &self,
        env: Environment,
        argv: impl IntoIterator<Item = impl Into<OsString>>,
    ) -> Program {
        self.exec(env, true, argv)
    }

    /// The same for a program that has no terminal, because the engine itself
    /// reads what it prints.
    pub(crate) fn run_unseen(
        &self,
        env: Environment,
        argv: impl IntoIterator<Item = impl Into<OsString>>,
    ) -> Program {
        self.exec(env, !has_terminal(), argv).dir(&self.home)
    }

    fn exec(
        &self,
        env: Environment,
        interactive: bool,
        argv: impl IntoIterator<Item = impl Into<OsString>>,
    ) -> Program {
        let name = self.shell.file_name().unwrap_or_default();
        let shell = if POSIX_SHELLS.iter().any(|shell| name == *shell) {
            &self.shell
        } else {
            Path::new(FALLBACK)
        };
        Program::new(shell, env)
            .args(["-l"])
            .args(interactive.then_some("-i"))
            .args(["-c", EXEC, NAME])
            .args(argv)
    }
}

/// Whether the engine was started in a terminal and is still attached to it,
/// which happens only during development. An interactive shell without a terminal
/// of its own would want that one for itself, and wait for it for ever.
pub(crate) fn has_terminal() -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
        .open("/dev/tty")
        .is_ok()
}
