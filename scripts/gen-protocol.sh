#!/usr/bin/env bash
# Write the TypeScript protocol types from the Rust crate goober-protocol, and
# the list of settings from goober-engine, into packages/protocol/src/generated.
# CI runs this and fails if anything changed.
# Usage: gen-protocol.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
out=packages/protocol/src/generated
new=$(mktemp -d "${TMPDIR:-/tmp}/goober-protocol.XXXXXX")
trap 'rm -rf "$new"' EXIT

TS_RS_EXPORT_DIR="$new" cargo test --quiet -p goober-protocol --lib export_bindings
TS_RS_EXPORT_DIR="$new" cargo test --quiet -p goober-engine --lib export_bindings
index=$(cd "$new" && printf 'export * from "./%s";\n' *.ts | sed 's/\.ts"/.js"/')
printf '%s\n' "$index" >"$new/index.ts"

# Replace the whole directory, so a type removed from Rust goes away here too.
rm -rf "$out"
mkdir -p "$out"
cp "$new"/*.ts "$out/"
node_modules/.bin/biome check --write "$out"
