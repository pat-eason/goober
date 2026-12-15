#!/usr/bin/env bash
# CI hygiene for .github/workflows: read-only token, no pull_request_target,
# no secrets, every third-party action pinned by full commit SHA.
# YAML comments are ignored. Usage: check-workflows.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

flows=$(gate_select '^\.github/workflows/.*\.ya?ml$')
if [ -z "$flows" ]; then
  gate_fail "no workflow found under .github/workflows"
  gate_done
fi

# Print "file:line:text" of each non-comment line, for the pattern checks.
code_lines() {
  printf '%s\n' "$flows" | while IFS= read -r f; do
    sed 's/[[:space:]]*#.*$//' "$f" | awk -v f="$f" '{ print f ":" NR ":" $0 }'
  done
}
lines=$(code_lines)

gate_fail_if_output "pull_request_target is not allowed" \
  "$(printf '%s\n' "$lines" | grep -E 'pull_request_target' || true)"

gate_fail_if_output "write permission is not allowed" \
  "$(printf '%s\n' "$lines" | grep -E ':[[:space:]]*(write|write-all)[[:space:]]*$' || true)"

gate_fail_if_output "secrets are not allowed" \
  "$(printf '%s\n' "$lines" | grep -E 'secrets\.|secrets:[[:space:]]*inherit' || true)"

gate_fail_if_output "action not pinned to a 40-character commit SHA" \
  "$(printf '%s\n' "$lines" | grep -E '[[:space:]]uses:' |
    grep -Ev 'uses:[[:space:]]*(\./|docker://)' |
    grep -Ev 'uses:[[:space:]]*[^[:space:]@]+@[0-9a-f]{40}[[:space:]]*$' || true)"

missing=""
while IFS= read -r f; do
  grep -Eq '^permissions:' "$f" || missing="$missing$f"$'\n'
done <<<"$flows"
gate_fail_if_output "workflow has no top-level permissions block" "$missing"

gate_done
