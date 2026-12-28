//! Finding `gh`, and making sure that only the user can have put it there.
//!
//! The user's login shell knows best, because its start-up files say where their
//! programs are. After that come the two folders that installers use. The shell
//! only says where it is: it is started without one, or those files could give it
//! a token or another place to look for its sign-in.
//!
//! A program that somebody else on this Mac can change is not started. So the
//! file, and all folders on the way to it, have to belong to the user or to the
//! system. The file and the folder that it is really in may be changed by nobody
//! but their owner. The place where it was found is often another one: Homebrew
//! keeps the program in a folder of its own and puts a link into a common one,
//! which every administrator of the Mac may change. That is allowed, because they
//! can change everything else as well, and so it is in the folders above. Lists of
//! who may do what beyond that are not looked at.

use std::collections::BTreeSet;
use std::fs::{self, Metadata};
use std::future::pending;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use goober_pr::{Args, Ended, OLDEST, Problem, Version};
use goober_worktree::End;
use nix::unistd::{AccessFlags, Uid, access};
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

/// In a folder with this mark, nobody can put something else in the place of what
/// is not theirs, whoever may write there.
const STICKY: u32 = 0o1000;

/// More links in a row than the system follows.
const LINKS: usize = 40;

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

/// A file that was looked at. The program that answers for a plan is looked at in
/// the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::services) struct Program {
    /// Without a link anywhere in it.
    path: PathBuf,
    file: File,
}

/// Somebody else can change the program, or a folder on the way to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services) struct NotSafe;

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
        Self::look_as(Uid::effective().as_raw(), |_, it| it.uid(), place)
    }

    /// The same for a program that is not `gh`. None also when what is there cannot
    /// be started.
    pub(in crate::services) fn look_at_another(place: &Path) -> Option<Result<Self, NotSafe>> {
        match Self::look(place)? {
            Ok(program) => Some(Ok(program)),
            Err(Problem::NotSafe) => Some(Err(NotSafe)),
            Err(_) => None,
        }
    }

    /// The same for any user. `owner` says whose something is.
    fn look_as(
        user: u32,
        owner: impl Fn(&Path, &Metadata) -> u32,
        place: &Path,
    ) -> Option<Result<Self, Problem>> {
        // A link that leads nowhere is nothing.
        let path = place.canonicalize().ok()?;
        let is_ours = |path: &Path, it: &Metadata| is_trusted(owner(path, it), user);
        let looked = Self::check(place, path, is_ours);
        Some(looked.unwrap_or(Err(Problem::NotSafe)))
    }

    fn check(
        place: &Path,
        path: PathBuf,
        is_ours: impl Fn(&Path, &Metadata) -> bool,
    ) -> Option<Result<Self, Problem>> {
        let found = fs::symlink_metadata(&path).ok()?;
        if !found.is_file() || access(&path, AccessFlags::X_OK).is_err() {
            return Some(Err(Problem::NoVersion));
        }
        let around = fs::metadata(path.parent()?).ok()?;
        let mut is_safe = is_ours(&path, &found) && only_by_owner(&found) && only_by_owner(&around);
        for folder in on_the_way(place)? {
            let it = fs::metadata(&folder).ok()?;
            is_safe &= is_ours(&folder, &it) && not_by_strangers(it.mode(), it.gid());
        }
        let file = File::of(&found);
        Some(
            is_safe
                .then_some(Self { path, file })
                .ok_or(Problem::NotSafe),
        )
    }

    pub(in crate::services) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether it is still the file that was looked at.
    pub(in crate::services) fn is_same(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok_and(|it| File::of(&it) == self.file)
    }
}

/// Whether nobody but the user is behind something with this owner. The system
/// can change everything anyway.
fn is_trusted(owner: u32, user: u32) -> bool {
    owner == 0 || owner == user
}

fn only_by_owner(it: &Metadata) -> bool {
    it.mode() & 0o022 == 0
}

/// Whether only the owner of a folder and the administrators can put something
/// else in the place of what is in it.
fn not_by_strangers(mode: u32, group: u32) -> bool {
    let by_others = mode & 0o002 != 0;
    let by_group = mode & 0o020 != 0 && group != ADMIN;
    mode & STICKY != 0 || !(by_others || by_group)
}

/// All folders on the way to a file, up to the root: those that it is really in,
/// and those of each link that leads to it. None when there is no end to them.
fn on_the_way(place: &Path) -> Option<BTreeSet<PathBuf>> {
    let mut all = BTreeSet::new();
    let mut next = place.to_owned();
    for _ in 0..=LINKS {
        let around = next.parent()?.to_owned();
        let real = around.canonicalize().ok()?;
        let above = around.ancestors().chain(real.ancestors());
        all.extend(above.map(Path::to_owned));
        match fs::read_link(&next) {
            Ok(to) => next = around.join(to),
            Err(_) => return Some(all),
        }
    }
    None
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
            true => ask_shell(NAME, limits.shell).await,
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

/// Where the user's login shell finds the program with this name. None when it
/// finds none, and when it does not get through its start-up files.
pub(in crate::services) async fn ask_shell(name: &'static str, time: Duration) -> Option<PathBuf> {
    let ready = spawn_blocking(move || {
        let login = Login::current();
        let env = login.environment()?.set("TERM", "dumb")?;
        Ok::<_, crate::spawn::SpawnError>(login.run_unseen(env, [WHICH, name]))
    });
    let run = Run {
        label: "where a program is",
        program: ready.await.ok()?.ok()?,
        input: Vec::new(),
        output: Output::Keep { most: PRINTED },
        time,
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
    (path.is_absolute() && path.ends_with(name)).then_some(path)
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

    #[test]
    fn whose_it_may_be() {
        for (owner, user, is) in [
            (501, 501, true),
            (0, 501, true),
            (0, 0, true),
            (502, 501, false),
            (501, 502, false),
            (501, 0, false),
        ] {
            assert_eq!(is_trusted(owner, user), is, "{owner} {user}");
        }
        for (mode, group, is) in [
            (0o755, 20, true),
            (0o775, ADMIN, true),
            (0o775, 20, false),
            (0o775, 0, false),
            (0o757, ADMIN, false),
            (0o777, ADMIN, false),
            (0o1777, 0, true),
            (0o1775, 20, true),
        ] {
            assert_eq!(not_by_strangers(mode, group), is, "{mode:o} {group}");
        }
    }

    /// As Homebrew does it, with one more link and one more folder: `ours/bin/gh`
    /// leads to `opt/gh`, which leads to `keg/1/bin/gh`.
    #[test]
    fn every_folder_on_the_way() {
        const ME: u32 = 501;
        const OTHER: u32 = 502;
        let dir = tempfile::tempdir().expect("temporary directory");
        let real = dir.path().canonicalize().expect("is there");
        for name in ["ours/bin", "opt", "keg/1/bin"] {
            fs::create_dir_all(real.join(name)).expect("creates");
        }
        let program = real.join("keg/1/bin/gh");
        fs::write(&program, "#!/bin/sh\n").expect("writes");
        mode(&program, 0o755);
        symlink("../keg/1/bin/gh", real.join("opt/gh")).expect("links");
        symlink("../../opt/gh", real.join("ours/bin/gh")).expect("links");
        // It is asked for through a folder that is a link itself.
        symlink("ours", real.join("mine")).expect("links");
        let place = real.join("mine/bin/gh");
        let mut above: Vec<_> = ["", "ours", "ours/bin", "opt", "keg", "keg/1"]
            .map(|it| real.join(it))
            .into();
        for folder in &above {
            mode(folder, 0o755);
        }
        mode(&real.join("keg/1/bin"), 0o755);

        // All of it is of one account, but for one part.
        let look = |all: u32, part: &Path, owner: u32| {
            let owner = |path: &Path, _: &Metadata| match path.canonicalize() {
                Ok(path) if path == part => owner,
                _ => all,
            };
            let found = Program::look_as(ME, owner, &place).expect("is there");
            found.map(|it| it.path)
        };
        let none = Path::new("");
        assert_eq!(look(ME, none, ME), Ok(program.clone()));
        assert_eq!(look(0, none, 0), Ok(program.clone()));
        assert_eq!(look(OTHER, none, OTHER), Err(Problem::NotSafe));
        for folder in &above {
            for (open, is) in [(0o757, false), (0o1777, true), (0o755, true)] {
                mode(folder, open);
                let found = look(ME, none, ME);
                assert_eq!(found.is_ok(), is, "{} {open:o}", folder.display());
            }
        }
        above.extend([real.join("keg/1/bin"), program.clone(), PathBuf::from("/")]);
        for part in &above {
            assert_eq!(look(ME, part, 0), Ok(program.clone()));
            let found = look(ME, part, OTHER);
            assert_eq!(found, Err(Problem::NotSafe), "{}", part.display());
        }

        // Of the system, whoever asks.
        let system = Program::look_as(OTHER, |_, it| it.uid(), Path::new("/bin/sh"));
        assert!(system.expect("is there").is_ok());
        // It leads to itself.
        fs::remove_file(real.join("opt/gh")).expect("removes");
        symlink("../ours/bin/gh", real.join("opt/gh")).expect("links");
        assert_eq!(Program::look(&place), None);
        assert_eq!(on_the_way(&place), None);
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
