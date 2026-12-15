#!/usr/bin/env bash
# Fails until a person has recorded the results of both probes in
# docs/decisions/0001-stack.md. Not part of `pnpm check`, because the probes
# need someone at a Mac. Usage: verify-probes.sh [file]
set -uo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
file=${1:-$root/docs/decisions/0001-stack.md}
failed=0

section() { awk -v name="## $1" '$0 == name { on = 1; next } /^## / { on = 0 } on' "$file"; }

expect() { # expect SECTION COUNT PATTERN
  local found
  found=$(section "$1" | grep -cE "$3")
  if [ "$found" = "$2" ]; then
    echo "ok   $1: $2 results recorded"
  else
    echo "FAIL $1: $found of $2 results recorded"
    failed=1
  fi
}

yn='(yes|no)'
expect notification_probe 2 "^- run [12]: appears: $yn, click_reaches_app: $yn$"
expect keychain_probe 2 "^- run [12]: prompted: $yn$"
expect keychain_probe 1 "^- build 2 reads the entry of build 1: prompted: $yn$"
exit "$failed"
