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
//! - What comes in may only go to the branches of the remotes. A repository can ask
//!   for its own branches to be overwritten, as a mirror does. That is refused too.
//! - No branch of a remote is deleted, also not when it is gone there: commits can be
//!   on none but that.
//! - Only `https` and `ssh`. Nobody is asked for a password or about a host: that
//!   would come up in no window.
//! - What git prints has addresses and names in it. It stays here.
//!
//! **Open:** a program can change the settings between the look at them and the
//! command.

use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use tokio::task::spawn_blocking;

use crate::error::Refused;
use crate::filters::{self, Whose, listed};
use crate::git::{Answer, Git, Question, Takes};
use crate::repository::{REMOTES, Repository, UNREADABLE};

/// The most remotes that are asked in one go.
pub const REMOTES_AT_ONCE: usize = 10;

/// More worktrees than anybody has.
const WORKTREES: usize = 1000;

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

const LEFT_OUT: Refused = Refused::new(
    "fetch_left_out",
    "this repository has more remotes than Goober fetches from in one go",
);

/// How it went with one remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub remote: String,
    /// None when everything that is there is here now.
    pub problem: Option<Refused>,
}

impl Git {
    /// Fetch from the remotes, one after the other, those that matter most first. An
    /// error says that no remote was asked.
    pub async fn fetch(&self, repository: &Repository) -> Result<Vec<Fetched>, Refused> {
        // In the order in which they are offered.
        let order = self.refs(repository).await?.remotes;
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
        let check = move || check(&settings.output, &places);
        let there = spawn_blocking(check).await.map_err(|_| UNREADABLE)??;
        let remotes: Vec<_> = order.into_iter().filter(|it| there.contains(it)).collect();
        if remotes.is_empty() {
            return Err(NOWHERE);
        }

        let mut all = Vec::with_capacity(remotes.len());
        for (index, remote) in remotes.into_iter().enumerate() {
            let problem = if index < REMOTES_AT_ONCE {
                self.fetch_one(repository, &remote, index == 0).await?
            } else {
                Some(LEFT_OUT)
            };
            all.push(Fetched { remote, problem });
        }
        Ok(all)
    }

    async fn fetch_one(
        &self,
        repository: &Repository,
        remote: &str,
        is_first: bool,
    ) -> Result<Option<Refused>, Refused> {
        let mut args = vec![
            "fetch",
            "--quiet",
            "--no-prune",
            "--no-prune-tags",
            "--no-recurse-submodules",
            "--no-auto-maintenance",
        ];
        if !is_first {
            // Git keeps the time and what came in a file, which the next one would
            // begin again.
            args.push("--append");
        }
        args.extend(["--", remote]);
        let command = Question {
            args: &args,
            ..Question::default()
        };
        let asked = self.ask_with(repository.about(), Takes::Fetch, command);
        match asked.await {
            Ok(answer) if answer.worked() => Ok(None),
            Ok(answer) => Ok(Some(why(&answer))),
            // The next remote can still be there.
            Err(slow) if slow.code == "git_timed_out" => Ok(Some(slow)),
            Err(other) => Err(other),
        }
    }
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
fn check(answer: &[u8], places: &[PathBuf]) -> Result<Vec<String>, Refused> {
    let mut there = Vec::new();
    for setting in listed(answer, places)? {
        if setting.of == Whose::Commands {
            continue;
        }
        let name = Name::of(setting.name);
        if name.short == "remote.fetch" && !goes_to_remotes(setting.value) {
            return Err(OWN_SETTINGS);
        }
        if setting.of == Whose::Repositorys && !name.is_harmless() {
            return Err(OWN_SETTINGS);
        }
        if name.short == "remote.url"
            && let Ok(remote) = std::str::from_utf8(name.middle)
            && !remote.is_empty()
            && !there.iter().any(|it| it == remote)
        {
            there.push(remote.to_owned());
        }
    }
    Ok(there)
}

/// Parts of the settings that are about reaching a remote. In these, only what is in
/// [`HARMLESS`] is.
const ABOUT_REMOTES: [&str; 8] = [
    "bundle.",
    "credential.",
    "fetch.",
    "http.",
    "remote.",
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
    use super::*;
    use crate::testing::{temp_dir, write};

    fn answer(settings: &[(&str, &str, &str)]) -> Vec<u8> {
        let mut answer = Vec::new();
        for (scope, file, setting) in settings {
            answer.extend(format!("{scope}\0file:{file}\0{setting}\0").bytes());
        }
        answer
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
        check(&all, &["/r".into()]).map_err(|why| why.code)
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
        let found = check(&answer(&[users, helper, goobers, one]), &places);
        assert_eq!(found.expect("fine"), ["up/stream"]);
        // The file of the user, but it is in the repository.
        let found = check(&answer(&[users, one]), std::slice::from_ref(&real));
        assert_eq!(found.expect_err("refused").code, "fetch_own_settings");
        // An address and nothing to fetch is one too, and a name alone is none.
        let named = ("local", "/r/.git/config", "remote.x.gh-resolved\nbase");
        assert_eq!(check(&answer(&[named]), &places).expect("fine"), [""; 0]);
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
