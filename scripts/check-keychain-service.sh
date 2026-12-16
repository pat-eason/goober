#!/usr/bin/env bash
# The Keychain service that holds a user's real keys is written out in exactly
# one line, its definition in goober-secrets. Everything else refers to that
# constant. So a test, script or benchmark cannot name the service by accident,
# change a real key, or put a Keychain prompt on screen. Docs are exempt.
# The needle is built in two pieces so this file does not match itself.
# The type that opens the Keychain is named in one more place, the engine's
# main.rs. The engine itself takes the place where keys are kept as an argument,
# so a test that wants the Keychain would have to name the type, and fails here.
# Usage: check-keychain-service.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

needle='app.goober.'"secrets"
exempt='(\.md$|^docs/|^__plans__/|(^|/)pnpm-lock\.yaml$|(^|/)Cargo\.lock$)'
definition="^crates/goober-secrets/src/keychain\.rs:[0-9]+:pub const RELEASE_SERVICE: &str = \"$needle\";\$"

gate_fail_if_output "real Keychain service written out; use goober_secrets::RELEASE_SERVICE" \
  "$(gate_grep -Fi "$needle" . "$exempt" | grep -Ev "$definition" || true)"

gate_fail_if_output "only the engine's main.rs opens the Keychain; pass a MemoryStore" \
  "$(gate_grep -F KeychainStore '\.rs$' '^crates/(goober-secrets/src/|goober-engine/src/main\.rs$)')"

gate_done
