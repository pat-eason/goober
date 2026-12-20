#!/usr/bin/env bash
# Every request to a provider costs the user's money, so there is one way to
# send one: `Till::call` in crates/goober-engine/src/services/chat/till.rs, which
# holds it against the spending limits and writes it down. Fails when other code
# in crates/*/src gets hold of a provider, admits a request with books of its
# own, or brings an HTTP client. goober-chat, which the providers are in, is
# exempt: it has no limits, no keys and nothing that calls it but the engine.
# It also looks at where a request can go: three constant addresses, one client
# for an address of the user's, and one function that makes every HTTP client.
# Usage: check-provider-calls.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='^crates/[^/]+/(src/.*\.rs|Cargo\.toml)$'
exempt='^crates/(goober-chat/|goober-engine/src/services/chat/(till|providers|fake)\.rs$)'

# The trait, the types that implement it under whatever path, everything of
# their module at once, the first step of a request, and the HTTP client.
providers='(ChatProvider|FakeProvider|(^|[^:A-Za-z0-9_])(Anthropic|OpenAi|Fireworks|LiteLlm)([^A-Za-z0-9_]|$)|provider::(Anthropic|OpenAi|Fireworks|LiteLlm)([^A-Za-z0-9_]|$)|provider::\*|call::\*|Call::admit|call::Call([^A-Za-z0-9_]|$)|call::\{([^}]*[^A-Za-z0-9_])?Call[^A-Za-z0-9_]|reqwest|hyper(::|[ ="]))'
gate_fail_if_output "a provider is reached without the till; use Till::call" \
  "$(gate_grep -E "$providers" "$scope" "$exempt" | grep -Ev ':[0-9]+:[[:space:]]*//' || true)"

# And the till itself sends in one place.
till=crates/goober-engine/src/services/chat/till.rs
if [ -f "$till" ]; then
  for step in 'Call::admit(' '.start(&key)'; do
    count=$(grep -cF "$step" "$till" || true)
    if [ "$count" -ne 1 ]; then gate_fail "$till has $count places with $step instead of one"; fi
  done
  # The list of a proxy's models is the one request that is in no book, because
  # it costs nothing. It has one place too.
  count=$(grep -cF '.models(&key)' "$till" || true)
  if [ "$count" -gt 1 ]; then gate_fail "$till has $count places with .models(&key) instead of one"; fi
elif [ -f Cargo.toml ]; then
  gate_fail "$till is missing"
fi

# One function in all of Goober makes an HTTP client. It follows no redirect,
# uses no proxy and names no page that it came from.
http=crates/goober-chat/src/provider/http.rs
clients='(Client|ClientBuilder)::(builder|new|default)\(|reqwest::(get|blocking)|redirect::Policy::(limited|custom|default)|danger_accept'
made=$(gate_rust '^crates/[^/]+/src/.*\.rs$' | grep -E "$clients" || true)
gate_fail_if_output "an HTTP client is made outside of $http" \
  "$(printf '%s\n' "$made" | grep -v "^$http:" | grep . || true)"
if [ -f "$http" ]; then
  if [ "$(printf '%s\n' "$made" | grep -c "^$http:" || true)" -ne 1 ]; then
    gate_fail "$http makes more than one HTTP client" "$made"
  fi
  for rule in 'redirect::Policy::none()' '.no_proxy()' '.referer(false)' '.https_only(https_only)'; do
    if ! grep -qF "$rule" "$http"; then gate_fail "$http has no $rule"; fi
  done
  # The companies' addresses are constants and https.
  fixed=$(grep -E '^const [A-Z]+: &str = "[a-z]+://' "$http" || true)
  if [ "$(printf '%s\n' "$fixed" | grep -c '"https://' || true)" -ne 3 ] ||
    [ "$(printf '%s\n' "$fixed" | grep -c . || true)" -ne 3 ]; then
    gate_fail "$http has other fixed addresses than the three of the companies" "$fixed"
  fi
fi
gate_fail_if_output "only LiteLLM's client goes to an address of the user's" \
  "$(gate_rust '^crates/[^/]+/src/.*\.rs$' | grep -F 'Http::to_the_users(' |
    grep -v '^crates/goober-chat/src/provider/litellm\.rs:' || true)"

gate_done
