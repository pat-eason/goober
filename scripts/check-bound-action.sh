#!/usr/bin/env bash
# What the user has to see before it is done is compared with what there is now in
# one place: crates/goober-engine/src/bound.rs. Only that says that something is
# not what was shown, with the codes below. Code that makes one of them itself
# has compared in a way of its own, or not at all.
# Usage: check-bound-action.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='^crates/[^/]+/src/.*\.rs$'
bound=crates/goober-engine/src/bound.rs
codes='"(preview_stale|card_stale|tasks_changed|item_stale|decision_stale)"'
gate_fail_if_output "a stale code outside of bound.rs; use Shown::check or bound::same" \
  "$(gate_rust "$scope" "^$bound\$" | grep -E "$codes" || true)"

if [ -d crates/goober-engine/src/services/tasks/confirm ]; then
  # A code that nothing makes any more would make this pass for nothing.
  for code in preview_stale card_stale tasks_changed item_stale decision_stale; do
    if ! grep -qs "\"$code\"" "$bound"; then gate_fail "$bound does not make $code"; fi
  done
fi

gate_done
