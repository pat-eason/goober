#!/usr/bin/env bash
# Run every scripts/check-*.sh. Runs all of them, then fails if any failed.
# Usage: run-gates.sh [repo-root]
set -uo pipefail

here=$(cd "$(dirname "$0")" && pwd)
status=0
for gate in "$here"/check-*.sh; do
  "$gate" "$@" || status=1
done
exit "$status"
