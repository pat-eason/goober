#!/usr/bin/env bash
# Chat output can never become a command (I3), so goober-chat must not be able
# to reach the crates that start processes and type into terminals: not
# directly, not through another crate, and not behind a feature or a platform.
#
# An agent can ask for a tool, and goober-chat only says what it asked for. So
# neither can it reach the crate that reads the user's files, and it has no way
# of its own to files, programs or the network, but for the client that talks to
# the providers.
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

# The name and the version, because each line also has the folder it is in.
gate_fail_if_output "goober-chat depends on a crate that runs commands or reads files" \
  "$(printf '%s\n' "$tree" | grep -E '(^|[^A-Za-z0-9_-])goober-(pty|agents|files) v[0-9]' || true)"

# The stub is a provider on this machine, and only compiled for tests.
gate_fail_if_output "goober-chat has its own way to files, programs or the network" \
  "$(gate_rust '^crates/goober-chat/src/' '/provider/stub\.rs$' |
    grep -E '(^|[^A-Za-z0-9_])(fs|process|os|env)::|(std|tokio)::(\{.*[^A-Za-z0-9_])?(fs|process|os|env)([^A-Za-z0-9_!]|$)|Command::new|File::|(Tcp|Udp|Unix)(Listener|Stream|Socket|Datagram)|libc::|extern "C"' || true)"

gate_done
