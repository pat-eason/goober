#!/usr/bin/env bash
# A fresh clone can get the Electron binary although no dependency may run an
# install script. Clones the last commit into a temporary directory and uses an
# empty download cache, so it needs the network. Usage: test-get-electron.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/gb-clone.XXXXXX")
trap 'rm -rf "$work"' EXIT

git clone --quiet --no-hardlinks "$root" "$work/goober"
cd "$work/goober"
export electron_config_cache="$work/cache"

pnpm install --frozen-lockfile
if [ -e app/node_modules/electron/dist ]; then
  echo "test-get-electron: the binary came without being asked for" >&2
  exit 1
fi
scripts/get-electron.sh
scripts/check-install-scripts.sh

version=$(pnpm -C app exec electron --version)
if [ "$version" != v45.7.0 ]; then
  echo "test-get-electron: expected v45.7.0, got $version" >&2
  exit 1
fi
echo "test-get-electron: ok ($version, empty install-script allowlist)"
