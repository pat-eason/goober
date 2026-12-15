#!/usr/bin/env bash
# Scripts and tests stop only the process they started, by pid. Name-based
# kills can take down someone else's running engine or terminal. Fails on
# pkill, killall or pgrep -f in shell scripts, test files, bench code and
# workflows. Docs are exempt.
# Usage: check-process-kills.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='(\.sh$|^scripts/|^bench/|^\.github/|/tests?/|\.(test|spec)\.[cm]?[jt]sx?$)'
exempt='(\.md$|^docs/|^__plans__/|^scripts/(check-process-kills|test-gates)\.sh$)'
pattern='(^|[^[:alnum:]_])(pkill|killall)([^[:alnum:]_]|$)|pgrep[[:space:]]+(-[[:alnum:]]*f|--full)'

gate_fail_if_output "name-based process kill found" \
  "$(gate_grep -E "$pattern" "$scope" "$exempt")"

gate_done
