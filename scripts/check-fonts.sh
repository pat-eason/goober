#!/usr/bin/env bash
# Every font in the repository is one that may be passed on, is the file that
# its makers published, and has its licence with it. Fails on a font without an
# entry in app/assets/fonts/FONTS.json, on an entry without its licence, on a
# file with another SHA-256, on a family that THIRD_PARTY_NOTICES.md does not
# name, and on a font of macOS, which Apple lets nobody pass on.
#
# To add a family:
#   1. Take the official WOFF2 files as they are. Don't make them smaller and
#      don't convert them: a changed font may have to have another name.
#   2. Put them into app/assets/fonts/<family>/, with the text of the licence as
#      OFL.txt. A name has letters, digits, dots, dashes and underscores only, or
#      the app does not serve the file.
#   3. Give it an entry in FONTS.json. `id` is the name that the engine stores
#      (`look.font` or `look.mono`), `use` is `interface` or `code`, and
#      `reserved_name` is there when the copyright line has one.
#   4. Give it a part in THIRD_PARTY_NOTICES.md.
# The app then offers it, without any change to its code.
# Usage: check-fonts.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
script=$(cd "$(dirname "$0")" && pwd)/check-fonts.ts
gate_init "${1:-}"

fonts=$(gate_select '\.(woff2?|ttf|otf|ttc|otc|dfont|eot)$')
if out=$(printf '%s\n' "$fonts" | node "$script" . 2>&1); then
  echo "$GATE_NAME: $out"
else
  gate_fail "app/assets/fonts, see the top of scripts/check-fonts.sh" "$out"
fi

gate_done
