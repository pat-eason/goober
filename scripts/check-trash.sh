#!/usr/bin/env bash
# The user's own Trash is reached in one way, by SystemTrash in goober-trash. It
# is named in one more place, the engine's main.rs, and there only for builds
# that people use. Tests start development builds, and a test that forgets to
# say where its Trash is does not compile. So no test, script or benchmark can
# put anything into the Trash of whoever runs it. The one exception is a test
# beside SystemTrash itself that nothing runs by itself. Docs are exempt.
# Usage: check-trash.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

type='System'"Trash"
gate_fail_if_output "only the engine's main.rs names the user's Trash; pass a FolderTrash" \
  "$(gate_grep -F "$type" '\.rs$' '^crates/(goober-trash/src/|goober-engine/src/main\.rs$)')"

# Another way there: the same call elsewhere, the Finder, or a path.
ways='trashItem|recycleURLs|performFileOperation|tell application .*Finder|(~|HOME\}?|home)/\.Trash'
gate_fail_if_output "another way into the Trash than goober-trash" \
  "$(gate_grep -E "$ways" '\.(rs|ts|tsx|sh|mjs|js)$' \
    '^(crates/goober-trash/src/system\.rs|scripts/(check-(trash|release-features)|test-gates)\.sh)$')"

# The line above the function that returns it.
main=crates/goober-engine/src/main.rs
if [ -f "$main" ]; then
  gate_fail_if_output "the user's Trash in a build that tests start" "$(
    awk -v type="$type" -v file="$main" '
      /^#\[cfg\(/ { guard = $0 }
      /^}/ { guard = "" }
      index($0, type) && guard != "#[cfg(not(any(debug_assertions, feature = \"test-providers\")))]" {
        print file ":" FNR ":" $0
      }' "$main"
  )"
fi

# Nothing but a person runs the test that uses it.
real=crates/goober-trash/src/system.rs
if [ -f "$real" ]; then
  gate_fail_if_output "a test that uses the user's Trash is not ignored" "$(
    awk -v type="$type" -v file="$real" '
      /#\[test\]/ { ignored = 0 }
      /#\[ignore/ { ignored = 1 }
      /^    }/ { ignored = 0 }
      index($0, type) && !ignored && tests { print file ":" FNR ":" $0 }
      /^mod tests/ { tests = 1 }' "$real"
  )"
fi

gate_done
