#!/usr/bin/env bash
# Starts the packaged app and tries what it must do and must not do. Not part of
# `pnpm check`, because packaging takes a while.
#
# It starts the variant for tests and never the one for people: that one works
# with the real data of whoever runs it, and nothing can talk it out of that.
# Both come out of the same script and the same settings, and
# scripts/check-bundle.sh compares what is inside.
#
# Usage: test-package.sh [--built]
#   --built  use the one in dist-soak/ as it is
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "${1:-}" != --built ]; then scripts/package.sh --soak; fi
app="dist-soak/mac-arm64/Goober Test.app"
scripts/check-bundle.sh "$app"
unset GOOBER_DATA_DIR
exec node scripts/test-package.ts "$PWD/$app"
