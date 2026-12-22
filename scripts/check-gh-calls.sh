#!/usr/bin/env bash
# Goober asks GitHub through the user's own gh, with their sign-in. So there is
# one place that starts it, one file that has everything it is started with, and
# nothing in there that changes anything at GitHub. Nothing of Goober reads gh's
# files or knows where a token could be. Tests are exempt.
#
# This is a second net. What gh gets is held by tests: only_fixed_argument_lists
# has the lists, and child_environment what is around them. This one knows the
# file with the lists word for word, and looks for the usual ways around it.
# Usage: check-gh-calls.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

list='crates/goober-pr/src/args.rs'
makes='crates/goober-pr/src/.*'
starts='crates/goober-engine/src/services/pr_status(/.*)?'

# Everywhere else nobody starts it, by its name, by a path or in a command line:
# where a string begins, and where a command in a string does.
others=$(gate_rust '^crates/[^/]+/(src/.*|build)\.rs$' "^($makes|$starts)\.rs\$")
next='([;&|]|\$\(|\\n) *'
called="[\"'\`]([^\"'\`]*$next)?([^\"'\`;&|( ]*/)?gh([\"'\`]| +-?-?[a-z])"
gate_fail_if_output "gh outside of crates/goober-pr and services/pr_status" \
  "$(printf '%s\n' "$others" | grep -E "$called" || true)"
gate_fail_if_output "gh in the app" \
  "$(gate_grep -E "$called" \
    '^(app|packages|bench)/.*\.(ts|tsx|js|mjs|cjs|json)$' '\.test\.tsx?$')"
gate_fail_if_output "gh in a script" \
  "$(gate_grep -E '(^|[;&|(`]|[^a-z](then|do|else|exec|env|xargs|command|sudo))[ ]*([^ "]*/)?gh +-?-?[a-z]' \
    '\.sh$' '^scripts/(check-gh-calls|test-gates)\.sh$|/tests/')"

# The lists themselves, word for word: which version it is, the pull requests of a
# branch, the checks of one, and those of them that are required. Whoever changes
# them changes this as well, and so somebody reads what gh is told. Only comments
# and tests can change without it.
known() {
  cat <<'EOF'
use crate::input::{Branch, Number, Repo};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args(Vec<String>);
impl Args {
    pub fn version() -> Self {
        Self(vec!["--version".to_owned()])
    }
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
    pub fn into_list(self) -> Vec<String> {
        self.0
    }
}
#[cfg(test)]
mod tests {
}
EOF
}
# Without empty lines, without lines that are only a comment (but a line can go on
# in the next one, and then that is none), and without what is in the tests, as
# long as nothing in there adds to what is outside of them.
is_there() {
  awk '
    tests && $0 != "}" {
      if ($0 ~ /(^|[^a-z_])(impl|pub|mod|include|macro_rules)([^a-z_]|$)/) print
      next
    }
    !goes_on && /^[ \t]*(\/\/.*)?$/ { next }
    { print; goes_on = /\\$/; tests = ($0 == "mod tests {") }' "$1"
}
if [ -f "$list" ]; then
  gate_fail_if_output "$list is not what this gate knows (<), but has this (>)" \
    "$(diff <(known) <(is_there "$list") || true)"
elif [ -f crates/goober-pr/Cargo.toml ]; then
  gate_fail "$list is gone, which has everything that gh is started with"
fi

# Only the service that starts gh gets to these lists, and it does not hand them
# on. A dependency under another name would get around that.
gate_fail_if_output "goober-pr is only for services/pr_status" \
  "$(printf '%s\n' "$others" | grep -E '(^|[^A-Za-z0-9_])goober_pr([^A-Za-z0-9_]|$)' || true)"
allowed=$(
  echo 'Cargo.toml|  "crates/goober-pr",'
  echo 'crates/goober-engine/Cargo.toml|goober-pr = { path = "../goober-pr" }'
)
gate_fail_if_output "only goober-engine needs goober-pr" \
  "$(gate_grep -E '(^|[^A-Za-z0-9_-])goober-pr([^A-Za-z0-9_-]|$)' '(^|/)Cargo\.toml$' '^crates/goober-pr/' |
    gate_except "$allowed" || true)"

# The rest of the two has none of the words that gh knows as commands, or as parts
# of `gh pr`, and no flag. Some other commands are also words of the database and
# of the answers.
ours=$(gate_rust "^($makes|$starts)\.rs\$")
rest=$(printf '%s\n' "$ours" | grep -Ev "^$list:" || true)
gate_fail_if_output "services/pr_status hands on what goober-pr has" \
  "$(printf '%s\n' "$rest" | grep -E "^$starts\.rs:[0-9]+:pub(\([^)]*\))? (use|type) .*(goober_pr|Args)" || true)"
commands='agent-task|alias|api|attestation|auth|browse|cache|codespace|completion|config|copilot|extension|gist|gpg-key|issue|licenses|org|preview|repo|ruleset|run|search|secret|skill|ssh-key|variable'
of_pr='checkout|close|comment|create|diff|edit|lock|merge|ready|reopen|revert|review|unlock|update-branch|view'
gate_fail_if_output "a command of gh that is not in $list" \
  "$(printf '%s\n' "$rest" | grep -E "\"($commands|$of_pr)(\"| )" || true)"
gate_fail_if_output "an argument for gh that is not in $list" \
  "$(printf '%s\n' "$rest" | grep -E '"(pr|list|checks)"|[" ]--?[A-Za-z]' || true)"

# One start, of the file that was looked at, and one question to the shell.
allowed=$(
  echo 'crates/goober-engine/src/services/pr_status/run.rs|let gh = spawn::Program::new(program.path(), env)'
  echo 'crates/goober-engine/src/services/pr_status/run.rs|.args(args.into_list())'
  echo 'crates/goober-engine/src/services/pr_status/find.rs|Ok::<_, crate::spawn::SpawnError>(login.run_unseen(env, [WHICH, NAME]))'
)
gate_fail_if_output "another way to start something" \
  "$(printf '%s\n' "$rest" | grep -E '(^|[^A-Za-z0-9_])(Program::new|Command|arg|args|run_unseen|run_seen|exec|system)[ ]*\(|Command::' |
    gate_except "$allowed" || true)"

# The crate that makes the lists and reads the answers does nothing else.
gate_fail_if_output "goober-pr only works on text" \
  "$(printf '%s\n' "$ours" | grep -E '^crates/goober-pr/' |
    grep -E 'std::(process|net|fs|env|os)|(^|[^A-Za-z0-9_])(tokio|nix|libc|rustix|reqwest|hyper|tracing)::|println!|eprintln!|dbg!' || true)"
if [ -f crates/goober-pr/Cargo.toml ]; then
  gate_fail_if_output "goober-pr needs only goober-text and serde_json" \
    "$(awk '/^\[/ { on = ($0 ~ /dependencies/) } on && /^[a-z]/ && !/^(goober-text|serde_json)( |\.)/' crates/goober-pr/Cargo.toml)"
fi

# Its sign-in is its own. Goober reads none of its files, and passes on nothing
# that is one or that says where it is.
signs='GH_TOKEN|GITHUB_TOKEN|GH_ENTERPRISE_TOKEN|GITHUB_ENTERPRISE_TOKEN|GH_CONFIG_DIR|\.config/gh|gh/hosts|hosts\.yml|api\.github\.com'
all=$(gate_rust '^crates/[^/]+/(src/.*|build)\.rs$')
gate_fail_if_output "the sign-in of gh is none of Goober's business" \
  "$(printf '%s\n' "$all" | grep -E "$signs" || true)"
gate_fail_if_output "the sign-in of gh is none of the app's business" \
  "$(gate_grep -E "$signs" '^(app|packages)/.*\.(ts|tsx|js|mjs|cjs|json)$' '\.test\.tsx?$')"

gate_done
