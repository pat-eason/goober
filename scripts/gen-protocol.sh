#!/usr/bin/env bash
# Write the TypeScript protocol types from the Rust crate goober-protocol into
# packages/protocol/src/generated, and beside them the list of settings and the
# names of the engine's methods. CI runs this and fails if anything changed.
# Usage: gen-protocol.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
out=packages/protocol/src/generated
new=$(mktemp -d "${TMPDIR:-/tmp}/goober-protocol.XXXXXX")
trap 'rm -rf "$new"' EXIT

TS_RS_EXPORT_DIR="$new" cargo test --quiet -p goober-protocol --lib export_bindings
cargo run --quiet -p goober-engine -- --print-protocol >"$new/protocol.json"
node - "$new" <<'EOF'
const { readFileSync, writeFileSync } = require("node:fs");
const { join } = require("node:path");
const dir = process.argv[2];
const { methods } = JSON.parse(readFileSync(join(dir, "protocol.json"), "utf8"));
const names = methods.filter((method) => method.origin === "app").map((method) => method.name);
if (names.length === 0) throw new Error("the engine listed no methods");
writeFileSync(
  join(dir, "methods.ts"),
  `// This file was generated from goober-engine --print-protocol. Do not edit it.

/** Every method of the engine that the app may call. */
export const METHODS = ${JSON.stringify(names)} as const;

export type Method = (typeof METHODS)[number];
`,
);
EOF
TS_RS_EXPORT_DIR="$new" cargo test --quiet -p goober-engine --lib export_bindings
index=$(cd "$new" && printf 'export * from "./%s";\n' *.ts | sed 's/\.ts"/.js"/')
printf '%s\n' "$index" >"$new/index.ts"

# Replace the whole directory, so a type removed from Rust goes away here too.
rm -rf "$out"
mkdir -p "$out"
cp "$new"/*.ts "$out/"
node_modules/.bin/biome check --write "$out"
