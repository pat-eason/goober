#!/usr/bin/env bash
# Private-content gate. Fails when a commit would carry:
#   - anything under __plans__/ (tracked, or untracked and not excluded)
#   - a local home path of the form /Users/<name>/
#   - a term from the local, untracked denylist .git/info/private-denylist
# Usage: check-private-content.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

gate_fail_if_output "__plans__/ would be committed (run scripts/init-local-git.sh)" \
  "$(gate_select '^__plans__/')"

gate_fail_if_output "home path found" \
  "$(gate_grep -E '/Users/[A-Za-z0-9._-]+/' . '^__plans__/')"

denylist=$(git rev-parse --git-path info/private-denylist)
if [ -f "$denylist" ]; then
  terms=$(mktemp)
  trap 'rm -f "$terms"' EXIT
  grep -Ev '^[[:space:]]*(#|$)' "$denylist" >"$terms" || true
  if [ -s "$terms" ]; then
    gate_fail_if_output "denylist term found in file content" \
      "$(gate_files | grep -Ev '^__plans__/' | tr '\n' '\0' |
        xargs -0 grep -InHiF -f "$terms" /dev/null || true)"
    gate_fail_if_output "denylist term found in a file name" \
      "$(gate_files | grep -iF -f "$terms" || true)"
  fi
fi

gate_done
