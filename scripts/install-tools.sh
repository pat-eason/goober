#!/usr/bin/env bash
# Install pinned command-line tools into .tools/ inside this repo (git-ignored).
# Nothing is installed globally. Safe to re-run.
set -euo pipefail

CARGO_DENY_VERSION=0.22.3

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if [ "$(.tools/bin/cargo-deny --version 2>/dev/null || true)" = "cargo-deny $CARGO_DENY_VERSION" ]; then
  echo "install-tools: cargo-deny $CARGO_DENY_VERSION already present"
  exit 0
fi
cargo install --root .tools --locked cargo-deny --version "$CARGO_DENY_VERSION"
