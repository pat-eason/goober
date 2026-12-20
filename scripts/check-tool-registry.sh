#!/usr/bin/env bash
# Every method of the engine has exactly one entry in tools/registry, which says
# whether a tool does it at once (class 1), prepares it for a click of the user
# (class 2), or only takes the user to the right screen (class 3). A few, from a
# fixed list, say instead that only the app uses them. A method without either
# fails, and so does an entry that says too little or too much.
#
# The registry is data. Nothing can be called through it: an entry has no field
# for code, the folder has no program in it, and no code but the one that
# describes tools may read it. The engine decides what a call may do.
# Usage: check-tool-registry.sh [repo-root] [methods.json]
#   methods.json  what goober-engine --print-protocol says, instead of asking one
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
script=$(cd "$(dirname "$0")" && pwd)/check-tool-registry.ts
listed=${2:-}
gate_init "${1:-}"

# goober-tools describes tools to a model. Anything else that reads the registry
# would be on its way to acting on it.
gate_fail_if_output "only goober-tools may read the registry" \
  "$(gate_grep -E 'tools/registry|tools.{1,12}registry.{1,12}(BACKLOG|U[0-9]+)' \
    '^(crates|app|packages|bench)/.*\.(rs|ts|tsx|js|mjs|json|toml|sh)$' \
    '^crates/goober-tools/')"

if [ -n "$listed" ]; then
  said=$(cat "$listed")
elif [ ! -f crates/goober-engine/Cargo.toml ]; then
  # Only in a checkout without Rust code, such as the ones of test-gates.sh.
  if [ -f Cargo.toml ]; then gate_fail "crates/goober-engine is missing"; fi
  gate_done
elif ! said=$(cargo run --quiet --locked -p goober-engine -- --print-protocol); then
  gate_fail "the engine did not list its methods"
  gate_done
fi

if [ ! -d tools/registry ]; then
  gate_fail "tools/registry is missing"
  gate_done
fi
if out=$(printf '%s\n' "$said" | node "$script" . 2>&1); then
  echo "$GATE_NAME: $out"
else
  gate_fail "tools/registry, see tools/registry/schema.md" "$out"
fi

gate_done
