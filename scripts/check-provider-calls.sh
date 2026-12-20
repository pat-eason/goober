#!/usr/bin/env bash
# Every request to a provider costs the user's money, so there is one way to
# send one: `Till::call` in crates/goober-engine/src/services/chat/till.rs, which
# holds it against the spending limits and writes it down. Fails when other code
# in crates/*/src gets hold of a provider, admits a request with books of its
# own, or brings an HTTP client. goober-chat, which the providers are in, is
# exempt: it has no limits, no keys and nothing that calls it but the engine.
# Usage: check-provider-calls.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='^crates/[^/]+/(src/.*\.rs|Cargo\.toml)$'
# goober-chatgpt-auth talks to OpenAI's sign-in server, which costs nothing and
# is no provider. It is exempt for its HTTP client and may name no provider.
signin='crates/goober-chatgpt-auth/'
exempt="^crates/(goober-chat/|goober-chatgpt-auth/|goober-engine/src/services/chat/(till|providers|fake)\\.rs\$)"

# The trait, the types that implement it under whatever path, everything of
# their module at once, the first step of a request, and the HTTP client.
providers='(ChatProvider|FakeProvider|(^|[^:A-Za-z0-9_])(Anthropic|OpenAi|Fireworks)([^A-Za-z0-9_]|$)|provider::(Anthropic|OpenAi|Fireworks)([^A-Za-z0-9_]|$)|provider::\*|call::\*|Call::admit|call::Call([^A-Za-z0-9_]|$)|call::\{([^}]*[^A-Za-z0-9_])?Call[^A-Za-z0-9_]|reqwest|hyper(::|[ ="]))'
gate_fail_if_output "a provider is reached without the till; use Till::call" \
  "$(gate_grep -E "$providers" "$scope" "$exempt" | grep -Ev ':[0-9]+:[[:space:]]*//' || true)"

# The sign-in never reaches the API of a model, the till, chat or the engine.
gate_fail_if_output "$signin reaches a provider, the till or chat" \
  "$(gate_grep -E '/v1/responses|/v1/chat|/v1/messages|[Tt]ill|goober[-_](chat|engine)([^a-z_-]|$)|ChatProvider' \
    "^$signin(src/.*\\.rs|Cargo\\.toml)\$" | grep -Ev ':[0-9]+:[[:space:]]*(//|#)' || true)"

# And the till itself sends in one place.
till=crates/goober-engine/src/services/chat/till.rs
if [ -f "$till" ]; then
  for step in 'Call::admit(' '.start(&key)'; do
    count=$(grep -cF "$step" "$till" || true)
    if [ "$count" -ne 1 ]; then gate_fail "$till has $count places with $step instead of one"; fi
  done
elif [ -f Cargo.toml ]; then
  gate_fail "$till is missing"
fi

gate_done
