#!/usr/bin/env bash
# Chat, its threads and the workspaces have to work without terminals and coding
# agents. Fails when their code names one of those services or crates.
# Usage: check-m2-standalone.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

# --- Chat, threads, and the projects and sessions they are in ----------------

services='crates/goober-engine/src/services'
talk="^($services/(chat|threads|thread_[a-z_]+|workspace)(\.rs|/.*\.rs)|crates/goober-chat/src/.*\.rs)\$"
# In these files `super` is where all services are.
roots="^$services/((chat|threads|thread_[a-z_]+|workspace)\.rs|(chat|workspace)/mod\.rs):"
# The service that the session service calls `agents` is another one: it has the
# agents that people chat with. So only a path counts here, and not the word.
others='(terminals?|agents|handoff)([^A-Za-z0-9_]|$)'

# Without comments and strings, and an import over several lines as one line.
talk_code() {
  gate_select "$talk" | tr '\n' '\0' | xargs -0 awk '
    FNR == 1 { import = "" }
    {
      line = $0
      gsub(/"([^"\\]|\\.)*"/, "\"\"", line)
      sub(/\/\/.*$/, "", line)
      if (import == "" && line ~ /^[ \t]*(pub(\([a-z: ]+\))? )?use /) from = FNR
      else if (import == "") { print FILENAME ":" FNR ":" line; next }
      import = import " " line
      if (line ~ /;/) { print FILENAME ":" from ":" import; import = "" }
    }' /dev/null
}

if [ -f Cargo.toml ] && [ -d "$services" ]; then
  # A name that nothing has any more would make this pass for nothing.
  for file in threads.rs chat/mod.rs workspace/mod.rs; do
    if [ ! -f "$services/$file" ]; then gate_fail "$services/$file is missing"; fi
  done
fi
code=$(talk_code)
gate_fail_if_output "chat, threads or workspaces use terminals or coding agents" "$(
  {
    printf '%s\n' "$code" | grep -E '(^|[^A-Za-z0-9_])goober_(pty|agents)([^A-Za-z0-9_]|$)'
    printf '%s\n' "$code" | grep -E "(services|super::super)::(\{([^;]*[^A-Za-z0-9_:])?)?$others"
    printf '%s\n' "$code" | grep -E "$roots" | grep -E "super::(\{([^;]*[^A-Za-z0-9_:])?)?$others"
    # The same services as fields of what all services are made of.
    printf '%s\n' "$code" | grep -E "context\.$others"
  } | sort -u || true
)"

gate_done
