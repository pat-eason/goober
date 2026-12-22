#!/bin/sh
# Stands in for `gh`. It contacts nobody.
#
# What it says is in the folder `say` beside the folder that it is in, and each
# start is written down there, with what the clock of the test says. An answer
# can be for one branch or one pull request, as in `list.main.json`, or for all
# of them, as in `list.json`. With `list.exit` it ends with that code, and
# `list.sh` is run in place of all this.
say="${0%/*}/../say"
read -r time <"$say/time"
echo "$time $*" >>"$say/starts"
case "$1 $2" in
  "--version ") name=version ;;
  "pr list") name=list of=$6 ;;
  "pr checks")
    name=checks of=$3
    if [ "$6" = --required ]; then name=required; fi
    ;;
  *) exit 64 ;;
esac
of=$(echo "$of" | /usr/bin/tr / _)
for it in "$say/$name.$of" "$say/$name"; do
  if [ -f "$it.sh" ]; then
    . "$it.sh"
    exit
  fi
  if [ -f "$it.json" ] || [ -f "$it.exit" ]; then
    if [ -f "$it.json" ]; then /bin/cat "$it.json"; fi
    if [ -f "$it.exit" ]; then exit "$(/bin/cat "$it.exit")"; fi
    exit 0
  fi
done
exit 1
