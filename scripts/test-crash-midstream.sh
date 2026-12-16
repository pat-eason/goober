#!/usr/bin/env bash
# Kill the engine with -9 while an agent is replying, start it again, and look
# at what it made of that: one reply, marked as interrupted, with the text that
# was saved, and its largest possible cost in the books. Uses the engine that
# end-to-end tests of the app use, so this also shows how to start one.
# Usage: test-crash-midstream.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
# Short, because the path of the socket has to fit in 103 bytes.
work=$(mktemp -d /tmp/gb-crash.XXXXXX)
export GOOBER_DATA_DIR="$work/d"
mkdir "$work/folder"
pid=
cleanup() {
  if [ -n "$pid" ]; then kill -9 "$pid" 2>/dev/null || true; fi
  rm -rf "$work"
}
trap cleanup EXIT

# Its providers are scripted and its keys are in memory. It can contact nobody
# and never asks for the Keychain. A target directory of its own, because the
# same program without the feature would otherwise be replaced by this one.
cargo build --quiet --locked -p goober-engine --features test-providers \
  --target-dir target/test-providers
engine=target/test-providers/debug/goober-engine

start() { # start the engine and wait for the line that says it is ready
  : >"$work/ready"
  "$engine" >"$work/ready" 2>>"$work/log" &
  pid=$!
  local tries=0
  until [ -s "$work/ready" ]; do
    tries=$((tries + 1))
    if [ "$tries" -gt 600 ] || ! kill -0 "$pid" 2>/dev/null; then
      echo "the engine did not start:" >&2
      cat "$work/log" >&2
      exit 1
    fi
    sleep 0.1
  done
}

expect() { # expect SQL VALUE
  local found
  found=$(sqlite3 -readonly "$GOOBER_DATA_DIR/goober.db" "$1")
  if [ "$found" != "$2" ]; then
    echo "FAIL: $1" >&2
    echo "  expected $2, found $found" >&2
    exit 1
  fi
}

start
node scripts/lib/crash-midstream.ts before "$GOOBER_DATA_DIR" "$work/folder"
kill -9 "$pid"
wait "$pid" 2>/dev/null || true
expect "select count(*) from message where state='streaming'" 1

start
node scripts/lib/crash-midstream.ts after "$GOOBER_DATA_DIR"
reply="from message as m join content as c on c.id = m.body_content_id where author='agent'"
expect "select count(*) from message where author='agent'" 1
expect "select state, end_code, body $reply" 'interrupted|engine_stopped|Half a reply'
expect "select count(*) from message where author='user'" 1
expect "select state from burst" interrupted
expect "select count(*), cost_basis, cost_micro_usd > 0 from usage_event" '1|estimated|1'

kill "$pid"
wait "$pid"
pid=
echo "test-crash-midstream: ok"
