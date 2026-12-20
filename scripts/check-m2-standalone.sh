#!/usr/bin/env bash
# Chat, its threads and the workspaces have to work without terminals and coding
# agents. Fails when their code names one of those services or crates.
#
# The code of git worktrees does not use the chat either: whether something runs
# in a workspace is read from the rows in the database. Fails as well when
# goober-worktree depends on one of those crates.
# Usage: check-m2-standalone.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

# --- Git worktrees -----------------------------------------------------------

scope='^(crates/goober-worktree/src/.*|crates/goober-engine/src/services/project_workspace.*)\.rs$'
removal='^crates/goober-engine/src/services/project_workspace_removal(\.rs$|/)'
# Any use of the name in code. In a string it can be the name of a table.
names='^[^:]*:[0-9]+:(.*[^A-Za-z0-9_])?(terminals?|chat|agents|coding_runs?|handoff|goober_(pty|agents|chat))([^A-Za-z0-9_]|$)'
without_strings() { sed -E 's/"([^"\\]|\\.)*"/""/g'; }

gate_fail_if_output "workspace code uses terminals, agents or the chat" \
  "$(gate_rust "$scope" | without_strings | grep -E "$names" || true)"
# Only removing a workspace has to do with the Trash.
gate_fail_if_output "only project_workspace_removal may use the Trash" \
  "$(gate_rust "$scope" "$removal" | without_strings | grep -E 'goober_trash' || true)"

if [ -f crates/goober-worktree/Cargo.toml ]; then
  # A tree that cannot be read must not pass for a clean one.
  if ! tree=$(cargo tree --locked -p goober-worktree --all-features --target all 2>&1); then
    gate_fail "cargo tree failed" "$tree"
    gate_done
  fi
  # The name and the version, because each line also has the folder it is in.
  gate_fail_if_output "goober-worktree depends on a crate it has to do without" \
    "$(printf '%s\n' "$tree" | grep -E '(^|[^A-Za-z0-9_-])goober-(pty|agents|chat|trash|engine) v[0-9]' || true)"
elif [ -f Cargo.toml ]; then
  # Only a checkout without Rust code, such as those of test-gates.sh, has none.
  if [ -d crates/goober-engine/src/services ]; then gate_fail "crates/goober-worktree is missing"; fi
fi

# --- Reading files ------------------------------------------------------------

# Whoever shows a file needs nothing of the rest, and git least of all: it runs
# programs that a repository names.
files='^crates/goober-engine/src/services/files(/.*)?\.rs$'
gate_fail_if_output "the code that shows files uses terminals, agents or the chat" \
  "$(gate_rust "$files" | without_strings | grep -E "$names" || true)"
if [ -f crates/goober-files/Cargo.toml ]; then
  if ! tree=$(cargo tree --locked -p goober-files --all-features --target all 2>&1); then
    gate_fail "cargo tree failed" "$tree"
    gate_done
  fi
  gate_fail_if_output "goober-files depends on another part of Goober" \
    "$(printf '%s\n' "$tree" | grep -E '(^|[^A-Za-z0-9_-])goober-[a-z]+ v[0-9]' | grep -v '^goober-files v' || true)"
elif [ -f crates/goober-engine/src/services/files.rs ]; then
  gate_fail "crates/goober-files is missing"
fi

# --- Tasks -------------------------------------------------------------------

# What reads suggestions out of text needs to know about text and nothing else.
if [ -f crates/goober-tasks/Cargo.toml ]; then
  if ! tree=$(cargo tree --locked -p goober-tasks --all-features --target all 2>&1); then
    gate_fail "cargo tree failed" "$tree"
    gate_done
  fi
  gate_fail_if_output "goober-tasks depends on more than goober-text" \
    "$(printf '%s\n' "$tree" | grep -E '(^|[^A-Za-z0-9_-])goober-[a-z]+ v[0-9]' | grep -vE 'goober-(tasks|text) v' || true)"
elif [ -d crates/goober-engine/src/services/tasks ]; then
  gate_fail "crates/goober-tasks is missing"
fi

# --- Chat, threads, tasks, and the projects and sessions they are in ---------

services='crates/goober-engine/src/services'
talk="^($services/(chat|tasks|threads|thread_[a-z_]+|workspace)(\.rs|/.*\.rs)|crates/goober-(chat|tasks)/src/.*\.rs)\$"
# In these files `super` is where all services are.
roots="^$services/((chat|threads|thread_[a-z_]+|workspace)\.rs|(chat|tasks|workspace)/mod\.rs):"
# The service that the session service calls `agents` is another one: it has the
# agents that people chat with. So only a path counts here, and not the word.
others='(terminals?|agents|handoff)([^A-Za-z0-9_]|$)'

# Without comments and strings, and an import over several lines as one line.
talk_code() {
  gate_select "$talk" | tr '\n' '\0' | xargs -0 awk '
    FNR == 1 { import = "" }
    {
      line = $0
      gsub(/"([^"\\]|\\.)*"/, "\"\"", line)
      sub(/\/\/.*$/, "", line)
      if (import == "" && line ~ /^[ \t]*(pub(\([a-z: ]+\))? )?use /) from = FNR
      else if (import == "") { print FILENAME ":" FNR ":" line; next }
      import = import " " line
      if (line ~ /;/) { print FILENAME ":" from ":" import; import = "" }
    }' /dev/null
}

if [ -f Cargo.toml ] && [ -d "$services" ]; then
  # A name that nothing has any more would make this pass for nothing.
  for file in threads.rs chat/mod.rs workspace/mod.rs; do
    if [ ! -f "$services/$file" ]; then gate_fail "$services/$file is missing"; fi
  done
fi
code=$(talk_code)
gate_fail_if_output "chat, threads or workspaces use terminals or coding agents" "$(
  {
    printf '%s\n' "$code" | grep -E '(^|[^A-Za-z0-9_])goober_(pty|agents)([^A-Za-z0-9_]|$)'
    printf '%s\n' "$code" | grep -E "(services|super::super)::(\{([^;]*[^A-Za-z0-9_:])?)?$others"
    printf '%s\n' "$code" | grep -E "$roots" | grep -E "super::(\{([^;]*[^A-Za-z0-9_:])?)?$others"
    # The same services as fields of what all services are made of.
    printf '%s\n' "$code" | grep -E "context\.$others"
  } | sort -u || true
)"

# The same for what is on the screen: no path in a string leads there, whether it
# is imported, loaded later or used by a style sheet. The word alone is also the
# name of a way in which threads end.
gate_fail_if_output "the chat or the threads use terminals or coding agents on the screen" \
  "$(gate_grep "-E" "[\"'\`][^\"'\`]*/(terminal|handoff)([./][^\"'\`]*)?[\"'\`]" \
    '^app/src/renderer/(chat|threads)/.*\.(css|ts|tsx)$')"

gate_done
