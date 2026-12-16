#!/usr/bin/env bash
# How the app looks is decided in one place, the tokens: every colour, font
# family, font size and side of a component is a named one, so a palette or a
# setting can change all of them. Fails on a value written out in a file of
# app/src/renderer, in a style sheet, a component or a page. The directories
# named `tokens` are where the values are.
# Usage: check-tokens.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='^app/src/renderer/.*\.(css|html|js|jsx|svg|ts|tsx)$'
exempt='^app/src/renderer/([^/]+/)?tokens/|\.(test|spec)\.tsx?$'

# What may come before the name of a property: nothing, or something that
# cannot be part of a longer name such as `--my-color` or `data-left`.
start='(^|[^[:alnum:]_$-])'
# Between a property and its value, in CSS, in a style object, in an attribute.
is="[\"']?[[:space:]]*[:=][[:space:]]*[{]?[\"'\`]?"
# A variable can be called `top` or `left`, so for these only what sets one.
sets="[\"']?[[:space:]]*:[[:space:]]*[\"'\`]?"

look() { # look MESSAGE PATTERN [GREP_FLAGS]
  gate_fail_if_output "$1" "$(gate_grep "-E ${3:-}" "$2" "$scope" "$exempt")"
}

look "hard-coded colour" \
  "(^|[^.[:alnum:]])#([[:xdigit:]]{8}|[[:xdigit:]]{6}|[[:xdigit:]]{3,4})([^[:alnum:]_-]|\$)"
look "hard-coded colour" \
  "$start(rgba?|hsla?|hwb|lab|lch|oklab|oklch|color|color-mix|light-dark)[(]" -i

# Colours by name. Only as the value of something that takes a colour, because
# most of them are also words.
paints='([a-z]+-)*(color|background|fill|stroke|border|outline|shadow)(-[a-z]+)*|[a-z]*(Color|Shadow)|border(Top|Right|Bottom|Left|Block|Inline)[A-Za-z]*'
names='black|silver|gr[ae]y|white|maroon|red|purple|fuchsia|magenta|green|lime|olive|yellow|navy|blue|teal|aqua|cyan|orange|pink|brown|gold|violet|indigo|crimson|tomato|salmon|coral|khaki|ivory|beige|(dark|light|medium|pale|deep|hot|dodger|royal|steel|sky|slate|dim|forest|sea|spring|lawn)[a-z]+'
look "hard-coded colour" "$start($paints)$is([^;\"'\`}]*[[:space:]])?($names)([^[:alnum:]_-]|\$)"

look "hard-coded font family" \
  "$start(font-family|fontFamily)$is[[:space:]]*([^v[:space:]i]|v[^a]|i[^n])"
look "hard-coded font size" "$start(font-size|fontSize)$is[[:space:]]*[0-9.]"
# The short form sets both.
look "hard-coded font" "$start(font)$is[^;]*[0-9](px|rem|em|pt|%)"

# A side. Names without one, such as `margin-inline-start`, follow the layout.
look "fixed side" "$start(left|right|top|bottom)$sets-?[[:space:]]*[0-9.v]"
look "fixed side" "$start(margin|padding|border|scroll-margin|scroll-padding)-(left|right)([^[:alnum:]_]|\$)"
look "fixed side" "$start(margin|padding|border)(Left|Right)"
look "fixed side" "$start(float|clear|text-align|textAlign)$is(left|right)"

gate_done
