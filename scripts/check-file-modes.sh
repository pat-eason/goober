#!/usr/bin/env bash
# The engine keeps the file mode mask of the user, because its children get the
# same one. So it has to name the mode of every file (0600) and directory
# (0700) it makes. Fails when code in crates/*/src makes one in a way that takes
# no mode, or leaves the mode out. Tests are exempt.
# Usage: check-file-modes.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

code=$(gate_rust '^crates/[^/]+/src/.*\.rs$')

gate_fail_if_output "a file or directory is made without naming its mode" \
  "$(printf '%s\n' "$code" |
    grep -E 'File::create(_new)?\(|(^|[^A-Za-z0-9_])fs::(write|copy|create_dir|create_dir_all)\(' || true)"

# With a builder, the mode is in the same chain of calls: within four lines of
# what says that it makes something.
gate_fail_if_output "a file or directory is made and its mode is left out" \
  "$(printf '%s\n' "$code" | awk '
    { text[NR] = $0; file = $0; sub(/:.*$/, "", file); name[NR] = file }
    END {
      for (i = 1; i <= NR; i++) {
        if (text[i] !~ /\.create(_new)?\(true\)|DirBuilder::new\(\)/) continue
        found = 0
        for (j = i - 4; j <= i + 4; j++)
          if (name[j] == name[i] && text[j] ~ /\.mode\(/) found = 1
        if (!found) print text[i]
      }
    }')"

gate_done
