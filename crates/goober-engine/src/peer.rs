//! Who is on the other end of a connection, before a byte of it is read.
//!
//! The engine serves its own user, and refuses every process that descends from
//! it: those are the shells and agents running in its terminals.
//!
//! The kernel names the peer by pid, and a pid is a weak name. The process may
//! be gone, and its pid may belong to somebody else by now. So a pid counts
//! only if its process is older than the connection, and the chain of parents
//! counts only if two readings agree. Everything uncertain is refused. The app
//! simply connects again.
//!
//! `docs/PROTOCOL.md` lists what this cannot catch.

use std::fmt;
use std::os::fd::AsFd;

use nix::sys::socket::{getsockopt, sockopt};
use nix::unistd::geteuid;

use crate::process::{Processes, Ticks};

/// Deeper process trees than this are refused rather than followed.
const MAX_DEPTH: usize = 256;

/// Why a connection was turned away. [`Refusal::code`] goes into the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Another user's process.
    ForeignUser,
    /// The engine itself, or a process that descends from it.
    Descendant,
    /// The process is gone, its pid was reused, or its ancestry changed while
    /// it was being read.
    Unidentified,
    /// Another process took over the connection during the handshake.
    Changed,
}

impl Refusal {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::ForeignUser => "foreign_user",
            Self::Descendant => "descends_from_engine",
            Self::Unidentified => "unidentified",
            Self::Changed => "peer_changed",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// A peer that passed the checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Peer {
    pub(crate) pid: i32,
    started: Ticks,
}

/// What peers are checked against: the engine's own process.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Gatekeeper {
    uid: u32,
    pid: i32,
}

impl Gatekeeper {
    pub(crate) fn this_process() -> Self {
        Self {
            uid: geteuid().as_raw(),
            pid: std::process::id() as i32,
        }
    }

    /// For tests, which cannot become another user, and which connect from the
    /// process that plays the engine.
    #[cfg(test)]
    pub(crate) fn pretend(uid: u32, pid: i32) -> Self {
        Self { uid, pid }
    }

    /// Check the peer of `socket`, which was accepted at `accepted`.
    pub(crate) fn admit(
        &self,
        socket: &impl AsFd,
        accepted: Ticks,
        processes: &impl Processes,
    ) -> Result<Peer, Refusal> {
        // Both calls fail once the other side has closed.
        let user = getsockopt(socket, sockopt::LocalPeerCred).or(Err(Refusal::Unidentified))?;
        if user.uid() != self.uid {
            return Err(Refusal::ForeignUser);
        }
        let pid = getsockopt(socket, sockopt::LocalPeerPid).or(Err(Refusal::Unidentified))?;
        self.judge(pid, accepted, processes)
    }

    /// Check again that `peer` is still the one using `socket`. The kernel
    /// reports the last process that used the other end, so this sees a
    /// connection that was inherited or passed on.
    pub(crate) fn confirm(
        &self,
        socket: &impl AsFd,
        accepted: Ticks,
        peer: Peer,
        processes: &impl Processes,
    ) -> Result<(), Refusal> {
        if self.admit(socket, accepted, processes)? == peer {
            Ok(())
        } else {
            Err(Refusal::Changed)
        }
    }

    fn judge(
        &self,
        pid: i32,
        accepted: Ticks,
        processes: &impl Processes,
    ) -> Result<Peer, Refusal> {
        let (started, chain) = identify(pid, accepted, processes)?;
        if chain.contains(&self.pid) {
            return Err(Refusal::Descendant);
        }
        Ok(Peer { pid, started })
    }

    /// The number of the process at the other end of `socket`, if it is of this
    /// user. Only [`lineage`] says more about it.
    pub(crate) fn pid(&self, socket: &impl AsFd) -> Result<i32, Refusal> {
        let user = getsockopt(socket, sockopt::LocalPeerCred).or(Err(Refusal::Unidentified))?;
        if user.uid() != self.uid {
            return Err(Refusal::ForeignUser);
        }
        getsockopt(socket, sockopt::LocalPeerPid).or(Err(Refusal::Unidentified))
    }
}

/// A process that connected before `accepted`, and all its ancestors, itself
/// first. For the socket of hooks, which only descendants of the engine have a
/// use for.
pub(crate) fn lineage(
    pid: i32,
    accepted: Ticks,
    processes: &impl Processes,
) -> Result<Vec<i32>, Refusal> {
    identify(pid, accepted, processes).map(|(_, chain)| chain)
}

/// When a process started, and the process with its ancestors.
fn identify(
    pid: i32,
    accepted: Ticks,
    processes: &impl Processes,
) -> Result<(Ticks, Vec<i32>), Refusal> {
    let started = processes.started(pid).ok_or(Refusal::Unidentified)?;
    if started > accepted {
        return Err(Refusal::Unidentified);
    }
    // A process keeps its parent for as long as that parent lives. So if the
    // second reading finds the same chain, every pid in the first one still
    // named the process it was read from.
    let chain = ancestry(pid, processes)?;
    if ancestry(pid, processes)? != chain || processes.started(pid) != Some(started) {
        return Err(Refusal::Unidentified);
    }
    Ok((started, chain))
}

/// `pid` and its ancestors, up to but not including launchd.
fn ancestry(pid: i32, processes: &impl Processes) -> Result<Vec<i32>, Refusal> {
    let mut chain = Vec::new();
    let mut at = pid;
    while at > 1 {
        if chain.len() == MAX_DEPTH {
            return Err(Refusal::Unidentified);
        }
        chain.push(at);
        at = processes.parent(at).ok_or(Refusal::Unidentified)?;
    }
    Ok(chain)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::process::Kernel;

    const ENGINE: i32 = 100;
    const ACCEPTED: Ticks = Ticks(50);

    /// `(pid, parent, start)`
    type Row = (i32, i32, u64);

    /// A process table that turns into another one after some lookups.
    struct Table {
        now: Vec<Row>,
        later: Vec<Row>,
        lookups_left: Cell<u32>,
    }

    impl Table {
        fn new(rows: &[Row]) -> Self {
            Self::changing(rows, rows, u32::MAX)
        }

        fn changing(now: &[Row], later: &[Row], after: u32) -> Self {
            Self {
                now: now.to_vec(),
                later: later.to_vec(),
                lookups_left: Cell::new(after),
            }
        }

        fn get(&self, pid: i32) -> Option<(i32, u64)> {
            let left = self.lookups_left.get();
            self.lookups_left.set(left.saturating_sub(1));
            let rows = if left > 0 { &self.now } else { &self.later };
            let row = rows.iter().find(|row| row.0 == pid);
            row.map(|(_, parent, started)| (*parent, *started))
        }
    }

    impl Processes for Table {
        fn parent(&self, pid: i32) -> Option<i32> {
            self.get(pid).map(|(parent, _)| parent)
        }

        fn started(&self, pid: i32) -> Option<Ticks> {
            self.get(pid).map(|(_, started)| Ticks(started))
        }
    }

    fn judge(pid: i32, table: &Table) -> Result<Peer, Refusal> {
        Gatekeeper::pretend(501, ENGINE).judge(pid, ACCEPTED, table)
    }

    #[test]
    fn descendants_at_any_depth_are_refused() {
        let table = Table::new(&[
            (ENGINE, 1, 10),
            (200, ENGINE, 20),
            (300, 200, 30),
            (400, 300, 40),
        ]);
        for pid in [ENGINE, 200, 300, 400] {
            assert_eq!(judge(pid, &table), Err(Refusal::Descendant), "{pid}");
        }
    }

    #[test]
    fn strangers_ancestors_and_siblings_are_accepted() {
        // The app (50) started the engine from a shell (40).
        let table = Table::new(&[
            (40, 1, 1),
            (50, 40, 5),
            (ENGINE, 50, 10),
            (60, 40, 20),
            (70, 1, 20),
        ]);
        for pid in [40, 50, 60, 70] {
            assert_eq!(judge(pid, &table).map(|peer| peer.pid), Ok(pid));
        }
    }

    #[test]
    fn a_process_that_is_gone_is_refused() {
        let table = Table::new(&[(ENGINE, 1, 10)]);
        assert_eq!(judge(200, &table), Err(Refusal::Unidentified));
    }

    #[test]
    fn a_reused_pid_is_refused() {
        // 200 connected and went away. The new 200 is nobody's descendant, and
        // younger than the connection it would be vouching for.
        let table = Table::new(&[(ENGINE, 1, 10), (200, 1, 51)]);
        assert_eq!(judge(200, &table), Err(Refusal::Unidentified));
    }

    #[test]
    fn a_descendant_is_refused_whatever_changes_during_the_check() {
        let engine = (ENGINE, 1, 10);
        let before = [engine, (200, ENGINE, 20), (300, 200, 30)];
        // One lookup for the start, three for each reading of the ancestry, one
        // for the start again.
        for lookups in 1..8 {
            // The peer exits, and then its pid goes to somebody harmless.
            let gone = [engine, (200, ENGINE, 20)];
            let reused = [engine, (200, ENGINE, 20), (300, 1, 45)];
            for after in [&gone[..], &reused] {
                let table = Table::changing(&before, after, lookups);
                assert!(judge(300, &table).is_err(), "{after:?} {lookups}");
            }
        }
        // The shell above the peer exits, so launchd adopts the peer, and the
        // shell's pid goes to somebody harmless. From the second lookup on the
        // check has seen the old parent. Before that it sees an orphan, which is
        // the gap docs/PROTOCOL.md describes.
        let orphaned = [engine, (200, 1, 45), (300, 1, 30)];
        for lookups in 2..8 {
            let table = Table::changing(&before, &orphaned, lookups);
            assert!(judge(300, &table).is_err(), "{lookups}");
        }
        let table = Table::changing(&before, &orphaned, 1);
        assert!(judge(300, &table).is_ok());
    }

    #[test]
    fn endless_ancestry_is_refused() {
        let rows: Vec<_> = (1_000..2_000).map(|pid| (pid, pid + 1, 1)).collect();
        assert_eq!(judge(1_000, &Table::new(&rows)), Err(Refusal::Unidentified));
        let ring = Table::new(&[(200, 300, 1), (300, 200, 1)]);
        assert_eq!(judge(200, &ring), Err(Refusal::Unidentified));
    }

    fn listener() -> (tempfile::TempDir, UnixListener) {
        let dir = tempfile::Builder::new()
            .prefix("gb-")
            .tempdir_in("/tmp")
            .expect("temporary directory");
        let listener = UnixListener::bind(dir.path().join("s")).expect("bind");
        (dir, listener)
    }

    /// Not an ancestor of this test, unlike the test's own process.
    fn outsider() -> Gatekeeper {
        Gatekeeper::pretend(geteuid().as_raw(), i32::MAX)
    }

    #[test]
    fn auth_foreign_uid_is_refused() {
        let (dir, listener) = listener();
        let _client = UnixStream::connect(dir.path().join("s")).expect("connect");
        let (socket, _) = listener.accept().expect("accept");
        let now = Ticks::now();
        assert!(outsider().admit(&socket, now, &Kernel).is_ok());

        let other_user = Gatekeeper::pretend(geteuid().as_raw() + 1, i32::MAX);
        let refused = other_user.admit(&socket, now, &Kernel);
        assert_eq!(refused, Err(Refusal::ForeignUser));
    }

    #[test]
    fn a_peer_that_closed_before_accept_is_refused() {
        let (dir, listener) = listener();
        let mut client = UnixStream::connect(dir.path().join("s")).expect("connect");
        client.write_all(b"left behind").expect("write");
        drop(client);
        let (mut socket, _) = listener.accept().expect("accept");
        // Another test may be starting a process, which holds a copy of every
        // descriptor for a moment. So the connection may close a little later.
        let started = Instant::now();
        while outsider().admit(&socket, Ticks::now(), &Kernel) != Err(Refusal::Unidentified) {
            assert!(started.elapsed() < Duration::from_secs(20), "admitted");
            thread::sleep(Duration::from_millis(1));
        }
        // The bytes are still there to be read, which is why this matters.
        let mut left = String::new();
        socket.read_to_string(&mut left).expect("read");
        assert_eq!(left, "left behind");
    }

    /// A child of this test inherits the connection and then speaks on it.
    #[test]
    fn a_connection_that_was_passed_on_is_refused() {
        let (dir, listener) = listener();
        let client = UnixStream::connect(dir.path().join("s")).expect("connect");
        let (mut socket, _) = listener.accept().expect("accept");
        let accepted = Ticks::now();
        let peer = outsider()
            .admit(&socket, accepted, &Kernel)
            .expect("this test is admitted");
        assert_eq!(peer.pid, std::process::id() as i32);
        let unchanged = outsider().confirm(&socket, accepted, peer, &Kernel);
        assert_eq!(unchanged, Ok(()));

        let mut heir = Command::new("/bin/sh")
            .args(["-c", "printf x; exec cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::from(std::os::fd::OwnedFd::from(client)))
            .spawn()
            .expect("start sh");
        socket.read_exact(&mut [0]).expect("read");
        // The heir is younger than the connection, so it is not even vouched
        // for, let alone taken for the peer that was admitted.
        let refused = outsider().confirm(&socket, accepted, peer, &Kernel);
        assert_eq!(refused, Err(Refusal::Unidentified));
        let refused = outsider().confirm(&socket, Ticks::now(), peer, &Kernel);
        assert_eq!(refused, Err(Refusal::Changed));

        drop(heir.stdin.take());
        heir.wait().expect("wait for sh");
    }
}
