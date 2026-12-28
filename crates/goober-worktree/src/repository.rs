//! Looking at a repository. Nothing here changes it.

use std::path::{Path, PathBuf};

use crate::error::Refused;
use crate::git::{About, Git, Takes};
use crate::names::{check_branch_name, check_ref_name};
use crate::place::real_path;

pub(crate) const UNREADABLE: Refused = Refused::new(
    "repository_unreadable",
    "git cannot read this repository; run `git status` in it to see why",
);

const NO_WORK_TREE: Refused = Refused::new(
    "not_a_work_tree",
    "main_path: is not the top folder of a git checkout",
);

pub(crate) const HEADS: &str = "refs/heads/";
pub(crate) const REMOTES: &str = "refs/remotes/";

/// Leads to the branch that the remote repository calls its own.
pub const ORIGINS_OWN: &str = "refs/remotes/origin/HEAD";

/// The most refs of one kind in a list.
const REFS: usize = 1000;

/// The most that all names in a list take together.
const REFS_BYTES: usize = 512 * 1024;

/// A repository, as it was found a moment ago.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    /// The top folder of the main checkout. For a repository that has none, of
    /// the worktree that was asked about.
    pub top: PathBuf,
    /// Git's directory of that checkout.
    pub git_dir: PathBuf,
    /// Git's directory that all worktrees share. The same for each of them, so
    /// this is what tells one repository from another.
    pub common_dir: PathBuf,
    /// Some of its objects may be on a server only.
    partial: bool,
}

/// What a worktree starts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    /// The full name of a branch or tag. The id of the commit if it was asked
    /// for by that.
    pub name: String,
    /// The full id.
    pub commit: String,
}

/// Branches and tags, by their full names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Refs {
    pub names: Vec<String>,
    /// There are more.
    pub truncated: bool,
    /// The branch that is checked out.
    pub current: Option<String>,
    /// The branch that the remote repository calls its own, or else the current
    /// one.
    pub suggested: Option<String>,
    /// The names of the remotes that the settings have. First is the one that the
    /// current branch follows, then `origin`.
    pub remotes: Vec<String>,
    /// The branches that have a worktree, and the folder of that as git has it.
    pub checked_out: Vec<(String, String)>,
}

/// A branch to open: one that is there, or one of a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Existing {
    /// Without `refs/heads/`.
    pub branch: String,
    /// The branch itself, or the one of the remote, and the commit it is at.
    pub from: Base,
    /// There is none with this name yet, so one has to be made that follows the
    /// one of the remote.
    pub is_fetched: bool,
}

impl Repository {
    #[cfg(test)]
    pub(crate) fn at(common_dir: &Path) -> Self {
        Self {
            top: common_dir.to_owned(),
            git_dir: common_dir.to_owned(),
            common_dir: common_dir.to_owned(),
            partial: false,
        }
    }

    pub(crate) fn about(&self) -> About<'_> {
        About::Pinned {
            git_dir: &self.git_dir,
            work_tree: &self.top,
        }
    }
}

impl Git {
    /// Find the repository that `folder` is a checkout of. `folder` has to be
    /// its own [`real_path`].
    pub async fn inspect(&self, folder: &Path) -> Result<Repository, Refused> {
        let mut found = self.look(folder).await?;
        // A worktree stands for its repository. Files are copied from the main
        // checkout, which goes on being there when the worktree does not.
        if found.git_dir != found.common_dir
            && found.common_dir.file_name().is_some_and(|it| it == ".git")
            && let Some(main) = found.common_dir.parent().and_then(real_path)
            && let Ok(main) = self.look(&main).await
            && main.git_dir == found.common_dir
        {
            found = main;
        }

        let names = self.settings(found.about()).await?;
        found.partial = names.iter().any(|name| {
            name == "extensions.partialclone"
                || part(name, "remote.", ".promisor").is_some()
                || part(name, "remote.", ".partialclonefilter").is_some()
        });
        Ok(found)
    }

    /// The names of the settings that count in a checkout, from all files that
    /// have any. Refused if hooks are among them.
    pub(crate) async fn settings(&self, about: About<'_>) -> Result<Vec<String>, Refused> {
        let question = ["config", "--list", "--name-only", "-z"];
        let answer = self.ask(about, Takes::Look, &question, Vec::new()).await?;
        if !answer.worked() {
            return Err(answer.failure(UNREADABLE));
        }
        let names = answer.output.split(|byte| *byte == 0);
        let names: Vec<_> = names
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect();
        for name in &names {
            check_no_hook(name)?;
        }
        Ok(names)
    }

    async fn look(&self, folder: &Path) -> Result<Repository, Refused> {
        let question = [
            "rev-parse",
            "--path-format=absolute",
            "--is-inside-work-tree",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ];
        let about = About::Folder(folder);
        let answer = self.ask(about, Takes::Look, &question, Vec::new()).await?;
        let lines = answer.lines();
        if !answer.worked() {
            // There is something, and git does not want to read it, for example
            // because it belongs to another user.
            let there = folder.join(".git").symlink_metadata().is_ok();
            let inside = lines.is_some_and(|it| it.first() == Some(&"false"));
            return Err(if there && !inside {
                UNREADABLE
            } else {
                NO_WORK_TREE
            });
        }
        // A path with a line break in it makes more lines.
        let Some([_, top, git_dir, common_dir]) = lines.as_deref() else {
            return Err(Refused::new(
                "folder_characters",
                "main_path: line breaks and control characters are not allowed",
            ));
        };
        let real = |path: &str| real_path(Path::new(path)).ok_or(UNREADABLE);
        // `core.worktree` can name any other folder.
        if real(top)? != folder {
            return Err(NO_WORK_TREE);
        }
        let repository = Repository {
            top: folder.to_owned(),
            git_dir: real(git_dir)?,
            common_dir: real(common_dir)?,
            partial: false,
        };
        let odd = |path: &Path| path.to_str().is_none_or(|it| it.contains(char::is_control));
        if odd(&repository.git_dir) || odd(&repository.common_dir) {
            return Err(UNREADABLE);
        }
        Ok(repository)
    }

    /// The branch that is checked out. None on a detached HEAD.
    async fn current_branch(&self, repository: &Repository) -> Result<Option<String>, Refused> {
        self.symbolic_ref(repository, "HEAD").await
    }

    pub(crate) async fn symbolic_ref(
        &self,
        repository: &Repository,
        name: &str,
    ) -> Result<Option<String>, Refused> {
        let question = ["symbolic-ref", "--quiet", name];
        let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
        let answer = asked.await?;
        let name = answer
            .lines()
            .and_then(|it| it.first().map(|it| (*it).to_owned()));
        Ok(name.filter(|_| answer.worked()))
    }

    /// What can be chosen to start from.
    pub async fn refs(&self, repository: &Repository) -> Result<Refs, Refused> {
        let mut refs = Refs::default();
        let count = format!("--count={}", REFS + 1);
        for kind in ["refs/heads", "refs/remotes", "refs/tags"] {
            // A folder can have a line break in its name, and nothing has a zero.
            let question = [
                "for-each-ref",
                &count,
                "--format=%(refname)%00%(symref)%00%(worktreepath)%00",
                kind,
            ];
            let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
            let answer = asked.await?;
            if !answer.worked() {
                return Err(answer.failure(UNREADABLE));
            }
            let parts: Vec<_> = answer.output.split(|byte| *byte == 0).collect();
            // What comes after the last one is a line break.
            let all = parts.chunks_exact(3);
            refs.truncated |= all.len() > REFS;
            for each in all.take(REFS) {
                let text = |at: usize| std::str::from_utf8(each[at]).ok();
                let (Some(name), Some(target)) = (text(0), text(1)) else {
                    continue;
                };
                // `origin/HEAD` is another name for one that is listed itself.
                if !target.is_empty() {
                    continue;
                }
                let name = name.trim_start_matches('\n');
                refs.names.push(name.to_owned());
                if let Some(folder) = text(2).filter(|it| !it.is_empty()) {
                    refs.checked_out.push((name.to_owned(), folder.to_owned()));
                }
            }
        }
        // A name can be a thousand letters long.
        let mut room = REFS_BYTES;
        let fit = refs.names.iter().take_while(|name| {
            let fits = name.len() <= room;
            room = room.saturating_sub(name.len());
            fits
        });
        let fit = fit.count();
        refs.truncated |= fit < refs.names.len();
        refs.names.truncate(fit);
        refs.checked_out.truncate(REFS);
        refs.remotes = self.remotes(repository).await?;
        refs.current = self.current_branch(repository).await?;
        let followed = self.followed(repository, refs.current.as_deref()).await?;
        let place = |name: &String| (*name != followed, name != "origin");
        refs.remotes.sort_by_key(place);
        let remote = self.symbolic_ref(repository, ORIGINS_OWN);
        let remote = remote.await?.filter(|name| refs.names.contains(name));
        refs.suggested = remote.or_else(|| refs.current.clone());
        Ok(refs)
    }

    /// The remote of the branch that this one follows. Empty when there is none.
    async fn followed(
        &self,
        repository: &Repository,
        branch: Option<&str>,
    ) -> Result<String, Refused> {
        let Some(branch) = branch else {
            return Ok(String::new());
        };
        let question = ["for-each-ref", "--format=%(upstream:remotename)", branch];
        let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
        let answer = asked.await?;
        let name = answer
            .lines()
            .and_then(|it| it.first().map(|it| (*it).to_owned()));
        Ok(name.unwrap_or_default())
    }

    async fn remotes(&self, repository: &Repository) -> Result<Vec<String>, Refused> {
        let mut remotes: Vec<String> = Vec::new();
        for setting in self.settings(repository.about()).await? {
            let name = setting.strip_prefix("remote.");
            let name = name.and_then(|it| it.rsplit_once('.')).map(|it| it.0);
            if let Some(name) = name.filter(|name| !remotes.iter().any(|it| it == name)) {
                remotes.push(name.to_owned());
            }
        }
        remotes.truncate(REFS);
        Ok(remotes)
    }

    /// Settle which branch is meant by the name of one, short or in full. One
    /// that is here goes before one of a remote. Refused when it can't have a
    /// worktree.
    pub async fn existing(&self, repository: &Repository, name: &str) -> Result<Existing, Refused> {
        let none = Refused::new(
            "branch_not_found",
            "existing_branch: this repository has no such branch, and nobody has fetched one",
        );
        check_ref_name(name).map_err(|_| none)?;
        let names = if name.starts_with(HEADS) || name.starts_with(REMOTES) {
            vec![name.to_owned()]
        } else {
            vec![format!("{HEADS}{name}"), format!("{REMOTES}{name}")]
        };
        let full = self.first_of(repository, &names).await?.ok_or(none)?;
        let from = self.base(repository, Some(&full)).await?;
        if let Some(branch) = full.strip_prefix(HEADS) {
            let there = self.branch(repository, branch).await?;
            if there.is_some_and(|it| it.checked_out) {
                return Err(Refused::new(
                    "branch_checked_out",
                    "existing_branch: this branch is checked out in another folder; switch that \
                     one to another branch first",
                ));
            }
            return Ok(Existing {
                branch: branch.to_owned(),
                from,
                is_fetched: false,
            });
        }
        let below = full.strip_prefix(REMOTES).ok_or(none)?;
        let remotes = self.remotes(repository).await?;
        // The name of a remote can be the beginning of that of another one.
        let branch = remotes
            .iter()
            .filter_map(|remote| below.strip_prefix(remote.as_str())?.strip_prefix('/'))
            .min_by_key(|branch| branch.len())
            .ok_or(Refused::new(
                "branch_not_followed",
                "existing_branch: the remote of this branch is not in the git settings any more, \
                 so no branch can follow it; start a new branch from it",
            ))?;
        self.check_branch(repository, branch)
            .await
            .map_err(|why| match why.code {
                "branch_exists" => Refused::new(
                    why.code,
                    "existing_branch: this repository has a branch with this name already; open \
                     that one",
                ),
                "branch_blocked" => Refused::new(
                    why.code,
                    "existing_branch: another branch is in the way, because its name begins the \
                     same way or has the same letters in another case",
                ),
                _ => why,
            })?;
        Ok(Existing {
            branch: branch.to_owned(),
            from,
            is_fetched: true,
        })
    }

    /// Where the branch at `commit` left the one that work here usually starts
    /// from: `usual`, or the branch that the remote repository calls its own.
    /// The commit itself when there is no such place.
    pub async fn left_at(
        &self,
        repository: &Repository,
        commit: &str,
        usual: Option<&str>,
    ) -> Result<String, Refused> {
        let usual = match usual {
            Some(usual) => Some(usual.to_owned()),
            None => match self.symbolic_ref(repository, ORIGINS_OWN).await? {
                None => self.current_branch(repository).await?,
                own => own,
            },
        };
        let Some(usual) = usual else {
            return Ok(commit.to_owned());
        };
        let question = ["merge-base", "--end-of-options", &usual, commit];
        let asked = self.ask(repository.about(), Takes::Work, &question, Vec::new());
        let answer = asked.await?;
        // Whoever has deleted that branch meanwhile gets no worse than this.
        Ok(match answer.lines().as_deref() {
            Some([id, ..]) if answer.worked() && is_id(id) => (*id).to_owned(),
            _ => commit.to_owned(),
        })
    }

    /// Settle what to start from. Without a name it is the branch that is
    /// checked out.
    pub async fn base(&self, repository: &Repository, name: Option<&str>) -> Result<Base, Refused> {
        let name = match name {
            Some(name) => self.full_name(repository, name).await?,
            None => self.current_branch(repository).await?.ok_or(Refused::new(
                "base_ref_detached",
                "base_ref: the main checkout is on no branch, so say what to start from",
            ))?,
        };
        let commit = format!("{name}^{{commit}}");
        let question = [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &commit,
        ];
        let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
        let answer = asked.await?;
        let commit = match answer.lines().as_deref() {
            Some([commit]) if answer.worked() && is_id(commit) => (*commit).to_owned(),
            _ => return Err(NO_BASE),
        };
        self.check_commit(repository, &commit).await?;
        Ok(Base { name, commit })
    }

    /// A branch goes before a remote one, that before a tag, and all of them
    /// before a commit. Git itself prefers tags, and only warns about it.
    async fn full_name(&self, repository: &Repository, name: &str) -> Result<String, Refused> {
        check_ref_name(name)?;
        let names = if name.starts_with("refs/") {
            vec![name.to_owned()]
        } else {
            let kinds = ["refs/heads", "refs/remotes", "refs/tags"];
            kinds.map(|kind| format!("{kind}/{name}")).to_vec()
        };
        if let Some(known) = self.first_of(repository, &names).await? {
            return Ok(known);
        }
        let hex = |it: u8| it.is_ascii_hexdigit();
        if (7..=64).contains(&name.len()) && name.bytes().all(hex) {
            return Ok(name.to_ascii_lowercase());
        }
        Err(NO_BASE)
    }

    /// The first of these full names that there is.
    async fn first_of(
        &self,
        repository: &Repository,
        names: &[String],
    ) -> Result<Option<String>, Refused> {
        let mut question = vec!["for-each-ref", "--format=%(refname)"];
        question.extend(names.iter().map(String::as_str));
        let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
        let answer = asked.await?;
        if !answer.worked() {
            return Ok(None);
        }
        let found: Vec<_> = answer.output.split(|byte| *byte == b'\n').collect();
        let known = names.iter().find(|it| found.contains(&it.as_bytes()));
        Ok(known.cloned())
    }

    /// Whether a worktree can be made from this commit.
    async fn check_commit(&self, repository: &Repository, commit: &str) -> Result<(), Refused> {
        let incomplete = Refused::new(
            "repository_incomplete",
            "this clone lacks some of the files of that commit; fetch them with git first, \
             because Goober does not use the network for this",
        );
        if repository.partial {
            let question = [
                "rev-list",
                "--quiet",
                "--objects",
                "--no-walk",
                "--end-of-options",
                commit,
            ];
            let asked = self.ask(repository.about(), Takes::Work, &question, Vec::new());
            if !asked.await?.worked() {
                return Err(incomplete);
            }
        }
        let question = ["ls-tree", "-z", "--name-only", commit];
        let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
        let answer = asked.await?;
        if !answer.worked() {
            return Err(answer.failure(incomplete));
        }
        let mut names = answer.output.split(|byte| *byte == 0);
        // On a drive that ignores case, any spelling is the file that git reads.
        if names.any(|name| name.eq_ignore_ascii_case(b".gitmodules")) {
            return Err(Refused::new(
                "submodules_unsupported",
                "Goober cannot make a workspace from a commit with submodules yet",
            ));
        }
        Ok(())
    }

    /// Whether a branch with this name can be made.
    pub async fn check_branch(&self, repository: &Repository, name: &str) -> Result<(), Refused> {
        check_branch_name(name)?;
        let first = name.split('/').next().unwrap_or(name);
        // The first one finds only a branch with just this name when the case is
        // another.
        let pattern = format!("refs/heads/{first}");
        let below = format!("{pattern}/**");
        let question = [
            "for-each-ref",
            "--ignore-case",
            "--format=%(refname)",
            &pattern,
            &below,
        ];
        let asked = self.ask(repository.about(), Takes::Look, &question, Vec::new());
        let answer = asked.await?;
        if !answer.worked() {
            return Err(answer.failure(UNREADABLE));
        }
        for line in answer.output.split(|byte| *byte == b'\n') {
            let line = String::from_utf8_lossy(line);
            if let Some(there) = line.strip_prefix("refs/heads/") {
                check_clash(there, name)?;
            }
        }
        Ok(())
    }
}

const NO_BASE: Refused = Refused::new(
    "base_ref_not_found",
    "base_ref: this repository has no such branch, tag or commit, or the branch has no commits",
);

/// Refuse a setting that defines a hook.
pub(crate) fn check_no_hook(setting: &str) -> Result<(), Refused> {
    let has = |variable| part(setting, "hook.", variable).is_some();
    if has(".command") || has(".event") {
        return Err(Refused::new(
            "repository_has_config_hooks",
            "the git settings of this repository, or your own, define hooks \
             (hook.<name>.command), and Goober cannot be sure to keep them from running",
        ));
    }
    Ok(())
}

/// `<name>` in a setting that is called `<section><name><variable>`.
pub(crate) fn part<'a>(setting: &'a str, section: &str, variable: &str) -> Option<&'a str> {
    setting.strip_prefix(section)?.strip_suffix(variable)
}

/// The full id of a commit, as git prints it.
pub(crate) fn is_id(text: &str) -> bool {
    let hex = |it: u8| it.is_ascii_digit() || (b'a'..=b'f').contains(&it);
    (text.len() == 40 || text.len() == 64) && text.bytes().all(hex)
}

/// Whether the branch `there` keeps `new` from being made. Git stores a branch
/// as a file, so `a` and `a/b` cannot both exist. And on a drive that ignores
/// case, making `a/x` beside `A/x` would change what the other one means.
fn check_clash(there: &str, new: &str) -> Result<(), Refused> {
    let mut parts = there.split('/').zip(new.split('/'));
    let blocked = loop {
        match parts.next() {
            // One of them is the beginning of the other, or they are the same.
            None => break true,
            Some((there, new)) if there == new => {}
            Some((there, new)) => break there.to_lowercase() == new.to_lowercase(),
        }
    };
    if there.to_lowercase() == new.to_lowercase() {
        return Err(Refused::new(
            "branch_exists",
            "branch: this repository already has one with this name",
        ));
    }
    if blocked {
        return Err(Refused::new(
            "branch_blocked",
            "branch: another branch is in the way, because its name begins the same way or has \
             the same letters in another case",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches_in_the_way() {
        let code = |there: &str| check_clash(there, "goober/shop").err().map(|it| it.code);
        for (there, why) in [
            ("goober/shop", Some("branch_exists")),
            ("goober/Shop", Some("branch_exists")),
            ("Goober/shop", Some("branch_exists")),
            ("goober", Some("branch_blocked")),
            ("Goober", Some("branch_blocked")),
            ("goober/shop/cart", Some("branch_blocked")),
            ("Goober/other", Some("branch_blocked")),
            ("goober/Shop/cart", Some("branch_blocked")),
            ("goober/other", None),
            ("goober/shop-2", None),
            ("goober2/shop", None),
            ("main", None),
        ] {
            assert_eq!(code(there), why, "{there}");
        }
    }
}
