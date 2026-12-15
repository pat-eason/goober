//! Where Goober keeps its data.
//!
//! Every engine, test and script resolves the data directory through this
//! crate. Development builds never fall back to the real directory: they
//! require `GOOBER_DATA_DIR` and refuse to run against live user data.
//! Release builds default to the per-user application support directory.

use std::ffi::OsStr;
use std::fmt;
use std::path::{Component, Path, PathBuf};

/// Environment variable that selects the data directory.
pub const ENV_DATA_DIR: &str = "GOOBER_DATA_DIR";

/// Why a data directory could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathsError {
    /// Development build with `GOOBER_DATA_DIR` unset or empty.
    DataDirRequired,
    /// Development build pointed at (or inside) the real data directory.
    DataDirIsLive,
    /// `GOOBER_DATA_DIR` is not an absolute path.
    DataDirNotAbsolute,
    /// `HOME` is not set, so the default directory cannot be derived.
    HomeUnset,
}

impl PathsError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::DataDirRequired => "data_dir_required",
            Self::DataDirIsLive => "data_dir_is_live",
            Self::DataDirNotAbsolute => "data_dir_not_absolute",
            Self::HomeUnset => "home_unset",
        }
    }
}

impl fmt::Display for PathsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hint = match self {
            Self::DataDirRequired => "set GOOBER_DATA_DIR to a temporary directory",
            Self::DataDirIsLive => "GOOBER_DATA_DIR must not be the real data directory",
            Self::DataDirNotAbsolute => "GOOBER_DATA_DIR must be an absolute path",
            Self::HomeUnset => "HOME is not set",
        };
        write!(f, "{}: {hint}", self.code())
    }
}

impl std::error::Error for PathsError {}

/// The real per-user data directory under `home`.
pub fn live_data_dir(home: &Path) -> PathBuf {
    home.join("Library/Application Support/Goober")
}

/// Resolve the data directory from the process environment.
///
/// Debug builds are strict (see [`resolve`]); release builds are not.
pub fn data_dir() -> Result<PathBuf, PathsError> {
    let env = std::env::var_os(ENV_DATA_DIR);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    resolve(env.as_deref(), home.as_deref(), cfg!(debug_assertions))
}

/// Pure resolution logic, separated from the environment for testing.
///
/// With `strict` (debug builds) the variable is required and may not name the
/// live directory or anything inside it. Without `strict` (release builds) an
/// unset or empty variable selects the live directory.
pub fn resolve(
    env: Option<&OsStr>,
    home: Option<&Path>,
    strict: bool,
) -> Result<PathBuf, PathsError> {
    let chosen = env.filter(|v| !v.is_empty()).map(PathBuf::from);
    let Some(dir) = chosen else {
        if strict {
            return Err(PathsError::DataDirRequired);
        }
        return home.map(live_data_dir).ok_or(PathsError::HomeUnset);
    };
    if !dir.is_absolute() {
        return Err(PathsError::DataDirNotAbsolute);
    }
    if strict {
        let home = home.ok_or(PathsError::HomeUnset)?;
        if is_inside(&dir, &live_data_dir(home)) {
            return Err(PathsError::DataDirIsLive);
        }
    }
    Ok(dir)
}

/// True when `dir` is `live` or lies inside it. Compares lexically and, for
/// paths that exist, after resolving symlinks. Case is ignored because the
/// default macOS volume is case-insensitive.
fn is_inside(dir: &Path, live: &Path) -> bool {
    let lexical = |p: &Path| lower(&normalize(p));
    if lexical(dir).starts_with(lexical(live)) {
        return true;
    }
    match (dir.canonicalize(), live.canonicalize()) {
        (Ok(d), Ok(l)) => lower(&d).starts_with(lower(&l)),
        _ => false,
    }
}

/// Remove `.` and resolve `..` without touching the filesystem.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn lower(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/home/example";

    fn run(env: Option<&str>, strict: bool) -> Result<PathBuf, PathsError> {
        resolve(env.map(OsStr::new), Some(Path::new(HOME)), strict)
    }

    #[test]
    fn strict_requires_the_variable() {
        assert_eq!(run(None, true), Err(PathsError::DataDirRequired));
        assert_eq!(run(Some(""), true), Err(PathsError::DataDirRequired));
    }

    #[test]
    fn strict_refuses_the_live_directory() {
        let live = "/home/example/Library/Application Support/Goober";
        assert_eq!(run(Some(live), true), Err(PathsError::DataDirIsLive));
    }

    #[test]
    fn strict_refuses_spelling_tricks() {
        for p in [
            "/home/example/Library/Application Support/Goober/",
            "/home/example/Library/Application Support/Goober/run",
            "/home/example/Library/Application Support/goober",
            "/home/example/Library/./Application Support/Goober",
            "/home/example/Library/Caches/../Application Support/Goober",
        ] {
            assert_eq!(run(Some(p), true), Err(PathsError::DataDirIsLive), "{p}");
        }
    }

    #[test]
    fn strict_accepts_a_temp_directory() {
        let tmp = std::env::temp_dir().join("goober-paths-ok");
        let got = run(tmp.to_str(), true);
        assert_eq!(got, Ok(tmp));
    }

    #[test]
    fn strict_accepts_a_sibling_of_the_live_directory() {
        let p = "/home/example/Library/Application Support/Goober-dev";
        assert_eq!(run(Some(p), true), Ok(PathBuf::from(p)));
    }

    #[test]
    fn relative_paths_are_refused() {
        assert_eq!(
            run(Some("tmp/x"), true),
            Err(PathsError::DataDirNotAbsolute)
        );
        assert_eq!(
            run(Some("tmp/x"), false),
            Err(PathsError::DataDirNotAbsolute)
        );
    }

    #[test]
    fn lenient_defaults_to_the_live_directory() {
        let want = PathBuf::from("/home/example/Library/Application Support/Goober");
        assert_eq!(run(None, false), Ok(want));
    }

    #[test]
    fn lenient_without_home_fails() {
        assert_eq!(resolve(None, None, false), Err(PathsError::HomeUnset));
    }

    #[test]
    fn codes_are_stable() {
        assert_eq!(PathsError::DataDirRequired.code(), "data_dir_required");
        assert_eq!(PathsError::DataDirIsLive.code(), "data_dir_is_live");
    }
}
