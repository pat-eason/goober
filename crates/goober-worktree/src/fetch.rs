//! What is new at the remotes of a repository. Nothing else here uses the network,
//! and this does so only when the user has asked for it.
//!
//! Git reaches a remote with the user's own sign-in: with their keys for `ssh`, or
//! with the helper for passwords that their settings name. Goober sees neither. But
//! the settings of a repository can name such programs as well, and an agent that
//! works in one of its worktrees can write to them. So:
//!
//! - When the repository has a setting of its own about how a remote is reached, git
//!   isn't started at all. The user can still fetch in a terminal. A key for one
//!   repository (`core.sshCommand`) is the usual reason.
//! - Git gets what to fetch and where that goes from here, and not from the settings
//!   that it finds: a group of remotes or a file from an old git can have the name of
//!   a remote that was looked at, and lead somewhere else.
//! - What comes in may only go to the branches of the remotes. A repository can ask
//!   for its own branches to be overwritten, as a mirror does. That is refused too.
//! - Git adds a line to the log of each branch that changes, and it follows links. One
//!   there could lead to any file of the user's. So there may be none, no list of what
//!   was fetched is written (`FETCH_HEAD`), and such a line has nobody's words in it.
//! - No branch of a remote is deleted, also not when it is gone there: commits can be
//!   on none but that.
//! - Only `https` and `ssh`. Nobody is asked for a password or about a host: that
//!   would come up in no window.
//! - What git prints has addresses and names in it. It stays here.
//!
//! **Open:** a program can change the settings between the look at them and the
//! command. That is a moment, for each remote anew.

use std::fs;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use tokio::task::spawn_blocking;

use crate::error::Refused;
use crate::filters::{self, Setting, Whose, listed};
use crate::git::{Answer, Git, Takes};
use crate::repository::{REMOTES, Repository, UNREADABLE};

/// The most remotes that are asked in one go.
pub const REMOTES_AT_ONCE: usize = 10;

/// More worktrees than anybody has.
const WORKTREES: usize = 1000;

/// Where the branches of a server are.
const HEADS: &str = "refs/heads/";

const OWN_SETTINGS: Refused = Refused::new(
    "fetch_own_settings",
    "this repository has settings of its own for how its remotes are reached, and an agent could \
     have written them; run `git fetch` yourself",
);

const NOWHERE: Refused = Refused::new(
    "fetch_no_remote",
    "this repository has no remote to fetch from",
);

const NOT_THIS_WAY: Refused = Refused::new(
    "fetch_protocol",
    "Goober only fetches over https and ssh, and this remote is reached in another way",
);

const UNREACHABLE: Refused = Refused::new(
    "fetch_unreachable",
    "the remote could not be reached; check the connection and try again",
);

const NO_ACCESS: Refused = Refused::new(
    "fetch_no_access",
    "the remote did not let git in, or wants to ask something first; run `git fetch` yourself once",
);

const FAILED: Refused = Refused::new(
    "fetch_failed",
    "git could not fetch from this remote; run `git fetch` yourself to see why",
);

const CHANGED: Refused = Refused::new(
    "fetch_changed",
    "the address of this remote is another one than the user has seen; look at it again",
);

const LINKED: Refused = Refused::new(
    "fetch_linked",
    "in git's folder there is a link where a fetch writes, and it could lead anywhere; run \
     `git fetch` yourself",
);

const NO_PULL_REQUEST: Refused = Refused::new(
    "pull_request_not_found",
    "the remote has no pull request with this number, or you may not see it",
);

const LEFT_OUT: Refused = Refused::new(
    "fetch_left_out",
    "this repository has more remotes than Goober fetches from in one go",
);

/// A remote that has an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub remote: String,
    /// As it stands in the settings. It can have a password in it.
    pub address: String,
    /// What is fetched from it, and where that goes.
    what: Vec<String>,
}

/// Whether the user has agreed to ask the remote at this address. None when it can't
/// be reached over https or ssh.
pub type IsMeant<'a> = dyn Fn(&str) -> Option<bool> + Send + Sync + 'a;

/// The settings, and the folders that a path in them can be from.
type ReadsRemotes = fn(&[u8], &[PathBuf]) -> Result<Vec<Address>, Refused>;

/// How it went with one remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub remote: String,
    /// None when everything that is there is here now.
    pub problem: Option<Refused>,
}

impl Git {
    /// Where each of these remotes leads to. For looking only: before one is reached,
    /// more has to be right.
    pub async fn addresses(
        &self,
        repository: &Repository,
        remotes: Vec<String>,
    ) -> Result<Vec<Address>, Refused> {
        let found = self.reach(repository, addresses).await?;
        Ok(sorted(remotes, found))
    }

    /// Fetch from the remotes, one after the other, those that matter most first. An
    /// error says that no remote was asked.
    pub async fn fetch(
        &self,
        repository: &Repository,
        is_meant: &IsMeant<'_>,
    ) -> Result<Vec<Fetched>, Refused> {
        let order = self.refs(repository).await?.remotes;
        let there = sorted(order, self.reach(repository, check).await?);
        if there.is_empty() {
            return Err(NOWHERE);
        }
        let mut all = Vec::with_capacity(there.len());
        for (index, Address { remote, .. }) in there.into_iter().enumerate() {
            let problem = if index < REMOTES_AT_ONCE {
                self.fetch_one(repository, &remote, is_meant, None).await?
            } else {
                Some(LEFT_OUT)
            };
            all.push(Fetched { remote, problem });
        }
        Ok(all)
    }

    /// Fetch from this remote, and find the branch that a pull request there is from.
    /// Returns its full name here. When it is of another repository, or two branches
    /// are at the same commit, the pull request gets a name among the branches of the
    /// remote: `origin/pull/12`.
    pub async fn fetch_pull_request(
        &self,
        repository: &Repository,
        remote: &str,
        number: u32,
        is_meant: &IsMeant<'_>,
    ) -> Result<String, Refused> {
        let fetched = self.fetch_one(repository, remote, is_meant, None);
        if let Some(why) = fetched.await? {
            return Err(why);
        }
        // So the server has it, for as long as there is the pull request.
        let head = format!("refs/pull/{number}/head");
        if let Some(why) = self.why_not(repository, remote, is_meant).await? {
            return Err(why);
        }
        let branches = format!("{HEADS}*");
        let question = ["ls-remote", "--quiet", "--", remote, &head, &branches];
        let asked = self.ask(repository.about(), Takes::Fetch, &question, Vec::new());
        let answer = asked.await?;
        if !answer.worked() {
            return Err(why(&answer));
        }
        let there = refs_in(&answer);
        let commit = |name: &str| there.iter().find(|it| it.1 == name).map(|it| it.0);
        let commit = commit(&head).ok_or(NO_PULL_REQUEST)?;
        let own = format!("{REMOTES}{remote}/pull/{number}");
        if let Some(branch) = self.only_at(repository, remote, commit, &there).await? {
            return Ok(branch);
        }
        let what = format!("+{head}:{own}");
        let fetched = self.fetch_one(repository, remote, is_meant, Some(what));
        fetched.await?.map_or(Ok(own), Err)
    }

    /// The one branch of this remote that is at this commit, besides its usual one.
    /// None when there are more. `there` is what the server has: a branch that is long
    /// gone, or that somebody put here, is not the one. A push would make it anew.
    async fn only_at(
        &self,
        repository: &Repository,
        remote: &str,
        commit: &str,
        there: &[(&str, &str)],
    ) -> Result<Option<String>, Refused> {
        let at = format!("--points-at={commit}");
        let below = format!("{REMOTES}{remote}/");
        let question = ["for-each-ref", &at, "--format=%(refname)", &below];
        let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
        let answer = asked.await?;
        let usual = format!("{below}HEAD");
        let usual = self.symbolic_ref(repository, &usual).await?;
        // Git fails when it doesn't have the commit, and then no branch is there.
        let names = answer.worked().then(|| answer.lines()).flatten();
        let mut names = names.unwrap_or_default().into_iter().filter(|name| {
            let branch = name.strip_prefix(&below);
            let is_there = branch.is_some_and(|branch| {
                let at = there.iter().filter(|it| it.0 == commit);
                at.filter_map(|it| it.1.strip_prefix(HEADS))
                    .any(|it| it == branch)
            });
            is_there && Some(*name) != usual.as_deref()
        });
        let first = names.next().map(str::to_owned);
        Ok(first.filter(|_| names.next().is_none()))
    }

    /// What the settings say about the remotes, read by `with`.
    async fn reach(
        &self,
        repository: &Repository,
        with: ReadsRemotes,
    ) -> Result<Vec<Address>, Refused> {
        let asked = self.ask(
            repository.about(),
            Takes::Look,
            &filters::QUESTION,
            Vec::new(),
        );
        let settings = asked.await?;
        if !settings.worked() {
            return Err(settings.failure(UNREADABLE));
        }
        let places = vec![repository.top.clone(), repository.common_dir.clone()];
        let read = move || with(&settings.output, &places);
        spawn_blocking(read).await.map_err(|_| UNREADABLE)?
    }

    /// Why this remote can't be asked right now. None when it can.
    async fn why_not(
        &self,
        repository: &Repository,
        remote: &str,
        is_meant: &IsMeant<'_>,
    ) -> Result<Option<Refused>, Refused> {
        let found = self.allowed(repository, remote, is_meant).await?;
        Ok(found.err())
    }

    /// Look at the settings and at what is in git's folder once more, just before git
    /// gets to it. What to fetch from this remote, or why nothing is.
    async fn allowed(
        &self,
        repository: &Repository,
        remote: &str,
        is_meant: &IsMeant<'_>,
    ) -> Result<Result<Vec<String>, Refused>, Refused> {
        let there = match self.reach(repository, check).await {
            Ok(there) => there,
            Err(why) if why.code == OWN_SETTINGS.code => return Ok(Err(why)),
            Err(other) => return Err(other),
        };
        let Some(it) = there.into_iter().find(|it| it.remote == remote) else {
            return Ok(Err(NOWHERE));
        };
        match is_meant(&it.address) {
            Some(true) => {}
            Some(false) => return Ok(Err(CHANGED)),
            None => return Ok(Err(NOT_THIS_WAY)),
        }
        let Repository {
            git_dir,
            common_dir,
            ..
        } = repository.clone();
        let looked = spawn_blocking(move || check_links(&git_dir, &common_dir)).await;
        Ok(looked.map_err(|_| UNREADABLE)?.map(|()| it.what))
    }

    /// `what` in place of what the settings say: a part of the remote, and where it
    /// goes.
    async fn fetch_one(
        &self,
        repository: &Repository,
        remote: &str,
        is_meant: &IsMeant<'_>,
        what: Option<String>,
    ) -> Result<Option<Refused>, Refused> {
        let usual = match self.allowed(repository, remote, is_meant).await? {
            Ok(usual) => usual,
            Err(why) => return Ok(Some(why)),
        };
        let mut args = vec![
            "fetch",
            "--quiet",
            "--no-prune",
            "--no-prune-tags",
            "--no-recurse-submodules",
            "--no-auto-maintenance",
            "--no-write-fetch-head",
            "--no-write-commit-graph",
            // Only what follows counts, whatever the settings say by now.
            "--refmap=",
            "--",
            remote,
        ];
        let what = what.map_or(usual, |it| vec![it]);
        args.extend(what.iter().map(String::as_str));
        let asked = self.ask(repository.about(), Takes::Fetch, &args, Vec::new());
        match asked.await {
            Ok(answer) if answer.worked() => Ok(None),
            Ok(answer) => Ok(Some(why(&answer))),
            // The next remote can still be there.
            Err(slow) if slow.code == "git_timed_out" => Ok(Some(slow)),
            Err(other) => Err(other),
        }
    }
}

/// Refuse when something in git's folder leads out of it, where a fetch writes: the
/// branches of the remotes, tags, and the logs of both. A hard link is a file like any
/// other but for having a second name, and git makes none there. Looks at the drive.
fn check_links(git_dir: &Path, common_dir: &Path) -> Result<(), Refused> {
    // This one gets a line when a branch of a remote is checked out.
    if look(&git_dir.join("logs"))?.is_some_and(|it| !it.is_dir())
        || look(&git_dir.join("logs/HEAD"))?.is_some_and(|it| is_link(&it))
    {
        return Err(LINKED);
    }
    for (top, kind) in [
        ("refs", "remotes"),
        ("refs", "tags"),
        ("logs/refs", "remotes"),
        ("logs/refs", "tags"),
    ] {
        let mut place = common_dir.to_owned();
        let mut is_there = true;
        for part in top.split('/').chain([kind]) {
            place.push(part);
            match look(&place)? {
                Some(found) if found.is_dir() => {}
                Some(_) => return Err(LINKED),
                None => {
                    is_there = false;
                    break;
                }
            }
        }
        let mut next = if is_there { vec![place] } else { Vec::new() };
        while let Some(dir) = next.pop() {
            for entry in fs::read_dir(&dir).map_err(|_| UNREADABLE)? {
                let path = entry.map_err(|_| UNREADABLE)?.path();
                // Another git can have been here since.
                let Some(found) = look(&path)? else {
                    continue;
                };
                if found.is_dir() {
                    next.push(path);
                } else if is_link(&found) || (top == "refs" && leads_away(&path, kind)) {
                    return Err(LINKED);
                }
            }
        }
    }
    Ok(())
}

fn look(path: &Path) -> Result<Option<fs::Metadata>, Refused> {
    match fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(why) if why.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(UNREADABLE),
    }
}

fn is_link(found: &fs::Metadata) -> bool {
    !found.is_file() || found.nlink() > 1
}

/// A branch can be another name for one, as `origin/HEAD` is. Then git writes to that.
/// No tag is.
fn leads_away(path: &Path, kind: &str) -> bool {
    // Longer than any id, and enough of a name to see where it is.
    let mut begins = Vec::new();
    let read = fs::File::open(path).and_then(|it| it.take(200).read_to_end(&mut begins));
    // Gone since, or nothing that git could read either.
    if read.is_err() {
        return false;
    }
    begins.strip_prefix(b"ref:").is_some_and(|it| {
        kind != "remotes" || !it.trim_ascii_start().starts_with(REMOTES.as_bytes())
    })
}

/// In this order. Those that are not in it are left out.
fn sorted(order: Vec<String>, mut all: Vec<Address>) -> Vec<Address> {
    let place = |it: &Address| order.iter().position(|name| *name == it.remote);
    all.retain(|it| place(it).is_some());
    all.sort_by_key(place);
    all
}

/// The commits and the names in an answer such as `<id>\t<name>`.
fn refs_in(answer: &Answer) -> Vec<(&str, &str)> {
    let is_id =
        |id: &str| matches!(id.len(), 40 | 64) && id.bytes().all(|it| it.is_ascii_hexdigit());
    let lines = answer.lines().unwrap_or_default().into_iter();
    lines
        .filter_map(|line| line.split_once('\t'))
        .filter(|(id, _)| is_id(id))
        .collect()
}

/// Why it failed. Git speaks English here.
fn why(answer: &Answer) -> Refused {
    let failed = answer.failure(FAILED);
    if failed.code == "disk_full" {
        failed
    } else if answer.says(&["' not allowed"]) {
        NOT_THIS_WAY
    // Before the next ones: ssh and git both add that they could not read from it.
    } else if answer.says(&[
        "Could not resolve host",
        "Couldn't connect to server",
        "Failed to connect",
        "Connection refused",
        "Connection reset",
        "Connection timed out",
        "Operation timed out",
        "Network is unreachable",
        "No route to host",
        "Undefined error: 0",
    ]) {
        UNREACHABLE
    } else if answer.says(&[
        "Permission denied",
        "Host key verification failed",
        "Authentication failed",
        "could not read Username",
        "could not read Password",
        "Repository not found",
        "returned error: 401",
        "returned error: 403",
        "returned error: 404",
        "' not found",
        "Could not read from remote repository",
    ]) {
        NO_ACCESS
    } else {
        FAILED
    }
}

/// The remotes that have an address. Refused when a setting that is not the user's
/// says how they are reached, or when what comes in would go elsewhere.
fn check(answer: &[u8], places: &[PathBuf]) -> Result<Vec<Address>, Refused> {
    let all = listed(answer, places)?;
    for setting in all.iter().filter(|it| it.of != Whose::Commands) {
        let name = Name::of(setting.name);
        if name.short == "remote.fetch" && !goes_to_remotes(setting.value) {
            return Err(OWN_SETTINGS);
        }
        // With an empty one git forgets those before, and looks in other places.
        if name.short == "remote.url" && setting.value.unwrap_or_default().is_empty() {
            return Err(OWN_SETTINGS);
        }
        if setting.of == Whose::Repositorys && !name.is_harmless() {
            return Err(OWN_SETTINGS);
        }
    }
    Ok(addresses_in(&all))
}

/// The same without a refusal, for whoever only looks.
fn addresses(answer: &[u8], places: &[PathBuf]) -> Result<Vec<Address>, Refused> {
    Ok(addresses_in(&listed(answer, places)?))
}

fn addresses_in(all: &[Setting<'_>]) -> Vec<Address> {
    let mut there: Vec<Address> = Vec::new();
    let mut what: Vec<(&[u8], String)> = Vec::new();
    for setting in all.iter().filter(|it| it.of != Whose::Commands) {
        let name = Name::of(setting.name);
        let value = setting.value.unwrap_or_default();
        let Ok(value) = std::str::from_utf8(value) else {
            continue;
        };
        if name.short == "remote.fetch" && !value.is_empty() {
            what.push((name.middle, value.to_owned()));
        }
        if name.short == "remote.url"
            && let Ok(remote) = std::str::from_utf8(name.middle)
            && !remote.is_empty()
            // Of several, git fetches from the first.
            && !there.iter().any(|it| it.remote == remote)
        {
            there.push(Address {
                remote: remote.to_owned(),
                address: value.to_owned(),
                what: Vec::new(),
            });
        }
    }
    for it in &mut there {
        let its = what.iter().filter(|(of, _)| *of == it.remote.as_bytes());
        it.what.extend(its.map(|(_, what)| what.clone()));
        if it.what.is_empty() {
            let usual = format!("+refs/heads/*:{REMOTES}{}/*", it.remote);
            it.what.push(usual);
        }
    }
    there
}

/// Parts of the settings that are about reaching a remote. In these, only what is in
/// [`HARMLESS`] is.
const ABOUT_REMOTES: [&str; 10] = [
    "bundle.",
    "credential.",
    "fetch.",
    "http.",
    "promisor.",
    "remote.",
    // Groups of them. One can have the name of a remote.
    "remotes.",
    "ssh.",
    "transfer.",
    "url.",
];

/// Settings that name no program, no file, no other address and no way around a
/// check. Without what stands in the middle, such as the name of a remote.
const HARMLESS: [&str; 39] = [
    "credential.interactive",
    "credential.provider",
    "credential.usehttppath",
    "credential.username",
    "fetch.all",
    "fetch.fsckobjects",
    "fetch.negotiationalgorithm",
    "fetch.output",
    "fetch.parallel",
    "fetch.prune",
    "fetch.prunetags",
    "fetch.recursesubmodules",
    "fetch.showforcedupdates",
    "fetch.unpacklimit",
    "fetch.writecommitgraph",
    "http.lowspeedlimit",
    "http.lowspeedtime",
    "http.maxrequests",
    "http.minsessions",
    "http.postbuffer",
    "http.version",
    // Where it goes is looked at: see `goes_to_remotes`.
    "remote.fetch",
    "remote.followremotehead",
    "remote.gh-resolved",
    "remote.mirror",
    "remote.partialclonefilter",
    "remote.promisor",
    "remote.prune",
    "remote.prunetags",
    "remote.push",
    "remote.pushdefault",
    "remote.pushurl",
    "remote.skipdefaultupdate",
    "remote.skipfetchall",
    "remote.tagopt",
    "remote.url",
    "transfer.fsckobjects",
    "transfer.hiderefs",
    "transfer.unpacklimit",
];

/// Programs that git starts to reach a remote, in the one part of the settings that
/// is mostly about something else.
const PROGRAMS: [&str; 4] = [
    "core.alternaterefscommand",
    "core.askpass",
    "core.gitproxy",
    "core.sshcommand",
];

/// The name of a setting, such as `remote.origin.url`.
struct Name<'a> {
    /// `origin`
    middle: &'a [u8],
    /// `remote.url`
    short: String,
}

impl<'a> Name<'a> {
    fn of(name: &'a [u8]) -> Self {
        let dot = |byte: &u8| *byte == b'.';
        let first = name.iter().position(dot).unwrap_or(name.len());
        let last = name.iter().rposition(dot).unwrap_or(first);
        // Git writes these in small letters, and takes them in any.
        let small = |part: &[u8]| String::from_utf8_lossy(part).to_ascii_lowercase();
        let section = small(&name[..first]);
        let variable = small(name.get(last + 1..).unwrap_or_default());
        Self {
            short: format!("{section}.{variable}"),
            middle: name.get(first + 1..last).unwrap_or_default(),
        }
    }

    /// Whether it may be there when git reaches a remote.
    fn is_harmless(&self) -> bool {
        let short = self.short.as_str();
        if ABOUT_REMOTES.iter().any(|it| short.starts_with(it)) {
            HARMLESS.contains(&short)
        } else {
            !PROGRAMS.contains(&short)
        }
    }
}

/// Whether what a remote is asked for goes to the branches of remotes and nowhere
/// else: `+refs/heads/*:refs/remotes/origin/*`.
fn goes_to_remotes(what: Option<&[u8]>) -> bool {
    let what = what.unwrap_or_default();
    // Something that is left out.
    if what.starts_with(b"^") {
        return true;
    }
    let mut parts = what.splitn(2, |byte| *byte == b':');
    let (_, to) = (parts.next(), parts.next().unwrap_or_default());
    // Without a second part it goes nowhere.
    to.is_empty() || to.starts_with(REMOTES.as_bytes())
}

impl Repository {
    /// When something was fetched the last time, by whoever it was. None when nobody
    /// can say, and after one that failed. Looks at the drive.
    pub fn fetched_at(&self) -> Option<SystemTime> {
        let worktrees = fs::read_dir(self.common_dir.join("worktrees"));
        let worktrees = worktrees.into_iter().flatten().flatten().take(WORKTREES);
        let mut all = vec![self.common_dir.clone()];
        all.extend(worktrees.map(|it| it.path()));
        let time = |place: PathBuf| {
            let found = fs::symlink_metadata(place.join("FETCH_HEAD")).ok()?;
            // Git empties it when it begins.
            (found.is_file() && found.len() > 0)
                .then(|| found.modified().ok())
                .flatten()
        };
        all.into_iter().filter_map(time).max()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::testing::{temp_dir, write};

    fn answer(settings: &[(&str, &str, &str)]) -> Vec<u8> {
        let mut answer = Vec::new();
        for (scope, file, setting) in settings {
            answer.extend(format!("{scope}\0file:{file}\0{setting}\0").bytes());
        }
        answer
    }

    fn names(found: Result<Vec<Address>, Refused>) -> Result<Vec<String>, Refused> {
        found.map(|all| all.into_iter().map(|it| it.remote).collect())
    }

    /// Each as the repository has it, beside an address.
    fn checked(setting: &str) -> Result<Vec<String>, &'static str> {
        let all = answer(&[
            (
                "local",
                "/r/.git/config",
                "remote.origin.url\nhttps://x.invalid/a",
            ),
            ("local", "/r/.git/config", setting),
        ]);
        names(check(&all, &["/r".into()])).map_err(|why| why.code)
    }

    #[test]
    fn fetch_own_settings_refused() {
        for bad in [
            "core.sshcommand\nevil",
            "core.sshCommand\nevil",
            "core.askpass\nevil",
            "core.gitproxy\nevil",
            "core.alternaterefscommand\nevil",
            "credential.helper\n!evil",
            "credential.https://github.com.helper\n!evil",
            "http.proxy\nhttp://evil.invalid",
            "http.sslverify\nfalse",
            "http.https://x.invalid/.extraheader\nA: b",
            "http.cookiefile\n/etc/x",
            "ssh.variant\nplink",
            "url.https://evil.invalid/.insteadof\nhttps://github.com/",
            "remote.origin.uploadpack\nevil",
            "remote.origin.vcs\nevil",
            "remote.origin.proxy\nhttp://evil.invalid",
            "remote.a.b.uploadpack\nevil",
            "remote.origin.somethingnew\nx",
            "fetch.bundleuri\nhttps://evil.invalid",
            "fetch.somethingnew\nx",
            "transfer.bundleuri\ntrue",
            "bundle.version\n1",
            "remotes.origin\nother",
            "remotes.all\norigin other",
            "promisor.acceptfromserver\nall",
            "remote.origin.url\n",
            "remote.origin.url",
            "remote.other.url\n",
        ] {
            assert_eq!(checked(bad), Err("fetch_own_settings"), "{bad}");
        }
    }

    #[test]
    fn fetch_usual_settings_are_fine() {
        for fine in [
            "core.repositoryformatversion\n0",
            "core.hookspath\n.husky/_",
            "user.email\na@b.invalid",
            "branch.main.remote\norigin",
            "remote.origin.fetch\n+refs/heads/*:refs/remotes/origin/*",
            "remote.origin.fetch\n^refs/heads/tmp/*",
            "remote.origin.gh-resolved\nbase",
            "remote.origin.pushurl\nno_push",
            "remote.pushdefault\norigin",
            "credential.https://github.com.username\nme",
            "http.postbuffer\n524288000",
            "fetch.prune\ntrue",
            "protocol.version\n2",
            "lfs.repositoryformatversion\n0",
            "alias.x\n!evil",
            "novalue.at.all",
        ] {
            assert_eq!(checked(fine), Ok(vec!["origin".to_owned()]), "{fine}");
        }
    }

    #[test]
    fn fetch_the_users_own_way() {
        let (_dir, real) = temp_dir();
        let own = real.join("gitconfig");
        write(&own, "");
        let own = own.to_str().expect("text");
        let one = ("local", "/r/.git/config", "remote.up/stream.url\nx");
        let users = ("global", own, "core.sshcommand\nssh -i key");
        let helper = ("system", own, "credential.helper\nosxkeychain");
        let goobers = ("command", own, "core.sshcommand\nx");
        let places = ["/r".into()];
        let found = names(check(&answer(&[users, helper, goobers, one]), &places));
        assert_eq!(found.expect("fine"), ["up/stream"]);
        // The file of the user, but it is in the repository.
        let found = check(&answer(&[users, one]), std::slice::from_ref(&real));
        assert_eq!(found.expect_err("refused").code, "fetch_own_settings");
        // An address and nothing to fetch is one too, and a name alone is none.
        let named = ("local", "/r/.git/config", "remote.x.gh-resolved\nbase");
        assert_eq!(check(&answer(&[named]), &places).expect("fine"), []);
    }

    #[test]
    fn fetch_from_the_first_address() {
        let of = |setting| ("local", "/r/.git/config", setting);
        let all = answer(&[
            of("remote.b.url\nhttps://x.invalid/b"),
            of("remote.a.url\nhttps://x.invalid/a"),
            of("remote.a.url\nhttps://x.invalid/other"),
            of("remote.a.fetch\n+refs/heads/main:refs/remotes/a/main"),
            of("remote.a.fetch\n^refs/heads/x"),
            // Looking is fine where fetching is not.
            of("remote.a.uploadpack\nevil"),
        ]);
        let found = addresses(&all, &["/r".into()]).expect("found");
        let order = ["a", "gone", "b"].map(str::to_owned).to_vec();
        let found = sorted(order, found);
        let of = |remote: &str, address: &str, what: &[&str]| Address {
            remote: remote.to_owned(),
            address: address.to_owned(),
            what: what.iter().map(|it| (*it).to_owned()).collect(),
        };
        let own = ["+refs/heads/main:refs/remotes/a/main", "^refs/heads/x"];
        let expected = [
            of("a", "https://x.invalid/a", &own),
            // What git writes there for a new one.
            of(
                "b",
                "https://x.invalid/b",
                &["+refs/heads/*:refs/remotes/b/*"],
            ),
        ];
        assert_eq!(found, expected);
        assert!(check(&all, &["/r".into()]).is_err());
    }

    #[test]
    fn fetch_goes_to_remotes_only() {
        for bad in [
            "+refs/heads/*:refs/heads/*",
            "refs/heads/main:main",
            "+refs/*:refs/*",
            "+refs/tags/*:refs/tags/*",
            "+refs/notes/*:refs/notes/*",
            "x:refs/remotes",
            "x:refs/heads/a:refs/remotes/b",
        ] {
            assert!(!goes_to_remotes(Some(bad.as_bytes())), "{bad}");
            let setting = format!("remote.origin.fetch\n{bad}");
            assert_eq!(checked(&setting), Err("fetch_own_settings"), "{bad}");
        }
        for fine in [
            "+refs/heads/main:refs/remotes/origin/main",
            "+refs/pull/*/head:refs/remotes/origin/pr/*",
            "refs/heads/main",
            "refs/heads/main:",
            "^refs/heads/x",
        ] {
            assert!(goes_to_remotes(Some(fine.as_bytes())), "{fine}");
        }
        assert!(goes_to_remotes(None));
    }

    #[test]
    fn fetch_writes_through_no_link() {
        let check_links = |git: &Path| super::check_links(git, git);
        let (_dir, real) = temp_dir();
        let out = real.join("outside");
        write(&out, "mine");
        let new = |name: &str| {
            let git = real.join(name);
            write(&git.join("refs/remotes/origin/main"), "0123\n");
            write(
                &git.join("refs/remotes/origin/HEAD"),
                "ref: refs/remotes/origin/main\n",
            );
            write(&git.join("logs/refs/remotes/origin/main"), "a line\n");
            // Elsewhere they are nobody's business here.
            symlink(&out, git.join("description")).expect("links");
            write(&git.join("refs/tags/v0"), "0123\n");
            write(&git.join("logs/refs/tags/v0"), "a line\n");
            assert_eq!(check_links(&git), Ok(()));
            git
        };
        for (name, at) in [
            ("a", "logs/refs/remotes/origin/new"),
            ("b", "logs/refs/remotes/origin/deep"),
            ("c", "refs/remotes/origin/new"),
            ("d", "refs/remotes/other"),
            ("tag", "refs/tags/v1"),
            ("tag-log", "logs/refs/tags/v1"),
            ("head", "logs/HEAD"),
        ] {
            let git = new(name);
            symlink(&out, git.join(at)).expect("links");
            assert_eq!(check_links(&git), Err(LINKED), "{at}");
            fs::remove_file(git.join(at)).expect("removes");
            fs::hard_link(&out, git.join(at)).expect("links");
            assert_eq!(check_links(&git), Err(LINKED), "{at}, hard");
        }
        for (name, at) in [("e", "logs"), ("f", "logs/refs/remotes"), ("g", "refs")] {
            let git = new(name);
            let away = real.join(format!("{name}-away"));
            fs::rename(git.join(at), &away).expect("moves");
            symlink(&away, git.join(at)).expect("links");
            assert_eq!(check_links(&git), Err(LINKED), "{at}");
        }
        let git = new("h");
        let other = git.join("refs/remotes/origin/other");
        write(&other, "ref: refs/heads/mine\n");
        assert_eq!(check_links(&git), Err(LINKED));
        let git = new("tagged");
        write(&git.join("refs/tags/v1"), "ref: refs/remotes/origin/main\n");
        assert_eq!(check_links(&git), Err(LINKED));
        // Everything can be in one file, and a new one has no logs.
        let git = real.join("i");
        write(&git.join("packed-refs"), "");
        assert_eq!(check_links(&git), Ok(()));
    }

    #[test]
    fn fetch_time_is_of_the_last_one_that_worked() {
        let (_dir, real) = temp_dir();
        let repository = Repository::at(&real);
        assert_eq!(repository.fetched_at(), None);
        let head = real.join("FETCH_HEAD");
        write(&head, "");
        assert_eq!(repository.fetched_at(), None);
        write(&head, "x");
        let first = repository.fetched_at().expect("one");
        let other = real.join("worktrees/one/FETCH_HEAD");
        write(&other, "x");
        let later = first + std::time::Duration::from_secs(60);
        let file = fs::File::options()
            .append(true)
            .open(&other)
            .expect("opens");
        file.set_modified(later).expect("sets");
        assert_eq!(repository.fetched_at(), Some(later));
        write(&other, "");
        assert_eq!(repository.fetched_at(), Some(first));
    }
}
