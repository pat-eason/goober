#!/usr/bin/env bash
# Shared helpers for scripts/check-*.sh. Source it; do not run it.
# bash 3.2 compatible (macOS default).

# gate_init [root]: cd to the repo root (default: parent of scripts/).
gate_init() {
  GATE_NAME=$(basename "$0" .sh)
  GATE_FAILED=0
  if [ -n "${1:-}" ]; then
    GATE_ROOT=$1
  else
    GATE_ROOT=$(cd "$(dirname "$0")/.." && pwd)
  fi
  cd "$GATE_ROOT"
  git rev-parse --git-dir >/dev/null 2>&1 || {
    echo "$GATE_NAME: $GATE_ROOT is not a git repository" >&2
    exit 2
  }
}

# gate_files: every file a commit could contain (tracked, plus untracked and
# not ignored), one path per line, existing regular files only.
gate_files() {
  git -c core.quotepath=off ls-files --cached --others --exclude-standard |
    sort -u |
    while IFS= read -r f; do
      if [ -f "$f" ]; then printf '%s\n' "$f"; fi
    done
}

# gate_select INCLUDE_ERE EXCLUDE_ERE: gate_files filtered by path. An empty
# INCLUDE_ERE means "everything".
gate_select() {
  local inc=${1:-.} exc=${2:-'^$'}
  gate_files | grep -E -- "$inc" | grep -Ev -- "$exc" || true
}

# gate_grep GREP_FLAGS PATTERN INCLUDE_ERE EXCLUDE_ERE: print file:line:text
# for every match in the selected files (binary files skipped).
gate_grep() {
  local flags=$1 pattern=$2 inc=${3:-.} exc=${4:-'^$'}
  gate_select "$inc" "$exc" | tr '\n' '\0' |
    xargs -0 grep -InH $flags -e "$pattern" /dev/null || true
}

# gate_fail MESSAGE [DETAIL]: record a failure and print it.
gate_fail() {
  GATE_FAILED=1
  echo "$GATE_NAME: FAIL: $1" >&2
  if [ -n "${2:-}" ]; then printf '%s\n' "$2" | sed 's/^/    /' >&2; fi
}

# gate_fail_if_output MESSAGE OUTPUT: fail when OUTPUT is not empty.
gate_fail_if_output() {
  if [ -n "$2" ]; then gate_fail "$1" "$2"; fi
}

# gate_done: exit with the recorded status.
gate_done() {
  if [ "$GATE_FAILED" -eq 0 ]; then echo "$GATE_NAME: ok"; fi
  exit "$GATE_FAILED"
}
