#!/usr/bin/env bash
# Run cargo-deny from .tools/ (see scripts/install-tools.sh), falling back to
# PATH. Pass cargo-deny arguments through: scripts/deny.sh check
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if [ -x .tools/bin/cargo-deny ]; then
  exec .tools/bin/cargo-deny "$@"
elif command -v cargo-deny >/dev/null 2>&1; then
  exec cargo-deny "$@"
fi
echo "deny: cargo-deny not found; run scripts/install-tools.sh" >&2
exit 127
