//! Which pull request belongs to the branch in the folder.
//!
//! GitHub is asked for a branch by its name only, and anybody can have a branch
//! of the same name in a fork. Such a pull request is a stranger's: it is counted
//! and never shown.

use std::cmp::Reverse;

use crate::input::Repo;
use crate::problem::Problem;
use crate::pull_request::{PullRequest, PullRequests, State};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The one to show: an open one, or else the one that changed last.
    pub shown: Option<PullRequest>,
    /// Other open ones, by their numbers, the newest first.
    pub other_open: Vec<u32>,
    /// From a fork, with a branch of the same name.
    pub from_forks: u32,
    /// Of another account, although it is not from a fork.
    pub of_others: u32,
}

/// Choose from what GitHub has for this repository and branch.
pub fn choose(repo: &Repo, all: PullRequests) -> Result<Found, Problem> {
    let (mut from_forks, mut of_others) = (0, 0);
    let mut ours = all.list;
    ours.retain(|it| {
        let is_ours = !it.from_a_fork && it.owner.as_deref().is_some_and(|it| repo.is_of(it));
        match (is_ours, it.from_a_fork) {
            (true, _) => {}
            (false, true) => from_forks += 1,
            (false, false) => of_others += 1,
        }
        is_ours
    });
    ours.sort_by_key(|it| (it.state != State::Open, Reverse(it.updated_ms)));
    let has_open = ours.first().is_some_and(|it| it.state == State::Open);
    // Strangers can fill the list, and the one that is looked for would then be
    // missing in it.
    if all.is_full && !has_open {
        return Err(Problem::TooMany);
    }
    let open = ours.iter().filter(|it| it.state == State::Open);
    let other_open = open.skip(1).map(|it| it.number.get()).collect();
    Ok(Found {
        shown: ours.into_iter().next(),
        other_open,
        from_forks,
        of_others,
    })
}

impl Found {
    /// What to say beside the pull request, or in place of it.
    pub fn sentences(&self, repo: &Repo) -> Vec<String> {
        let mut all = Vec::new();
        match &self.shown {
            None => all.push(format!(
                "No pull request for this branch in {}. If this is a fork, the pull request may \
                 be in the original; Goober does not look there yet.",
                repo.full()
            )),
            Some(shown) if !self.other_open.is_empty() => {
                let others: Vec<_> = self.other_open.iter().map(|it| format!("#{it}")).collect();
                let others = match others.as_slice() {
                    [one] => format!("the other one is {one}"),
                    [some @ .., last] => {
                        format!("the others are {} and {last}", some.join(", "))
                    }
                    [] => String::new(),
                };
                all.push(format!(
                    "{} open pull requests for this branch; showing #{}, and {others}",
                    self.other_open.len() + 1,
                    shown.number.get()
                ));
            }
            Some(_) => {}
        }
        match self.from_forks {
            0 => {}
            1 => {
                all.push("1 pull request from a fork with this branch name was ignored".to_owned())
            }
            count => all.push(format!(
                "{count} pull requests from forks with this branch name were ignored"
            )),
        }
        match self.of_others {
            0 => {}
            1 => all.push(
                "1 pull request of another owner with this branch name was ignored".to_owned(),
            ),
            count => all.push(format!(
                "{count} pull requests of other owners with this branch name were ignored"
            )),
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::Limits;
    use crate::pull_request::tests::{all, one};

    fn repo() -> Repo {
        Repo::new("Acme", "shop").expect("fits")
    }

    fn found(list: &[Value]) -> Found {
        choose(&repo(), all(list).expect("reads")).expect("chooses")
    }

    fn at(day: u32) -> String {
        format!("2026-03-{day:02}T10:00:00Z")
    }

    #[test]
    fn pr_choice() {
        let number = |it: &Found| it.shown.as_ref().map(|it| it.number.get());
        // An open one, even if others are newer. Of several the newest.
        let some = found(&[
            one(38, json!({"state": "MERGED", "updatedAt": at(9)})),
            one(39, json!({"updatedAt": at(2)})),
            one(41, json!({"updatedAt": at(3)})),
            one(40, json!({"state": "CLOSED", "updatedAt": at(8)})),
        ]);
        assert_eq!(
            (number(&some), some.other_open.as_slice()),
            (Some(41), &[39][..])
        );
        assert_eq!(
            some.sentences(&repo()),
            ["2 open pull requests for this branch; showing #41, and the other one is #39"]
        );
        let three = found(&[
            one(1, json!({"updatedAt": at(1)})),
            one(3, json!({"updatedAt": at(3)})),
            one(2, json!({"updatedAt": at(2)})),
        ]);
        assert_eq!(
            three.sentences(&repo()),
            ["3 open pull requests for this branch; showing #3, and the others are #2 and #1"]
        );
        // Only those that are over.
        let over = found(&[
            one(4, json!({"state": "CLOSED", "updatedAt": at(4)})),
            one(5, json!({"state": "MERGED", "updatedAt": at(5)})),
        ]);
        assert_eq!(number(&over), Some(5));
        assert_eq!(over.shown.expect("one").state, State::Merged);
        assert!(over.other_open.is_empty());

        let none = found(&[]);
        assert_eq!(number(&none), None);
        assert_eq!(
            none.sentences(&repo()),
            [
                "No pull request for this branch in Acme/shop. If this is a fork, the pull request \
                 may be in the original; Goober does not look there yet."
            ]
        );
    }

    #[test]
    fn pr_choice_of_strangers() {
        let fork = json!({"isCrossRepository": true, "headRepositoryOwner": {"login": "mallory"}});
        let gone = json!({"isCrossRepository": true, "headRepositoryOwner": null});
        // Its owner has the same name, and it is from a fork all the same.
        let odd = json!({"isCrossRepository": true});
        let other = json!({"headRepositoryOwner": {"login": "mallory"}});
        let look_alike = json!({"headRepositoryOwner": {"login": "\u{430}cme"}});
        for (stranger, forks, others) in [
            (&fork, 1, 0),
            (&gone, 1, 0),
            (&odd, 1, 0),
            (&other, 0, 1),
            (&look_alike, 0, 1),
        ] {
            let alone = found(&[one(7, stranger.clone())]);
            assert_eq!(alone.shown, None, "{stranger}");
            assert_eq!((alone.from_forks, alone.of_others), (forks, others));
            let beside = found(&[one(7, stranger.clone()), one(6, json!({"state": "CLOSED"}))]);
            assert_eq!(beside.shown.expect("ours").number.get(), 6);
        }
        let both = found(&[one(1, fork.clone()), one(2, fork.clone()), one(3, other)]);
        assert_eq!(
            both.sentences(&repo())[1..],
            [
                "2 pull requests from forks with this branch name were ignored",
                "1 pull request of another owner with this branch name was ignored",
            ]
        );
        assert_eq!(
            found(&[one(1, fork.clone()), one(2, json!({}))]).sentences(&repo()),
            ["1 pull request from a fork with this branch name was ignored"]
        );

        // Somebody has filled the list, so nobody knows whether there is one.
        let mut full: Vec<_> = (1..=20).map(|it| one(it, fork.clone())).collect();
        assert_eq!(full.len(), Limits::PULL_REQUESTS);
        let chosen = choose(&repo(), all(&full).expect("reads"));
        assert_eq!(chosen, Err(Problem::TooMany));
        full[3] = one(4, json!({"state": "MERGED"}));
        let chosen = choose(&repo(), all(&full).expect("reads"));
        assert_eq!(chosen, Err(Problem::TooMany), "an open one can be missing");
        full[3] = one(4, json!({}));
        assert_eq!(found(&full).shown.expect("ours").number.get(), 4);
        full.truncate(19);
        full.remove(3);
        assert_eq!(found(&full).shown, None);
    }
}
