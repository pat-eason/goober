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
protocol. It reaches nothing on the network, by any means. Packaged builds turn
off the Electron fuses that allow running as plain Node or attaching an
inspector, and exit if started with a remote debugging port.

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

## The app's window

How the Electron app keeps I4, and what it adds to I1 and I2.

**What a page can do.** `window.goober` has five functions: call a method of the
engine, follow the event log, get the port of a terminal, be told about the
connection, and let the user choose a folder. The main process checks every
message: it must come from the top frame of one of the app's own windows, from
the origin `app://goober`, and a method must be in the list generated from the
engine. Parameters must be plain JSON. Whether they fit the method is for the
engine to decide. A page never gets the socket, the token or a process id, and
of a failed connection it learns only the name of the case.

Nothing in a page reads the disk. The folder of a project is chosen in a dialog
of the system that the main process opens, right after a click or a key and one
at a time. The page gets the path that the user chose there and nothing else.
Whether a project can use that folder is for the engine to say.

An API key goes from its field into the request that stores it. The app keeps it
in no state, the field is replaced by an empty one before the request is sent,
and no method gives a key back. The app asks whether there is one only while a
screen that shows it is open.

What a terminal shows comes over a port, and the port is all that a page has of
a view. The number that the engine knows the view by is chosen in the main
process and stays there, and the methods that take one are refused to pages. So
no page can name a view of another.

**Where pages come from.** `app://goober/` serves a fixed list of files that is
read once, when the app starts. A request looks up a name in that list and never
reaches the file system, so no path leads out of it. Every answer carries the
content policy. The session lives in memory: no cache, service worker or storage
is left for a later version.

**Where pages can go.** Nowhere. Navigation, new windows, embedded pages and
saving files are refused, and so is every permission.

A link to an `https` address, without a name or password in it, opens in the
user's browser when the user has clicked it or pressed Enter on it. The preload
decides whether it was the user, out of the page's reach: an event that a script
made up does not count. The main process also wants to have seen a click or a key
in that window within five seconds, and each is good for one link. `window.open`
opens nothing.

**The network.** The app never uses it. Everything outside goes through the
engine. Five levels keep a page that was taken over from doing otherwise, because
each alone leaves something open:

| Level | Leaves open when it is the only one |
|---|---|
| `Content-Security-Policy` | WebRTC, looking up names |
| Requests are cancelled in the main process | WebRTC, WebTransport, looking up names, signing in with another site (FedCM) |
| `Connection-Allowlist: (response-origin)` | Nothing that we know of |
| Chromium resolves no name and no address (`--host-resolver-rules`) | WebRTC over UDP to a numeric address |
| WebRTC may use UDP only through a proxy, and there is none | All that is not WebRTC over UDP |

`app/e2e/leak.spec.ts` tries each way out against each level alone, with
listeners on the same machine, and against the app with all of them. It also
reads Chromium's own network log, which shows that the app looks up no name and
opens no connection from its start to its end. Two things look like levels and
are none: Chromium ignores the `webrtc` directive of the content policy, and it
has no switch that removes WebRTC.

What is left to a page that was taken over:

- It can put a link where the user is about to click, and the address can carry
  data.
- It is the app as far as the engine can tell. It can do all that the app can,
  and that includes typing into a terminal, whose programs can use the network.

**When the page crashes** it is loaded again, once. After a second crash within a
minute there is a plain page with a button instead. What the old page had open in
the engine is let go of.

**The engine.** A packaged app starts the engine it ships with. A development
build has to be told which one, in `GOOBER_ENGINE_BIN`, by absolute path. `PATH`
is never searched. The engine is given a short list of variables and not the
app's environment, so an API key that a shell exports does not get into the
engine or into what the engine starts. Before the app sends the token it checks
that the run directory and the token belong to the user and to nobody else.

**Development builds** refuse to work in the user's Library, where the live data
is. The app tells Chromium not to use the Keychain, in every build. Only the
engine opens it.

**Electron's own recommendations** are followed, with these remarks:

- The page has no remote content, so those about remote content hold by having
  none.
- The content policy allows inline styles, which xterm.js needs. Inline scripts
  and `eval` are not allowed.
- `shell.openExternal` gets addresses that come from content, which Electron
  warns about. That is what a link is. Its scheme and form are checked, and that
  the user has clicked.
- The fuses are set when the app is packaged, which no build does yet. A packaged
  app already refuses to start with a switch that opens it to a debugger.

## Purging a project

Purging a project removes what it is called and where it is, not what was said
in its sessions.

## Purging a channel

Purging a channel removes its name and purpose, not its projects or what was
said in them.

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
- A message is purged in one place and gone from every thread that began with it,
  because threads have no copies. A purge is refused while somebody is writing who
  is shown the text.
- What comes back from a thread is text that agents wrote. It is stored with
  Goober as its author and is shown to agents as a quotation, between fences that
  nothing inside can close, under a header that says so. The header is a fixed
  text with numbers and names in it; no model writes it. The text mentions nobody,
  starts no reply and is never read as a command.
- Only what the user confirmed comes back. A draft is stored nowhere. The user
  sees what it can cost first, and it is not sent if it can cost more by then.
- Ending a thread is for the user's own click. Nothing that acts for the user may
  be given `thread.merge.*`, because it would put text that agents wrote into
  another conversation.
- A recap or a note is a text of its own and can repeat what is deleted later. The
  engine finds all of them by where they came from, through any number of steps
  and sessions. It tells the user, and deletes them too if the user says so.
- The main line of a session and its threads can be answered at the same time. The
  limit of the day is for all of them together, and the other limit is for each
  burst.
- A parked thread takes nothing new, and opening it again sends nothing.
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
- It runs in your login shell with the same few variables that a terminal starts
  with, among them `SSH_AUTH_SOCK`, and with what your own shell files set. Keys
  that Goober keeps are not among them.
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
- When the engine is asked to stop, it stops git, which takes away what it has
  made, and starts no setup any more.
- When the engine is killed in the middle of it, everything stays as it is. The
  next engine marks the workspace, and runs nothing in a folder that git did not
  finish.

The folder of a workspace is opened again before something is copied into it or
run there, and no link is followed. What is copied or run goes into the folder
that was opened, whatever its path leads to by then. Git itself can only be given
a path. A program of yours that swaps folders at that very moment can make git
write somewhere else. Goober notices that afterwards, and does not go on.

## Reading files

A repository can come from anybody, and an agent can be at work in a workspace
while you look at it. So showing its files follows these rules:

- **Nothing outside of the workspace is read.** The app names a workspace and a
  path in it. A path with `..`, an empty part or a slash at the start is refused.
  The engine goes from the open folder of the workspace to the file one name at a
  time, and follows no link, wherever it leads. What is read is the file that was
  opened, so it does not matter who swaps what in between. A workspace whose
  folder was moved or replaced is not read at all.
- **What git keeps is not shown.** `.git` is refused and not listed, at any depth,
  in any spelling that the drive takes for the same name.
- **Only files are read.** A pipe, a socket or a device is not even opened, as far
  as can be told before, because opening one can already do something.
- **Nothing is run and nothing is changed.** Looking at a file starts no program,
  no git and no filter, and reads no setting of the repository. A check of this
  repository fails when the code for it writes, renames, deletes or starts
  anything.
- **Everything has a limit.** At most 2 MiB and 50,000 lines of a file, 5,000
  entries of a folder, and 10 seconds for a drive that does not answer. A file
  that iCloud keeps online is not fetched.
- **Nobody else learns of it.** Text, names and paths go to the connection that
  asked. They are in no log, no event and no database, and no agent gets them.
- **Secrets.** Files such as `.env`, private keys and `.npmrc` are your own, so
  you can open them. They are marked, going by their names, so that the app asks
  first. A secret in a file with an ordinary name has no mark.
- **Characters that hide.** A text can hold characters that nobody sees, or that
  make it read in another order than a program does. There is one list of them,
  in `crates/goober-text`, and the app writes them out as `<U+202E>`.
- **Watching.** Only a workspace that is on screen is watched, and two at most.
  The app is told that something changed and not what.

What stays open:

- A hard link looks like any other file, and package managers such as pnpm use
  them. One that leads to a file outside of the workspace is read. Whoever made
  it could read that file before.
- A folder in which another drive is mounted is a part of the workspace.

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
  lists it, and deletes it only when you say so.
- **A channel is purged at its end.** The name and purpose of a channel that is
  in use cannot be purged, nor only what they were before: it has to be archived
  first, without an open project in it, and cannot be restored afterwards.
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
