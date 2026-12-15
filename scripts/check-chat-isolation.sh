#!/usr/bin/env bash
# Chat output can never become a command (I3), so goober-chat must not be able
# to reach the crates that start processes and type into terminals: not
# directly, not through another crate, and not behind a feature or a platform.
# Usage: check-chat-isolation.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

if [ ! -f crates/goober-chat/Cargo.toml ]; then
  # Only in a checkout without Rust code, such as the ones of test-gates.sh.
  if [ -f Cargo.toml ]; then gate_fail "crates/goober-chat is missing"; fi
  gate_done
fi

# A tree that cannot be read must not pass for a clean one.
if ! tree=$(cargo tree --locked -p goober-chat --all-features --target all 2>&1); then
  gate_fail "cargo tree failed" "$tree"
  gate_done
fi
if ! printf '%s\n' "$tree" | grep -q '^goober-chat v'; then
  gate_fail "cargo tree does not show goober-chat" "$tree"
fi

gate_fail_if_output "goober-chat depends on a crate that runs commands" \
  "$(printf '%s\n' "$tree" | grep -E 'goober-(pty|agents)' || true)"

gate_done
