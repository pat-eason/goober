#!/usr/bin/env bash
# Every request to a provider costs the user's money or some of their plan, so
# there is one way to send one: `Till::call` in crates/goober-engine/src/services/chat/till.rs, which
# holds it against the spending limits and writes it down. Fails when other code
# in crates/*/src gets hold of a provider, admits a request with books of its
# own, or brings an HTTP client. goober-chat, which the providers are in, is
# exempt: it has no limits, no keys and nothing that calls it but the engine.
# It also looks at where a request can go: four constant addresses, one client
# for an address of the user's, and the two functions that make an HTTP client.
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
providers='(ChatProvider|FakeProvider|(^|[^:A-Za-z0-9_])(Anthropic|OpenAi|Fireworks|LiteLlm|ClaudePlan|ChatGpt|ChatGptPlan)([^A-Za-z0-9_]|$)|provider::(Anthropic|OpenAi|Fireworks|LiteLlm|ClaudePlan|ChatGpt|ChatGptPlan)([^A-Za-z0-9_]|$)|provider::\*|call::\*|Call::admit|call::Call([^A-Za-z0-9_]|$)|call::\{([^}]*[^A-Za-z0-9_])?Call[^A-Za-z0-9_]|reqwest|hyper(::|[ ="]))'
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
  # The list of a proxy's models is the one request that is in no book, because
  # it costs nothing. It has one place too.
  count=$(grep -cF '.models(&key)' "$till" || true)
  if [ "$count" -gt 1 ]; then gate_fail "$till has $count places with .models(&key) instead of one"; fi
elif [ -f Cargo.toml ]; then
  gate_fail "$till is missing"
fi

# The list of a ChatGPT plan's models costs nothing either, and has one place in the
# plan's route. Only the till asks there, after it has looked for the limits.
routes=crates/goober-engine/src/services/chat/providers.rs
gate_fail_if_output "the models of a ChatGPT plan are asked for in more than one place" \
  "$(gate_rust '^crates/goober-engine/src/.*\.rs$' "^$till\$" | grep -F '.models(&key)' |
    awk -v routes="$routes:" 'index($0, routes) != 1 || seen++' || true)"

# The token of a ChatGPT sign-in goes from the service that keeps it into the
# plan's route and nowhere else. So what is not in these files can neither send with
# it nor say who is signed in.
signins=crates/goober-engine/src/services/providers_chatgpt.rs
gate_fail_if_output "a token of the ChatGPT sign-in is used outside of $routes" \
  "$(gate_rust '^crates/[^/]+/src/.*\.rs$' \
    "^($routes|$signins|crates/goober-engine/src/services/chatgpt_tokens\.rs)\$" |
    grep -E '\.access\(\)|RequestSignIn|providers_chatgpt::' || true)"

# Which provider an agent has says who pays for it. It is in the agent's row, and
# only what the user does to an agent writes that one: nothing puts an agent on
# another provider because its own is used up or has no key.
agents=crates/goober-engine/src/services/workspace/agents.rs
gate_fail_if_output "an agent's row is written outside of $agents" \
  "$(gate_rust '^crates/[^/]+/src/.*\.rs$' "^$agents\$" |
    grep -E ':[0-9]+:("agent",$|.*RowChange::[a-z_]+\("agent")' || true)"

# Two functions in all of Goober make an HTTP client: the one for the providers,
# and the one for OpenAI's sign-in server. Each has a file of its own, and both
# follow no redirect, use no proxy and name no page that they came from.
http=crates/goober-chat/src/provider/http.rs
signin_http="${signin}src/http.rs"
clients='(Client|ClientBuilder)::(builder|new|default)\(|reqwest::(get|blocking)|redirect::Policy::(limited|custom|default)|danger_accept'
made=$(gate_rust '^crates/[^/]+/src/.*\.rs$' | grep -E "$clients" || true)
gate_fail_if_output "an HTTP client is made outside of $http and $signin_http" \
  "$(printf '%s\n' "$made" | grep -v -e "^$http:" -e "^$signin_http:" | grep . || true)"
for file in "$http" "$signin_http"; do
  [ -f "$file" ] || continue
  if [ "$(printf '%s\n' "$made" | grep -c "^$file:" || true)" -ne 1 ]; then
    gate_fail "$file does not make exactly one HTTP client" "$made"
  fi
  for rule in 'redirect::Policy::none()' '.no_proxy()' '.referer(false)' '.https_only(https_only)'; do
    if ! grep -qF "$rule" "$file"; then gate_fail "$file has no $rule"; fi
  done
done
# The sign-in goes to one server. RESOURCE is only the name of what a token is
# for, and the stub is on this Mac and in no release.
gate_fail_if_output "the sign-in has an address that is not OpenAI's sign-in server" \
  "$(gate_rust "^${signin}src/addresses\\.rs\$" | grep -E '"[a-z]+://' |
    grep -vE ':[0-9]+:(pub )?const [A-Z_]+: &str = "https://auth\.openai\.com[/"]' |
    grep -vE ':[0-9]+:pub const RESOURCE: &str = "https://api\.openai\.com/v1";$' |
    grep -vF 'let base = format!("http://{address}/{STUB_MARK}");' || true)"
if [ -f "$http" ]; then
  # The companies' addresses are constants and https. OpenAI has two: the second is
  # for a ChatGPT plan, and takes no key.
  fixed=$(grep -E '^const [A-Z]+: &str = "[a-z]+://' "$http" || true)
  if [ "$(printf '%s\n' "$fixed" | grep -c '"https://' || true)" -ne 4 ] ||
    [ "$(printf '%s\n' "$fixed" | grep -c . || true)" -ne 4 ]; then
    gate_fail "$http has other fixed addresses than the four there should be" "$fixed"
  fi
fi
gate_fail_if_output "only LiteLLM's client goes to an address of the user's" \
  "$(gate_rust '^crates/[^/]+/src/.*\.rs$' | grep -F 'Http::to_the_users(' |
    grep -v '^crates/goober-chat/src/provider/litellm\.rs:' || true)"

gate_done
