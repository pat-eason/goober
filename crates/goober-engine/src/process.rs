//! Facts about other processes, from the kernel.
#![allow(unsafe_code)]

use std::collections::BTreeSet;
use std::io;
use std::mem::{MaybeUninit, size_of, size_of_val};

use nix::errno::Errno;
use nix::unistd::{Pid, getpgid, getsid};

/// A moment on the kernel's monotonic clock, in its own ticks. Wall-clock time
/// would do until someone, or a time server, sets the clock back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Ticks(pub(crate) u64);

impl Ticks {
    #[allow(deprecated)] // One call is not worth a second bindings crate.
    pub(crate) fn now() -> Self {
        // SAFETY: takes nothing, touches no memory of ours and cannot fail.
        Self(unsafe { libc::mach_absolute_time() })
    }
}

/// Where facts about processes come from. Tests put a made-up table here.
pub(crate) trait Processes {
    /// The parent's pid, or `None` when there is no such process.
    fn parent(&self, pid: i32) -> Option<i32>;
    /// When the process started, or `None` when there is no such process or it
    /// belongs to another user.
    fn started(&self, pid: i32) -> Option<Ticks>;
}

pub(crate) struct Kernel;

/// "Process is working its way in exit()". From `sys/proc_info.h`; the `libc`
/// crate does not have it.
const PROC_FLAG_INEXIT: u32 = 4;

/// "Process debugging or suspension." From `sys/proc.h`.
const SSTOP: u32 = 4;

/// "The processes of this terminal" and "of this parent". From
/// `sys/proc_info.h` as well.
const PROC_TTY_ONLY: u32 = 3;
const PROC_PPID_ONLY: u32 = 6;

/// How much a process has done: counts that only grow while it does anything.
/// Two that are equal say that it did nothing in between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Progress {
    /// Its threads that run or wait for a processor. None of them when it waits
    /// for something to happen.
    pub(crate) running: i32,
    pub(crate) calls: [i32; 2],
    pub(crate) switches: i32,
}

/// Only to tell whether two are the same. It says nothing about what is run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Build(pub(crate) [u8; 16]);

impl Kernel {
    /// Whether the process has finished and is not gone yet. On a terminal it
    /// stays like that until everything it printed has been read.
    pub(crate) fn is_exiting(&self, pid: i32) -> bool {
        self.record(pid)
            .is_some_and(|it| it.pbi_flags & PROC_FLAG_INEXIT != 0)
    }

    /// Whether a signal has stopped the process, such as that of Ctrl-Z. It does
    /// nothing until another one lets it go on.
    pub(crate) fn is_stopped(&self, pid: i32) -> bool {
        self.record(pid).is_some_and(|it| it.pbi_status == SSTOP)
    }

    /// The process groups in the session that `leader` leads on its terminal,
    /// without its own. To a shell these are its jobs. What has left the
    /// session, as a daemon does, is not among them. `leader` must not have been
    /// reaped, or its number may stand for somebody else.
    pub(crate) fn jobs(&self, leader: Pid) -> BTreeSet<Pid> {
        let Some(record) = self.record(leader.as_raw()) else {
            return BTreeSet::new();
        };
        let pids = list(PROC_TTY_ONLY, record.e_tdev).unwrap_or_default();
        let pids = pids.into_iter().map(|pid| Some(Pid::from_raw(pid)));
        // Without a terminal the list can be of anybody. The session cannot.
        pids.filter(|pid| getsid(*pid) == Ok(leader))
            .filter_map(|pid| getpgid(pid).ok())
            .filter(|group| *group != leader)
            .collect()
    }

    /// The children of a process. Those that have ended and that it has not
    /// asked about yet are among them.
    pub(crate) fn children(&self, parent: i32) -> io::Result<Vec<i32>> {
        list(PROC_PPID_ONLY, parent.unsigned_abs())
    }

    /// Every process in the session that `leader` leads on the terminal with
    /// this number, itself included. Whoever has left the session is not there.
    pub(crate) fn session(&self, leader: i32, terminal: u32) -> io::Result<Vec<i32>> {
        let leader = Pid::from_raw(leader);
        let mut found = Vec::new();
        for pid in list(PROC_TTY_ONLY, terminal)? {
            match getsid(Some(Pid::from_raw(pid))) {
                // The system uses the number of a terminal again while programs
                // of the one before are still there.
                Ok(session) if session != leader => {}
                Ok(_) => found.push(pid),
                // It has ended since.
                Err(Errno::ESRCH) => {}
                Err(err) => return Err(err.into()),
            }
        }
        Ok(found)
    }

    /// How much a process has done. Fails for one that is ending.
    pub(crate) fn progress(&self, pid: i32) -> io::Result<Progress> {
        let mut info = MaybeUninit::<libc::proc_taskinfo>::uninit();
        let size = size_of::<libc::proc_taskinfo>() as i32;
        // SAFETY: the buffer is valid for writes of the `size` bytes passed.
        let written = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTASKINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        if written != size {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the kernel filled the whole record, which is plain integers.
        let info = unsafe { info.assume_init() };
        Ok(Progress {
            running: info.pti_numrunning,
            calls: [info.pti_syscalls_unix, info.pti_syscalls_mach],
            switches: info.pti_csw,
        })
    }

    /// Which build of which program a process runs. It is the same for all that
    /// run it, and another one after `exec` has put another in its place.
    pub(crate) fn build(&self, pid: i32) -> io::Result<Build> {
        Ok(Build(usage(pid)?.ri_uuid))
    }

    fn record(&self, pid: i32) -> Option<libc::proc_bsdinfo> {
        let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let size = size_of::<libc::proc_bsdinfo>() as i32;
        // 1 asks for processes that are ending as well. Without it the kernel
        // says that there is no such process.
        // SAFETY: the buffer is valid for writes of the `size` bytes passed.
        let written = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                1,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        // SAFETY: when the kernel has filled the whole record it is plain
        // integers and characters.
        (written == size).then(|| unsafe { info.assume_init() })
    }
}

impl Processes for Kernel {
    fn parent(&self, pid: i32) -> Option<i32> {
        // The short record is the one the kernel gives out for every user's
        // processes. `login`, above most shells, runs as root.
        let mut info = MaybeUninit::<libc::proc_bsdshortinfo>::uninit();
        let size = size_of::<libc::proc_bsdshortinfo>() as i32;
        // SAFETY: the buffer is valid for writes of the `size` bytes passed.
        let written = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDT_SHORTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        if written != size {
            return None;
        }
        // SAFETY: the kernel filled the whole record, which is plain integers.
        let info = unsafe { info.assume_init() };
        i32::try_from(info.pbsi_ppid).ok()
    }

    fn started(&self, pid: i32) -> Option<Ticks> {
        Some(Ticks(usage(pid).ok()?.ri_proc_start_abstime))
    }
}

fn usage(pid: i32) -> io::Result<libc::rusage_info_v0> {
    let mut usage = MaybeUninit::<libc::rusage_info_v0>::uninit();
    // SAFETY: for this flavor the kernel writes one `rusage_info_v0`, which
    // is what the buffer holds. The parameter type is a C mistake: the
    // function takes the buffer itself, not a pointer to a pointer.
    let status =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V0, usage.as_mut_ptr().cast()) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so the record is filled. Plain integers.
    Ok(unsafe { usage.assume_init() })
}

/// The ids of the processes that the kernel has under `what`, which is of the
/// `kind`.
fn list(kind: u32, what: u32) -> io::Result<Vec<i32>> {
    let mut pids = vec![0_i32; 64];
    loop {
        let size = size_of_val(pids.as_slice()) as i32;
        // Zero is the answer for none and for a failure. Only the second one
        // leaves an error behind.
        Errno::clear();
        // SAFETY: the buffer is valid for writes of the `size` bytes passed.
        let written = unsafe { libc::proc_listpids(kind, what, pids.as_mut_ptr().cast(), size) };
        if written <= 0 && Errno::last_raw() != 0 {
            return Err(io::Error::last_os_error());
        }
        if written < size {
            let found = usize::try_from(written).unwrap_or(0);
            pids.truncate(found / size_of::<i32>());
            return Ok(pids);
        }
        pids.resize(pids.len() * 2, 0);
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn the_kernel_knows_parents_and_start_times() {
        let before = Ticks::now();
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("start cat");
        let after = Ticks::now();
        let pid = child.id() as i32;

        assert_eq!(Kernel.parent(pid), Some(std::process::id() as i32));
        let started = Kernel.started(pid).expect("start time");
        assert!(before <= started && started <= after, "{started:?}");

        drop(child.stdin.take());
        child.wait().expect("wait for cat");
        assert_eq!(Kernel.parent(pid), None);
        assert_eq!(Kernel.started(pid), None);
    }

    #[test]
    fn a_stopped_process_is_told_from_one_that_waits() {
        use nix::sys::signal::{Signal, kill};
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("start cat");
        let pid = child.id() as i32;
        let send = |signal| kill(nix::unistd::Pid::from_raw(pid), signal).expect("signal");
        let becomes = |stopped| {
            // A signal takes effect a moment after it was sent.
            for _ in 0..10_000 {
                if Kernel.is_stopped(pid) == stopped {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            panic!("it never became so: {stopped}");
        };
        assert!(!Kernel.is_stopped(pid));
        send(Signal::SIGSTOP);
        becomes(true);
        send(Signal::SIGCONT);
        becomes(false);
        drop(child.stdin.take());
        child.wait().expect("wait for cat");
        assert!(!Kernel.is_stopped(pid));
    }

    #[test]
    fn parents_of_other_users_processes_are_visible() {
        assert_eq!(Kernel.parent(1), Some(0), "launchd runs as root");
    }

    #[test]
    fn children_are_found_and_none_is_no_failure() {
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("start cat");
        let pid = child.id() as i32;
        let children = |of| Kernel.children(of).expect("a list");
        assert!(children(std::process::id() as i32).contains(&pid));
        assert!(children(pid).is_empty());
        drop(child.stdin.take());
        child.wait().expect("wait for cat");
        assert!(!children(std::process::id() as i32).contains(&pid));
        assert!(children(pid).is_empty());
        // Those of other users as well: a program under `sudo` is one.
        assert!(!children(1).is_empty());
    }

    #[test]
    fn a_program_that_waits_does_nothing() {
        use std::io::{Read, Write};
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start cat");
        let pid = child.id() as i32;
        let mut input = child.stdin.take().expect("piped");
        let mut output = child.stdout.take().expect("piped");
        let mut pass_on = || {
            input.write_all(b"text").expect("write");
            output.read_exact(&mut [0; 4]).expect("read");
        };
        let progress = || Kernel.progress(pid).expect("progress");
        // It waits for more once it has passed that on. How long that takes is
        // up to the machine.
        pass_on();
        let rested = (0..60_000).find_map(|_| {
            let before = progress();
            std::thread::sleep(std::time::Duration::from_millis(1));
            (before.running == 0 && progress() == before).then_some(before)
        });
        let rested = rested.expect("it does nothing while it waits");
        pass_on();
        assert_ne!(progress(), rested);

        drop((input, output));
        child.wait().expect("wait for cat");
        Kernel.progress(pid).expect_err("it is gone");
        Kernel.build(pid).err().expect("it is gone");
    }

    #[test]
    fn two_programs_are_told_apart_and_two_of_one_are_not() {
        let start = |program| {
            let mut command = Command::new(program);
            command.stdin(Stdio::piped()).stdout(Stdio::null());
            command.spawn().expect("start")
        };
        let mut all = ["/bin/cat", "/bin/cat", "/bin/sh"].map(start);
        let build = |at: usize| Kernel.build(all[at].id() as i32).expect("a build");
        assert!(build(0) == build(1));
        assert!(build(0) != build(2));
        for child in &mut all {
            drop(child.stdin.take());
            child.wait().expect("wait");
        }
    }
}
