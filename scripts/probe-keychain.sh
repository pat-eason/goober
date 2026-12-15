#!/usr/bin/env bash
# Does macOS ask before an ad-hoc signed program uses its own Keychain entry,
# and what happens to that entry when the program is rebuilt?
#
# macOS may ask for permission, and only a person can answer that. Run it
# yourself; it takes one command and prints what to do and what to write down.
# It uses one entry, named app.goober.bench, and removes it at the end.
#
#   scripts/probe-keychain.sh          the probe, with a person watching
#   scripts/probe-keychain.sh --check  build and sign both programs only,
#                                      without using the Keychain
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
check_only=no
if [ "${1:-}" = --check ]; then check_only=yes; fi

service=app.goober.bench
work=$(mktemp -d "${TMPDIR:-/tmp}/gb-keychain.XXXXXX")
touched=no
clean_up() {
  rm -rf "$work"
  # Only if a step failed half-way. This is the probe's own entry.
  if [ "$touched" = yes ]; then
    security delete-generic-password -s "$service" >/dev/null 2>&1 || true
  fi
}
trap clean_up EXIT

# build N: compile, sign ad-hoc, and print the code hash.
build() {
  PROBE_BUILD="$1" cargo build --quiet --release -p keychain-probe
  cp target/release/keychain-probe "$work/probe"
  codesign --force --sign - --identifier app.goober.bench.probe "$work/probe" \
    2>/dev/null
  codesign -d --verbose=4 "$work/probe" 2>&1 | sed -n 's/^CDHash=//p'
}

ask() { # ask QUESTION -> yes or no
  local answer
  while true; do
    read -r -p "  $1 (yes/no) " answer
    case "$answer" in yes | no) echo "$answer" && return ;; esac
  done
}

# Every step is a new process from the same path, like a restarted engine.
step() { "$work/probe" "$1" | sed 's/^/  /'; }

hash1=$(build 1)
"$work/probe" about | grep -qx "build 1, service $service"

if [ "$check_only" = yes ]; then
  hash2=$(build 2)
  "$work/probe" about | grep -qx "build 2, service $service"
  [ "$hash1" != "$hash2" ] || { echo "both builds are the same" >&2; exit 1; }
  echo "ok: two different signed builds ($hash1, $hash2). Keychain not used."
  exit 0
fi

cat <<'EOF'
Three steps follow. Watch for a macOS window that says "keychain-probe" or
"probe" wants to use "app.goober.bench" in your keychain. If one appears, note
at which step, and answer it with Allow (not Always Allow). It may ask for your
login password; type that only into the macOS window, never here.

EOF
read -r -p "Press Return to start. "
touched=yes

echo "Build 1 ($hash1) writes, reads and deletes its entry."
step write
step read
step delete
prompted1=$(ask "Did macOS ask for anything?")

echo "Build 1 writes an entry and build 2 reads it, as after an update."
step write
hash2=$(build 2)
[ "$hash1" != "$hash2" ] || { echo "both builds are the same" >&2; exit 1; }
step read || echo "  (build 2 could not read it)"
step delete
crossed=$(ask "Did macOS ask for anything?")

echo "Build 2 ($hash2) writes, reads and deletes its entry."
step write
step read
step delete
prompted2=$(ask "Did macOS ask for anything?")
touched=no

cat <<EOF

In docs/decisions/0001-stack.md, under "keychain_probe", replace the three
lines that say TODO with these:

- run 1: prompted: $prompted1
- run 2: prompted: $prompted2
- build 2 reads the entry of build 1: prompted: $crossed

Then run scripts/verify-probes.sh.
EOF
