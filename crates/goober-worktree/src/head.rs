//! Where the branch of a checkout is kept beside this Mac, and how what is
//! checked out stands to a commit from there.
//!
//! Git only reads here, and it reads what is on this Mac: it asks no server. The
//! address of a remote is the one that is written in the repository's own
//! settings. What the user's settings would make of it, or what another file
//! says that they include, does not count.

use std::sync::Arc;

use crate::checkout::Checkout;
use crate::error::Refused;
use crate::git::{Git, TOO_LARGE};
use crate::look::Look;
use crate::repository::{UNREADABLE, is_id};

/// The remote of most repositories, and the one for a branch that names none.
const USUAL: &str = "origin";

/// What is checked out, and the remote that belongs to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Upstream {
    /// No branch is checked out.
    Detached,
    /// There is no such remote.
    NoRemote { branch: String },
    /// The address as it is stored. It can be anything, and can have a password
    /// in it.
    At { branch: String, address: String },
}

/// How what is checked out stands to a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// It is that commit.
    Same,
    /// It has that commit and more on top.
    Ahead,
    /// The repository has the commit, but not in what is checked out.
    Apart,
    /// The repository does not have it.
    Missing,
}

impl Git {
    /// Which branch is checked out, and where it would be pushed to.
    pub async fn upstream(&self, checkout: &Arc<Checkout>) -> Result<Upstream, Refused> {
        let look = Look::new(self, checkout, self.limits().changes);
        let answer = look.ask(&["symbolic-ref", "--quiet", "HEAD"]).await?;
        let branch = match (answer.code, answer.lines().as_deref()) {
            (Some(0), Some([name])) => name.strip_prefix("refs/heads/").map(str::to_owned),
            (Some(1), _) => None,
            _ => return Err(answer.failure(UNREADABLE)),
        };
        let Some(branch) = branch else {
            look.check_in_place().await?;
            return Ok(Upstream::Detached);
        };
        let own = look.settings(&format!("branch.{branch}.remote")).await?;
        // The last one counts. It can also be an address, or stand for this
        // repository, and then it names no remote.
        let own = own.last().filter(|it| is_simple(it));
        let remote = own.map_or(USUAL, String::as_str);
        // The first one is where git gets commits from.
        let addresses = look.settings(&format!("remote.{remote}.url")).await?;
        look.check_in_place().await?;
        Ok(match addresses.into_iter().next() {
            Some(address) => Upstream::At { branch, address },
            None => Upstream::NoRemote { branch },
        })
    }

    /// How what is checked out stands to `commit`, the full id of one.
    pub async fn standing(
        &self,
        checkout: &Arc<Checkout>,
        commit: &str,
    ) -> Result<Standing, Refused> {
        if !is_id(commit) {
            return Err(UNREADABLE);
        }
        let look = Look::new(self, checkout, self.limits().changes);
        let head = look.resolve("HEAD").await?;
        let standing = if head.as_deref() == Some(commit) {
            Standing::Same
        } else if look.resolve(commit).await?.is_none() {
            Standing::Missing
        } else if let Some(head) = head {
            let question = ["merge-base", "--is-ancestor", commit, &head];
            let answer = look.ask(&question).await?;
            match answer.code {
                Some(0) => Standing::Ahead,
                Some(1) => Standing::Apart,
                _ => return Err(answer.failure(UNREADABLE)),
            }
        } else {
            // A branch without a commit.
            Standing::Apart
        };
        look.check_in_place().await?;
        Ok(standing)
    }
}

impl Look<'_> {
    /// The values that the repository's own settings have for a name, in order.
    async fn settings(&self, name: &str) -> Result<Vec<String>, Refused> {
        let question = [
            "config",
            "--local",
            "--no-includes",
            "--null",
            "--get-all",
            name,
        ];
        let answer = self.ask(&question).await?;
        if answer.cut {
            return Err(TOO_LARGE);
        }
        match answer.code {
            Some(0) => {}
            // There is none.
            Some(1) => return Ok(Vec::new()),
            _ => return Err(answer.failure(UNREADABLE)),
        }
        let text = String::from_utf8(answer.output).map_err(|_| UNREADABLE)?;
        let values = text.split_terminator('\0');
        Ok(values.map(str::to_owned).collect())
    }
}

/// Whether this is a plain name of a remote.
fn is_simple(name: &str) -> bool {
    let first = name.bytes().next();
    first.is_some_and(|it| it.is_ascii_alphanumeric() || it == b'_')
        && name.len() <= 100
        && name
            .bytes()
            .all(|it| it.is_ascii_alphanumeric() || b"._-".contains(&it))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::*;
    use crate::git::GitLimits;
    use crate::runner::{End, Finished, Job, NotStarted, Pending, Runner};
    use crate::testing::{temp_dir, write};

    const ID: &str = "1234567890abcdef1234567890abcdef12345678";
    const OTHER: &str = "fedcba0987654321fedcba0987654321fedcba09";

    /// Git with these answers. What it does not know fails with exit code 1, as
    /// git does for what is not there.
    #[derive(Default)]
    struct Pretend {
        answers: HashMap<&'static str, (i32, String)>,
        asked: Mutex<Vec<String>>,
    }

    impl Runner for Pretend {
        fn run(&self, job: Job) -> Pending<'_, Result<Finished, NotStarted>> {
            let args: Vec<_> = job.args.iter().filter_map(|it| it.to_str()).collect();
            let args = args.join(" ");
            let found = self.answers.iter().find(|(it, _)| args.ends_with(*it));
            let (code, output) = match args.ends_with("version") {
                true => (0, "git version 2.50.1\n".to_owned()),
                false => found.map_or((1, String::new()), |(_, it)| it.clone()),
            };
            self.asked.lock().expect("locks").push(args);
            Box::pin(async move {
                Ok(Finished {
                    end: End::Exited(Some(code)),
                    output: output.into_bytes(),
                    errors: Vec::new(),
                })
            })
        }
    }

    type Answers = Vec<(&'static str, i32, &'static str)>;

    fn git(answers: &Answers) -> (tempfile::TempDir, PathBuf, Arc<Checkout>, Arc<Pretend>, Git) {
        let (dir, real) = temp_dir();
        write(&real.join("shop/.git/HEAD"), "ref: refs/heads/main\n");
        let checkout = Checkout::of_folder(&real.join("shop")).expect("a checkout");
        let answers = answers.iter();
        let pretend = Arc::new(Pretend {
            answers: answers
                .map(|(question, code, said)| (*question, (*code, (*said).to_owned())))
                .collect(),
            ..Pretend::default()
        });
        let git = Git::new(pretend.clone(), GitLimits::default());
        (dir, real, Arc::new(checkout), pretend, git)
    }

    const HEAD: (&str, i32, &str) = ("symbolic-ref --quiet HEAD", 0, "refs/heads/a/b.c\n");
    const OWN: &str = "--get-all branch.a/b.c.remote";

    #[tokio::test]
    async fn which_remote_belongs_to_a_branch() {
        let at = |address: &str| Upstream::At {
            branch: "a/b.c".to_owned(),
            address: address.to_owned(),
        };
        let origin = ("--get-all remote.origin.url", 0, "one\0two\0");
        let mine = ("--get-all remote.mine.url", 0, "three\0");
        for (answers, is) in [
            (vec![HEAD, origin], at("one")),
            (vec![HEAD, (OWN, 0, "mine\0"), origin, mine], at("three")),
            (vec![HEAD, (OWN, 0, "x\0mine\0"), origin, mine], at("three")),
            // No name of a remote, so it says nothing.
            (vec![HEAD, (OWN, 0, ".\0"), origin], at("one")),
            (vec![HEAD, (OWN, 0, "https://a.b/c\0"), origin], at("one")),
            (vec![HEAD, (OWN, 0, "--x\0"), origin], at("one")),
            (vec![HEAD, (OWN, 0, "\0"), origin], at("one")),
            // A line break is a part of it.
            (
                vec![HEAD, ("--get-all remote.origin.url", 0, "one\nx\0")],
                at("one\nx"),
            ),
            (
                vec![HEAD, (OWN, 0, "gone\0"), origin],
                Upstream::NoRemote {
                    branch: "a/b.c".to_owned(),
                },
            ),
            (vec![origin], Upstream::Detached),
            (
                vec![("symbolic-ref --quiet HEAD", 0, "refs/tags/x\n")],
                Upstream::Detached,
            ),
        ] {
            let (_dir, _, checkout, pretend, git) = git(&answers);
            assert_eq!(git.upstream(&checkout).await, Ok(is), "{answers:?}");
            for asked in pretend.asked.lock().expect("locks").iter() {
                let of_config = asked.contains(" config ");
                let only_its_own = asked.contains("config --local --no-includes --null --get-all");
                assert!(!of_config || only_its_own, "{asked}");
            }
        }
        for broken in [
            vec![("symbolic-ref --quiet HEAD", 128, "")],
            vec![HEAD, (OWN, 3, "")],
            vec![HEAD, ("--get-all remote.origin.url", 128, "")],
        ] {
            let (_dir, _, checkout, _, git) = git(&broken);
            assert_eq!(git.upstream(&checkout).await, Err(UNREADABLE), "{broken:?}");
        }
    }

    #[tokio::test]
    async fn how_it_stands_to_a_commit() {
        let here = (
            "--end-of-options HEAD^{commit}",
            0,
            "1234567890abcdef1234567890abcdef12345678\n",
        );
        let there = (
            "--end-of-options fedcba0987654321fedcba0987654321fedcba09^{commit}",
            0,
            "fedcba0987654321fedcba0987654321fedcba09\n",
        );
        let ancestor = "merge-base --is-ancestor fedcba0987654321fedcba0987654321fedcba09 \
                        1234567890abcdef1234567890abcdef12345678";
        for (answers, commit, is) in [
            (vec![here], ID, Ok(Standing::Same)),
            (vec![here], OTHER, Ok(Standing::Missing)),
            (
                vec![here, there, (ancestor, 0, "")],
                OTHER,
                Ok(Standing::Ahead),
            ),
            (
                vec![here, there, (ancestor, 1, "")],
                OTHER,
                Ok(Standing::Apart),
            ),
            (
                vec![here, there, (ancestor, 128, "")],
                OTHER,
                Err(UNREADABLE),
            ),
            (vec![there], OTHER, Ok(Standing::Apart)),
        ] {
            let (_dir, _, checkout, _, git) = git(&answers);
            assert_eq!(git.standing(&checkout, commit).await, is, "{answers:?}");
        }
        // Only the id of a commit reaches git.
        for odd in ["", "HEAD", "--all", "1234", "main"] {
            let (_dir, _, checkout, pretend, git) = git(&vec![here]);
            assert_eq!(git.standing(&checkout, odd).await, Err(UNREADABLE));
            assert!(pretend.asked.lock().expect("locks").is_empty(), "{odd}");
        }
        // Another folder has its place by now.
        let (_dir, real, checkout, _, git) = git(&vec![here]);
        std::fs::rename(real.join("shop"), real.join("away")).expect("rename");
        let gone = git.standing(&checkout, ID).await.expect_err("is gone");
        assert_eq!(gone.code, "folder_changed");
    }
}
