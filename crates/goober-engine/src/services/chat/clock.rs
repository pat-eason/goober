//! Which day it is where the user is.

use std::mem::MaybeUninit;
use std::time::{SystemTime, UNIX_EPOCH};

/// Tells the day that the daily limit counts in.
pub trait Clock: Send + Sync {
    /// The calendar day in the user's time zone, counted from 1 January 1970.
    fn today(&self) -> i64;
}

/// The computer's own clock and time zone.
pub(super) struct SystemClock;

impl Clock for SystemClock {
    fn today(&self) -> i64 {
        let now = now_ms().div_euclid(1_000);
        (now + offset_from_utc(now)).div_euclid(24 * 60 * 60)
    }
}

/// Milliseconds since 1970.
pub(in crate::services) fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| {
        i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
    })
}

/// How many seconds local time is ahead of UTC at this moment. macOS notices by
/// itself when the user changes the time zone, so this is asked every time.
#[allow(unsafe_code)]
fn offset_from_utc(now: i64) -> i64 {
    let mut parts = MaybeUninit::<libc::tm>::uninit();
    // SAFETY: both pointers are valid for the call, which keeps neither.
    let filled = unsafe { libc::localtime_r(&now, parts.as_mut_ptr()) };
    if filled.is_null() {
        // Only for a year that does not fit its type.
        return 0;
    }
    // SAFETY: the call says that it has filled it in.
    unsafe { parts.assume_init() }.tm_gmtoff
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not a test by itself. The one below runs it.
    #[test]
    #[ignore = "started by another test"]
    fn say_the_day() {
        println!("day {}", SystemClock.today());
    }

    fn day_in(zone: &str) -> i64 {
        // In a process of its own, because the zone is the whole process's.
        let said = std::process::Command::new(std::env::current_exe().expect("this binary"))
            .args(["--exact", "services::chat::clock::tests::say_the_day"])
            .args(["--ignored", "--nocapture"])
            .env("TZ", zone)
            .output()
            .expect("runs");
        let said = String::from_utf8_lossy(&said.stdout);
        let day = said.split_once("day ").expect("says it").1;
        let day = day.split_whitespace().next().expect("a number");
        day.parse().expect("a number")
    }

    #[test]
    fn the_day_is_the_one_on_the_users_calendar() {
        let utc = || now_ms().div_euclid(24 * 60 * 60 * 1_000);
        loop {
            let before = utc();
            // Never on the same day: they are 26 hours apart.
            let (east, west) = (day_in("UTC-14"), day_in("UTC+12"));
            if utc() != before {
                continue; // Midnight came in between.
            }
            assert!((1..=2).contains(&(east - west)), "{east} and {west}");
            assert!((west..=east).contains(&before));
            break;
        }
    }
}
