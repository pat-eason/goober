#!/usr/bin/env bash
# There is one list of the characters that nobody sees, in crates/goober-text,
# and the app has a copy of it in packages/protocol. With a second list
# somewhere, a name that one part of Goober refuses is shown by another as if
# nothing were wrong. So this fails when other code has a range of them, asks
# for a whole class of them, or names several.
#
# It also fails when one of them is in the source itself, where nobody who
# reviews a change would see it. Write it as an escape.
#
# Tests may name as many as they like. Usage: check-hidden-characters.sh [root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

rust='^crates/.*/src/.*\.rs$'
script='^(app/src|packages)/.*\.(ts|tsx|js|jsx|css|html)$'
own='^(crates/goober-text/|packages/protocol/src/generated/)'
tests='(\.test\.(ts|tsx)$)'

# Hexadecimal digits of the characters in the list.
digits='(0*(ad|34f|61c|115f|1160|17b[45]|180[b-f]|200[b-f]|202[89a-e]|206[0-9a-f]|2800|3164|fe0[0-9a-f]|feff|ffa0|fff[0-9ab]|1343[0-9a-f]|1bca[0-3]|1d17[3-9a]|e0[01][0-9a-f]{2}))'
one="(\\\\u\\{$digits\\}|\\\\u$digits|\\\\x\\{$digits\\}|0x0*(200[b-f]|202[89a-e]|206[0-9a-f]|3164|feff|e00[0-9a-f]{2}))"
class='\\p\{(C|Other|Cf|Format|Zl|Zp|Variation_Selector|VS|Default_Ignorable_Code_Point|DI|Bidi_Control|Bidi_C)\}'

code=$(
  gate_rust "$rust" "$own"
  # Comments stay in: a list of these has no business there either.
  gate_grep -E '[\\]|0x' "$script" "$own|$tests"
)
found=$(printf '%s\n' "$code" | grep -iE "$one" || true)

gate_fail_if_output "a range of hidden characters; use goober-text or HIDDEN_CHARACTERS" \
  "$(printf '%s\n' "$found" | grep -iE "$one['\"]?(\\.\\.=?|-)['\"]?(\\\\|0x)|\\[$one, *$one\\]" || true)"
gate_fail_if_output "a class of hidden characters; use goober-text or HIDDEN_CHARACTERS" \
  "$(printf '%s\n' "$code" | grep -E "$class" || true)"
# One or two can be there for a reason of their own, such as a byte order mark.
gate_fail_if_output "many hidden characters in one file; use goober-text or HIDDEN_CHARACTERS" \
  "$(printf '%s\n' "$found" | grep -ioE "^[^:]*:|$one" |
    awk '/:$/ { file = $0; next } { it = tolower($0) } !seen[file it]++ { count[file]++ }
      END { for (file in count) if (count[file] > 2) print file " " count[file] }' || true)"

# The bytes of the characters, for a grep that knows nothing about them.
raw=$(printf '\302\255|\315\217|\330\234|\341\205[\237\240]|\342\200[\213-\217\250-\256]|\342\201[\240-\257]|\342\240\200|\343\205\244|\357\270[\200-\217]|\357\273\277|\357\276\240|\363\240')
gate_fail_if_output "a hidden character in the source; write it as an escape" \
  "$(gate_select "($rust)|($script)" "$tests" | tr '\n' '\0' |
    LC_ALL=C xargs -0 grep -InHE -e "$raw" /dev/null | LC_ALL=C tr -d '\200-\377' || true)"

gate_done
