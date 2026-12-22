//! Finding `gh`, and making sure that only the user can have put it there.
//!
//! The user's login shell knows best, because its start-up files say where their
//! programs are. After that come the two folders that installers use. The shell
//! only says where it is: it is started without one, or those files could give it
//! a token or another place to look for its sign-in.
//!
//! A program that somebody else on this Mac can change is not started. So the
//! file and the folder that it is really in may be changed by nobody but their
//! owner. The place where it was found is often another one: Homebrew keeps the
//! program in a folder of its own and puts a link into a common one, which every
//! administrator of the Mac may change. That is allowed, because they can change
//! everything else as well. Lists of who may do what beyond that are not looked
//! at.

use std::fs::{self, Metadata};
use std::future::pending;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use goober_pr::{Args, Ended, OLDEST, Problem, Version};
use goober_worktree::End;
use nix::unistd::{AccessFlags, access};
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::run::{Limits, NotRun, Wanted, run};
use crate::login::Login;
use crate::services::project_workspace_runner::{Output, Run, StopWith};

const NAME: &str = "gh";

/// Says where a program is. It takes only names, and follows no short names of
/// the shell.
const WHICH: &str = "/usr/bin/which";

/// More than start-up files print.
const PRINTED: usize = 64 * 1024;

/// The administrators of this Mac.
const ADMIN: u32 = 80;

/// Where to look for it.
#[derive(Debug, Clone)]
pub struct Places {
    /// Whether to ask the user's login shell.
    pub login: bool,
    /// And then, in this order.
    pub folders: Vec<PathBuf>,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            login: true,
            folders: vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into()],
        }
    }
}

/// A file that was looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Program {
    /// Without a link anywhere in it.
    path: PathBuf,
    file: File,
}

/// What tells a file from any other, and from itself before it was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct File {
    device: u64,
    number: u64,
    size: u64,
    mode: u32,
    written: (i64, i64),
    changed: (i64, i64),
}

impl File {
    fn of(found: &Metadata) -> Self {
        Self {
            device: found.dev(),
            number: found.ino(),
            size: found.size(),
            mode: found.mode(),
            written: (found.mtime(), found.mtime_nsec()),
            changed: (found.ctime(), found.ctime_nsec()),
        }
    }
}

impl Program {
    /// Look at what is there. None when there is nothing.
    fn look(place: &Path) -> Option<Result<Self, Problem>> {
        // A link that leads nowhere is nothing.
        let path = place.canonicalize().ok()?;
        let looked = Self::check(place, path);
        Some(looked.unwrap_or(Err(Problem::NotSafe)))
    }

    fn check(place: &Path, path: PathBuf) -> Option<Result<Self, Problem>> {
        let found = fs::symlink_metadata(&path).ok()?;
        if !found.is_file() || access(&path, AccessFlags::X_OK).is_err() {
            return Some(Err(Problem::NoVersion));
        }
        let by_others = |it: &Metadata| it.mode() & 0o022 != 0;
        let around = fs::metadata(path.parent()?).ok()?;
        let around_place = fs::metadata(place.parent()?).ok()?;
        let by_strangers = around_place.mode() & 0o002 != 0
            || (around_place.mode() & 0o020 != 0 && around_place.gid() != ADMIN);
        if by_others(&found) || by_others(&around) || by_strangers {
            return Some(Err(Problem::NotSafe));
        }
        let file = File::of(&found);
        Some(Ok(Self { path, file }))
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether it is still the file that was looked at.
    pub(super) fn is_same(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok_and(|it| File::of(&it) == self.file)
    }
}

/// Find one that Goober can use. The first one counts, and when there is none
/// that can be used, the one that comes closest says why.
pub(super) async fn find(
    places: &Places,
    work: &Path,
    limits: Limits,
    wanted: &Wanted,
) -> Result<Program, Problem> {
    let mut why = Problem::NotFound;
    let mut seen = Vec::new();
    let by_login = async {
        match places.login {
            true => ask_shell(limits).await,
            false => None,
        }
    };
    let mut candidates: Vec<_> = by_login.await.into_iter().collect();
    candidates.extend(places.folders.iter().map(|it| it.join(NAME)));
    for place in candidates {
        let looking = spawn_blocking(move || Program::look(&place));
        // A drive on a network that is gone never answers.
        let Ok(Ok(Some(found))) = timeout(limits.call, looking).await else {
            continue;
        };
        let usable = match found {
            Ok(program) if seen.contains(&program) => continue,
            Ok(program) => {
                seen.push(program.clone());
                check_version(program, work, limits, wanted).await
            }
            Err(why) => Err(why),
        };
        match usable {
            Ok(program) => return Ok(program),
            Err(other) if closeness(other) > closeness(why) => why = other,
            Err(_) => {}
        }
    }
    Err(why)
}

fn closeness(why: Problem) -> u8 {
    match why {
        Problem::TooOld => 3,
        Problem::NoVersion => 2,
        Problem::NotSafe => 1,
        _ => 0,
    }
}

async fn check_version(
    program: Program,
    work: &Path,
    limits: Limits,
    wanted: &Wanted,
) -> Result<Program, Problem> {
    let said = run(
        program.clone(),
        Args::version(),
        work.to_owned(),
        limits,
        wanted,
    );
    let version = match said.await {
        Ok((Ended::Exit(0), printed)) => Version::read(&printed),
        Err(NotRun::NotWanted) => return Err(Problem::Cancelled),
        _ => None,
    };
    match version {
        Some(version) if version >= OLDEST => Ok(program),
        Some(_) => Err(Problem::TooOld),
        None => Err(Problem::NoVersion),
    }
}

/// Where the user's login shell finds it. None when it finds none, and when it
/// does not get through its start-up files.
async fn ask_shell(limits: Limits) -> Option<PathBuf> {
    let ready = spawn_blocking(|| {
        let login = Login::current();
        let env = login.environment()?.set("TERM", "dumb")?;
        Ok::<_, crate::spawn::SpawnError>(login.run_unseen(env, [WHICH, NAME]))
    });
    let run = Run {
        label: "where gh is",
        program: ready.await.ok()?.ok()?,
        input: Vec::new(),
        output: Output::Keep { most: PRINTED },
        time: limits.shell,
        stop_with: StopWith::HangUp,
        stop: Box::pin(pending()),
    };
    let done = run.to_its_end().await.ok()?;
    if done.end != End::Exited(Some(0)) {
        return None;
    }
    // What the start-up files print comes before it.
    let printed = String::from_utf8(done.output).ok()?;
    let path = PathBuf::from(printed.lines().next_back()?);
    (path.is_absolute() && path.ends_with(NAME)).then_some(path)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    fn mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("sets the mode");
    }

    /// A program in `bin/`, which only the owner can change.
    fn scene() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("temporary directory");
        let real = dir.path().canonicalize().expect("is there");
        for name in ["bin", "links"] {
            fs::create_dir(real.join(name)).expect("creates");
            mode(&real.join(name), 0o755);
        }
        let place = real.join("bin/gh");
        fs::write(&place, "#!/bin/sh\n").expect("writes");
        mode(&place, 0o755);
        (dir, place)
    }

    #[test]
    fn who_can_change_it() {
        let (_dir, place) = scene();
        let bin = place.parent().expect("a parent").to_owned();
        let look = |place: &Path| Program::look(place).map(|it| it.map(|it| it.path));
        assert_eq!(look(&place), Some(Ok(place.clone())));
        for (path, open, why) in [
            (&place, 0o775, Problem::NotSafe),
            (&place, 0o757, Problem::NotSafe),
            (&bin, 0o775, Problem::NotSafe),
            (&bin, 0o777, Problem::NotSafe),
            (&bin, 0o1777, Problem::NotSafe),
            (&place, 0o644, Problem::NoVersion),
        ] {
            mode(path, open);
            assert_eq!(look(&place), Some(Err(why)), "{open:o}");
            mode(path, 0o755);
        }
        assert_eq!(look(&bin.join("other")), None);
        assert_eq!(look(&bin), Some(Err(Problem::NoVersion)), "a folder");

        // Through a link: what it leads to counts, and where the link is.
        let links = bin.with_file_name("links");
        let link = links.join("gh");
        symlink("../bin/gh", &link).expect("links");
        assert_eq!(look(&link), Some(Ok(place.clone())));
        mode(&place, 0o775);
        assert_eq!(look(&link), Some(Err(Problem::NotSafe)));
        mode(&place, 0o755);
        mode(&links, 0o777);
        assert_eq!(look(&link), Some(Err(Problem::NotSafe)));
        mode(&links, 0o775);
        let is_of_admins = fs::metadata(&links).expect("is there").gid() == ADMIN;
        assert_eq!(look(&link).expect("is there").is_ok(), is_of_admins);
        mode(&links, 0o755);
        fs::remove_file(&place).expect("removes");
        assert_eq!(look(&link), None, "it leads nowhere");
    }

    /// It says which version it is, and writes down that it was started.
    #[tokio::test]
    async fn nothing_starts_when_nobody_wants_it() {
        let (dir, place) = scene();
        let started = place.with_file_name("started");
        let says = "#!/bin/sh\necho x >\"${0%/*}/started\"\necho gh version 2.103.3\n";
        fs::write(&place, says).expect("writes");
        let program = Program::look(&place).expect("is there").expect("is safe");
        let work = dir.path().join("work");
        let wanted = Wanted::new();
        let ask = || check_version(program.clone(), &work, Limits::default(), &wanted);
        assert_eq!(ask().await, Ok(program.clone()));
        fs::remove_file(&started).expect("it was started");

        wanted.end();
        assert_eq!(ask().await, Err(Problem::Cancelled));
        assert!(!started.exists());
    }

    #[test]
    fn it_is_the_file_that_was_looked_at() {
        let (_dir, place) = scene();
        let look = || Program::look(&place).expect("is there").expect("is safe");
        let first = look();
        assert!(first.is_same());
        // The same name, size and mode, and another file.
        let other = place.with_file_name("other");
        fs::write(&other, "#!/bin/zh\n").expect("writes");
        mode(&other, 0o755);
        fs::rename(&other, &place).expect("renames");
        assert!(!first.is_same());
        // The same file, and other contents.
        let second = look();
        let written = fs::metadata(&place).expect("is there").modified();
        fs::write(&place, "#!/bin/xh\n").expect("writes");
        let file = fs::File::options().write(true).open(&place).expect("opens");
        file.set_modified(written.expect("a time")).expect("sets");
        assert!(!second.is_same());
        let third = look();
        fs::remove_file(&place).expect("removes");
        assert!(!third.is_same());
    }
}
