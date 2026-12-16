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

## The search index

- The index is a copy of some texts, taken apart into words, and a purge reaches
  it like the texts themselves: the words are gone from every file when the purge
  is finished. Making the index again cannot bring one back.
- Never indexed are API keys, terminal output, what is in files, the paths of
  ignored files, setup commands, comments on files, personas, the text about the
  user, and the assistant's conversation with everything its tools returned. The
  list is `crates/goober-search/src/catalog.rs`, and a text that is not on it
  fails the tests.
- What somebody searches for is turned into words before it gets to the database,
  and is in no log, no event and no error.
- A name that was replaced, or a file of a workspace that went to the Trash, is
  not found any more at once. Its words stay in the database file until the next
  purge of anything.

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

## Terminals

How the invariants hold for programs in terminals. The details are in
[PROTOCOL.md](PROTOCOL.md#terminals).

- **Starting (I3, I5).** It takes an `AppOrigin`. The program and its arguments
  are arguments of the user's login shell and never text that it reads.
- **Typing (I3).** Only the method `terminal.input` types. The code behind it is
  private to the terminal service, so no other part of the engine can call it:
  it does not compile, with or without an `AppOrigin`. The engine itself sends a
  program nothing but answers to questions about the terminal, which consist of
  numbers.
- **Looking.** Output goes to the stream connection that belongs to the control
  connection which asked for it. The token alone is not enough to get any.
- **The environment (I2).** A program starts with a fixed list of variables. The
  only secret in it is `GOOBER_HOOK_TOKEN`, which names one terminal and is worth
  nothing once its program has ended.
- **What is kept.** What a terminal shows, what is typed and what was started are
  in no log, no event and no database. The folder is in the database as text that
  a purge removes. Buffers that held a frame from the app are overwritten.
- **Escape sequences (I7).** The engine's own screen drops requests for the
  clipboard and the window, and what it draws for a new view holds none. Live
  output is passed on unchanged, so a view has to ignore them too.

## Known limits

These are gaps, stated plainly.

- **Start-up files.** A terminal runs the start-up files of the user's shell, as
  every terminal does. They can do anything the user can, and can add secrets to
  the environment of what runs there.
- **What is typed passes through memory.** Frames are overwritten, but the parser
  can leave a copy of a text that has escape sequences in it, and so can the
  system.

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
  configured in a repository still run during checkout.
- **Ad-hoc signing.** Local builds are not notarized.

## Reporting a vulnerability

Open a private security advisory on the project's repository once it is
published, or contact the maintainers privately. Please do not file public
issues for vulnerabilities.
