//! Facts about other processes, from the kernel.
#![allow(unsafe_code)]

use std::collections::BTreeSet;
use std::mem::{MaybeUninit, size_of, size_of_val};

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

/// "The processes of this terminal". From `sys/proc_info.h` as well.
const PROC_TTY_ONLY: u32 = 3;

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
        let mut pids = vec![0_i32; 64];
        loop {
            let size = size_of_val(pids.as_slice()) as i32;
            // SAFETY: the buffer is valid for writes of the `size` bytes passed.
            let written = unsafe {
                libc::proc_listpids(PROC_TTY_ONLY, record.e_tdev, pids.as_mut_ptr().cast(), size)
            };
            if written < size {
                let found = usize::try_from(written).unwrap_or(0);
                pids.truncate(found / size_of::<i32>());
                break;
            }
            pids.resize(pids.len() * 2, 0);
        }
        let pids = pids.into_iter().map(|pid| Some(Pid::from_raw(pid)));
        // Without a terminal the list can be of anybody. The session cannot.
        pids.filter(|pid| getsid(*pid) == Ok(leader))
            .filter_map(|pid| getpgid(pid).ok())
            .filter(|group| *group != leader)
            .collect()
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
        let mut usage = MaybeUninit::<libc::rusage_info_v0>::uninit();
        // SAFETY: for this flavor the kernel writes one `rusage_info_v0`, which
        // is what the buffer holds. The parameter type is a C mistake: the
        // function takes the buffer itself, not a pointer to a pointer.
        let status =
            unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V0, usage.as_mut_ptr().cast()) };
        if status != 0 {
            return None;
        }
        // SAFETY: the call succeeded, so the record is filled. Plain integers.
        let usage = unsafe { usage.assume_init() };
        Some(Ticks(usage.ri_proc_start_abstime))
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
}
