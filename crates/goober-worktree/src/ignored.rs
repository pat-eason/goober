//! Which files git ignores, for whoever must not get one of them.
//!
//! [`Git::marks`](crate::git::Git) and [`Git::ignored`](crate::git::Git) are a
//! help for the eye. When they are wrong, a list shows a name too much. Here a
//! wrong answer sends a file to a company that must not have it, so:
//!
//! - There is an answer only when git had nothing to complain about. It says
//!   "none is ignored" about a `.gitignore` that it cannot read, with a warning
//!   that nobody sees.
//! - Every path has an answer of its own, and none is taken from silence. For
//!   many files at once there is a list of those that are not ignored, so one
//!   that git says nothing about is not in it.
//! - The rules that the user has for all repositories count, whatever the
//!   settings of this one say. Whoever works in a workspace can write to those.
//!   They can add rules, and take none away.
//! - Capitals do not matter, as they do not for the drive.
//!
//! What git tracks it does not ignore, also when a rule fits. That is in every
//! clone already.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use crate::checkout::Checkout;
use crate::error::Refused;
use crate::filters::{self, variables};
use crate::git::{Answer, Git, TOO_LARGE, Variable};
use crate::look::Look;
use crate::repository::UNREADABLE;

/// Where git finds the user's own rules when no setting says it.
const USUAL: &str = "~/.config/git/ignore";

/// The setting, as git writes its name.
const EXCLUDES: &[u8] = b"core.excludesfile";

/// The files with rules that settings name.
#[derive(Debug, PartialEq, Eq)]
struct Named {
    users: Vec<u8>,
    repositorys: Option<Vec<u8>>,
}

/// Reads the answer to [`filters::QUESTION`]. `usual` is for when the user has
/// no such setting.
fn named(answer: &[u8], usual: Vec<u8>) -> Option<Named> {
    let mut parts: Vec<_> = answer.split(|byte| *byte == 0).collect();
    let ends_well = parts.pop().is_some_and(<[u8]>::is_empty);
    // Goober's own settings are always in it.
    if !ends_well || parts.is_empty() || parts.len() % 3 != 0 {
        return None;
    }
    let (mut users, mut repositorys) = (None, None);
    for setting in parts.chunks_exact(3) {
        let [scope, _, text] = setting else {
            return None;
        };
        let mut words = text.splitn(2, |byte| *byte == b'\n');
        if words.next() != Some(EXCLUDES) {
            continue;
        }
        let value = words.next()?.to_vec();
        // A later one wins, and git has them in that order.
        match *scope {
            b"system" | b"global" => users = Some(value),
            b"local" | b"worktree" => repositorys = Some(value),
            // From Goober.
            b"command" => {}
            _ => return None,
        }
    }
    Some(Named {
        users: users.unwrap_or(usual),
        repositorys,
    })
}

/// What git says about each of these paths, in their order. None when that is
/// not what it was asked.
fn read(answer: &Answer, paths: &[String]) -> Option<Vec<bool>> {
    let output = answer.output.strip_suffix(b"\0")?;
    let fields: Vec<_> = output.split(|byte| *byte == 0).collect();
    if fields.len() != paths.len() * 4 {
        return None;
    }
    let mut ignored = Vec::with_capacity(paths.len());
    for (path, record) in paths.iter().zip(fields.chunks_exact(4)) {
        let [_file, _line, rule, about] = record else {
            return None;
        };
        if about.strip_prefix(b"./") != Some(path.as_bytes()) {
            return None;
        }
        // One that begins with this says that the path is not ignored.
        ignored.push(!rule.is_empty() && !rule.starts_with(b"!"));
    }
    Some(ignored)
}

impl Git {
    /// Say which of these paths in a checkout git ignores, or that nobody can
    /// tell. They need not exist. None may be empty.
    pub async fn surely_ignored(
        &self,
        checkout: &Arc<Checkout>,
        paths: &[String],
    ) -> Result<Vec<bool>, Refused> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let paths: Vec<_> = paths.iter().map(|path| checkout.for_git(path)).collect();
        let look = Look::new(self, checkout, self.limits().marks);
        let mut ignored = vec![false; paths.len()];
        for file in files_with_rules(&look).await? {
            let answer = look.check_rules(&paths, file).await?;
            check(&answer)?;
            let found = read(&answer, &paths).ok_or(UNREADABLE)?;
            for (ignored, found) in ignored.iter_mut().zip(found) {
                *ignored |= found;
            }
        }
        look.check_in_place().await?;
        Ok(ignored)
    }

    /// All files in a folder of a checkout, and in those below it, that git does
    /// not ignore, or that nobody can tell. An empty path is all of the checkout,
    /// and that of a file is this one.
    ///
    /// They are those that git tracks and those that it does not know yet. One
    /// can be gone, or be a repository of its own: that has a slash at its end, or
    /// looks like a file.
    pub async fn surely_listed(
        &self,
        checkout: &Arc<Checkout>,
        path: &str,
    ) -> Result<Vec<String>, Refused> {
        let look = Look::new(self, checkout, self.limits().marks);
        let folder = checkout.for_git(path);
        let mut listed: Option<BTreeSet<String>> = None;
        for file in files_with_rules(&look).await? {
            let answer = look.list_files(folder.trim_end_matches('/'), file).await?;
            check(&answer)?;
            if !answer.worked() {
                return Err(answer.failure(UNREADABLE));
            }
            let found = names(&answer, checkout).ok_or(UNREADABLE)?;
            listed = Some(match listed {
                Some(before) => &before & &found,
                None => found,
            });
        }
        look.check_in_place().await?;
        Ok(listed.unwrap_or_default().into_iter().collect())
    }
}

/// Where to find the rules that settings name, for one command after the other:
/// git takes only one such file at a time.
async fn files_with_rules(look: &Look<'_>) -> Result<Vec<Vec<Variable>>, Refused> {
    let settings = look.ask(&filters::QUESTION).await?;
    check(&settings)?;
    let named = named(&settings.output, usual()).ok_or(UNREADABLE)?;
    let files = [Some(named.users), named.repositorys].into_iter().flatten();
    let files = files.map(|file| variables(vec![(EXCLUDES.to_vec(), file)]));
    Ok(files.collect())
}

/// The paths in a list of git's. None when it does not end as one does. A name
/// that is no text is nothing that anybody could ask for.
fn names(answer: &Answer, checkout: &Checkout) -> Option<BTreeSet<String>> {
    if answer.output.is_empty() {
        return Some(BTreeSet::new());
    }
    let paths = answer.output.strip_suffix(b"\0")?.split(|byte| *byte == 0);
    let paths = paths.filter_map(|path| {
        let path = std::str::from_utf8(checkout.inside(path)?).ok()?;
        Some(path.to_owned())
    });
    Some(paths.collect())
}

/// Whether git answered, with everything there is and nothing to complain about.
fn check(answer: &Answer) -> Result<(), Refused> {
    if answer.cut {
        return Err(TOO_LARGE);
    }
    // One means that no path is ignored.
    if !matches!(answer.code, Some(0 | 1)) || answer.complained() {
        return Err(answer.failure(UNREADABLE));
    }
    Ok(())
}

fn usual() -> Vec<u8> {
    use std::os::unix::ffi::OsStringExt;
    let place = std::env::var_os("XDG_CONFIG_HOME").filter(|it| !it.is_empty());
    place.map_or_else(
        || USUAL.into(),
        |place| {
            PathBuf::from(place)
                .join("git/ignore")
                .into_os_string()
                .into_vec()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(settings: &[(&str, &str)]) -> Vec<u8> {
        let settings = settings.iter();
        let settings = settings.map(|(scope, text)| format!("{scope}\0file:/x\0{text}\0"));
        settings.collect::<String>().into_bytes()
    }

    #[test]
    fn whose_rules_count() {
        let own = ("command", "core.excludesfile\n/dev/null");
        let of = |settings: &[(&str, &str)]| {
            let found = named(&listed(settings), b"usual".to_vec())?;
            let text = |it: Vec<u8>| String::from_utf8(it).expect("text");
            Some((text(found.users), found.repositorys.map(text)))
        };
        let wanted =
            |users: &str, other: Option<&str>| Some((users.to_owned(), other.map(str::to_owned)));
        assert_eq!(of(&[own]), wanted("usual", None));
        let global = ("global", "core.excludesfile\n~/mine");
        assert_eq!(of(&[global, own]), wanted("~/mine", None));
        let system = ("system", "core.excludesfile\n/etc/all");
        assert_eq!(of(&[system, global, own]), wanted("~/mine", None));
        assert_eq!(of(&[system, own]), wanted("/etc/all", None));
        // The repository cannot switch them off, and what it adds counts too.
        let local = ("local", "core.excludesfile\n/dev/null");
        assert_eq!(
            of(&[global, local, own]),
            wanted("~/mine", Some("/dev/null"))
        );
        let worktree = ("worktree", "core.excludesfile\nmore");
        assert_eq!(of(&[local, worktree, own]), wanted("usual", Some("more")));
        // Another setting.
        let other = ("local", "core.ignorecase\nfalse");
        assert_eq!(of(&[other, own]), wanted("usual", None));

        for unclear in [
            &b""[..],
            b"global\0file:/x\0",
            b"global\0file:/x\0core.excludesfile\nx",
            b"global\0file:/x\0core.excludesfile\0",
            b"elsewhere\0file:/x\0core.excludesfile\nx\0",
        ] {
            assert_eq!(named(unclear, Vec::new()), None);
        }
    }

    #[test]
    fn an_answer_for_each_path() {
        let paths = ["a.log", "keep", "b"].map(str::to_owned);
        let of = |text: &str| read(&Answer::of(text.as_bytes()), &paths);
        let whole = ".gitignore\x001\0*.log\0./a.log\0.gitignore\x002\0!keep\0./keep\0\0\0\0./b\0";
        assert_eq!(of(whole), Some(vec![true, false, false]));
        for wrong in [
            "",
            "\0",
            // One is missing.
            ".gitignore\x001\0*.log\0./a.log\0\0\0\0./b\0",
            // In another order, and about something else.
            "\0\0\0./keep\0\0\0\0./a.log\0\0\0\0./b\0",
            "\0\0\0./a.log\0\0\0\0./keep\0\0\0\0./c\0",
            // It ends in the middle.
            "\0\0\0./a.log\0\0\0\0./keep\0\0\0\0./b",
        ] {
            assert_eq!(of(wrong), None, "{wrong:?}");
        }
    }
}
