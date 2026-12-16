//! The open-descriptor limit.

use std::io;

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// macOS `OPEN_MAX`, and far above what a few hundred terminals need.
const TARGET: u64 = 10_240;

/// The soft descriptor limit before and after [`raise_nofile`]. `None` means
/// unlimited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NofileLimit {
    pub before: Option<u64>,
    pub after: Option<u64>,
}

/// Raise the soft limit on open descriptors to the lower of the hard limit
/// and 10,240. Never lowers it.
///
/// Call once, early in `main`: a process started by launchd gets a soft limit
/// of 256, and every terminal holds two descriptors while its program runs, so
/// that is fewer than 128 terminals. Programs started afterwards inherit the
/// raised limit.
pub fn raise_nofile() -> io::Result<NofileLimit> {
    let limit = getrlimit(Resource::Nofile);
    let target = limit.maximum.map_or(TARGET, |hard| hard.min(TARGET));
    let mut after = limit.current;
    if limit.current.is_some_and(|soft| soft < target) {
        after = Some(target);
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: after,
                maximum: limit.maximum,
            },
        )?;
    }
    Ok(NofileLimit {
        before: limit.current,
        after,
    })
}
