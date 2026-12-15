//! `data_dir()` against the real process environment.
//!
//! One test function in its own test binary, so changing the environment
//! cannot race another test. Expectations depend on the build profile.
#![allow(unsafe_code)]

use std::path::PathBuf;

use goober_paths::{ENV_DATA_DIR, PathsError, data_dir};

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME is set"))
}

#[test]
fn data_dir_follows_the_build_profile() {
    let live = home().join("Library/Application Support/Goober");

    // SAFETY: this is the only test in this binary, so nothing else reads or
    // writes the environment concurrently.
    unsafe { std::env::remove_var(ENV_DATA_DIR) };
    if cfg!(debug_assertions) {
        assert_eq!(data_dir(), Err(PathsError::DataDirRequired));
    } else {
        assert_eq!(data_dir(), Ok(live.clone()));
    }

    unsafe { std::env::set_var(ENV_DATA_DIR, &live) };
    if cfg!(debug_assertions) {
        assert_eq!(data_dir(), Err(PathsError::DataDirIsLive));
    } else {
        assert_eq!(data_dir(), Ok(live));
    }

    let tmp = std::env::temp_dir().join("goober-paths-env");
    unsafe { std::env::set_var(ENV_DATA_DIR, &tmp) };
    assert_eq!(data_dir(), Ok(tmp));
}
