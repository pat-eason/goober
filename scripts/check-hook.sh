#!/usr/bin/env bash
# The program that coding tools run as a hook is silent and powerless (I8), and
# Goober leaves what the tools keep for themselves alone (I6).
#
# - goober-hook prints nothing, runs nothing, touches no file and has nothing of
#   the engine in it. Its tests see what it does; this sees what it could do.
# - No code asks a coding tool to skip its questions, and none has a use for the
#   transcripts that the tools write.
# Usage: check-hook.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

gate_fail_if_output "goober-hook could print, run something or touch a file" \
  "$(gate_rust '^crates/goober-hook/src/' |
    grep -E '(print(ln)?|dbg|write(ln)?)!|std(out|err)\(|process::(Command|\{)|Command::new|[^a-z_]fs::|File::|exit\([^0]' || true)"

# One start is no coding tool at work: the user's program that writes a reply on
# their plan. It has no tools of its own, and nobody whom it could ask. So one line
# may choose a mode, and only the one in which everything is refused that it would
# ask about. What it has are Goober's tools, which it asks Goober for, and one more
# line names them. No other line gives a coding tool any, or a server.
reply=crates/goober-engine/src/services/chat/claude_plan/start.rs
given='const TOOLS: [&str; 4] = ["--mcp-config", SERVERS, "--allowedTools", ALLOWED];'
gate_fail_if_output "Goober does not choose what a coding tool may do without asking" \
  "$(gate_rust '^(crates|bench)/.*\.rs$' |
    grep -E -e '--(dangerously-skip-permissions|allow-dangerously|permission-mode)|bypassPermissions' |
    gate_except "$reply|\"--permission-mode\"," || true)"
gate_fail_if_output "Goober gives a coding tool no tools and no servers" \
  "$(gate_rust '^(crates|bench)/.*/src/.*\.rs$' |
    grep -E -e '"--(tools|allowed-?[tT]ools|(strict-)?mcp-config|permission-prompt-tool)[="]' |
    gate_except "$reply|\"--strict-mcp-config\",
$reply|\"--tools\",
$reply|$given" || true)"
if [ -f "$reply" ]; then
  # followed_by OPTION VALUE: the one line after the option.
  followed_by() {
    gate_rust "^$reply\$" | grep -A1 -F "\"$1\"," | grep -cE ":[0-9]+:\"$2\",\$" || true
  }
  if [ "$(followed_by --permission-mode dontAsk)" -ne 1 ]; then
    gate_fail "$reply has another permission mode than dontAsk"
  fi
  if [ "$(followed_by --tools '')" -ne 1 ]; then
    gate_fail "$reply gives the program tools of its own"
  fi
fi

# Codex's options of that kind, and those that would run it elsewhere or with
# other settings (docs/CODEX.md). Tests may name them, to see they are text.
gate_fail_if_output "Goober passes Codex no option about approvals, the sandbox, trust, features, folders, the cloud or a server" \
  "$(gate_rust '^(crates|bench)/.*/src/.*\.rs$' |
    grep -E -e '--(dangerously-bypass[a-z-]*|approve-for-me|ask-for-approval|sandbox|add-dir|remote|cloud|oss|enable|disable|profile|worktree)([^[:alnum:]-]|$)' || true)"

gate_fail_if_output "transcripts belong to the tool that writes them" \
  "$(gate_rust '^(crates|bench)/.*/src/.*\.rs$' | grep -E 'transcript_path|agent_transcript' || true)"

if [ ! -f crates/goober-hook/Cargo.toml ]; then
  # Only in a checkout without Rust code, such as the ones of test-gates.sh.
  if [ -f Cargo.toml ]; then gate_fail "crates/goober-hook is missing"; fi
  gate_done
fi
if ! tree=$(cargo tree --locked -p goober-hook -e normal --all-features --target all --prefix none 2>&1); then
  gate_fail "cargo tree failed" "$tree"
  gate_done
fi
if ! printf '%s\n' "$tree" | grep -q '^goober-hook v'; then
  gate_fail "cargo tree does not show goober-hook" "$tree"
fi
gate_fail_if_output "goober-hook depends on another part of Goober" \
  "$(printf '%s\n' "$tree" | grep -E '^goober-' | grep -Ev '^goober-(hook|text) v' || true)"

gate_done
