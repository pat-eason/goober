#!/usr/bin/env bash
# Goober never reads another tool's credential or settings files (I6).
# Fails when source or scripts mention one of them, or a Claude sign-in of
# Goober's own. Docs (*.md, docs/) are exempt; so are lockfiles and the two
# scripts that must name the strings.
# Usage: check-forbidden-strings.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

exempt='(\.md$|^docs/|^__plans__/|(^|/)pnpm-lock\.yaml$|(^|/)Cargo\.lock$|^scripts/(check-forbidden-strings|test-gates)\.sh$)'
patterns='(^|[^[:alnum:]_])auth\.json|\.credentials|Claude Code-credentials|\.claude\.json|\.claude/settings\.json|CODEX_HOME|(~|\$HOME|\$\{HOME\})/\.codex'

# The list of names that no agent is given, wherever in a project they are. It
# keeps such a file from being read, and leads to none.
exceptions=$(
  echo 'crates/goober-files/src/secrets.rs|    "auth.json",'
  echo 'crates/goober-files/src/secrets.rs|    ".claude.json",'
)
gate_fail_if_output "forbidden string found" \
  "$(gate_grep -E "$patterns" . "$exempt" | gate_except "$exceptions")"

# Skills are in a few named folders beside those files. One module opens them, and
# nothing else may know where they are. The protocol and the app say it in words, and
# two files of tests write or name some of their own.
places='\.(claude|codex|agents)/(skills|commands|prompts)'
gate_fail_if_output "only goober-files knows where skills are" \
  "$(gate_grep -E "$places" '^(crates/[^/]+/src|app/src|packages|scripts)/' \
    "${exempt%)}|^crates/goober-files/src/skills(_tests)?\.rs\$|^crates/goober-engine/src/services/chat/skills_tests\.rs\$|^(crates/goober-protocol/src|packages/protocol/src/generated)/skills\.(rs|ts)\$|^app/src/renderer/chat/skills/(words\.ts|list\.test\.tsx)\$)")"

# Goober has no sign-in for Claude and takes no token of one: the user's own
# program has it. Tests may set such a variable to see that it goes nowhere.
login='[Ss](ign|igns|igned|igning) in with (your )?Claude|claudeAiOauth|claude\.ai/oauth|setup-token|CLAUDE_CODE_OAUTH_TOKEN'
gate_fail_if_output "a Claude sign-in of Goober's own" \
  "$(gate_grep -E "$login" . "${exempt%)}|^crates/[^/]+/tests/)")"

gate_done
