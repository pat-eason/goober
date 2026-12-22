//! Everything that `gh` is ever started with.
//!
//! `scripts/check-gh-calls.sh` reads this file: it has these commands and flags,
//! and no code elsewhere has any.

use crate::input::{Branch, Number, Repo};

/// The arguments for one start of `gh`. Only the functions here make them, and
/// none of them changes anything at GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args(Vec<String>);

impl Args {
    /// Which version this is. It needs no network.
    pub fn version() -> Self {
        Self(vec!["--version".to_owned()])
    }

    /// The pull requests of a branch, in whatever state.
    pub fn pull_requests(repo: &Repo, branch: &Branch) -> Self {
        Self::new([
            "pr",
            "list",
            "--repo",
            &repo.full(),
            "--head",
            branch.as_str(),
            "--state",
            "all",
            "--limit",
            "20",
            "--json",
            "number,title,url,state,isDraft,isCrossRepository,headRepositoryOwner,headRefOid,\
             baseRefName,mergeable,mergeStateStatus,reviewDecision,updatedAt",
        ])
    }

    /// The checks of a pull request.
    pub fn checks(repo: &Repo, number: Number) -> Self {
        Self::new([
            "pr",
            "checks",
            &number.get().to_string(),
            "--repo",
            &repo.full(),
            "--json",
            "bucket,completedAt,description,event,link,name,startedAt,state,workflow",
        ])
    }

    /// Those of its checks that have to pass.
    pub fn required(repo: &Repo, number: Number) -> Self {
        Self::new([
            "pr",
            "checks",
            &number.get().to_string(),
            "--repo",
            &repo.full(),
            "--required",
            "--json",
            "name,workflow",
        ])
    }

    fn new<const N: usize>(args: [&str; N]) -> Self {
        Self(args.map(str::to_owned).into())
    }

    /// One after the other, for a program that is started without a shell.
    pub fn into_list(self) -> Vec<String> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;

    #[test]
    fn only_fixed_argument_lists() {
        let repo = Repo::new("acme", "shop").expect("fits");
        let branch = Branch::new("feature/one").expect("fits");
        let number = Number::new(41).expect("fits");
        let all = [
            Args::version(),
            Args::pull_requests(&repo, &branch),
            Args::checks(&repo, number),
            Args::required(&repo, number),
        ];
        let [version, list, checks, required] = all.clone().map(Args::into_list);
        assert_eq!(version, ["--version"]);
        assert_eq!(
            list,
            [
                "pr",
                "list",
                "--repo",
                "acme/shop",
                "--head",
                "feature/one",
                "--state",
                "all",
                "--limit",
                "20",
                "--json",
                "number,title,url,state,isDraft,isCrossRepository,headRepositoryOwner,headRefOid,baseRefName,mergeable,mergeStateStatus,reviewDecision,updatedAt",
            ]
        );
        assert_eq!(list[9], Limits::PULL_REQUESTS.to_string());
        assert_eq!(
            checks,
            [
                "pr",
                "checks",
                "41",
                "--repo",
                "acme/shop",
                "--json",
                "bucket,completedAt,description,event,link,name,startedAt,state,workflow",
            ]
        );
        assert_eq!(
            required,
            [
                "pr",
                "checks",
                "41",
                "--repo",
                "acme/shop",
                "--required",
                "--json",
                "name,workflow",
            ]
        );
        let never = [
            "--watch",
            "--web",
            "--jq",
            "--template",
            "--fail-fast",
            "--interval",
            "--app",
            "--search",
        ];
        for args in all {
            let args = args.into_list();
            assert!(!args.iter().any(|it| never.contains(&it.as_str())));
            let command: Vec<_> = args.iter().take_while(|it| !it.starts_with('-')).collect();
            assert!(command.is_empty() || (command[0] == "pr" && command.len() <= 3));
        }
    }
}
