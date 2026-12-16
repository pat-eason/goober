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
repository hooks and the filesystem monitor disabled.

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

## Settings

- Text that the assistant reads can tell it to change a setting. What it may
  change without a click is a written list of things that concern how Goober looks
  and sounds. A new setting is not on it unless somebody puts it there and changes
  the test that has the list too. Everything else needs a card or cannot be
  changed by a tool at all.
- The engine checks this in the transaction of the change, with the one who asks,
  whatever was checked before. For one message of the user at most three changes
  are made at once, an undo does not make room for more, and one click takes back
  all of them.
- The assistant cannot choose a palette in which something cannot be read.
- What it may do, its shortcuts, whether other tools can connect, where workspaces
  are, the spending limits and the sites that a link opens without a question are
  for the user only. `settings.set` writes none of them. No setting holds a key.
- Values from the database are checked like those from a request. A colour is
  three numbers and a name is one of a list, so neither can carry anything into a
  style sheet.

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
- **Channels cannot be purged.** There is no method yet that deletes the name and
  purpose of a channel, or what they were before.
- **Spending and power cuts.** A crash of the engine never makes the day's total
  too low. A power cut can undo the last commits, and with them the record of a
  request that had just left.
- **Checkout filters.** Engine git commands disable hooks, but filters
  configured in a repository still run during checkout.
- **Ad-hoc signing.** Local builds are not notarized.

## Reporting a vulnerability

Open a private security advisory on the project's repository once it is
published, or contact the maintainers privately. Please do not file public
issues for vulnerabilities.
