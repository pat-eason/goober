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

# gate_rust INCLUDE_ERE EXCLUDE_ERE: the code of the selected Rust files, as
# file:line:code. Without comments, without blocks that are only compiled for
# tests, and without files that are (named *_tests.rs, testing.rs or
# typescript.rs). Expects what rustfmt makes: the end of a block at the start of
# a line.
gate_rust() {
  gate_select "$1" "${2:-}" | tr '\n' '\0' | xargs -0 awk '
    FNR == 1 {
      tests = 0; gated = 0; block = 0
      skip = FILENAME ~ /(_tests|\/testing|\/typescript)\.rs$/
    }
    skip { next }
    tests { if ($0 == "}") tests = 0; next }
    {
      line = $0
      sub(/^[ \t]+/, "", line)
      sub(/[ \t]+$/, "", line)
      if (line == "#[cfg(test)]") { gated = 1; next }
      if (gated && $0 ~ /^(pub(\([a-z]+\))? )?mod [a-z_]+ \{$/) { gated = 0; tests = 1; next }
      if (line != "" && line !~ /^#\[/) gated = 0
      if (block) { if (!sub(/^.*\*\//, "", line)) next; block = 0 }
      # Not the two slashes of an address in a string.
      if (line ~ /^\/\//) next
      sub(/[ \t]\/\/ .*$/, "", line)
      gsub(/\/\*[^*]*\*\//, "", line)
      if (sub(/\/\*.*$/, "", line)) block = 1
      if (line != "") print FILENAME ":" FNR ":" line
    }' /dev/null
}

# gate_except EXCEPTIONS: filter for file:line:code. Takes out the lines that
# EXCEPTIONS names, one per line as file|code. Each excuses that code once, and
# has to go when the code goes.
gate_except() {
  EXCEPTIONS=$1 awk '
    BEGIN {
      count = split(ENVIRON["EXCEPTIONS"], lines, "\n")
      for (i = 1; i <= count; i++) if (lines[i] != "") allowed[lines[i]]++
    }
    {
      file = $0; sub(/:[0-9]+:.*$/, "", file)
      code = $0; sub(/^[^:]*:[0-9]+:/, "", code)
      if (allowed[file "|" code] > 0) allowed[file "|" code]--
      else print
    }
    END {
      for (key in allowed) {
        file = key; sub(/\|.*$/, "", file)
        # A checkout without this file has nothing to excuse.
        if (allowed[key] > 0 && (getline line < file) >= 0) print "exception without its line: " key
      }
    }'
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
