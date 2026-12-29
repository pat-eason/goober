#!/usr/bin/env bash
# Proves every gate can fail. Each case builds a throwaway git repo in a temp
# directory, seeds one bad input, and asserts the gate exits non-zero; a clean
# repo must pass. Also proves the plans_excluded rule with a control.
# Nothing here touches the real repo. Usage: test-gates.sh
set -uo pipefail

src=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/goober-gates.XXXXXX")
trap 'rm -rf "$work"' EXIT

passed=0
failed=0
git_t() { git -c user.name=gate-test -c user.email=gate-test@example.invalid -c commit.gpgsign=false "$@"; }

put() { # put REPO PATH CONTENT
  mkdir -p "$(dirname "$1/$2")"
  printf '%s\n' "$3" >"$1/$2"
}

new_repo() { # a clean repo that every gate passes
  local d
  d=$(mktemp -d "$work/r.XXXXXX")
  git -C "$d" init -q -b main
  cp -R "$src/scripts" "$d/scripts"
  put "$d" README.md 'Goober runs Claude Code in a terminal.'
  put "$d" crates/goober-paths/src/lib.rs "// $PATHS_NEEDLE"
  put "$d" crates/goober-engine/src/main.rs 'fn main() {}'
  put "$d" package.json '{"name":"goober-test","scripts":{"test":"true"}}'
  put "$d" pnpm-lock.yaml "lockfileVersion: '9.0'"
  put "$d" pnpm-workspace.yaml 'onlyBuiltDependencies: []'
  put "$d" .github/workflows/ci.yml "name: CI
on: [push]
permissions:
  contents: read
jobs:
  x:
    runs-on: macos-15
    steps:
      - uses: actions/checkout@$SHA40
      - uses: ./local-action"
  echo "$d"
}

SHA40=0123456789abcdef0123456789abcdef01234567
PATHS_NEEDLE='Library/Application Support/'"Goober"
SERVICE_NEEDLE='app.goober.'"secrets"

run() { # run REPO GATE -> exit status of the gate inside REPO
  "$1/scripts/$2.sh" >"$work/last.out" 2>&1
}

expect_pass() { # expect_pass NAME REPO GATE
  if run "$2" "$3"; then
    passed=$((passed + 1)); echo "ok   $3: $1 passes"
  else
    failed=$((failed + 1)); echo "FAIL $3: $1 should pass"; sed 's/^/       /' "$work/last.out"
  fi
}

expect_fail() { # expect_fail NAME REPO GATE
  if run "$2" "$3"; then
    failed=$((failed + 1)); echo "FAIL $3: $1 should fail but passed"
  else
    passed=$((passed + 1)); echo "ok   $3: $1 fails"
  fi
}

seed_fail() { # seed_fail NAME GATE PATH CONTENT
  local r; r=$(new_repo); put "$r" "$3" "$4"; expect_fail "$1" "$r" "$2"
}
seed_pass() { # seed_pass NAME GATE PATH CONTENT
  local r; r=$(new_repo); put "$r" "$3" "$4"; expect_pass "$1" "$r" "$2"
}

# --- clean tree passes every gate -------------------------------------------
clean=$(new_repo)
for gate in "$src"/scripts/check-*.sh; do
  g=$(basename "$gate" .sh)
  expect_pass "clean tree" "$clean" "$g"
done

# --- plans_excluded ---------------------------------------------------------
# Control: without the init script, a careless `git add .` stages __plans__/.
ctl=$(mktemp -d "$work/ctl.XXXXXX")
git -C "$ctl" init -q -b main
put "$ctl" __plans__/x private
put "$ctl" README.md hello
git -C "$ctl" add .
if [ -n "$(git -C "$ctl" ls-files __plans__)" ]; then
  passed=$((passed + 1)); echo "ok   plans_excluded: control stages __plans__ without the exclude"
else
  failed=$((failed + 1)); echo "FAIL plans_excluded: control did not stage __plans__; the test cannot fail"
fi

# With the init script, the same careless add stages nothing from __plans__/.
pe=$(mktemp -d "$work/pe.XXXXXX")
cp -R "$src/scripts" "$pe/scripts"
"$pe/scripts/init-local-git.sh" "$pe" >/dev/null
put "$pe" __plans__/x private
put "$pe" README.md hello
git -C "$pe" add .
git_t -C "$pe" commit -q -m "test"
ls_files=$(git -C "$pe" ls-files __plans__)
in_tree=$(git -C "$pe" ls-tree -r HEAD --name-only | grep -c '^__plans__/')
remotes=$(git -C "$pe" remote)
if [ -z "$ls_files" ] && [ "$in_tree" = 0 ] && [ -z "$remotes" ] &&
  grep -qx '__plans__/' "$pe/.git/info/exclude"; then
  passed=$((passed + 1)); echo "ok   plans_excluded: nothing from __plans__ tracked, exclude line present, no remote"
else
  failed=$((failed + 1)); echo "FAIL plans_excluded: tracked='$ls_files' tree=$in_tree remotes='$remotes'"
fi
"$pe/scripts/init-local-git.sh" "$pe" >/dev/null && echo "ok   plans_excluded: init script is re-runnable" && passed=$((passed + 1))
expect_pass "after init and commit" "$pe" check-private-content

# --- check-private-content --------------------------------------------------
G=check-private-content
r=$(new_repo); put "$r" __plans__/x private; git -C "$r" add -f __plans__/x
expect_fail "tracked __plans__/x" "$r" $G
seed_fail "untracked, unexcluded __plans__/x" $G __plans__/x private
seed_fail "home path" $G notes.txt "$(printf 'see /Users/%s/code' someone)"
r=$(new_repo); mkdir -p "$r/.git/info"; printf '# terms\nzzdenyzz\n' >"$r/.git/info/private-denylist"
put "$r" notes.txt 'mentions ZzDenyZz here'
expect_fail "denylist term in content (case-insensitive)" "$r" $G
r=$(new_repo); printf 'zzdenyzz\n' >"$r/.git/info/private-denylist"; put "$r" zzdenyzz-notes.txt ok
expect_fail "denylist term in a file name" "$r" $G
r=$(new_repo); printf '# only a comment\n\n' >"$r/.git/info/private-denylist"
expect_pass "denylist with no terms" "$r" $G

# --- check-forbidden-strings ------------------------------------------------
G=check-forbidden-strings
seed_fail "credentials file" $G crates/x/src/a.rs 'let p = ".credentials";'
seed_fail "auth.json" $G crates/x/src/a.rs 'open("auth.json")'
seed_fail "keychain item name" $G crates/x/src/a.rs 'service = "Claude Code-credentials"'
seed_fail "~/.claude.json" $G scripts/x.sh 'cat ~/.claude.json'
seed_fail "~/.claude/settings.json" $G app/src/a.ts 'read("~/.claude/settings.json")'
seed_pass "doc may mention them" $G docs/a.md 'Goober never reads auth.json or ~/.claude.json.'
seed_pass "oauth.json is not auth.json" $G crates/x/src/a.rs 'open("oauth.json")'
KEPT='const NAMES: [&str; 2] = [
    "auth.json",
    ".claude.json",
];'
seed_pass "the names that no agent is given" $G crates/goober-files/src/secrets.rs "$KEPT"
seed_fail "one of them beside that list" $G crates/goober-files/src/secrets.rs "$KEPT
fn read() { open(\"auth.json\"); }"
seed_fail "the same list in another file" $G crates/goober-files/src/list.rs "$KEPT"
seed_fail "Codex's own folder" $G crates/x/src/a.rs 'let p = "~/.codex/config.toml";'
seed_fail "Codex's own folder by variable" $G scripts/x.sh 'ls "$HOME/.codex"'
seed_fail "the variable that moves it" $G crates/x/src/a.rs 'env("CODEX_HOME", dir)'
seed_pass "a project's own .codex" $G crates/x/src/a.rs 'Some(".codex")'
seed_fail "a place of skills" $G crates/x/src/a.rs 'home.join(".claude/skills")'
seed_fail "one of them in the app" $G app/src/main/a.ts 'join(home, ".codex/prompts")'
seed_pass "the module that opens them" $G crates/goober-files/src/skills.rs 'folder: ".agents/skills",'
seed_pass "a test may write one" $G crates/x/tests/a.rs 'write(".claude/commands/a.md")'
seed_fail "the engine beside its tests" $G crates/goober-engine/src/services/chat/skills.rs 'home.join(".claude/skills")'
seed_pass "the engine's tests of skills" $G crates/goober-engine/src/services/chat/skills_tests.rs 'home.join(".claude/skills")'
seed_fail "no_claude_login_of_our_own a button" $G app/src/a.tsx '<button>Sign in with Claude</button>'
seed_fail "no_claude_login_of_our_own a token" $G crates/x/src/a.rs 'env.set("CLAUDE_CODE_OAUTH_TOKEN", token)'
seed_fail "no_claude_login_of_our_own its page" $G crates/x/src/a.rs 'const PAGE: &str = "https://claude.ai/oauth/authorize";'
seed_fail "no_claude_login_of_our_own a long-lived one" $G crates/x/src/a.rs '["setup-token"]'
seed_pass "no_claude_login_of_our_own a test may lay a trap" $G crates/x/tests/a.rs 'command.env("CLAUDE_CODE_OAUTH_TOKEN", canary)'
seed_pass "no_claude_login_of_our_own the user's own program" $G crates/x/src/a.rs '["claude", "auth", "login"]'

# --- check-naming -----------------------------------------------------------
G=check-naming
seed_fail "package name" $G app/package.json '{"name": "claude-code-desk"}'
seed_fail "productName" $G app/builder.yml 'productName: Claude Code Desk'
seed_fail "appId" $G app/builder.yml 'appId: com.example.claude-code'
seed_fail "window title" $G app/src/main.ts "const w = { title: 'Claude Code' };"
seed_fail "feature constant" $G crates/x/src/a.rs 'const FEATURE_NAME: &str = "Claude Code Panel";'
seed_pass "docs may say it runs Claude Code" $G docs/a.md 'Goober runs Claude Code.'
seed_pass "spawning the binary is fine" $G crates/x/src/a.rs 'Command::new("claude")'
seed_fail "naming_litellm package name" $G app/package.json '{"name": "goober-litellm"}'
seed_fail "naming_litellm crate" $G crates/x/Cargo.toml 'name = "lite-llm-chat"'
seed_fail "naming_litellm appId" $G app/builder.yml 'appId: com.example.litellm'
seed_fail "naming_litellm productName" $G app/builder.yml 'productName: LiteLLM Desk'
seed_fail "naming_litellm window title" $G app/src/main/window.ts "const w = { title: 'LiteLLM' };"
seed_fail "naming_litellm document title" $G app/src/renderer/a.ts 'document.title = "LiteLLM";'
seed_pass "naming_litellm docs" $G docs/a.md 'Goober can use a LiteLLM that you run.'
seed_pass "naming_litellm a heading" $G app/src/renderer/a.tsx 'const page = { title: "LiteLLM" };'
seed_fail "naming_codex package name" $G app/package.json '{"name": "goober-codex"}'
seed_fail "naming_codex crate" $G crates/x/Cargo.toml 'name = "codex-desk"'
seed_fail "naming_codex appId" $G app/builder.yml 'appId: com.example.codex'
seed_fail "naming_codex productName" $G app/builder.yml 'productName: Goober for Codex'
seed_fail "naming_codex window title" $G app/src/main/window.ts "const w = { title: 'Codex' };"
seed_fail "naming_codex document title" $G app/src/renderer/index.html '<title>Codex</title>'
seed_fail "naming_codex feature constant" $G crates/x/src/a.rs 'const FEATURE_NAME: &str = "Codex panel";'
seed_pass "naming_codex docs" $G docs/a.md 'Goober runs Codex in a terminal.'
seed_pass "naming_codex a table of names" $G app/src/renderer/a.ts 'const NAMES = { codex: "Codex" };'
seed_pass "naming_codex starting it" $G crates/x/src/a.rs 'Command::new("codex")'

# --- check-data-dir ---------------------------------------------------------
G=check-data-dir
seed_fail "hard-coded in engine" $G crates/goober-engine/src/dirs.rs "const D: &str = \"~/$PATHS_NEEDLE\";"
seed_fail "hard-coded in a script" $G scripts/x.sh "rm -rf \"\$HOME/$PATHS_NEEDLE\""
seed_pass "docs may name it" $G docs/a.md "Release builds use $PATHS_NEEDLE."
# The real directory for workspaces, in two pieces for the same reason.
LIVE='~/'"Goober"
seed_fail "workspace_root_literal" $G crates/goober-engine/src/dirs.rs "const ROOT: &str = \"$LIVE\";"
seed_fail "its folder in a test" $G crates/goober-engine/tests/a.rs "home.join(\"${LIVE#??}/workspaces\")"
seed_fail "through HOME in a script" $G scripts/x.sh "ls \"\$HOME/${LIVE#??}\""
seed_pass "goober-paths names it" $G crates/goober-paths/src/lib.rs "home.join(\"${LIVE#??}/workspaces\")"
seed_pass "a longer name" $G scripts/x.sh "ls $LIVE-backup"

# --- check-git-commands -----------------------------------------------------
G=check-git-commands
TREE=crates/goober-worktree/src/x.rs
for word in push commit checkout switch clean reset prune fetch ls-remote stash; do
  seed_fail "git $word" $G $TREE "let args = [\"$word\", path];"
done
FETCH=crates/goober-worktree/src/fetch.rs
# An exception has to have its line, so the file has both of them each time.
BOTH='"fetch",
let question = ["ls-remote", "--quiet", "--", remote, &head, &branches];'
seed_pass "the one fetch and the one question to a remote" $G $FETCH "$BOTH"
seed_fail "an exception that is not needed any more" $G $FETCH '"fetch",'
seed_fail "another question to a remote" $G $FETCH "$BOTH
let args = [\"ls-remote\", address];"
seed_fail "another command where the fetch is" $G $FETCH "$BOTH
let args = [\"push\", remote];"
seed_fail "a fetch of another shape" $G $FETCH "$BOTH
let args = [\"fetch\", \"--prune\", remote];"
seed_fail "a fetch in the service" $G crates/goober-engine/src/services/project_workspace/x.rs '"fetch",'
seed_fail "a way out for another command" $G $TREE 'self.ask(about, Takes::Fetch, &args, Vec::new());'
seed_fail "git worktree prune" $G $TREE 'let args = ["worktree", "prune"];'
seed_fail "hard" $G $TREE 'let args = ["--hard"];'
seed_fail "a short force flag" $G $TREE 'let args = ["worktree", "remove", "-f", path];'
seed_fail "a long force flag" $G $TREE 'let args = ["worktree", "remove", "--force", path];'
seed_fail "force-deleting a branch" $G $TREE 'let args = ["branch", "-D", name];'
seed_fail "in the service" $G crates/goober-engine/src/services/project_workspace.rs 'let args = ["push"];'
seed_fail "in a part of it" $G crates/goober-engine/src/services/project_workspace/x.rs 'let args = ["push"];'
seed_fail "no_delete_seeded" $G $TREE 'std::fs::remove_dir_all(path)?;'
READS=crates/goober-files/src/x.rs
seed_fail "files_write_seeded" $G $READS 'fs::write(path, text)?;'
seed_fail "files: in the service" $G crates/goober-engine/src/services/files.rs 'File::create(path)?;'
seed_fail "files: in a part of it" $G crates/goober-engine/src/services/files/x.rs 'fs::rename(from, to)?;'
seed_fail "files: where only the database may change" $G crates/goober-engine/src/services/files/viewed.rs \
  'fs::write(path, mark)?;'
for call in 'mkdirat(&dir, name, mode)' 'options.write(true)' 'renameat_with(a, b, c, d, flags)' \
  'symlinkat(a, &dir, b)' 'let flags = OFlags::RDWR' 'unlinkat(&dir, name, flags)' \
  'file.set_len(0)' 'use std::fs::write as put' 'Command::new("git")' 'git: Arc<dyn Runner>'; do
  seed_fail "files: $call" $G $READS "$call;"
done
LOOKS=crates/goober-engine/src/services/changes.rs
for file in $TREE $LOOKS; do
  seed_fail "no_index_seeded: in $file" $G $file 'let args = ["diff", "--no-index", "--", a, b];'
done
for file in $LOOKS crates/goober-engine/src/services/changes/x.rs crates/goober-worktree/src/diff.rs; do
  seed_fail "changes: writing, in $file" $G $file 'fs::write(path, text)?;'
  seed_fail "changes: a git command that writes, in $file" $G $file 'let args = ["checkout", path];'
done
seed_pass "files: writing into memory" $G $READS 'write!(f, "{code}")?; text.truncate(end);'
seed_fail "deleting a file" $G $TREE 'fs::remove_file(path)?;'
seed_fail "deleting by another name" $G $TREE 'use std::fs::remove_file as drop_file;'
seed_fail "unlinkat" $G $TREE 'unlinkat(&directory, name, AtFlags::empty())?;'
seed_fail "rm -rf" $G $TREE 'let script = "rm -rf build";'
REMOVAL=crates/goober-engine/src/services/project_workspace_removal.rs
for file in $REMOVAL crates/goober-trash/src/x.rs; do
  seed_fail "no_delete_seeded: a folder, in $file" $G $file 'std::fs::remove_dir_all(path)?;'
  seed_fail "no_delete_seeded: a file, in $file" $G $file 'std::fs::remove_file(path)?;'
  seed_fail "no_delete_seeded: rm -rf, in $file" $G $file 'let script = "rm -rf build";'
  seed_fail "no_delete_seeded: a force flag, in $file" $G $file 'let args = ["worktree", "remove", "--force", path];'
  seed_fail "no_delete_seeded: a branch by force, in $file" $G $file 'let args = ["branch", "-D", name];'
  seed_fail "no_delete_seeded: prune, in $file" $G $file 'let args = ["worktree", "prune"];'
done
seed_fail "the system's way to delete" $G crates/goober-trash/src/x.rs 'manager.removeItemAtURL_error(&url)?;'
seed_fail "a move that can replace" $G $TREE 'std::fs::rename(item, path)?;'
seed_fail "the same by a directory" $G $TREE 'renameat(&from, name, &to, name)?;'
seed_fail "a move without the flag" $G $TREE 'renameat_with(&from, name, &to, name, RenameFlags::empty())?;'
seed_pass "a move that replaces nothing" $G $TREE 'renameat_with(&from, name, &to, name, RenameFlags::NOREPLACE)?;'
seed_fail "an exception without its line" $G crates/goober-worktree/src/copy.rs 'fn nothing() {}'
seed_fail "after a block of tests" $G $TREE '#[cfg(test)]
mod tests {
    fn clean() { fs::remove_dir_all(path); }
}

fn real() { fs::remove_dir_all(path); }'
seed_pass "in tests" $G $TREE '#[cfg(test)]
mod tests {
    fn clean() { fs::remove_dir_all(path); }
}'
seed_pass "in a comment" $G $TREE '// Never remove_dir_all(path), and never "push".'
seed_pass "other commands" $G $TREE 'let args = ["worktree", "add", "--quiet", path, "update-ref", "-d"];'
seed_pass "elsewhere" $G crates/goober-store/src/x.rs 'fs::remove_file(path)?;'

# --- check-m2-standalone ----------------------------------------------------
G=check-m2-standalone
PROJWS=crates/goober-engine/src/services/project_workspace.rs
seed_fail "m2_standalone_workspace_violation" $G $PROJWS 'use crate::services::terminal;'
seed_fail "in a list" $G $PROJWS 'use crate::services::{
    terminal,
    workspace,
};'
seed_fail "the chat" $G $PROJWS 'use super::chat::Chat;'
seed_fail "the crate of terminals" $G crates/goober-worktree/src/x.rs 'use goober_pty::Terminal;'
seed_fail "the crate of agents" $G $PROJWS 'use goober_agents::Adapter;'
seed_fail "the Trash" $G $PROJWS 'use goober_trash::Trash;'
seed_pass "the Trash where it belongs" $G crates/goober-engine/src/services/project_workspace_removal.rs 'use goober_trash::Trash;'
seed_pass "the rows of terminals" $G $PROJWS 'let sql = "SELECT id FROM terminal WHERE cwd = ?1";'
tree_repo() { # tree_repo DEPENDENCIES: goober-worktree among other crates
  local r; r=$(new_repo)
  rm -r "$r/crates"
  put "$r" Cargo.toml '[workspace]
resolver = "3"
members = ["crates/*"]'
  manifest "$r" goober-pty ''
  manifest "$r" goober-trash ''
  manifest "$r" between '[dependencies]
goober-pty = { path = "../goober-pty" }'
  manifest "$r" goober-worktree "$1"
  (cd "$r" && cargo generate-lockfile --offline --quiet)
  echo "$r"
}
expect_tree() { # expect_tree pass|fail NAME DEPENDENCIES
  "expect_$1" "$2" "$(tree_repo "$3")" $G
}

# --- check-gh-calls ---------------------------------------------------------
G=check-gh-calls
LISTS=crates/goober-pr/src/args.rs
STARTS=crates/goober-engine/src/services/pr_status/run.rs
INSIDE=crates/goober-engine/src/services/pr_status/watch.rs
OTHER=crates/goober-engine/src/services/changes.rs
# The real files with one thing changed. If nothing changes, the gate passes and
# the case fails.
lists() { sed "$1" "$src/$LISTS"; }
starts() { sed "$1" "$src/$STARTS"; }
seed_pass "gh: the lists that it has" $G $LISTS "$(lists '')"
seed_pass "gh: other comments and tests in the file" $G $LISTS \
  "$(lists 's|^    /// The checks of a.*|    // Its checks.|; s|^        let never = .|        let more = "merge"; let never = [|')"
seed_fail "gh_call_violation" $G $LISTS "$(lists 's/"checks",/"merge",/')"
for word in auth api issue; do
  seed_fail "gh $word" $G $LISTS "$(lists "s/\"pr\",/\"$word\",/")"
done
for word in close comment review; do
  seed_fail "gh pr $word" $G $LISTS "$(lists "s/\"list\",/\"$word\",/")"
done
for flag in --watch --web --jq -w --json=title; do
  seed_fail "gh: $flag" $G $LISTS "$(lists "s/\"--required\",/\"$flag\",/")"
done
seed_fail "gh: another field" $G $LISTS "$(lists 's/"name,workflow"/"name,workflow,body"/')"
seed_fail "gh: a field in the next line" $G $LISTS "$(lists 's|^ *baseRefName,|             //,body,baseRefName,|')"
seed_fail "gh: concat!" $G $LISTS "$(lists 's/"list",/concat!("mer", "ge"),/')"
seed_fail "gh: format!" $G $LISTS "$(lists 's/"checks",/\&format!("mer{}", "ge"),/')"
seed_fail "gh: include_str!" $G $LISTS "$(lists 's/"checks",/include_str!("x"),/')"
seed_fail "gh: a value from outside" $G $LISTS "$(lists 's/(repo: &Repo, number: Number)/(repo: \&Repo, number: Number, word: \&str)/; s/"--required",/word,/')"
seed_fail "gh: a way to add arguments" $G $LISTS "$(lists 's/pub struct Args(Vec/pub struct Args(pub Vec/')"
seed_fail "gh: arguments that are handed on changed" $G $LISTS "$(lists 's/^        self\.0$/        more(self.0)/')"
for more in 'pub fn merge() -> Self { Self(Vec::new()) }' 'pub(crate) fn merge() -> Args { Args(more()) }' \
  'pub const fn merge(all: Vec<String>) -> Self { Self(all) }' 'more!();' '/* */ pub fn x() -> Self {'; do
  seed_fail "gh: $more" $G $LISTS "$(lists "s|^    fn new<|    $more fn new<|")"
done
seed_fail "gh: a fifth list at the end" $G $LISTS "$(lists '')
impl Args { pub fn merge() -> Self { Self(Vec::new()) } }"
seed_fail "gh: a fifth list among the tests" $G $LISTS \
  "$(lists 's/^    use super::\*;/    } impl Args { pub fn merge() -> Self { Self(Vec::new()) } } mod x { use super::*;/')"
seed_fail "gh: a list elsewhere in the crate" $G crates/goober-pr/src/x.rs 'let args = ["pr", "list"];'
seed_fail "gh: a list in the service" $G $INSIDE 'let args = ["pr", "list"];'
seed_fail "gh: a command in the service" $G $INSIDE 'let args = ["api", "user"];'
seed_fail "gh: a flag in the service" $G $INSIDE 'let more = "--web";'
seed_pass "gh: the one start" $G $STARTS "$(starts '')"
seed_fail "gh: an argument more" $G $STARTS "$(starts 's/^\( *\)\.args(args\.into_list())$/&.arg(more)/')"
seed_fail "gh: an argument more, in the next line" $G $STARTS "$(starts 's/^        \.dir(/        .arg(more).dir(/')"
seed_fail "gh: another program" $G $STARTS "$(starts 's/Program::new(program\.path(), env)/Program::new(name, env)/')"
seed_fail "gh: another start" $G $INSIDE 'let gh = Program::new(Path::new(name), env);'
seed_fail "gh: started in goober-pr" $G crates/goober-pr/src/x.rs 'use std::process::Command;'
seed_fail "gh: the lists are gone" $G crates/goober-pr/Cargo.toml '[dependencies]'
r=$(new_repo); put "$r" $LISTS "$(lists '')"; put "$r" crates/goober-pr/Cargo.toml '[dependencies]
serde_json = "1"'
expect_pass "gh: what goober-pr needs" "$r" $G
put "$r" crates/goober-pr/Cargo.toml '[dependencies]
reqwest = "0.13"'
expect_fail "gh: a request by goober-pr" "$r" $G
seed_fail "gh: the lists, elsewhere in the engine" $G $OTHER 'use goober_pr::Args;'
seed_fail "gh: the lists, by their whole name" $G $OTHER 'let args = goober_pr::Args::version().into_list();'
seed_fail "gh: the lists, under another name" $G crates/goober-chat/src/x.rs 'use goober_pr as asks;'
seed_fail "gh: another crate that needs goober-pr" $G crates/goober-chat/Cargo.toml '[dependencies]
goober-pr = { path = "../goober-pr" }'
seed_fail "gh: goober-pr under another name" $G crates/goober-chat/Cargo.toml '[dependencies]
asks = { package = "goober-pr", path = "../goober-pr" }'
seed_fail "gh: the lists, handed on by the service" $G $INSIDE 'pub(crate) use goober_pr::Args;'
seed_fail "gh: the lists, handed on as another type" $G $INSIDE 'pub type Asks = Args;'
seed_pass "gh: the lists in the service" $G $INSIDE 'use goober_pr::{Args, Ended};'
seed_pass "gh: another crate with a name like it" $G $OTHER 'use goober_protocol::pr_status::PrStatus;'
seed_fail "gh: its token" $G $STARTS "$(starts 's/"TMPDIR", /"GH_TOKEN", /')"
seed_fail "gh: its files" $G $OTHER 'let path = home.join(".config/gh/hosts.yml");'
seed_fail "gh: its files, in the app" $G app/src/main/x.ts 'const path = join(home, ".config/gh");'
seed_fail "gh: elsewhere in the engine" $G $OTHER 'let program = find("gh")?;'
seed_fail "gh: by its path" $G $OTHER 'let program = "/opt/homebrew/bin/gh";'
seed_fail "gh: for a shell" $G $OTHER 'let line = "gh pr merge 1";'
for before in 'cd x &&' 'cd x&&' 'cd x;' 'true |' 'false ||' 'echo $(' 'set -e\n' 'echo ok && /opt/homebrew/bin/'; do
  case $before in */) line="$before"gh ;; *) line="$before gh" ;; esac
  seed_fail "gh: after $before" $G $OTHER "let line = \"$line pr merge 1\";"
done
seed_fail "gh: after a quote and &&" $G $OTHER "let line = \"echo 'x' && gh api user\";"
seed_fail "gh: in the app" $G app/src/main/x.ts 'spawn("gh", ["pr", "list"]);'
seed_fail "gh: in the app, after &&" $G app/src/main/x.ts 'run(`cd ${folder} && gh pr list`);'
seed_fail "gh: in a script" $G scripts/x.sh 'if true; then gh pr list; fi'
seed_pass "gh: a name like it after &&" $G $OTHER 'let is = said("x") && gh_is_there || "a; ghost story" == x;'
seed_pass "gh: words about it" $G $OTHER 'let said = "Run gh auth login in a terminal, and look again.";'
seed_pass "gh: in tests" $G crates/goober-engine/tests/pr_x.rs 'let args = ["pr", "merge"]; Command::new("gh");'
seed_pass "gh: in a comment" $G $OTHER '// It never runs "gh".'

# --- check-file-modes -------------------------------------------------------
G=check-file-modes
MAKER=crates/goober-engine/src/x.rs
seed_fail "File::create" $G $MAKER 'let file = File::create(path)?;'
seed_fail "fs::write" $G $MAKER 'std::fs::write(path, text)?;'
seed_fail "fs::create_dir_all" $G $MAKER 'fs::create_dir_all(path)?;'
seed_fail "options without a mode" $G $MAKER 'let file = OpenOptions::new()
    .write(true)
    .create(true)
    .open(path)?;'
seed_fail "a directory builder without a mode" $G $MAKER 'DirBuilder::new().recursive(true).create(path)?;'
seed_pass "options with a mode" $G $MAKER 'let file = OpenOptions::new()
    .write(true)
    .create_new(true)
    .mode(0o600)
    .open(path)?;'
seed_pass "a directory builder with a mode" $G $MAKER 'DirBuilder::new().mode(0o700).create(path)?;'
seed_pass "in tests" $G $MAKER '#[cfg(test)]
mod tests {
    fn file() { fs::write(path, text); }
}'

# --- check-keychain-service -------------------------------------------------
G=check-keychain-service
DEFINITION="pub const RELEASE_SERVICE: &str = \"$SERVICE_NEEDLE\";"
seed_fail "hard-coded in a test" $G crates/goober-engine/tests/keys.rs "KeychainStore::new(\"$SERVICE_NEEDLE\".to_owned())"
seed_fail "hard-coded in a script" $G scripts/x.sh "security delete-generic-password -s $SERVICE_NEEDLE"
seed_fail "hard-coded in a benchmark" $G bench/x/src/main.rs "const SERVICE: &str = \"$SERVICE_NEEDLE\";"
seed_fail "defined a second time elsewhere" $G crates/goober-engine/src/keys.rs "$DEFINITION"
seed_fail "written out again beside the definition" $G crates/goober-secrets/src/keychain.rs "$DEFINITION
assert_ne!(name, \"$SERVICE_NEEDLE\");"
seed_pass "the definition itself" $G crates/goober-secrets/src/keychain.rs "$DEFINITION"
seed_pass "the development service" $G crates/goober-engine/tests/keys.rs 'starts_with("app.goober.dev.")'
seed_pass "docs may name it" $G docs/a.md "Keys are stored under $SERVICE_NEEDLE."
seed_fail "a test opens the Keychain" $G crates/goober-engine/tests/keys.rs 'run_with(false, |dir| Ok(Arc::new(KeychainStore::open(dir)?)), |_, _| {})'
seed_fail "the engine's library opens the Keychain" $G crates/goober-engine/src/lib.rs 'use goober_secrets::KeychainStore;'
seed_pass "the engine's program opens the Keychain" $G crates/goober-engine/src/main.rs 'use goober_secrets::KeychainStore;'

# --- check-chat-isolation ---------------------------------------------------
G=check-chat-isolation
manifest() { # manifest REPO NAME DEPENDENCIES: a crate of a small workspace
  put "$1" "crates/$2/Cargo.toml" "[package]
name = \"$2\"
version = \"0.0.0\"
edition = \"2024\"
$3"
  put "$1" "crates/$2/src/lib.rs" ''
}
chat_repo() { # chat_repo CHAT_DEPENDENCIES: goober-chat among other crates
  local r; r=$(new_repo)
  rm -r "$r/crates"
  put "$r" Cargo.toml '[workspace]
resolver = "3"
members = ["crates/*"]'
  manifest "$r" goober-pty ''
  manifest "$r" goober-agents ''
  manifest "$r" goober-files ''
  manifest "$r" between '[dependencies]
goober-pty = { path = "../goober-pty" }'
  manifest "$r" goober-chat "$1"
  (cd "$r" && cargo generate-lockfile --offline --quiet)
  echo "$r"
}
PTY='goober-pty = { path = "../goober-pty" }'
expect_pass "no such dependency" "$(chat_repo '')" $G
r=$(chat_repo ''); mv "$r" "$r-goober-pty-fix"
expect_pass "a folder with a name like the crate's" "$r-goober-pty-fix" $G
expect_fail "depends on goober-pty" "$(chat_repo "[dependencies]
$PTY")" $G
expect_fail "depends on goober-agents" "$(chat_repo '[dependencies]
goober-agents = { path = "../goober-agents" }')" $G
expect_fail "depends on goober-files" "$(chat_repo '[dependencies]
goober-files = { path = "../goober-files" }')" $G
chat_source() { # chat_source FILE CODE: goober-chat with this in it
  local r; r=$(chat_repo '')
  put "$r" "crates/goober-chat/src/$1" "$2"
  echo "$r"
}
expect_fail "reads a file" "$(chat_source tools.rs 'fn read() { let _ = std::fs::read("x"); }')" $G
expect_fail "reads a file by another name" "$(chat_source tools.rs 'use std::fs as disk;')" $G
expect_fail "reads files, among others" "$(chat_source tools.rs 'use std::{fmt, fs};')" $G
expect_fail "reads a file while others go on" "$(chat_source a/b.rs 'use tokio::fs::File;')" $G
expect_fail "starts a program" "$(chat_source tools.rs 'use std::process::Command;')" $G
expect_fail "looks at its environment" "$(chat_source tools.rs 'fn home() { let _ = std::env::var("HOME"); }')" $G
expect_fail "opens a connection" "$(chat_source tools.rs 'use tokio::net::TcpStream;')" $G
expect_pass "words are no code" "$(chat_source tools.rs '// Never std::fs::read.
use std::fmt;')" $G
expect_pass "tests read the sources" "$(chat_source tools_tests.rs 'use std::fs;')" $G
expect_fail "through another crate" "$(chat_repo '[dependencies]
between = { path = "../between" }')" $G
expect_fail "behind a feature" "$(chat_repo '[dependencies]
goober-pty = { path = "../goober-pty", optional = true }')" $G
expect_fail "on another platform" "$(chat_repo "[target.'cfg(windows)'.dependencies]
$PTY")" $G
expect_fail "in tests only" "$(chat_repo "[dev-dependencies]
$PTY")" $G
r=$(chat_repo ''); rm -r "$r/crates/goober-chat"
expect_fail "the crate is missing" "$r" $G
r=$(chat_repo ''); put "$r" crates/goober-chat/Cargo.toml 'not a manifest'
expect_fail "the tree cannot be read" "$r" $G

# --- check-hook --------------------------------------------------------------
G=check-hook
HOOK=crates/goober-hook/src/main.rs
seed_fail "prints" $G $HOOK 'fn main() { println!("{}", 1); }'
seed_fail "prints an error" $G $HOOK 'fn main() { eprintln!("no"); }'
seed_fail "writes to its output" $G $HOOK 'fn main() { let _ = std::io::stdout(); }'
seed_fail "runs something" $G $HOOK 'use std::process::Command;'
seed_fail "reads a file" $G $HOOK 'fn main() { let _ = std::fs::read("x"); }'
seed_fail "ends with another code" $G $HOOK 'fn main() { std::process::exit(2); }'
seed_pass "ends with 0" $G $HOOK 'fn main() { std::process::exit(0); }'
seed_pass "others may print" $G crates/x/src/main.rs 'fn main() { println!("{}", 1); }'
seed_fail "no questions asked" $G crates/x/src/a.rs 'let f = "--dangerously-skip-permissions";'
seed_fail "Codex without hook trust" $G crates/x/src/a.rs 'argv.push("--dangerously-bypass-hook-trust");'
seed_fail "Codex without a sandbox" $G crates/x/src/a.rs 'let f = "--sandbox";'
seed_fail "Codex on a server" $G crates/x/src/a.rs 'argv.push("--remote".into());'
seed_pass "Codex's own list" $G crates/x/src/a.rs 'let f = "--no-daemon";'
seed_pass "tests may name them" $G crates/x/src/a_tests.rs 'let f = "--sandbox";'
seed_fail "a mode of its own" $G crates/x/src/a.rs 'let f = "--permission-mode";'
seed_fail "even the one that refuses" $G crates/x/src/a.rs '"--permission-mode",
"dontAsk",'
REPLY=crates/goober-engine/src/services/chat/claude_plan/start.rs
MODE='"--permission-mode",
"dontAsk",'
NONE='"--strict-mcp-config",
"--tools",
"",'
GIVEN='const TOOLS: [&str; 4] = ["--mcp-config", SERVERS, "--allowedTools", ALLOWED];'
seed_pass "a reply on a plan refuses" $G $REPLY "$NONE
$MODE
$GIVEN"
seed_fail "a reply on a plan refuses nothing" $G $REPLY "$NONE
\"--permission-mode\",
\"acceptEdits\",
$GIVEN"
seed_fail "a reply on a plan with two modes" $G $REPLY "$NONE
$MODE
\"--permission-mode\",
\"plan\",
$GIVEN"
seed_fail "a reply on a plan without questions" $G $REPLY "$NONE
$MODE
\"--dangerously-skip-permissions\",
$GIVEN"
seed_fail "a reply on a plan that has no mode" $G $REPLY "$NONE
$GIVEN"
seed_fail "a reply on a plan with tools of the program" $G $REPLY "\"--strict-mcp-config\",
\"--tools\",
\"default\",
$MODE
$GIVEN"
seed_fail "a reply on a plan that says nothing of tools" $G $REPLY "\"--strict-mcp-config\",
$MODE
$GIVEN"
seed_fail "a reply on a plan with other servers" $G $REPLY "\"--tools\",
\"\",
$MODE
$GIVEN"
seed_fail "a reply on a plan with one tool more" $G $REPLY "$NONE
$MODE
const TOOLS: [&str; 4] = [\"--mcp-config\", SERVERS, \"--allowedTools\", \"Bash\"];"
seed_fail "a reply on a plan with a second list" $G $REPLY "$NONE
$MODE
$GIVEN
\"--allowedTools=Bash\","
seed_fail "somebody else with a server" $G crates/x/src/a.rs 'let f = "--mcp-config";'
seed_fail "somebody else with tools" $G crates/x/src/a.rs 'argv.push("--allowed-tools".into());'
seed_pass "tests may name a server" $G crates/x/tests/a.rs 'let f = "--mcp-config";'
seed_fail "uses a transcript" $G crates/x/src/a.rs 'let p = it.transcript_path;'
seed_pass "a comment may explain" $G crates/x/src/a.rs '// Never `--permission-mode`.'
hook_repo() { # hook_repo HOOK_DEPENDENCIES: goober-hook among other crates
  local r; r=$(new_repo)
  rm -r "$r/crates"
  put "$r" Cargo.toml '[workspace]
resolver = "3"
members = ["crates/*"]'
  manifest "$r" goober-pty ''
  manifest "$r" goober-text ''
  manifest "$r" between '[dependencies]
goober-pty = { path = "../goober-pty" }'
  manifest "$r" goober-hook "$1"
  (cd "$r" && cargo generate-lockfile --offline --quiet)
  echo "$r"
}
expect_pass "the list of characters" "$(hook_repo '[dependencies]
goober-text = { path = "../goober-text" }')" $G
expect_fail "depends on goober-pty" "$(hook_repo "[dependencies]
$PTY")" $G
expect_fail "through another crate" "$(hook_repo '[dependencies]
between = { path = "../between" }')" $G
r=$(hook_repo ''); rm -r "$r/crates/goober-hook"
expect_fail "the crate is missing" "$r" $G
r=$(hook_repo ''); put "$r" crates/goober-hook/Cargo.toml 'not a manifest'
expect_fail "the tree cannot be read" "$r" $G

# --- check-m2-standalone, the crates it depends on ---------------------------
G=check-m2-standalone
expect_tree pass "no such dependency" ''
expect_tree fail "depends on goober-pty" "[dependencies]
$PTY"
expect_tree fail "depends on goober-trash" '[dependencies]
goober-trash = { path = "../goober-trash" }'
expect_tree fail "through another crate" '[dependencies]
between = { path = "../between" }'
FILES=crates/goober-engine/src/services/files.rs
for used in terminal chat coding_run goober_pty; do
  seed_fail "files use $used" $G $FILES "use super::$used;"
done
r=$(tree_repo ''); manifest "$r" goober-files "[dependencies]
$PTY"
(cd "$r" && cargo generate-lockfile --offline --quiet)
expect_fail "goober-files depends on another part" "$r" $G
r=$(tree_repo ''); manifest "$r" goober-files ''
(cd "$r" && cargo generate-lockfile --offline --quiet)
expect_pass "goober-files by itself" "$r" $G
TASKS=crates/goober-engine/src/services/tasks
seed_fail "tasks use terminals" $G $TASKS/mod.rs 'use super::terminal::Terminals;'
seed_fail "tasks use coding agents" $G $TASKS/edit.rs 'use goober_agents::Adapter;'
seed_fail "the crate of tasks uses terminals" $G crates/goober-tasks/src/lib.rs 'use goober_pty::Terminal;'
r=$(tree_repo ''); manifest "$r" goober-tasks "[dependencies]
$PTY"
(cd "$r" && cargo generate-lockfile --offline --quiet)
expect_fail "goober-tasks depends on another part" "$r" $G

# --- check-hidden-characters -------------------------------------------------
G=check-hidden-characters
RUST=crates/goober-engine/src/services/x.rs
TSX=app/src/renderer/files/viewer.tsx
seed_fail "hidden_list_seeded: a range" $G $RUST "matches!(it, '\\u{202A}'..='\\u{202E}')"
seed_fail "a range as numbers" $G $RUST 'let list = [(0x202a..=0x202e)];'
seed_fail "a range in a script" $G $TSX 'const HIDDEN = /[\u202a-\u202e]/gu;'
seed_fail "a range with braces" $G $TSX 'const HIDDEN = /[\u{e0000}-\u{e007f}]/gu;'
seed_fail "pairs of numbers" $G $TSX 'const HIDDEN = [[0x2066, 0x2069]];'
for class in C Cf Zl Variation_Selector Bidi_Control; do
  seed_fail "a whole class, $class" $G $TSX "const HIDDEN = /[a\\p{$class}]/gu;"
done
seed_pass "another class" $G $TSX 'const CONTROLS = /[\p{Cc}\p{Extended_Pictographic}]/gu;'
seed_fail "one after the other" $G $RUST "matches!(it, '\\u{200b}' | '\\u{2060}' | '\\u{feff}')"
seed_fail "in several lines" $G $RUST "let a = '\\u{200b}';
let b = '\\u{2060}';
let c = '\\u{feff}';"
seed_fail "one that nobody sees" $G $TSX "const name = \"a$(printf '\342\200\256')b\";"
seed_pass "a byte order mark" $G $RUST "let rest = text.strip_prefix('\\u{feff}');"
seed_pass "marks around a name" $G $TSX 'const isolated = `\u2068${name}\u2069`;'
seed_pass "in tests" $G $RUST "#[cfg(test)]
mod tests {
    const ALL: [char; 3] = ['\\u{200b}', '\\u{2060}', '\\u{feff}'];
}"
seed_pass "the list itself" $G crates/goober-text/src/lib.rs "('\\u{202A}', '\\u{202E}'), ('\\u{2060}', '\\u{206F}')"
seed_pass "other characters" $G $RUST "matches!(it, '\\u{300}'..='\\u{36f}')"

# --- check-tokens: token_hardcoded ------------------------------------------
G=check-tokens
CSS=app/src/renderer/chat/chat.css
TSX=app/src/renderer/chat/chat.tsx
seed_fail "token_hardcoded: a #rrggbb colour" $G $CSS '.a { color: #8fb8f6; }'
seed_fail "token_hardcoded: a short colour" $G $TSX '<path stroke="#fff" />'
seed_fail "token_hardcoded: an rgb() colour" $G $CSS '.a { background: rgb(16 16 17 / 50%); }'
seed_fail "token_hardcoded: an oklch() colour" $G $TSX 'const style = { color: "oklch(0.7 0.1 250)" };'
seed_fail "token_hardcoded: a colour by name" $G $CSS '.a { border: 1px solid white; }'
seed_fail "token_hardcoded: a colour by name in a style object" $G $TSX 'const style = { backgroundColor: "black" };'
seed_fail "token_hardcoded: a font-family name" $G $CSS '.a { font-family: Figtree, sans-serif; }'
seed_fail "token_hardcoded: a fontFamily in a style object" $G $TSX "const style = { fontFamily: 'Menlo' };"
seed_fail "token_hardcoded: a font-size: 14px" $G $CSS '.a { font-size: 14px; }'
seed_fail "token_hardcoded: a fontSize in a style object" $G $TSX 'const style = { fontSize: 14 };'
seed_fail "token_hardcoded: the short form of font" $G $CSS '.a { font: 500 13px var(--font-interface); }'
seed_fail "token_hardcoded: a left: 0 side" $G $CSS '.a { left: 0; }'
seed_fail "token_hardcoded: a side in a style object" $G $TSX 'const style = { position: "absolute", right: 4 };'
seed_fail "token_hardcoded: a margin on one side" $G $CSS '.a { margin-left: auto; }'
seed_fail "token_hardcoded: in a directory that only sounds like it" $G app/src/renderer/chat/my-tokens/a.css '.a { color: #8fb8f6; }'
seed_pass "the tokens themselves" $G app/src/renderer/shell/tokens/charcoal.ts 'export const ink = "#f0f0f2";'
seed_pass "the tokens of another part" $G app/src/renderer/appearance/tokens/paper.ts 'export const ink = "#202022";'
seed_pass "named values" $G $CSS '[data-strip="left"] .a {
  color: var(--color-ink);
  border: var(--edge) solid transparent;
  font-family: var(--font-code);
  font-size: var(--text-small);
  margin-inline-start: auto;
  inset-inline-start: 0;
}'
seed_pass "words that are no values" $G $TSX 'const left = 3; // white space to the left, see #12
const label = "Background: the white paper";'
seed_pass "the main process has no tokens" $G app/src/main/window.ts 'const backgroundColor = "#101011";'

# --- check-fonts: font_unlicensed -------------------------------------------
G=check-fonts
FONTS=app/assets/fonts
SAMPLE_COPYRIGHT='Copyright 2020 The Sample Authors (https://example.com/sample)'
font_entry() { # font_entry SHA256 -> the entry of a made-up family
  printf '{"id":"sample","use":"code","family":"Sample","version":"1.0","source":"https://example.com/sample/1.0","licence":"OFL-1.1","licence_file":"sample/OFL.txt","copyright":"%s","files":[{"file":"sample/Sample.woff2","original":"Sample.woff2","weight":"400","sha256":"%s"}]}' "$SAMPLE_COPYRIGHT" "$1"
}
font_repo() { # a repo with one family that has all it needs
  local d; d=$(new_repo)
  put "$d" $FONTS/sample/Sample.woff2 'wOF2, made up'
  put "$d" $FONTS/sample/OFL.txt "$SAMPLE_COPYRIGHT
SIL OPEN FONT LICENSE Version 1.1"
  put "$d" $FONTS/FONTS.json "[$(font_entry "$(shasum -a 256 "$d/$FONTS/sample/Sample.woff2" | cut -d' ' -f1)")]"
  put "$d" THIRD_PARTY_NOTICES.md "### Sample 1.0
- $SAMPLE_COPYRIGHT
- $FONTS/sample/OFL.txt
- https://example.com/sample/1.0"
  echo "$d"
}
font_change() { # font_change REPO OLD NEW, in FONTS.json
  local list=$1/$FONTS/FONTS.json text
  text=$(<"$list")
  printf '%s\n' "${text/"$2"/"$3"}" >"$list"
}
expect_pass "a family with all it needs" "$(font_repo)" $G
r=$(font_repo); rm "$r/$FONTS/sample/OFL.txt"
expect_fail "font_unlicensed: no text of the license" "$r" $G
r=$(font_repo); font_change "$r" OFL-1.1 Proprietary
expect_fail "font_unlicensed: another license" "$r" $G
r=$(font_repo); put "$r" $FONTS/sample/OFL.txt "$SAMPLE_COPYRIGHT
All rights reserved."
expect_fail "font_unlicensed: a file that is no license" "$r" $G
r=$(font_repo); put "$r" $FONTS/sample/OFL.txt 'Copyright 2021 Somebody else
SIL OPEN FONT LICENSE Version 1.1'
expect_fail "font_unlicensed: the license of another font" "$r" $G
r=$(font_repo); put "$r" $FONTS/sample/Other.woff2 'wOF2, made up too'
expect_fail "font_unlicensed: a file without an entry" "$r" $G
seed_fail "font_unlicensed: a font elsewhere" $G docs/Sample.ttf 'made up'
r=$(font_repo); put "$r" $FONTS/sample/Sample.woff2 'wOF2, changed'
expect_fail "a file with another SHA-256" "$r" $G
r=$(font_repo); rm "$r/$FONTS/sample/Sample.woff2"
expect_fail "an entry without its file" "$r" $G
r=$(font_repo); font_change "$r" 'Authors (' 'Authors with Reserved Font Name Sample ('
expect_fail "a reserved name that nobody wrote down" "$r" $G
r=$(font_repo); rm "$r/THIRD_PARTY_NOTICES.md"
expect_fail "no notice" "$r" $G
r=$(font_repo); font_change "$r" '"version":"1.0"' '"version":"1.1"'
expect_fail "the notice of another version" "$r" $G
r=$(font_repo); font_change "$r" '"family":"Sample"' '"family":"Menlo"'
expect_fail "a font of macOS" "$r" $G

# --- check-provider-calls ---------------------------------------------------
G=check-provider-calls
OTHER=crates/goober-engine/src/services/x.rs
TILL=crates/goober-engine/src/services/chat/till.rs
seed_fail "another service makes a provider" $G $OTHER 'let it = Anthropic::new();'
seed_fail "by its full path" $G $OTHER 'let it = goober_chat::provider::OpenAi::new();'
seed_fail "the trait in an import" $G $OTHER 'use goober_chat::provider::{ChatProvider, Chunk};'
seed_fail "everything of the module" $G $OTHER 'use goober_chat::provider::*;'
seed_fail "a request admitted elsewhere" $G $OTHER 'let call = Call::admit(&it, request, terms);'
seed_fail "the first step under another name" $G $OTHER 'use goober_chat::call::{Call as Send, Terms};'
seed_fail "an HTTP client of its own" $G crates/goober-engine/Cargo.toml 'reqwest = "0.13"'
seed_fail "the till sends in two places" $G $TILL 'Call::admit(a); call.start(&key); Call::admit(b);
Call::admit(c);'
seed_pass "the till sends in one place" $G $TILL 'let provider: &dyn ChatProvider = it;
let call = Call::admit(provider);
let reply = call.start(&key);'
seed_pass "the name of a provider is no provider" $G $OTHER 'let id = ProviderId::Anthropic;
use goober_chat::call::{ContextUse, Refusal};'
seed_pass "goober-chat has them" $G crates/goober-chat/src/x.rs 'pub struct Anthropic(Http);'
seed_fail "another service makes a proxy" $G $OTHER 'let it = LiteLlm::new(&address);'
seed_fail "another service asks the user's plan" $G $OTHER 'let it = ClaudePlan::new(launch);'
seed_fail "so does the module that starts its program" $G crates/goober-engine/src/services/chat/claude_plan/talk.rs 'use goober_chat::provider::{ClaudePlan, Launcher};'
seed_pass "what the app is told about it" $G $OTHER 'let it = ClaudePlanState { enabled };'
seed_fail "another service asks a ChatGPT plan" $G $OTHER 'let it = ChatGpt::new()?;'
seed_fail "or takes one that is signed in" $G $OTHER 'use goober_chat::provider::{ChatGptPlan, SignIn};'
seed_pass "the name of a ChatGPT plan" $G $OTHER 'let id = ProviderId::ChatGpt;
let state = ChatGptPlanEnabled { enabled };'
ROUTES=crates/goober-engine/src/services/chat/providers.rs
seed_fail "token_only_through_access another service has it" $G $OTHER 'let access = context.chatgpt.access().await?;'
seed_fail "token_only_through_access another service sends with it" $G $OTHER 'use super::providers_chatgpt::token;'
seed_fail "token_only_through_access another crate does" $G crates/goober-mcp/src/x.rs 'let access = tokens.access().await?;'
seed_pass "token_only_through_access the plan's route" $G $ROUTES 'let access = self.tokens.access().await?;
let list = plan.models(&key).await;'
seed_fail "a plan's models are asked for in two places" $G $ROUTES 'plan.models(&key);
plan.models(&key);'
seed_fail "a plan's models are asked for by a service" $G $OTHER 'plan.models(&key);'
seed_fail "an agent gets another provider" $G $OTHER 'let row = RowChange::update("agent", [("id", id)], set);'
seed_fail "the same in more than one line" $G $OTHER 'let row = RowChange::update(
    "agent",
    [("id", id)],'
seed_pass "the user changes an agent" $G crates/goober-engine/src/services/workspace/agents.rs 'let row = RowChange::update("agent", [("id", id)], set);'
seed_pass "a message of an agent" $G $OTHER '("author", "agent".into()),'
seed_fail "the till lists models in two places" $G $TILL 'Call::admit(a); call.start(&key);
proxy.models(&key);
proxy.models(&key);'
# What http.rs has to have, without the lines that a case is about.
HTTP=crates/goober-chat/src/provider/http.rs
http_with() { # http_with LINES...: a small http.rs with these lines in it
  printf '%s\n' 'const ONE: &str = "https://one.example/v1";' \
    'const TWO: &str = "https://two.example/v1";' \
    'const THREE: &str = "https://three.example/v1";' \
    '    .redirect(redirect::Policy::none())' '    .no_proxy()' '    .referer(false)' \
    '    .https_only(https_only)' "$@"
}
FOUR='const FOUR: &str = "https://four.example/v1";'
seed_pass "fixed_addresses as they should be" $G $HTTP "$(http_with "$FOUR" 'Client::builder()')"
seed_fail "fixed_addresses one is missing" $G $HTTP "$(http_with 'Client::builder()')"
seed_fail "fixed_addresses a fifth one" $G $HTTP "$(http_with "$FOUR" 'Client::builder()' 'const FIVE: &str = "https://five.example";')"
seed_fail "fixed_addresses one without https" $G $HTTP "$(http_with 'const FOUR: &str = "http://four.example";' 'Client::builder()')"
seed_fail "fixed_addresses a second client" $G $HTTP "$(http_with "$FOUR" 'Client::builder()' 'Client::new()')"
seed_fail "fixed_addresses a client that follows" $G $HTTP "$(http_with "$FOUR" 'Client::builder()' 'redirect::Policy::limited(3)')"
seed_fail "fixed_addresses without its rules" $G $HTTP "$FOUR"
seed_fail "fixed_addresses a client elsewhere in goober-chat" $G crates/goober-chat/src/x.rs 'let it = Client::builder().build();'
seed_fail "fixed_addresses a user's address for a company" $G crates/goober-chat/src/provider/compatible.rs '        Http::to_the_users(address).map(Self)'
SIGNIN=crates/goober-chatgpt-auth
seed_pass "the sign-in has an HTTP client" $G $SIGNIN/Cargo.toml 'reqwest = "0.13"'
seed_fail "another new crate has one" $G crates/goober-other/Cargo.toml 'reqwest = "0.13"'
RULES='    .redirect(redirect::Policy::none())
    .no_proxy()
    .referer(false)
    .https_only(https_only)'
seed_pass "signin_client with the rules" $G $SIGNIN/src/http.rs "Client::builder()
$RULES"
for rule in 'redirect::Policy::none()' no_proxy referer https_only; do
  seed_fail "signin_client without $rule" $G $SIGNIN/src/http.rs "Client::builder()
$(printf '%s\n' "$RULES" | grep -vF "$rule")"
done
seed_fail "signin_client a second one" $G $SIGNIN/src/http.rs "Client::builder()
$RULES
Client::new()"
seed_fail "signin_client in another file" $G $SIGNIN/src/flow.rs "Client::builder()
$RULES"
for file in refresh signout; do
  seed_fail "chatgpt_no_third_client in $file.rs" $G $SIGNIN/src/$file.rs "Client::builder()
$RULES"
  seed_pass "chatgpt_no_third_client $file.rs uses the one there is" $G $SIGNIN/src/$file.rs 'let client = http::client(endpoints.https_only())?;
let sent = http::post_form(&client, endpoints.revoke(), form, endpoints.patience()).await;'
done
seed_fail "chatgpt_no_third_client in the engine" $G crates/goober-engine/src/services/chatgpt_tokens.rs "reqwest::Client::builder()
$RULES"
seed_fail "chatgpt_no_third_client another address to revoke at" $G $SIGNIN/src/addresses.rs 'const REVOKE: &str = "https://openai.com/oauth/revoke";'
seed_pass "signin_client its server" $G $SIGNIN/src/addresses.rs 'const ISSUER: &str = "https://auth.openai.com";'
seed_pass "signin_client the name of what a token is for" $G $SIGNIN/src/addresses.rs 'pub const RESOURCE: &str = "https://api.openai.com/v1";'
seed_fail "signin_client that name on another address" $G $SIGNIN/src/addresses.rs 'pub const TOKEN: &str = "https://api.openai.com/v1";'
seed_fail "signin_client another server" $G $SIGNIN/src/addresses.rs 'const TOKEN: &str = "https://auth.openai.com.example/token";'
seed_fail "signin_client without https" $G $SIGNIN/src/addresses.rs 'const TOKEN: &str = "http://auth.openai.com/token";'
seed_fail "the sign-in names the API of a model" $G $SIGNIN/src/x.rs 'const API: &str = "https://api.openai.com/v1/responses";'
seed_fail "the sign-in reaches the till" $G $SIGNIN/src/x.rs 'use goober_engine::services::chat::Till;'
seed_fail "the sign-in depends on chat" $G $SIGNIN/Cargo.toml 'goober-chat = { path = "../goober-chat" }'

# --- check-listeners --------------------------------------------------------
G=check-listeners
PLACE=crates/goober-chatgpt-auth/src/listener.rs
GOOD_BIND='socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;'
seed_fail "a TcpListener in the engine" $G crates/goober-engine/src/x.rs 'let it = std::net::TcpListener::bind("127.0.0.1:0")?;'
seed_fail "a TcpSocket of tokio" $G crates/goober-engine/src/x.rs 'let it = tokio::net::TcpSocket::new_v4()?;'
seed_fail "a UdpSocket" $G crates/goober-chat/src/x.rs 'let it = UdpSocket::bind(address)?;'
seed_fail "a socket of nix" $G crates/goober-pty/src/x.rs 'let it = socket(AddressFamily::Inet, SockType::Stream, flags, None)?;'
seed_fail "an address of nix" $G crates/goober-pty/src/x.rs 'let at = SockaddrIn::new(127, 0, 0, 1, 0);'
seed_fail "an address of socket2" $G crates/goober-pty/src/x.rs 'let at = SockAddr::from(address);'
seed_fail "an HTTP server in code" $G crates/goober-engine/src/x.rs 'use hyper::server::conn::http1;'
seed_fail "an HTTP server crate" $G crates/goober-engine/Cargo.toml 'axum = "0.8"'
seed_fail "hyper as a server" $G crates/goober-engine/Cargo.toml 'hyper = { version = "1", features = ["server"] }'
seed_fail "a second bind in the place" $G $PLACE "$GOOD_BIND
other.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;"
seed_fail "a fixed port" $G $PLACE 'socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 1455)))?;'
seed_fail "every address" $G $PLACE 'socket.bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)))?;'
seed_fail "a shared port" $G $PLACE "socket.set_reuseport(true)?;
$GOOD_BIND"
seed_fail "a stub file that every build has" $G crates/goober-chat/src/provider/stub.rs 'let it = TcpListener::bind(address).await?;'
r=$(new_repo)
put "$r" crates/goober-chat/src/provider/stub.rs 'let it = TcpListener::bind(address).await?;'
put "$r" crates/goober-chat/src/provider/mod.rs '#[cfg(test)]
mod stub;'
expect_pass "a stub file that only tests have" "$r" $G
seed_pass "the one place" $G $PLACE "let socket = TcpSocket::new_v4()?;
socket.set_reuseaddr(false)?;
$GOOD_BIND
let listener = socket.listen(BACKLOG)?;"
seed_pass "a test module" $G crates/goober-engine/src/x.rs '#[cfg(test)]
mod tests {
    fn x() { let it = std::net::TcpListener::bind("127.0.0.1:0"); }
}'
seed_pass "a word that is a crate" $G crates/goober-protocol/src/x.rs 'Rocket = "rocket",'

# --- check-bound-action -----------------------------------------------------
G=check-bound-action
BOUND=crates/goober-engine/src/bound.rs
seed_fail "a service says that a preview is stale" $G $OTHER 'WorkspaceError::refused("preview_stale", "no")'
seed_fail "a service says that a card is stale" $G $OTHER 'let code = "card_stale";'
seed_fail "the tasks compare by themselves" $G $TASKS/confirm/x.rs 'Err(refuse("tasks_changed"))'
seed_fail "another crate does" $G crates/goober-mcp/src/x.rs 'const STALE: &str = "card_stale";'
seed_fail "the inbox compares by itself" $G crates/goober-engine/src/services/inbox/x.rs 'refused("item_stale", "no")'
seed_fail "the decisions compare by themselves" $G crates/goober-engine/src/services/decisions/x.rs 'refused("decision_stale", "no")'
seed_fail "nothing makes the codes any more" $G $TASKS/confirm/mod.rs 'fn x() {}'
seed_pass "bound.rs makes them" $G $BOUND 'let all = ["preview_stale", "card_stale", "tasks_changed", "item_stale", "decision_stale"];'
seed_pass "a comment names one" $G $OTHER '// The answer is "tasks_changed" then.'

# --- check-release-features -------------------------------------------------
G=check-release-features
engine_with() { # engine_with NAMES...: the path of something with these symbols
  local d name code= says='trashItemAtURL:resultingItemURL:error:'
  d=$(mktemp -d "$work/e.XXXXXX")
  for name in "$@"; do
    case $name in
      no_trash) says= ;;
      fake* | *://*) says="$says $name" ;;
      *) code="$code void $name(void) {}" ;;
    esac
  done
  printf '%s\n' "$code" | cc -x c -c - -o "$d/engine.o"
  # Behind the program, so that no compiler decides where it goes.
  printf '\0%s\0' "$says" >>"$d/engine.o"
  echo "$d/engine.o"
}
look_into() { # look_into NAME passes|fails ENGINE
  local does=passes
  "$clean/scripts/$G.sh" "$clean" "$3" >"$work/last.out" 2>&1 || does=fails
  if [ "$does" = "$2" ]; then
    passed=$((passed + 1)); echo "ok   $G: $1 $does"
  else
    failed=$((failed + 1)); echo "FAIL $G: $1 $does"; sed 's/^/       /' "$work/last.out"
  fi
}
look_into "an engine with real providers" passes "$(engine_with Anthropic)"
look_into "an engine with the scripted one" fails "$(engine_with Anthropic FakeProvider)"
look_into "an engine that answers fake.script" fails "$(engine_with Anthropic fake.script)"
look_into "an engine that goes to the server of a test" fails "$(engine_with Anthropic _ZN11goober_chat8provider7litellm7LiteLlm4stub17h0E)"
look_into "an engine that sends a ChatGPT plan's requests to a test" fails "$(engine_with Anthropic _ZN11goober_chat8provider7chatgpt7ChatGpt4stub17h0E)"
look_into "an engine that answers fake.chatgpt" fails "$(engine_with Anthropic fake.chatgpt)"
look_into "an engine that answers fake_chatgpt.stub" fails "$(engine_with Anthropic fake_chatgpt.stub)"
look_into "an engine with a stub sign-in server" fails "$(engine_with Anthropic http://127.0.0.1:1/goober-chatgpt-auth-stub)"
look_into "an engine with OpenAI's sign-in" passes "$(engine_with Anthropic https://auth.openai.com/api/accounts/oauth/token)"
look_into "an engine without a provider" fails "$(engine_with something_else)"
look_into "an engine with another Trash" fails "$(engine_with Anthropic no_trash)"
look_into "no engine" fails "$work/none"

# --- check-trash ------------------------------------------------------------
G=check-trash
MAIN=crates/goober-engine/src/main.rs
TYPE='System'"Trash"
GUARD='#[cfg(not(any(debug_assertions, feature = "test-providers")))]'
seed_fail "a test names it" $G crates/goober-engine/tests/x.rs "let trash = Arc::new(goober_trash::$TYPE);"
seed_fail "the engine's library names it" $G crates/goober-engine/src/lib.rs "use goober_trash::$TYPE;"
seed_fail "a benchmark names it" $G bench/x/src/main.rs "run(false, keys, |_| Arc::new($TYPE))"
seed_fail "every build has it" $G $MAIN "fn trash(_: &Path) -> TrashCan {
    Arc::new(goober_trash::$TYPE)
}"
seed_fail "only some test builds have another" $G $MAIN "#[cfg(not(feature = \"test-providers\"))]
fn trash(_: &Path) -> TrashCan {
    Arc::new(goober_trash::$TYPE)
}"
seed_fail "after the function that is guarded" $G $MAIN "$GUARD
fn trash(_: &Path) -> TrashCan {
    folder()
}
fn other() -> TrashCan { Arc::new(goober_trash::$TYPE) }"
seed_pass "builds that people use have it" $G $MAIN "$GUARD
fn trash(_: &Path) -> TrashCan {
    Arc::new(goober_trash::$TYPE)
}"
seed_fail "the same call elsewhere" $G crates/goober-engine/src/x.rs 'manager.trashItemAtURL_resultingItemURL_error(&url, None)?;'
seed_fail "by the Finder" $G scripts/x.sh "osascript -e 'tell application \"Finder\" to delete it'"
seed_fail "by its path" $G scripts/x.sh 'mv "$it" "$HOME/.Trash"'
seed_fail "its test runs by itself" $G crates/goober-trash/src/system.rs "mod tests {
    #[test]
    fn real_trash() { $TYPE.trash(path); }
}"
seed_pass "its test waits for a person" $G crates/goober-trash/src/system.rs "mod tests {
    #[test]
    #[ignore = \"puts a folder into the Trash of whoever runs it\"]
    fn real_trash() { $TYPE.trash(path); }
}"

# --- check-process-kills ----------------------------------------------------
G=check-process-kills
seed_fail "pkill in a script" $G scripts/x.sh 'pkill -x goober-engine'
seed_fail "killall in bench" $G bench/run.sh 'killall node'
seed_fail "pgrep -f in a test" $G app/tests/a.test.ts 'exec("pgrep -f goober")'
seed_fail "pgrep -fl in a script" $G scripts/y.sh 'pgrep -fl goober'
seed_pass "kill by pid" $G scripts/x.sh 'kill "$pid"'
seed_pass "docs may name them" $G docs/a.md 'Never use pkill.'

# --- check-spawn-helper -----------------------------------------------------
G=check-spawn-helper
SERVICE=crates/goober-engine/src/services/x.rs
seed_fail "std Command" $G $SERVICE 'let child = std::process::Command::new("git").spawn();'
seed_fail "std Command under another name" $G $SERVICE 'use std::process::Command as Runner;'
seed_fail "std Command in a long import" $G $SERVICE 'use std::{
    process::{
        Child, Command,
    },
};'
seed_fail "everything of std::process" $G $SERVICE 'use std::process::*;'
seed_fail "tokio Command" $G $SERVICE 'tokio::process::Command::new("git")'
seed_fail "tokio module" $G $SERVICE 'use tokio::process as run;'
seed_fail "nix fork" $G $SERVICE 'match unsafe { fork() } { _ => {} }'
seed_fail "nix fork by path" $G $SERVICE 'use nix::unistd::{fork, setsid};'
seed_fail "nix exec" $G $SERVICE 'nix::unistd::execve(&path, &argv, &envp)?;'
seed_fail "nix posix_spawn" $G $SERVICE 'nix::spawn::posix_spawn(&path, &actions, &attributes, &argv, &envp)?;'
seed_fail "nix forkpty" $G $SERVICE 'nix::pty::forkpty(None, None)'
seed_fail "libc posix_spawnp" $G $SERVICE 'libc::posix_spawnp(&mut pid, path, actions, attributes, argv, envp)'
seed_fail "libc system" $G $SERVICE 'unsafe { libc::system(line.as_ptr()) };'
seed_fail "own declaration" $G $SERVICE 'unsafe extern "C" {
    fn system(line: *const c_char) -> c_int;
}'
seed_fail "portable-pty" $G $SERVICE 'pair.slave.spawn_command(builder)'
seed_fail "a crate the engine uses" $G crates/goober-worktree/src/git.rs 'Command::new("/usr/bin/git")'
seed_fail "after a block of tests" $G $SERVICE '#[cfg(test)]
mod tests {
    use std::process::Command;
}
fn run() { Command::new("git"); }'
seed_fail "a module that only sounds like tests" $G $SERVICE 'mod tests {
    use std::process::Command;
}'
seed_fail "a test file compiled into the engine" $G $SERVICE '#[path = "x_tests.rs"]
mod x;'
EXCEPTION='let mut engine = Command::new(std::env::current_exe()?)'
IMPORT='use std::process::{Command, Stdio};'
seed_pass "a line that is excepted" $G crates/goober-engine/src/daemon.rs "$IMPORT
$EXCEPTION"
seed_fail "the same line twice" $G crates/goober-engine/src/daemon.rs "$IMPORT
$EXCEPTION
$EXCEPTION"
seed_fail "another line of that file" $G crates/goober-engine/src/daemon.rs "$IMPORT
$EXCEPTION
Command::new(\"git\")"
seed_fail "an excepted line elsewhere" $G $SERVICE "$EXCEPTION"
seed_fail "an exception that is no longer needed" $G crates/goober-engine/src/daemon.rs "$IMPORT"
seed_pass "the helper itself" $G crates/goober-engine/src/spawn.rs 'libc::posix_spawn(&mut pid, path, actions, attributes, argv, envp)'
seed_pass "using the helper" $G $SERVICE 'Program::new("/usr/bin/git", env).spawn()?;'
seed_pass "tests may start what they need" $G $SERVICE '#[cfg(test)]
mod tests {
    use std::process::Command;
}'
seed_pass "comments and other words" $G $SERVICE '// A Command is a closure. See fork().
let fork_message_id = thread.fork(message);
let exit: std::process::ExitStatus = status;'

# --- check-workflows --------------------------------------------------------
G=check-workflows
wf=.github/workflows/ci.yml
pre="name: CI
permissions:
  contents: read
jobs:
  x:
    runs-on: macos-15
    steps:"
seed_fail "pull_request_target" $G $wf "name: CI
on: [pull_request_target]
permissions:
  contents: read
jobs: {}"
seed_fail "write permission" $G $wf "name: CI
on: [push]
permissions:
  contents: write
jobs: {}"
seed_fail "write-all" $G $wf "name: CI
on: [push]
permissions: write-all
jobs: {}"
seed_fail "no permissions block" $G $wf "name: CI
on: [push]
jobs: {}"
seed_fail "unpinned action (tag)" $G $wf "$pre
      - uses: actions/checkout@v4"
seed_fail "unpinned action (short sha)" $G $wf "$pre
      - uses: actions/checkout@0123456"
seed_fail "secret reference" $G $wf "$pre
      - run: echo \${{ secrets.TOKEN }}"
r=$(new_repo); rm -rf "$r/.github"; expect_fail "workflow directory missing" "$r" $G
seed_pass "pinned action with comment" $G $wf "$pre
      - uses: actions/checkout@$SHA40 # pull_request_target is only a comment here"

# --- check-m2-standalone, chat and threads ----------------------------------
G=check-m2-standalone
SERVICES=crates/goober-engine/src/services
r=$(new_repo); cp "$src/$SERVICES/threads.rs" "$r/threads.rs"
mkdir -p "$r/$SERVICES"; mv "$r/threads.rs" "$r/$SERVICES/threads.rs"
expect_pass "the threads as they are" "$r" $G
printf '%s\n' 'use crate::services::terminal;' >>"$r/$SERVICES/threads.rs"
expect_fail "m2_standalone_violation" "$r" $G
for file in threads thread_merge chat/mod chat/runner workspace/mod workspace/sessions; do
  seed_fail "terminals in $file.rs" $G $SERVICES/$file.rs 'use crate::services::terminal::Terminals;'
done
seed_fail "in a list over several lines" $G $SERVICES/threads.rs 'use crate::services::{
    chat::Place,
    terminal,
};'
seed_fail "the agents service" $G $SERVICES/chat/runner.rs 'crate::services::agents::start();'
seed_fail "the handoff service" $G $SERVICES/threads.rs 'use super::handoff::Handoff;'
seed_fail "from a file beside it" $G $SERVICES/chat/mod.rs 'use super::{terminal, workspace};'
seed_fail "from a folder below" $G $SERVICES/chat/runner.rs 'use super::super::terminal;'
seed_fail "through the context" $G $SERVICES/workspace/mod.rs 'let it = context.terminals.clone();'
seed_fail "the crate of terminals" $G $SERVICES/chat/runner.rs 'use goober_pty::Terminal;'
seed_fail "in goober-chat" $G crates/goober-chat/src/x.rs 'use goober_agents::Adapter;'
seed_pass "the agents of a session" $G $SERVICES/workspace/sessions.rs 'use super::agents::choose_lead;'
seed_pass "rows, comments and other words" $G $SERVICES/chat/purge.rs '// Not services::terminal.
const SQL: &str = "SELECT id FROM terminal";
let handoff = all.agents.len();'
seed_pass "other services may" $G $SERVICES/x.rs 'use super::terminal::Terminals;'
r=$(new_repo); put "$r" Cargo.toml '[workspace]'; put "$r" $SERVICES/mod.rs 'mod chat;'
expect_fail "the files have other names now" "$r" $G
UI=app/src/renderer
seed_fail "m2_standalone_ui_violation" $G $UI/threads/seed.ts "import '../terminal/pane'"
seed_fail "the handoff screen" $G $UI/chat/seed.tsx 'import { Handoff } from "../handoff/dialog.tsx";'
seed_fail "over several lines, from further down" $G $UI/threads/merge/seed.ts 'import {
  pane,
} from "../../terminal/pane.tsx";'
seed_fail "loaded later" $G $UI/chat/text/seed.ts 'const pane = await import(`../../terminal/pane.tsx`);'
seed_fail "one file of that name" $G $UI/threads/seed.ts 'import "../handoff.ts";'
seed_fail "its style" $G $UI/threads/seed.css '@import "../terminal/terminal.css";'
seed_pass "a thread that is handed off" $G $UI/threads/seed.ts 'const mode = "handoff"; // ../terminal/pane.tsx'
seed_pass "other screens may" $G $UI/nav/seed.ts 'import { pane } from "../terminal/pane.tsx";'

# --- check-tool-registry ----------------------------------------------------
G=check-tool-registry
NAMED='[[entry]]
method = "project.rename"
class = 1
group = "tidy"
exposure = { assistant = true, mcp_look = false, mcp_change = true }
undo = "project.rename"
does = "Gives this project another name."
does_not = "Renames no folder."'
MOVED='[[entry]]
method = "project.move"
class = 2
group = "tidy"
exposure = { assistant = true, mcp_look = false, mcp_change = true }
does = "Moves this project to another channel."
does_not = "Moves no folder."'
LIMIT='[[entry]]
method = "limits.set"
class = 3
group = "go"
exposure = { assistant = true, mcp_look = false, mcp_change = false }
does = "Changes how much may be spent."
screen = "settings/limits"
field = "limits.daily_stop"
reason = "spend_lever"
withheld = "The limits are for all of Goober."'
DRAWN='[[app]]
method = "terminal.attach"
why = "Only a window can draw it."'
LEFT='[[open]]
method = "files.read"
why = "A file can hold keys."'
registry_repo() { # registry_repo ENTRIES [BACKLOG]: an engine with five methods
  local r; r=$(new_repo)
  put "$r" tools/registry/U1.toml "$1"
  put "$r" tools/registry/BACKLOG.toml "${2-$LEFT}"
  put "$r" methods.json '{"methods":[{"name":"files.read","origin":"app"},
    {"name":"limits.set","origin":"app"},{"name":"project.move","origin":"app"},
    {"name":"project.rename","origin":"app"},{"name":"terminal.attach","origin":"app"}]}'
  echo "$r"
}
expect_registry() { # expect_registry passes|fails NAME REPO [WORDS THAT IT SAYS]
  local does=passes
  "$3/scripts/$G.sh" "$3" "$3/methods.json" >"$work/last.out" 2>&1 || does=fails
  # It has to fail for the reason meant, and not because of a mistake in here.
  if [ "$does" = "$1" ] && grep -qF -- "${4:-}" "$work/last.out"; then
    passed=$((passed + 1)); echo "ok   $G: $2 $does"
  else
    failed=$((failed + 1)); echo "FAIL $G: $2 $does"; sed 's/^/       /' "$work/last.out"
  fi
}
ALL="$NAMED
$MOVED
$LIMIT
$DRAWN"
expect_registry passes "a whole registry" "$(registry_repo "$ALL")" \
  '1 in class 1, 1 in class 2, 1 in class 3, 1 only for the app, 1 in the backlog'
expect_registry fails "a feature hidden as the app's own" "$(registry_repo "$NAMED
$LIMIT
$DRAWN
${DRAWN/terminal.attach/project.move}")" 'project.move needs an entry: it is not one that only the app uses'
expect_registry fails "the app's own offered to a tool" "$(registry_repo "$NAMED
$MOVED
$LIMIT
${MOVED/project.move/terminal.attach}")" 'only the app uses terminal.attach'
expect_registry fails "the app's own without a reason" "$(registry_repo "$NAMED
$MOVED
$LIMIT
$(printf '%s\n' "$DRAWN" | grep -v '^why')")" 'why needs a text'
expect_registry fails "the app's own that says who gets it" "$(registry_repo "$ALL
class = 1")" 'class is no field of this'
expect_registry fails "the app's own in the backlog" \
  "$(registry_repo "$ALL" "$DRAWN")" '[[app]] does not belong here'
expect_registry fails "registry_gate_walks_methods: a method without an entry" \
  "$(registry_repo "$NAMED
$LIMIT")" 'project.move has no entry'
expect_registry fails "an entry without a method" "$(registry_repo "$ALL
${MOVED/project.move/project.fly}")" 'the engine has no method project.fly'
expect_registry fails "two entries for one method" "$(registry_repo "$ALL
$MOVED")" 'project.move is at U1.toml:'
expect_registry fails "an entry and the backlog" "$(registry_repo "$ALL" "$LEFT
${LEFT/files.read/project.move}")" 'project.move is at U1.toml:'
expect_registry fails "something new in the backlog" "$(registry_repo "$NAMED
$LIMIT" "$LEFT
${LEFT/files.read/project.move}")" 'project.move needs an entry'
expect_registry fails "the backlog without a reason" \
  "$(registry_repo "$ALL" "$(printf '%s\n' "$LEFT" | grep -v '^why')")" 'why needs a text'
without() { # without FIELD: all entries, less the lines with this field
  registry_repo "$(printf '%s\n' "$ALL" | grep -v "^$1 = ")"
}
expect_registry fails "class 3 without a reason" "$(without reason)" 'reason has to be one of'
expect_registry fails "class 3 without a screen" "$(without screen)" 'class 3 needs a screen'
expect_registry fails "class 3 without a field" "$(without field)" 'field has to name a place'
expect_registry fails "a card without its text" "$(without does)" 'does needs a text'
expect_registry fails "a card that does not say what stays" "$(without does_not)" 'does_not needs a text'
expect_registry fails "class 1 without an undo" "$(without undo)" 'class 1 either reads or has an undo'
expect_registry fails "nobody said who gets it" "$(without exposure)" 'exposure has to say'
expect_registry fails "kept from somebody without a reason" "$(without withheld)" 'withheld needs a text'
changed() { # changed FROM TO: all entries with another text in one place
  registry_repo "${ALL/"$1"/$2}"
}
expect_registry fails "a fourth class" "$(changed 'class = 2' 'class = 4')" 'class has to be 1, 2 or 3'
expect_registry fails "another group" "$(changed 'group = "tidy"' 'group = "misc"')" 'group has to be one of'
expect_registry fails "another reason" "$(changed spend_lever because)" 'reason has to be one of'
expect_registry fails "a limit by a click on a card" "$(registry_repo "$NAMED
$MOVED
${MOVED/project.move/limits.set}")" 'limits.set is for the user only'
expect_registry fails "an undo that needs a click" \
  "$(changed 'undo = "project.rename"' 'undo = "project.move"')" 'which is no method of class 1'
expect_registry fails "a change for who may only look" \
  "$(changed 'mcp_look = false' 'mcp_look = true')" 'mcp_look is only for what reads'
expect_registry fails "something to call" "$(changed 'does_not = "Moves no folder."' 'does_not = "Moves no folder."
handler = "project.move"')" 'handler is no field of an entry'
expect_registry fails "a list of commands" "$(changed 'does_not = "Moves no folder."' 'does_not = "Moves no folder."
run = ["project.move"]')" 'no form that the registry uses'
expect_registry fails "a path of somebody" "$(changed "$NAMED" "# See $(printf '/Users/%s' someone)/notes.
$NAMED")" "a path on somebody's Mac"
expect_registry fails "a key" "$(changed "$NAMED" "# $(printf 'sk-%s' 0123456789)
$NAMED")" 'looks like a key'
expect_registry fails "a long text" "$(changed 'Moves no folder.' "Moves no folder$(printf ' and %.0s' $(seq 40)) more.")" \
  'more than 140 characters'
expect_registry fails "a dash" "$(changed 'Moves no folder.' "Moves nothing $(printf '\342\200\224') no folder.")" 'only plain ASCII'
expect_registry fails "British spelling" "$(changed 'Moves no folder.' 'Changes no colour.')" 'not American spelling'
expect_registry fails "the name of a coding tool" "$(changed 'Moves no folder.' 'Starts no Codex.')" 'right for any coding tool'
expect_registry fails "a placeholder""$(changed 'Moves no folder.' 'Moves no {folder}.')" 'signs that belong to code'
r=$(registry_repo "$ALL"); put "$r" tools/registry/run.sh 'true'
expect_registry fails "a program beside it" "$r" 'run.sh: only README.md'
r=$(registry_repo "$ALL"); chmod +x "$r/tools/registry/U1.toml"
expect_registry fails "a file that can be started" "$r" 'U1.toml: only README.md'
r=$(registry_repo "$ALL"); mv "$r/tools/registry/U1.toml" "$r/U1.toml"
ln -s ../../U1.toml "$r/tools/registry/U1.toml"
expect_registry fails "a link" "$r" 'U1.toml: only README.md'
r=$(registry_repo "$ALL"); put "$r" crates/goober-engine/src/x.rs 'let all = include_str!("../../../tools/registry/U1.toml");'
expect_registry fails "the engine reads it" "$r" 'only goober-tools may read the registry'
r=$(registry_repo "$ALL"); put "$r" crates/goober-tools/src/x.rs 'let all = include_str!("../../../tools/registry/U1.toml");'
expect_registry passes "goober-tools describes it" "$r"
r=$(registry_repo "$ALL"); rm -r "$r/tools"
expect_registry fails "no registry" "$r" 'tools/registry is missing'
r=$(registry_repo "$ALL"); rm "$r/tools/registry/BACKLOG.toml"
expect_registry fails "no backlog" "$r" 'BACKLOG.toml is missing'
r=$(registry_repo "$ALL"); put "$r" methods.json '{"methods":[]}'
expect_registry fails "an engine that lists nothing" "$r" 'the engine listed no methods'
r=$(new_repo); put "$r" Cargo.toml '[workspace]'; rm -r "$r/crates/goober-engine"
expect_fail "no engine to ask" "$r" $G

# --- check-install-scripts --------------------------------------------------
G=check-install-scripts
seed_fail "allowlist has an entry" $G pnpm-workspace.yaml 'onlyBuiltDependencies:
  - esbuild'
seed_fail "allowlist declaration missing" $G pnpm-workspace.yaml 'packages: []'
seed_fail "allowBuilds present" $G pnpm-workspace.yaml 'onlyBuiltDependencies: []
allowBuilds:
  esbuild: true'
seed_fail "package.json allowlist" $G package.json '{"name":"x","pnpm":{"onlyBuiltDependencies":["esbuild"]}}'
seed_fail "locked package requires a build" $G pnpm-lock.yaml "lockfileVersion: '9.0'
packages:
  esbuild@0.0.0:
    requiresBuild: true"
seed_fail "postinstall script" $G app/package.json '{"name":"x","scripts":{"postinstall":"node setup.js"}}'
seed_fail "prepare script" $G package.json '{"name":"x","scripts":{"prepare":"husky"}}'
r=$(new_repo); rm "$r/pnpm-workspace.yaml"; expect_fail "workspace file missing" "$r" $G

echo
echo "gates: $passed passed, $failed failed"
[ "$failed" -eq 0 ]
