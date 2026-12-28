#!/usr/bin/env bash
# The scripted providers and the methods that script them are for tests. A
# release build of the engine has neither. Builds one and looks: no symbol and
# no text of theirs may be in it. Also proves that it can tell, by finding
# something that has to be there.
# Usage: check-release-features.sh [repo-root] [engine]
#   engine  look into this file instead of building one
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
engine=${2:-}
gate_init "${1:-}"

if [ -z "$engine" ]; then
  if [ ! -f crates/goober-engine/Cargo.toml ]; then
    # Only in a checkout without Rust code, such as the ones of test-gates.sh.
    if [ -f Cargo.toml ]; then gate_fail "crates/goober-engine is missing"; fi
    gate_done
  fi
  # The path comes from cargo, because the target directory can be elsewhere.
  if ! built=$(cargo build --release --locked --quiet -p goober-engine \
    --message-format=json-render-diagnostics); then
    gate_fail "the release build failed"
    gate_done
  fi
  engine=$(printf '%s\n' "$built" |
    sed -n 's/.*"executable":"\([^"]*goober-engine\)".*/\1/p' | tail -1)
fi
if [ ! -f "$engine" ]; then
  gate_fail "there is no engine to look into"
  gate_done
fi

# The bytes of the file, not what `strings` makes of them: its versions differ in
# which parts of a program they look into.
says() { LC_ALL=C grep -a -o -E "$1" "$engine" | head -5 || true; }

names=$(nm "$engine" 2>/dev/null || true)
# Counted rather than `grep -q`, which would close the pipe on its first find.
if [ "$(printf '%s\n' "$names" | grep -c 'ChatProvider\|Anthropic' || true)" -eq 0 ]; then
  gate_fail "the engine has no symbol of a provider, so this check sees nothing"
fi
gate_fail_if_output "a release build has the scripted provider" \
  "$(printf '%s\n' "$names" | grep -i 'FakeProvider\|FakeStream' | head -5 || true)"
# Constructors that take the address of a test's server. Rust puts the length of
# a name before it.
gate_fail_if_output "a release build can be sent to the server of a test" \
  "$(printf '%s\n' "$names" | grep -E '(4[Hh]ttp|6OpenAi|9Fireworks|9Anthropic|7LiteLlm|7ChatGpt)4stub|19chatgpt_on_this_mac' | head -5 || true)"
gate_fail_if_output "a release build has the methods of the scripted provider" \
  "$(says 'fake\.(script|more|requests|today|chatgpt)|fake_chatgpt\.stub')"
# The sign-in with ChatGPT goes to OpenAI's addresses only. A stub server's
# addresses, and the method that switches to them, are for tests.
gate_fail_if_output "a release build has the addresses of a stub sign-in server" \
  "$(says 'goober-chatgpt-auth-stub')"
# Builds for tests have a folder that stands for the Trash instead.
if [ -z "$(says 'trashItemAtURL:resultingItemURL:error:')" ]; then
  gate_fail "a release build does not use the user's Trash"
fi

gate_done
