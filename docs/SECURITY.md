# Security

Goober runs agents and terminals on your machine, so its security model is
written down. These eight invariants hold for every part of the product. A
change that breaks one is a bug, whatever else it does.

## Invariants

### I1. Local socket only

The engine listens on a Unix domain socket and nothing else; there is no TCP
listener. Local authentication is the socket mode (0600) inside a 0700
directory, a peer user-id check, a per-start random token, and refusal of any
peer whose process descends from the engine.

### I2. No secrets in the wrong places

No secret appears in the database, logs, events, protocol responses, command
lines or child environments, with one named exception: a per-terminal hook
token that is report-only and dies with its terminal. No session text or hook
text appears in events. API keys are write-only through the protocol, held in
the macOS Keychain, and wrapped in types that redact themselves when printed.
Only the live data directory uses the Keychain service that holds your real
keys, `app.goober.secrets`. Any other data directory gets a service of its own,
in every build, and a development build refuses the live directory.

### I3. Text never becomes a command by itself

No code path turns text from agents, repository files, web pages, terminal
output or tickets into a command without a human-originated approval. This is
enforced by:

- the `AppOrigin` type, which only app connections can obtain and which the
  process-starting and terminal-input operations require;
- `goober-chat` having no dependency on `goober-pty` or `goober-agents`;
- chat agents having no tools;
- terminal output never producing input, and pasted escape characters being
  stripped;
- handoff briefs being passed as a command-line argument, never as keystrokes.

### I4. A hardened renderer

The renderer runs with context isolation and the sandbox on, Node integration
off, no engine socket, a narrow typed preload, schema-validated IPC with sender
checks, and a strict content security policy served from a custom `app://`
protocol. Packaged builds turn off the Electron fuses that allow running as
plain Node or attaching an inspector, and exit if started with a remote
debugging port.

### I5. Argument-vector spawning

Processes are started from an argument vector, never through string
interpolation. Login-environment starts use `$SHELL -l -i -c 'exec "$@"'` with
the arguments passed positionally. Git commands started by the engine run with
repository hooks and the filesystem monitor disabled. There is one exception, the
setup command of a workspace: see [Workspace isolation](#workspace-isolation).

### I6. Other tools' credentials are off limits

Goober never reads, copies or edits another tool's credential files, their
Keychain entries, or that tool's user settings files. Hook settings reach a
coding CLI only through a file passed on its command line. A repository check
fails the build if source or scripts mention those files.

### I7. Terminal escape sequences are restricted

Escape sequences that read or write the clipboard, or that alter window state,
are off by default.

### I8. The hook reporter is silent and powerless

`goober-hook` prints nothing, exits 0 within one second, reports status only,
and cannot approve or deny anything. Hook output can reach an agent's context,
and a decision object is how a permission hook decides, so the reporter never
emits either.

## Purging a project

Purging a project removes what it is called and where it is, not what was said
in its sessions.

## Chat and spending

- There is one function that sends a request to a provider. It holds every
  request against the user's limits, whatever it is for, and stores the most the
  request can cost before it leaves. `scripts/check-provider-calls.sh` fails when
  other code gets hold of a provider.
- Nothing is sent until the user has chosen both limits. Goober has no amount of
  its own, and sends nothing because it was started.
- Saying yes to a request above a limit, and changing a limit or a price, are for
  the user's own click. Nothing that acts for the user may be given them.
- The text of a conversation is in the database and, while a reply is being
  written, in the engine's memory. Pieces of a reply go only to subscribed
  connections of the app. Events, logs and errors have ids, codes and numbers.
- A provider's own words about an error are dropped, because they can quote the
  request. Its status and the time to wait are kept.
- The scripted providers for tests are behind a build feature, and
  `scripts/check-release-features.sh` fails when a release build has them.

## Workspace isolation

A project can have a git worktree of its own, with separate files and a separate
branch. That keeps the work of two projects apart.

- It is not a sandbox. Programs that run in a workspace run as you. They can
  reach your other files, the other workspaces and the main checkout.
- A worktree and its main checkout
  share this repository's git settings, hooks and stashes.
  What a program in one of them changes there counts for all.
- Goober never changes the files, the index, the branch or the git settings of
  your main checkout. Making a workspace adds a branch and git's record of the
  worktree to the repository, and nothing else.

### Git in a repository that came from somebody else

A repository can name programs for git to start. Goober starts git without hooks,
without the filesystem monitor, without any `GIT_` variable from outside, and
without a network protocol. It refuses a repository whose settings define hooks
(`hook.<name>.command`), one with submodules, and a partial clone that lacks
files. Every command has a time limit and a limit on its output.
`crates/goober-worktree/src/git.rs` has the whole list.

What stays open are filters. Git's clean and smudge filters
run on status as well as checkout,
and a repository's own settings can define them. Goober lets them run when it
fills a new worktree, because its files would be wrong otherwise. A repository
that you cloned brings no settings along; one that you copied or unpacked can.

### The setup command

The one exception to I5, worded exactly:
a workspace setup command is a string the user typed into the app, once per repository, and it runs through the user's shell (`$SHELL -l -i -c <string>`) in the new workspace. Only text entered by the user through the app qualifies; never anything from a repository, agent, terminal output or file. Goober does not read hook files, package scripts or any repository file to find setup steps.

- A command such as an install
  runs the repository's own scripts, from the branch that the workspace starts
  from.
- While it runs, the command is
  visible in the process list
  to every user of the Mac. Do not put secrets in it.
- What it prints can hold secrets too. It goes to a file that only you can read,
  `logs/workspace-setup/` in the data directory, at most 1 MiB, and to nothing
  else. The file is kept until the next attempt begins or the project is purged.
- Replacing or clearing the command, or the list of files to copy, deletes the
  old text for good. Removing the repository from Goober deletes both.
- It gets a few variables of the engine's environment, such as `HOME`, `PATH`
  and `SSH_AUTH_SOCK`, and what your own shell files set. Keys that Goober keeps
  are not among them.
- Cancelling ends it with every process of its group. A daemon that it started
  in a group of its own goes on, and so does a setup whose engine was killed.

### Copied files

Files such as `.env` are copied into a new worktree only when git ignores them
there too, so that the next commit cannot include them. Links are refused
anywhere in the path, nothing is replaced, and a copy can be read by nobody but
you. Goober's log and events have their number, never a name.

### What is deleted

No code of Goober deletes the folder of a workspace or a file that somebody may
have written, and no git command has a force flag. A check of the repository
enforces both.

- Removing a workspace
  moves the folder to the Trash. Until Goober can do that, there is no way to
  remove one from the app.
- When a workspace cannot be made, git removes the files it has just written, and
  Goober removes the branch, if it still is where it was made a moment ago, and
  the folder, if it is empty. Anything else stays, and the project says so.
- When the engine is killed in the middle of it, everything stays as it is. The
  next engine marks the workspace, and runs nothing in a folder that git did not
  finish.

The path of a workspace is looked at again before something is copied into it or
run there, and no link is followed. Git itself can only be given a path. A program
of yours that swaps folders at that very moment can make git write somewhere else.
Goober notices that afterwards, and does not go on.

## Known limits

These are gaps, stated plainly.

- **Same-user malware.** The local checks keep other users and the engine's own
  descendants out. They do not stop other malware running as you that does not
  descend from the engine: such a process can read your files directly anyway.
- **Descendant check.** A process that detaches and is re-parented is not
  caught by the descendant check.
- **Purge.** Purging text removes it from Goober's database. It cannot reach
  Time Machine or disk snapshots, or text already sent to a provider, and
  deleting a backup also removes the migration rollback it held. A recap or a
  note that was made from a message is a text of its own: purging the message
  lists it and does not delete it.
- **Spending and power cuts.** A crash of the engine never makes the day's total
  too low. A power cut can undo the last commits, and with them the record of a
  request that had just left.
- **Checkout filters.** Engine git commands disable hooks, but filters
  configured in a repository still run during checkout. See
  [Workspace isolation](#workspace-isolation).
- **Ad-hoc signing.** Local builds are not notarized.

## Reporting a vulnerability

Open a private security advisory on the project's repository once it is
published, or contact the maintainers privately. Please do not file public
issues for vulnerabilities.
