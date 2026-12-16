#!/usr/bin/env bash
# The engine starts processes in one place, crates/goober-engine/src/spawn.rs:
# a child started any other way can inherit the app's connection and the
# engine's environment. Fails when code in crates/*/src names another way to
# start one: std, tokio, nix, libc, portable-pty or Foundation. Tests are
# exempt, in files that are only compiled for tests and in `mod tests` blocks.
# Usage: check-spawn-helper.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='^crates/[^/]+/src/.*\.rs$'
helper='^crates/goober-engine/src/spawn\.rs$'

# Exceptions. One per line of code: the file, a bar, and the line as it stands
# there without its indentation. Each excuses that line once and nothing else
# in the file, and has to go when the line goes. Say above it why the child
# cannot get hold of anything.
exceptions=$(
  # `--daemonize`: a program that starts the engine and exits. It has opened
  # nothing, and the engine is meant to have its environment.
  echo 'crates/goober-engine/src/daemon.rs|use std::process::{Command, Stdio};'
  echo 'crates/goober-engine/src/daemon.rs|let mut engine = Command::new(std::env::current_exe()?)'
  # Programs in terminals. portable-pty closes every descriptor above 2 in the
  # child before the program runs, and pty.rs clears the environment.
  echo 'crates/goober-pty/src/pty.rs|use portable_pty::{Child, CommandBuilder, PtySize, SlavePty, native_pty_system};'
  echo 'crates/goober-pty/src/pty.rs|pub(crate) fn builder(command: &CommandSpec) -> Result<CommandBuilder, PtyError> {'
  echo 'crates/goober-pty/src/pty.rs|pub(crate) fn start(builder: CommandBuilder, size: TermSize) -> Result<Started, PtyError> {'
  echo 'crates/goober-pty/src/pty.rs|let mut builder = CommandBuilder::from_argv(command.argv.clone());'
  echo 'crates/goober-pty/src/pty.rs|.spawn_command(builder)'
)

found=$(gate_select "$scope" "$helper" | tr '\n' '\0' |
  EXCEPTIONS=$exceptions xargs -0 awk '
  # A whole identifier, or several in a row as in a path.
  function has(word) { return match(code, "(^|[^A-Za-z0-9_])(" word ")([^A-Za-z0-9_]|$)") }
  function bad() {
    # The type that std, tokio and others start processes with, under whatever
    # name it is imported, and all of a module that has it. A type of ours
    # has to be called something else.
    if (has("Command|CommandExt|CommandBuilder|spawn_command|pre_exec")) return 1
    if (has("process::\\*|tokio::process|nix::spawn|spawn::posix_spawnp?")) return 1
    # libc and nix. Every one of these names is theirs alone.
    if (has("posix_spawnp?|vfork|forkpty|execl|execle|execlp|execv|execve|execvp|execvpe|execvP|fexecve|execveat|popen|ForkResult|NSTask")) return 1
    # These two are words. Not when they are called or imported.
    if (match(code, /(^|[^A-Za-z0-9_.])(fork|system)[ \t]*\(/) && code !~ /(^|[ \t])fn (fork|system)[ \t]*[(<]/) return 1
    if (code ~ /extern|libc|unistd/ && has("fork|system")) return 1
    if (has("(fork|system) as")) return 1
    return 0
  }
  BEGIN {
    count = split(ENVIRON["EXCEPTIONS"], lines, "\n")
    for (i = 1; i <= count; i++) allowed[lines[i]]++
  }
  FNR == 1 { tests = 0; gated = 0; block = 0; foreign = 0; seen[FILENAME] = 1
    # Compiled for tests only. Whoever names them has to say so, see below.
    skip = FILENAME ~ /(_tests|\/testing)\.rs$/
  }
  skip { next }
  # rustfmt puts the end of a block at the start of a line.
  tests { if ($0 == "}") tests = 0; next }
  {
    line = $0
    sub(/^[ \t]+/, "", line)
    sub(/[ \t]+$/, "", line)
    # Whether what comes next is for tests only. Other attributes may follow.
    if (line == "#[cfg(test)]") { gated = 1; next }
    if (gated && $0 ~ /^(pub(\([a-z]+\))? )?mod [a-z_]+ \{$/) { gated = 0; tests = 1; next }
    if (line ~ /(_tests|\/testing)\.rs"\]/ && !gated) {
      print FILENAME ":" FNR ": a test file compiled into the engine: " line
    }
    if (line ~ /^(pub(\([a-z]+\))? )?mod ([a-z_]+_tests|testing);/ && !gated) {
      print FILENAME ":" FNR ": a test file compiled into the engine: " line
    }
    if (line != "" && line !~ /^#\[/) gated = 0

    code = line
    # Comments, of both kinds.
    if (block) { if (!sub(/^.*\*\//, "", code)) next; block = 0 }
    sub(/\/\/.*$/, "", code)
    gsub(/\/\*[^*]*\*\//, "", code)
    if (sub(/\/\*.*$/, "", code)) block = 1
    # Inside `extern "C" { ... }` a declaration is the import.
    if (code ~ /extern[ \t]+"C"[ \t]*\{/) foreign = 1
    if (foreign && has("fork|system")) print FILENAME ":" FNR ": " line
    if (foreign && code ~ /^\}/) foreign = 0
    if (bad()) {
      key = FILENAME "|" line
      if (allowed[key] > 0) allowed[key]--
      else print FILENAME ":" FNR ": " line
    }
  }
  END {
    for (key in allowed) {
      file = key
      sub(/\|.*$/, "", file)
      if (allowed[key] > 0 && seen[file]) print "exception without its line: " key
    }
  }' /dev/null)

gate_fail_if_output "a process is started outside spawn.rs" "$found"

gate_done
