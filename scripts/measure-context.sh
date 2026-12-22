#!/usr/bin/env bash
# How long the engine takes to say how full three agents are, for conversations
# of different lengths, and beside it how long the messages of the screen take.
# It only measures and never fails because of a number. The providers are
# scripted, so nobody is contacted and nothing is paid.
# Usage: measure-context.sh [messages ...]
set -euo pipefail
cd "$(dirname "$0")/.."

# Short, because the path of the socket has to fit in 103 bytes.
work=$(mktemp -d /tmp/gb-context.XXXXXX)
export GOOBER_DATA_DIR="$work/d"
mkdir "$work/folder"
pid=
cleanup() {
  if [ -n "$pid" ]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

# As fast as the one that people have. A target directory of its own, because
# this one has test parts and that one must not.
cargo build --quiet --locked --release -p goober-engine \
  --features test-providers --target-dir target/test-providers
target/test-providers/release/goober-engine >"$work/ready" 2>"$work/log" &
pid=$!
until [ -s "$work/ready" ]; do
  if ! kill -0 "$pid" 2>/dev/null; then
    cat "$work/log" >&2
    exit 1
  fi
  sleep 0.1
done
node scripts/lib/measure-context.ts "$GOOBER_DATA_DIR" "$work/folder" "$@"
