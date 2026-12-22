#!/bin/sh
# Starts an engine that can find no `gh` but the stand-in of the engine's own tests.
# With pull requests turned on an engine looks for the one of whoever runs the tests,
# and asks GitHub with their account. So macOS keeps this one, and everything that it
# starts, away from it: the folders of installers are not there, nothing else with
# that name can be started, and there is no network. If any of that is not so, no
# engine starts.
#
# usage: sh only-stand-in.sh ENGINE STAND_IN [what the engine gets]
set -eu
engine=$1
stand_in=$2
shift 2

home=$(cd "$HOME" && pwd -P)
only="$home/bin/gh"
/bin/mkdir -p "$home/bin" "$home/say"
/bin/chmod 755 "$home" "$home/bin"
/bin/cp "$stand_in" "$only"
/bin/chmod 755 "$only"
echo "gh version 2.103.3 (2026-02-20)" >"$home/say/version.json"

kept="(version 1)
(allow default)
(deny network-outbound (remote ip))
(deny file-read* file-write* process-exec*
  (subpath \"/opt/homebrew\") (subpath \"/usr/local\"))
(deny process-exec* (regex #\"/gh\$\"))
(allow process-exec* (literal \"$only\"))"
inside() {
  /usr/bin/sandbox-exec -p "$kept" "$@"
}
refuse() {
  echo "no engine without a safe place for it: $1" >&2
  exit 1
}

# As the engine looks for it: the login shell says where it is, and then come these.
found=$(inside /bin/zsh -lc '/usr/bin/which -a gh' || true)
[ "$found" = "$HOME/bin/gh" ] || refuse "the login shell finds ${found:-nothing}"
for folder in /opt/homebrew/bin /usr/local/bin; do
  if inside /bin/test -e "$folder"; then refuse "$folder is there"; fi
done
# Another program of that name, which does nothing.
/bin/mkdir -p "$home/other"
/bin/cp /usr/bin/true "$home/other/gh"
if inside "$home/other/gh" 2>/dev/null; then refuse "another one can be started"; fi
/bin/rm -r "$home/other"

exec /usr/bin/sandbox-exec -p "$kept" "$engine" "$@"
