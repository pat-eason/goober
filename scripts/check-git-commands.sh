#!/usr/bin/env bash
# The code that makes and removes workspaces runs git next to work that people
# have nowhere else. So it has no git command that changes a checkout, rewrites
# history, deletes by force or uses the network, with one exception: a fetch that
# the user asks for. It deletes no files, and moves
# none over another one. Tests are exempt, in files that are only compiled for
# tests and in `mod tests` blocks.
# Usage: check-git-commands.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='^(crates/goober-(worktree|trash)/src/.*|crates/goober-engine/src/services/(project_workspace.*|changes(/.*)?))\.rs$'
code=$(gate_rust "$scope")

# A word of a git command is a string of its own here, or the beginning of one.
commands='push|fetch|ls-remote|pull|commit|checkout|switch|restore|reset|clean|rebase|merge|stash|cherry-pick|revert|am|rm|mv|prune|gc|repack|reflog|filter-branch|config --add|submodule'
# The one that gets what is new at a remote, once, and the one that asks it for the
# commit of a pull request. What comes goes to the branches of the remotes and to new
# tags, and none of those is deleted: see the file.
fetches=$(
  echo 'crates/goober-worktree/src/fetch.rs|"fetch",'
  echo 'crates/goober-worktree/src/fetch.rs|let question = ["ls-remote", "--quiet", "--", remote, &head, &branches];'
)
gate_fail_if_output "a git command that workspaces must not use" \
  "$(printf '%s\n' "$code" | grep -E "\"($commands)(\"| )" | gate_except "$fetches" || true)"
# No other command has a way out.
gate_fail_if_output "a command that may reach a remote" \
  "$(printf '%s\n' "$code" | grep -E 'Takes::Fetch|GIT_ALLOW_PROTOCOL' |
    grep -vE '^crates/goober-worktree/src/(git|fetch)\.rs:' || true)"
gate_fail_if_output "a force flag" \
  "$(printf '%s\n' "$code" | grep -E '"(-f|-ff|-B|-D|-fd|-fdx|--hard|--force[a-z-]*|--delete --force)("| )|[ "]--(hard|force)[ "]' || true)"

# With this git reads any path that it is given, inside of the repository or not,
# goes through links, and waits for pipes. Files that git does not know are read
# with crates/goober-files.
gate_fail_if_output "a diff of files outside of the repository" \
  "$(printf '%s\n' "$code" | grep -E '[ "]--no-index[ "]' || true)"

# Exceptions. One per line of code: the file, a bar, and the line as it stands
# there without its indentation. Say above it why nothing of anybody's can go.
exceptions=$(
  # Directories that the same call made a moment before. The system removes a
  # directory only when it is empty.
  echo 'crates/goober-worktree/src/place.rs|let gone = match unlinkat(&self.parent, &self.place.name, AtFlags::REMOVEDIR) {'
  echo 'crates/goober-worktree/src/place.rs|let _ = unlinkat(&root, &self.place.folder, AtFlags::REMOVEDIR);'
  echo 'crates/goober-worktree/src/recover.rs|let _ = unlinkat(&around, name, AtFlags::REMOVEDIR);'
  # One that an engine made just before it was stopped. It is where that engine
  # wrote down that it would make one, private to the user, and empty as well.
  echo 'crates/goober-worktree/src/place.rs|is_ours && unlinkat(&parent, name, AtFlags::REMOVEDIR).is_ok()'
  # A copy that the same call began under a name nothing had, outside of every
  # checkout.
  echo 'crates/goober-worktree/src/copy.rs|let _ = unlinkat(around, spare, AtFlags::empty());'
  # What a setup command printed, in the data directory.
  echo 'crates/goober-engine/src/services/project_workspace/log.rs|match std::fs::remove_file(path(data_dir, workspace)) {'
)
deletes='(^|[^A-Za-z0-9_])(remove_dir_all|remove_file|remove_dir|unlink|unlinkat|rmdir)([ ]*\(| as )|rm -[a-z]*[rf]|remove_dir_all|removeItem'
gate_fail_if_output "workspace code deletes something" \
  "$(printf '%s\n' "$code" | grep -E "$deletes" | gate_except "$exceptions" || true)"

# A plain move replaces what has the new name. `renameat_with` can refuse that.
replaced=$(
  # Files of git's own: where a record says that its folder is, and the one line
  # in a folder that says where its record is. Both are checked to be that.
  echo 'crates/goober-worktree/src/leave.rs|renameat(&record, new, &record, "gitdir").map_err(cannot_write)'
  echo 'crates/goober-worktree/src/recover.rs|renameat(&spare, ".git", &loose.folder, ".git").map_err(|_| UNAVAILABLE)'
)
gate_fail_if_output "workspace code may replace something" \
  "$(printf '%s\n' "$code" | grep -E '(^|[^A-Za-z0-9_])(rename|renameat)([ ]*\(| as )|RenameFlags::(empty|EXCHANGE)' |
    gate_except "$replaced" || true)"

# The code that shows files only reads. It changes nothing in a workspace, and
# runs nothing: neither git nor anything else.
reading='^(crates/goober-files/src/.*|crates/goober-engine/src/services/files(/.*)?)\.rs$'
changes='(^|[^A-Za-z0-9_])(write|write_all|write_at|set_len|ftruncate|create|create_new|create_dir|create_dir_all|mkdir|mkdirat|mkfifo|mkfifoat|mknodat|rename|renameat|renameat_with|copy|clonefile|fclonefileat|fcopyfile|hard_link|link|linkat|symlink|symlinkat|set_permissions|chmod|chmodat|fchmod|chown|chownat|fchown|set_times|utimensat|futimens|setxattr|fsetxattr|removexattr)([ ]*\(| as )'
changes="$changes|OFlags::(WRONLY|RDWR|CREATE|TRUNC|APPEND|EXCL)|O_(WRONLY|RDWR|CREAT|TRUNC|APPEND)"
read_only=$(gate_rust "$reading")
# To the database, and no file: which files somebody has marked as viewed.
marks='crates/goober-engine/src/services/files/viewed.rs|let done = self.inner.database.run(|store| store.write(change));'
gate_fail_if_output "code that only reads files changes something" \
  "$(printf '%s\n' "$read_only" | grep -E "$changes|$deletes" | gate_except "$marks" || true)"
# The code that says what has changed runs git, and only reads as well.
looking='^(crates/goober-worktree/src/(changes|checkout|diff|filters|head|look|marks)|crates/goober-engine/src/services/changes(/.*)?)\.rs$'
gate_fail_if_output "code that only looks at changes changes something" \
  "$(gate_rust "$looking" | grep -E "$changes|$deletes" || true)"
gate_fail_if_output "code that only reads files runs something" \
  "$(printf '%s\n' "$read_only" | grep -E '(^|[^A-Za-z0-9_])(process::|Command|posix_spawn|execv[a-z]*|Runner)([^A-Za-z0-9_]|$)' || true)"

gate_done
