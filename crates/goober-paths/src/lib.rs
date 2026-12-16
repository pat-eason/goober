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
    /// The directory for worktrees is not an absolute path, or has a space, a
    /// control character or `..` in it.
    WorkspacesRootInvalid,
    /// Development build with a directory for worktrees that is not inside its
    /// data directory, or inside the real one.
    WorkspacesRootOutside,
}

impl PathsError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::DataDirRequired => "data_dir_required",
            Self::DataDirIsLive => "data_dir_is_live",
            Self::DataDirNotAbsolute => "data_dir_not_absolute",
            Self::HomeUnset => "home_unset",
            Self::WorkspacesRootInvalid => "workspace_root_invalid",
            Self::WorkspacesRootOutside => "workspace_root_outside",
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
            Self::WorkspacesRootInvalid => {
                "the folder for workspaces has to be an absolute path without a space in it"
            }
            Self::WorkspacesRootOutside => {
                "a development build makes workspaces only inside its data directory"
            }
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

/// The real directory for worktrees under `home`. Not inside the data
/// directory, because that has a space in its path and some developer tools
/// cannot handle one.
pub fn live_workspaces_root(home: &Path) -> PathBuf {
    home.join("Goober/workspaces")
}

/// The directory that worktrees are made in. `configured` is what the user
/// chose instead of the default, if anything.
///
/// Debug builds are strict (see [`resolve_workspaces_root`]); release builds
/// are not.
pub fn workspaces_root(configured: Option<&Path>, data_dir: &Path) -> Result<PathBuf, PathsError> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let strict = cfg!(debug_assertions);
    resolve_workspaces_root(configured, data_dir, home.as_deref(), strict)
}

/// Pure resolution logic, separated from the environment for testing.
///
/// Only the live data directory goes with the live root. An engine with any
/// other one, which can be a release build under test, makes its worktrees
/// inside that. With `strict` (debug builds) no other place can be chosen.
pub fn resolve_workspaces_root(
    configured: Option<&Path>,
    data_dir: &Path,
    home: Option<&Path>,
    strict: bool,
) -> Result<PathBuf, PathsError> {
    let live = home.map(live_workspaces_root);
    let root = match (configured, &live) {
        (Some(chosen), _) => chosen.to_owned(),
        (None, Some(live)) if !strict && home.map(live_data_dir).as_deref() == Some(data_dir) => {
            live.clone()
        }
        (None, _) => data_dir.join("workspaces"),
    };
    let plain = |text: &str| !text.contains(|it: char| it.is_whitespace() || it.is_control());
    let steps = root
        .components()
        .all(|it| matches!(it, Component::RootDir | Component::Normal(_)));
    if !root.is_absolute() || !root.to_str().is_some_and(plain) || !steps || root.parent().is_none()
    {
        return Err(PathsError::WorkspacesRootInvalid);
    }
    if strict {
        let home = home.ok_or(PathsError::HomeUnset)?;
        let root = real(&root);
        // `Goober`, with everything else that is ever put there.
        let live = live_workspaces_root(home);
        let live = real(live.parent().unwrap_or(&live));
        if !root.starts_with(real(data_dir)) || root.starts_with(live) {
            return Err(PathsError::WorkspacesRootOutside);
        }
    }
    Ok(root)
}

/// A path without links, as far as it exists, in lower case.
fn real(path: &Path) -> PathBuf {
    let path = normalize(path);
    let found = path.ancestors().find_map(|there| {
        let real = there.canonicalize().ok()?;
        Some(real.join(path.strip_prefix(there).ok()?))
    });
    lower(&found.unwrap_or(path))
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

    fn root(chosen: Option<&str>, data: &str, strict: bool) -> Result<String, &'static str> {
        let home = Some(Path::new(HOME));
        resolve_workspaces_root(chosen.map(Path::new), Path::new(data), home, strict)
            .map(|root| root.to_str().expect("text").to_owned())
            .map_err(|err| err.code())
    }

    const LIVE: &str = "/home/example/Library/Application Support/Goober";

    #[test]
    fn workspaces_root_by_default() {
        let live = Ok("/home/example/Goober/workspaces".to_owned());
        assert_eq!(root(None, LIVE, false), live);
        // Only the live data directory goes with the live root.
        let other = Ok("/data/workspaces".to_owned());
        assert_eq!(root(None, "/data", false), other);
        assert_eq!(root(None, "/data", true), other);
        assert_eq!(
            root(None, "/my data", true),
            Err("workspace_root_invalid"),
            "a space"
        );
        let homeless = resolve_workspaces_root(None, Path::new("/data"), None, true);
        assert_eq!(homeless, Err(PathsError::HomeUnset));
    }

    #[test]
    fn workspaces_root_that_was_chosen() {
        assert_eq!(
            root(Some("/code/trees"), LIVE, false),
            Ok("/code/trees".to_owned())
        );
        for bad in [
            "/my code",
            "/code\t",
            "/code\n",
            "code",
            "",
            "/",
            "/code/../x",
            "~/x",
        ] {
            for strict in [false, true] {
                let refused = root(Some(bad), "/data", strict);
                assert_eq!(refused, Err("workspace_root_invalid"), "{bad:?}");
            }
        }
        // A development build stays inside its data directory.
        assert_eq!(
            root(Some("/data/trees"), "/data", true),
            Ok("/data/trees".to_owned())
        );
        for outside in [
            "/trees",
            "/database",
            "/home/example/Goober/workspaces",
            "/home/example/Goober",
            "/home/example/goober/x",
        ] {
            let refused = root(Some(outside), "/data", true);
            assert_eq!(refused, Err("workspace_root_outside"), "{outside}");
        }
        for data in ["/home/example/Goober", "/home/example/Goober/d"] {
            let refused = root(None, data, true);
            assert_eq!(refused, Err("workspace_root_outside"), "{data}");
        }
    }

    #[test]
    fn workspaces_root_is_not_fooled_by_a_link() {
        let dir = tempfile::Builder::new().prefix("gb-").tempdir_in("/tmp");
        let dir = dir.expect("temporary directory");
        let data = dir.path().join("data");
        std::fs::create_dir(&data).expect("create");
        std::fs::create_dir(dir.path().join("outside")).expect("create");
        std::os::unix::fs::symlink(dir.path().join("outside"), data.join("link")).expect("link");
        let check = |name: &str| {
            let chosen = data.join(name);
            let home = Some(Path::new(HOME));
            resolve_workspaces_root(Some(&chosen), &data, home, true).map(drop)
        };
        assert_eq!(check("inside/x"), Ok(()));
        assert_eq!(check("link"), Err(PathsError::WorkspacesRootOutside));
        assert_eq!(check("link/x"), Err(PathsError::WorkspacesRootOutside));
    }

    #[test]
    fn codes_are_stable() {
        assert_eq!(PathsError::DataDirRequired.code(), "data_dir_required");
        assert_eq!(PathsError::DataDirIsLive.code(), "data_dir_is_live");
    }
}
