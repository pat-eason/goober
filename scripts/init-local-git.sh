#!/usr/bin/env bash
# Create the local repo and exclude __plans__/ BEFORE any `git add`.
# Safe to re-run. Adds no remote and pushes nothing.
set -euo pipefail

root="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
cd "$root"

if [ ! -d .git ]; then
  git init -q -b main
fi

mkdir -p .git/info
exclude=.git/info/exclude
touch "$exclude"
if ! grep -qxF '__plans__/' "$exclude"; then
  printf '%s\n' '__plans__/' >> "$exclude"
fi

# Prove the exclusion works before anyone stages anything.
if ! git check-ignore -q __plans__/probe; then
  echo "init-local-git: __plans__/ is not ignored; refusing to continue" >&2
  exit 1
fi
echo "init-local-git: ok (branch $(git symbolic-ref --short HEAD), __plans__/ excluded)"
