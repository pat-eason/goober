#!/usr/bin/env bash
# Does a notification from an ad-hoc signed build appear, does a click on it
# reach the app, and is that still so after the app was rebuilt?
#
# macOS may ask for permission, and only a person can answer that and see the
# notification. Run it yourself; it takes one command and prints what to do
# and what to write down.
#
#   scripts/probe-notification.sh          both builds, with a person watching
#   scripts/probe-notification.sh --check  package both builds and check them,
#                                          without showing anything
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
check_only=no
if [ "${1:-}" = --check ]; then check_only=yes; fi

app="$root/app/dist/probe/mac-arm64/Goober Probe.app"
work=$(mktemp -d "${TMPDIR:-/tmp}/gb-probe.XXXXXX")
trap 'rm -rf "$work"' EXIT
export GOOBER_DATA_DIR="$work/data"

scripts/get-electron.sh >/dev/null

# package BUILD: make the app from scratch and print its code hash.
package() {
  BENCH_BUILD_ID="probe-$1-$(date +%s)" node app/bench/build.ts
  rm -rf "$root/app/dist/probe"
  # The Electron that is already here, so that nothing else is downloaded.
  if ! pnpm -C app exec electron-builder --mac --arm64 \
    --config build/electron-builder.probe.yml \
    -c.electronDist="$(cd app/node_modules/electron/dist && pwd -P)" \
    -c.electronVersion=45.7.0 >"$work/package.log" 2>&1; then
    cat "$work/package.log" >&2
    exit 1
  fi
  codesign --verify --deep --strict "$app"
  codesign -d --verbose=4 "$app" >"$work/signature" 2>&1
  grep -qx 'Signature=adhoc' "$work/signature"
  grep -qx 'Identifier=app.goober.desktop' "$work/signature"
  # Starts and ends before it opens a window or asks macOS for anything.
  "$app/Contents/MacOS/Goober Probe" --check-launch | grep -q '^launch ok' ||
    { echo "the packaged app does not start" >&2; exit 1; }
  sed -n 's/^CDHash=//p' "$work/signature"
}

# show RUN: start the app as Finder would, and wait until it ends itself.
show() {
  local out="$work/seen-$1.json"
  open -W -n --env GOOBER_DATA_DIR="$GOOBER_DATA_DIR" "$app" \
    --args --probe-notification "$out"
  echo "  The app was told: $(cat "$out")"
}

ask() { # ask QUESTION -> yes or no
  local answer
  while true; do
    read -r -p "  $1 (yes/no) " answer
    case "$answer" in yes | no) echo "$answer" && return ;; esac
  done
}

echo "Packaging build 1 ..."
hash1=$(package 1)
echo "  code hash $hash1"

if [ "$check_only" = yes ]; then
  echo "Packaging build 2 ..."
  hash2=$(package 2)
  echo "  code hash $hash2"
  [ "$hash1" != "$hash2" ] || { echo "both builds are the same" >&2; exit 1; }
  echo "ok: two different ad-hoc signed builds that start. Nothing was shown."
  exit 0
fi

cat <<'EOF'

A small window named "Goober notification probe" opens twice, once for each
build. Each time:
  1. If macOS asks whether "Goober Probe" may send notifications, click Allow.
  2. A notification named "Goober probe" should appear at the top right. It is
     sent again every 15 seconds. Click it. The small window then closes.
  3. If none appears, close the small window. It also closes after 2 minutes.
If Focus or Do Not Disturb is on, turn it off first.

EOF
read -r -p "Press Return to start. "

show 1
appears1=$(ask "Build 1: did the notification appear?")
click1=$(ask "Build 1: did the window close when you clicked the notification?")

echo "Packaging build 2, a changed program ..."
hash2=$(package 2)
echo "  code hash $hash2"
[ "$hash1" != "$hash2" ] || { echo "both builds are the same" >&2; exit 1; }
show 2
appears2=$(ask "Build 2: did the notification appear?")
click2=$(ask "Build 2: did the window close when you clicked the notification?")

cat <<EOF

In docs/decisions/0001-stack.md, under "notification_probe", replace the two
lines that say TODO with these:

- run 1: appears: $appears1, click_reaches_app: $click1
- run 2: appears: $appears2, click_reaches_app: $click2

Then run scripts/verify-probes.sh. To forget the permission afterwards, open
System Settings, Notifications, "Goober Probe".
EOF
