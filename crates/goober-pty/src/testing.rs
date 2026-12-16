//! Starts programs on terminals for the tests of this crate. The engine has its
//! own way, which the engine's tests cover.
#![allow(dead_code, unsafe_code)] // Not every test uses all of it.

use std::fs::OpenOptions;
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};

use goober_pty::{End, ExitStatus, GridMode, Process, Pty, PtyError, TermSize, Terminal};
use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, ioctl_tiocsctty, kill_process_group, setsid, waitid,
};

pub const SIZE: TermSize = TermSize {
    cols: 120,
    rows: 40,
};

pub fn spawn(argv: &[&str]) -> Result<Terminal, PtyError> {
    spawn_as(argv, SIZE, GridMode::ScreenOnly)
}

pub fn spawn_as(argv: &[&str], size: TermSize, grid: GridMode) -> Result<Terminal, PtyError> {
    let pty = Pty::open(size)?;
    let program = start(&pty, argv, true)?;
    Terminal::host(pty, program, grid)
}

/// Start a program on `pty`, which controls it unless told otherwise.
pub fn start(pty: &Pty, argv: &[&str], controlled: bool) -> io::Result<Box<dyn Process>> {
    let side = || -> io::Result<Stdio> {
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        let flags = rustix::fs::OFlags::NOCTTY.bits() as i32;
        Ok(options.custom_flags(flags).open(pty.device())?.into())
    };
    let mut command = Command::new(argv[0]);
    command
        .args(&argv[1..])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TERM", "xterm-256color")
        .env("PS1", "$ ")
        .current_dir("/")
        .stdin(side()?)
        .stdout(side()?)
        .stderr(side()?);
    // SAFETY: two system calls and nothing else, which is allowed between
    // `fork` and `exec`.
    unsafe {
        command.pre_exec(move || {
            setsid()?;
            if controlled {
                ioctl_tiocsctty(rustix::stdio::stdin())?;
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    Ok(Box::new(Started {
        pid: Pid::from_child(&child),
        child: Mutex::new(Some(child)),
    }))
}

struct Started {
    pid: Pid,
    /// Gone once it was collected.
    child: Mutex<Option<Child>>,
}

impl Process for Started {
    fn id(&self) -> i32 {
        self.pid.as_raw_nonzero().get()
    }

    fn end(&self, how: End) {
        let child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        if child.is_some() {
            let signal = match how {
                End::HangUp => Signal::HUP,
                End::Kill => Signal::KILL,
            };
            let _ = kill_process_group(self.pid, signal);
        }
    }

    fn wait(&self) -> ExitStatus {
        // Not collected yet, so that the number stays taken until the lock is
        // held.
        let ended = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        let _ = waitid(WaitId::Pid(self.pid), ended);
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        let status = child.take().and_then(|mut child| child.wait().ok());
        let code = status.and_then(|status| status.code());
        let signal = status.and_then(|status| status.signal());
        match (code, signal) {
            (Some(code), _) => ExitStatus::Code(code.unsigned_abs()),
            (_, Some(signal)) => ExitStatus::Signal(signal.to_string()),
            _ => ExitStatus::Unknown,
        }
    }
}
