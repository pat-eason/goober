#!/usr/bin/env bash
# Goober asks GitHub through the user's own gh, with their sign-in. So there is
# one place that starts it, one file that has everything it is started with, and
# nothing in there that changes anything at GitHub. Nothing of Goober reads gh's
# files or knows where a token could be. Tests are exempt.
# Usage: check-gh-calls.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

list='crates/goober-pr/src/args.rs'
makes='crates/goober-pr/src/.*'
starts='crates/goober-engine/src/services/pr_status(/.*)?'

# Everywhere else nobody starts it, by its name, by a path or in a command line.
others=$(gate_rust '^crates/[^/]+/(src/.*|build)\.rs$' "^($makes|$starts)\.rs\$")
begin="[\"'\`]([^\"'\` ]*/)?gh"
gate_fail_if_output "gh outside of crates/goober-pr and services/pr_status" \
  "$(printf '%s\n' "$others" | grep -E "$begin([\"'\`]| +-?-?[a-z])" || true)"
gate_fail_if_output "gh in the app" \
  "$(gate_grep -E "$begin([\"'\`]| +-?-?[a-z])" \
    '^(app|packages|bench)/.*\.(ts|tsx|js|mjs|cjs|json)$' '\.test\.tsx?$')"
gate_fail_if_output "gh in a script" \
  "$(gate_grep -E '(^|[;&|(`]|[^a-z](then|do|else|exec|env|xargs|command|sudo))[ ]*([^ "]*/)?gh +-?-?[a-z]' \
    '\.sh$' '^scripts/(check-gh-calls|test-gates)\.sh$|/tests/')"

ours=$(gate_rust "^($makes|$starts)\.rs\$")
asked=$(printf '%s\n' "$ours" | grep -E "^$list:" || true)
rest=$(printf '%s\n' "$ours" | grep -Ev "^$list:" || true)

# What it may be told to do: look at a list of pull requests, or at the checks of
# one. All other words are commands that it has, or parts of `gh pr`. Those in
# the second line are also words of the database and of the answers.
commands='agent-task|alias|api|attestation|auth|browse|cache|codespace|completion|config|copilot|extension|gist|gpg-key|issue|licenses|org|preview|repo|ruleset|run|search|secret|skill|ssh-key|variable'
words='label|project|release|status|workflow'
of_pr='checkout|close|comment|create|diff|edit|lock|merge|ready|reopen|revert|review|unlock|update-branch|view'
gate_fail_if_output "a command of gh that Goober must not use" \
  "$(printf '%s\n' "$ours" | grep -E "\"($commands|$of_pr)(\"| )" || true)"
gate_fail_if_output "a command of gh in $list" \
  "$(printf '%s\n' "$asked" | grep -E "\"($words)(\"| )" || true)"

# The flags that it may get. With others it opens a browser, waits without end,
# or runs a small program that somebody has to have written.
flags='repo|head|state|limit|json|required|version'
gate_fail_if_output "a flag of gh that Goober must not use" \
  "$(printf '%s\n' "$ours" | sed -E "s/\"--($flags)\"/\"\"/g" | grep -E '[" ]--?[A-Za-z]' || true)"

# All of that is in one file. The others get it from there as a whole.
gate_fail_if_output "an argument for gh that is not in $list" \
  "$(printf '%s\n' "$rest" | grep -E '"(--[a-z-]+|pr|list|checks)"' || true)"
if [ -n "$rest" ] && [ -n "$asked" ]; then
  made=$(printf '%s\n' "$asked" | grep -cE '^[^:]*:[0-9]+:pub fn [a-z_]+\(.*\) -> Self \{$' || true)
  if [ "$made" != 4 ]; then
    gate_fail "$list has to have four lists: the version, the pull requests, the checks, and those that are required"
  fi
fi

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
