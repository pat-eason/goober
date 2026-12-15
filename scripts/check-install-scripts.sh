#!/usr/bin/env bash
# No dependency may run an install script, and the allowlist stays empty.
#   1. pnpm-workspace.yaml declares `onlyBuiltDependencies: []` and nothing
#      else that allows builds.
#   2. pnpm-lock.yaml has no package marked requiresBuild.
#   3. No workspace package.json defines a lifecycle script that runs on
#      install.
# Usage: check-install-scripts.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

ws=pnpm-workspace.yaml
if [ ! -f "$ws" ]; then
  gate_fail "$ws is missing"
else
  grep -Eq '^onlyBuiltDependencies:[[:space:]]*\[\][[:space:]]*$' "$ws" ||
    gate_fail "$ws must declare 'onlyBuiltDependencies: []'"
  gate_fail_if_output "install-script allowlist is not empty" \
    "$(grep -nE '^(allowBuilds|neverBuiltDependencies|onlyBuiltDependenciesFile|dangerouslyAllowAllBuilds)' "$ws" || true)"
fi

gate_fail_if_output "package.json allows dependency builds" \
  "$(gate_grep -E '"(onlyBuiltDependencies|allowBuilds|trustedDependencies)"' '(^|/)package\.json$')"

gate_fail_if_output "locked package requires a build script" \
  "$(gate_grep -E 'requiresBuild:[[:space:]]*true' '(^|/)pnpm-lock\.yaml$')"

gate_fail_if_output "package.json defines an install-time script" \
  "$(gate_grep -E '"(preinstall|install|postinstall|prepare)"[[:space:]]*:' '(^|/)package\.json$')"

gate_done
