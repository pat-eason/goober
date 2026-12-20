#!/usr/bin/env bash
# Looks into a packaged app, without starting it: the fuses, the signature, what
# may not be in it, and the licences of everything that is. scripts/package.sh
# runs it on what it made.
#
# Usage: check-bundle.sh PATH_OF_THE_APP
#
# `pnpm check` runs every check without a path. There is nothing to look into
# then, because packaging takes minutes.
set -euo pipefail

case "${1:-}" in
*.app | *.app/) ;;
*)
  echo "check-bundle: skipped, it needs the path of an app"
  exit 0
  ;;
esac
if [ ! -d "$1" ]; then
  echo "check-bundle: there is no $1" >&2
  exit 1
fi
exec node "$(dirname "$0")/check-bundle.ts" "$(cd "$1" && pwd)"
