#!/usr/bin/env bash
# Fetch the Electron binary on demand. The `electron` package has no install
# script (the install-script allowlist stays empty); it ships an
# `install-electron` bin that downloads the binary when asked.
# Needs network. Run after `pnpm install --frozen-lockfile`.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

pnpm -C app exec install-electron
pnpm -C app exec electron --version
