#!/bin/sh
# Stands in for the program that answers for a Claude plan. It contacts nobody.
#
# What it says is in the folder `say` beside the folder that it is in, and there it
# writes down each start: its arguments, its number, its folder and what it finds in
# its environment.
#
# `version` and `status` are printed as they are, and `status.exit` is the code to
# end with. With `version.sh` or `status.sh` it runs that instead.
#
# A reply is the first file in `replies`, which is gone after that. Each line of it
# is printed, except these:
#   @read        takes one line of the input, which goes to `inputs`
#   @wait NAME   until there is a file with that name in `say`
#   @sh COMMAND  runs that
# After the last one it waits until its input is closed. The arguments are in `args`,
# one in each line, and one that is in `refuses` ends it at once.
say="${0%/*}/../say"
echo "$*" >>"$say/starts"
echo $$ >>"$say/pids"
pwd >"$say/folder"
case "$1 $2" in
  "--version ") name=version ;;
  "auth status") name=status ;;
  "-p "*) name=reply ;;
  *) exit 64 ;;
esac
/usr/bin/env >"$say/env.$name"
echo "canary-of-the-error-output" >&2

if [ "$name" != reply ]; then
  if [ -f "$say/$name.sh" ]; then
    . "$say/$name.sh"
    exit
  fi
  /bin/cat "$say/$name"
  if [ -f "$say/$name.exit" ]; then exit "$(/bin/cat "$say/$name.exit")"; fi
  exit 0
fi

for it; do printf '[%s]\n' "$it"; done >"$say/args"
if [ -f "$say/refuses" ]; then
  refuses=$(/bin/cat "$say/refuses")
  for it; do if [ "$it" = "$refuses" ]; then exit 1; fi; done
fi
before=
for it; do
  if [ "$before" = --system-prompt-file ]; then
    echo "$it" >"$say/system.path"
    /bin/cat "$it" >"$say/system"
  fi
  before=$it
done
mine=
for it in "$say"/replies/*; do
  if /bin/mv "$it" "$say/reply.$$" 2>/dev/null; then
    mine="$say/reply.$$"
    break
  fi
done
if [ -z "$mine" ]; then exit 65; fi
while IFS= read -r line <&3; do
  case "$line" in
    @read)
      IFS= read -r input || exit 66
      printf '%s\n' "$input" >>"$say/inputs"
      ;;
    "@wait "*)
      until [ -e "$say/${line#@wait }" ]; do /bin/sleep 0.02; done
      ;;
    "@sh "*) eval "${line#@sh }" ;;
    *) printf '%s\n' "$line" ;;
  esac
done 3<"$mine"
exec /bin/cat >/dev/null
