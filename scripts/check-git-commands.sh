#!/usr/bin/env bash
# The code that makes and removes workspaces runs git next to work that people
# have nowhere else. So it has no git command that changes a checkout, rewrites
# history, deletes by force or uses the network. It deletes no files, and moves
# none over another one. Tests are exempt, in files that are only compiled for
# tests and in `mod tests` blocks.
# Usage: check-git-commands.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='^(crates/goober-(worktree|trash)/src/.*|crates/goober-engine/src/services/project_workspace.*)\.rs$'
code=$(gate_rust "$scope")

# A word of a git command is a string of its own here, or the beginning of one.
commands='push|fetch|pull|commit|checkout|switch|restore|reset|clean|rebase|merge|stash|cherry-pick|revert|am|rm|mv|prune|gc|repack|reflog|filter-branch|config --add|submodule'
gate_fail_if_output "a git command that workspaces must not use" \
  "$(printf '%s\n' "$code" | grep -E "\"($commands)(\"| )" || true)"
gate_fail_if_output "a force flag" \
  "$(printf '%s\n' "$code" | grep -E '"(-f|-ff|-B|-D|-fd|-fdx|--hard|--force[a-z-]*|--delete --force)("| )|[ "]--(hard|force)[ "]' || true)"

# Exceptions. One per line of code: the file, a bar, and the line as it stands
# there without its indentation. Say above it why nothing of anybody's can go.
exceptions=$(
  # Directories that the same call made a moment before. The system removes a
  # directory only when it is empty.
  echo 'crates/goober-worktree/src/place.rs|let gone = match unlinkat(&self.parent, &self.place.name, AtFlags::REMOVEDIR) {'
  echo 'crates/goober-worktree/src/place.rs|let _ = unlinkat(&root, &self.place.folder, AtFlags::REMOVEDIR);'
  echo 'crates/goober-worktree/src/recover.rs|let _ = unlinkat(&around, name, AtFlags::REMOVEDIR);'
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
  echo 'crates/goober-worktree/src/recover.rs|renameat(&spare, ".git", &loose.folder, ".git").map_err(|_| UNAVAILABLE)?;'
)
gate_fail_if_output "workspace code may replace something" \
  "$(printf '%s\n' "$code" | grep -E '(^|[^A-Za-z0-9_])(rename|renameat)([ ]*\(| as )|RenameFlags::(empty|EXCHANGE)' |
    gate_except "$replaced" || true)"

gate_done
