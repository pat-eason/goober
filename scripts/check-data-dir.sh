#!/usr/bin/env bash
# The real data directory, and the real directory for workspaces, are named in
# exactly one crate, goober-paths (see docs/ARCHITECTURE.md). Everything else
# asks that crate. Docs are exempt.
# The needles are built in two pieces so this file does not match itself.
# Usage: check-data-dir.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

needle='Application Support/'"Goober"
workspaces='(~|HOME\}?"?)/'"Goober"'([^[:alnum:]_.-]|$)|Goober/'"workspaces"
exempt='(\.md$|^docs/|^__plans__/|^crates/goober-paths/|(^|/)pnpm-lock\.yaml$|(^|/)Cargo\.lock$)'

gate_fail_if_output "real data directory named outside goober-paths" \
  "$(gate_grep -Fi "$needle" . "$exempt")"
gate_fail_if_output "real directory for workspaces named outside goober-paths" \
  "$(gate_grep -Ei "$workspaces" . "$exempt")"

gate_done
