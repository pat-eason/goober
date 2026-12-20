#!/usr/bin/env bash
# "Claude Code" may not appear in a product or feature name (see
# docs/NAMING.md). Fails when a line that sets a product name, app id,
# package name, window title or feature-name constant also says it.
# Docs (*.md, docs/) may describe the product as running Claude Code. LiteLLM may
# not be in a name of the app itself.
# Usage: check-naming.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

exempt='(\.md$|^docs/|^__plans__/|(^|/)pnpm-lock\.yaml$|(^|/)Cargo\.lock$|^scripts/(check-naming|test-gates)\.sh$)'
claude_code='claude[ _-]?code'
name_keys='productName|appId|"name"|windowTitle|setTitle|title[:=]|FEATURE_[A-Z_]*|feature_name'

gate_fail_if_output "Claude Code used in a product or feature name" \
  "$(gate_grep -Ei "($name_keys).*$claude_code|$claude_code.*($name_keys)" . "$exempt")"

# The user sets up a LiteLLM of their own under that name, so a heading may say
# it. Nothing that names Goober may: not the app, its window or a package.
litellm='lite[ _-]?llm'
app_names='(productName|appId|windowTitle|setTitle|document\.title|<title>).*|"name": *"[^"]*|^name = "[^"]*'
gate_fail_if_output "LiteLLM used in a name of the app" \
  "$(gate_grep -Ei "($app_names)$litellm" . "$exempt")"
# The options of a window say its title like a heading does.
gate_fail_if_output "LiteLLM used in the title of a window" \
  "$(gate_grep -Ei "title[:=].*$litellm" '^app/src/main/' "$exempt")"

gate_done
