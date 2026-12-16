#!/usr/bin/env bash
# Chat in workspaces has to work without terminals and coding agents. So the
# code of workspaces uses neither those nor the chat: whether something runs in
# a workspace is read from the rows in the database. Fails when this code names
# one of those services or crates, or when goober-worktree depends on one.
# Usage: check-m2-standalone.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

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

gate_done
