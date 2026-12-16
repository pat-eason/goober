# Engine protocol

How the app talks to `goober-engine`. The Rust crate `goober-protocol` is the
source of the types; `pnpm gen:protocol` writes the TypeScript ones into
`packages/protocol`, and CI fails if they are stale.

The version is 0.1. Both sides must speak exactly the same one.

## Finding the engine

Everything is in `run/` inside the data directory, which is mode 0700. The files
are mode 0600.

| File | What it is |
|---|---|
| `engine.sock` | The Unix socket. There is no TCP listener. |
| `token` | 64 hexadecimal digits (32 random bytes), new at every engine start. |
| `lock` | Held by the running engine with `flock`. Never deleted. |

An engine writes the token, then opens the socket, then prints one line of JSON
on stdout: `{"pid": ..., "socket": ...}`. `goober-engine --daemonize` starts an
engine in the background, waits for that line, prints it and exits 0. The
background engine logs to `logs/engine.log` in the data directory.

A second engine for the same data directory exits with code 75 and touches
nothing. Only the holder of the lock replaces files that a crashed engine left,
so the socket of a live engine is never removed.

macOS limits a socket path to 103 bytes. An engine whose data directory is too
long for that refuses to start and says so.

SIGTERM and SIGINT stop the engine: it stops accepting, gives running requests
three seconds, hangs up every terminal and kills after three seconds what is left
of them, removes the socket and the token, and exits 0.

## Frames

| Bytes | Meaning |
|---|---|
| 4 | Length of the payload, big-endian |
| 1 | Type |
| length | Payload |

| Type | Payload | Largest payload | Direction |
|---|---|---|---|
| `0x01` control | JSON | 4 MiB | both |
| `0x02` output | 4-byte big-endian number of a view, then terminal output | 256 KiB | engine to client |
| `0x03` credit | 4-byte big-endian number of a view, 4-byte big-endian byte count | 8 bytes | client to engine |

What a view is, is described in [Looking at a terminal](#looking-at-a-terminal).

A larger frame, an unknown type, or a type in the wrong place closes the
connection, without an answer. The length is checked before any memory is set
aside for the payload.

A frame from a client can hold an API key or a password that somebody types. The
engine overwrites every buffer that held one as soon as the frame was taken
apart.

## Connecting

A client opens two connections to the same socket. `control` carries requests,
answers and pushed messages. `stream` carries terminal output and credit.

The first frame on each is a `Hello`, a control frame of at most 4 KiB:

```json
{
  "protocol": { "major": 0, "minor": 1 },
  "client_kind": "app",
  "channel": "control",
  "token": "..."
}
```

The answer is `{"welcome": {...}}` with the engine's version, the services it has
(`capabilities`) and what the connection may do (`scopes`, reserved, always
`["all"]` for now). Or it is `{"error": {"code": ..., "message": ...}}`, and the
connection closes.

The engine checks in this order and stops at the first failure:

1. **The peer's user**, by `LOCAL_PEERCRED`. It must be the engine's own.
2. **The peer's process**, by `LOCAL_PEERPID`. It must not be the engine or
   descend from it. See below.
3. **Room.** At most 16 connections that have not authenticated and 64 in all.
4. **The frame.** It must arrive within five seconds of connecting.
5. **The peer's process again**, now that it has sent something.
6. **The token**, compared in constant time: `unauthorized`.
7. **The version**: `protocol_mismatch`.
8. **The client kind**: `client_kind_refused`. This socket serves `app` and
   nothing else. Anything that is not the app gets a socket of its own, with its
   own rules.
9. **The binding**, for `stream` only: `stream_not_bound`. See below.

Nothing is read from a peer that fails 1 to 3. A connection that fails 1 to 5 is
closed without a word; the engine's log has the reason. Until the token is right,
`unauthorized` is the only answer there is, whatever else is wrong.

A token is only good for one engine. After `unauthorized` or a lost connection,
read it again.

A client should try again, with a growing pause, when it cannot connect or is
closed without a word. macOS also answers "connection refused" when many
connections are waiting to be accepted, so that error does not prove that the
engine is gone. Starting an engine settles it: code 75 means one is running.

### The stream connection

A `stream` connection belongs to one `control` connection. A client opens
`control` first, calls `terminal.bind_stream` there, and puts the `binding` it
gets into the `Hello` of the other one:

```json
{
  "protocol": { "major": 0, "minor": 1 },
  "client_kind": "app",
  "channel": "stream",
  "token": "...",
  "binding": "..."
}
```

A binding is 32 random bytes and is compared in constant time. It is good for one
attempt, for 30 seconds, for the process that asked for it, and for as long as
its control connection is open. Asking again makes the one before it worthless.

- When the control connection ends, the engine closes the stream connection.
- When the stream connection ends, its views end. The control connection goes on
  and can open another.
- A control connection has one stream connection. Opening another closes the one
  before it.

So knowing the token is not enough to see what a terminal shows: output goes to
the stream connection of the control connection that asked for it.

### What the process check does and does not catch

Shells and coding agents run as the same user as the engine and can read the
token file. They are kept out because they descend from the engine: the check
walks from the peer up through its parents, and refuses if it meets the engine.

A pid is a weak name for a process, so anything uncertain is refused:

- A peer that has closed the connection or exited.
- A pid whose process started after the connection was accepted. The process that
  connected is gone, and somebody else has its pid.
- A chain of parents that two readings in a row do not agree on.
- A connection that a different process uses than the one that opened it. The
  kernel reports the last process that used the other end, and the engine looks
  again after the `Hello`.

A refused app just connects again.

It does not catch:

- **A process that was orphaned.** When a parent exits, launchd adopts its
  children, and nothing connects them to the engine any more. A program in a
  terminal can do that to itself on purpose, by starting a copy of itself in the
  background and exiting.
- **A process started by somebody else on request.** A program in a terminal can
  ask launchd, or any other running program, to start a process or to connect for
  it.
- **A pid that is reused within moments.** If the process that connected exits,
  and its pid goes to a new process, before the engine gets to accept the
  connection, the new process is old enough to pass. The connection must also
  still be held open by a third process that has not used it. Handing out all pids
  takes far longer than accepting does, but nothing rules it out.
- **Any other program of the same user.** It can read the token file, and it
  could read the database too.

So the check stops a program in a terminal that simply connects. It does not
contain one that is determined to get around it.

## Requests

```json
{ "id": 7, "method": "engine.ping", "params": {} }
```

is answered by one of

```json
{ "id": 7, "result": {} }
{ "id": 7, "error": { "code": "bad_params", "message": "..." } }
```

- `id` is the client's, a whole number from 0 to 2^53 - 1. Leaving out `params`
  is the same as `{}`.
- Requests on one connection start in the order they were sent. Answers come when
  they are ready, in any order.
- At most 64 requests of a connection run at once. Further ones wait unread.
- When a client disconnects, the requests it already sent still run to the end.
- A control frame that is not a request closes the connection.

Codes any method can return are `unknown_method`, `bad_params`,
`response_too_large` and `internal`. Services add their own. A message never
repeats what the client sent, because that can be a secret.

`goober-engine --print-protocol` lists every method and who may call it. Today
they are `engine.ping`, which does nothing, the two that follow the event log,
those of [the workspace](#the-workspace) and those of [terminals](#terminals).

Two requests that are on their way at once can be carried out in either order.
So wait for the answer before you send something that depends on it.

### Who may call a method

Every method takes an `AppOrigin`, and one that does not cannot be registered: it
does not compile. An `AppOrigin` can only be made by the connection module, for a
request on a connection that completed the handshake above.

## Following the event log

`events.subscribe` with `{"since_seq": N}` sends the client every event after
number N, and then each new one as it is committed, until the client leaves or
calls `events.unsubscribe`. 0 means from the start. So an app that remembers the
last number it has seen loses nothing while it is away. Numbers start at 1 and
have no gaps.

The answer is `{"seq": M}`, the last event there is at that moment. It comes
before the first event. The client has caught up when it has event M, which is at
once when M is N.

What the engine sends by itself has no `id`:

```json
{ "push": "event", "seq": 42, "ts": 1700000000000, "actor": "user",
  "kind": "session.created", "entity_type": "session", "entity_id": "...",
  "data": {} }
{ "push": "live", "kind": "...", "payload": {} }
{ "push": "resync_required" }
```

An event says what changed, by id. It holds no text that a person or an agent
wrote. A client that needs the text asks for it.

### What a client can rely on

- Each event of a subscription arrives once, in the order of `seq`, without a
  gap. Only committed events are sent, and a request made after receiving one
  sees at least what it describes.
- A live message is for something that is not in the log, such as a piece of an
  answer that is still being written. It goes to clients that are subscribed at
  that moment and is never repeated. It arrives after the events that were
  committed before it and before the later ones.
- **A client that is too slow is told once.** When more than 4,096 events that
  were committed after it subscribed are waiting for it, or more than 4,096 live
  messages or 4 MiB of them, it gets `resync_required` after what was already on
  its way. That ends the subscription. The client fetches the state again, which
  comes with a `seq`, and subscribes from there. Events from before it subscribed
  are not counted: it may take its time over history.
- A slow client delays nobody else, and no commit waits for a client.
- The same happens when an event does not fit in a frame. Fetching the state gets
  the client past it.

### Odd cases

| Case | Answer |
|---|---|
| `since_seq` is larger than the last event | `since_seq_ahead`. The client knows something this database does not, so it has to fetch the state again. |
| `since_seq` is negative, or not a whole number | `bad_params` |
| A second `events.subscribe` on one connection | `already_subscribed`. The first one goes on. |
| `events.unsubscribe` without a subscription | An ordinary answer, because `resync_required` may be on its way to the client. |
| `events.unsubscribe` | Its answer comes after the last event. |
| The client leaves in the middle of a replay | Nothing. It may come back and go on from the last event it got. |

A power cut can undo the last commits, though never a crash of the engine alone.
So a number is good for as long as the computer stays on. Do not save one for
longer without the state that belongs to it.

### How it works

There is no queue of events in memory. The log is the queue, and a subscription
is a place in it. The task that writes to a client's socket reads the next page
from there, at most 256 events or 256 KiB, each time the socket has taken the
last one. When there is nothing left it waits for a commit. Replay and live
delivery are the same loop, so there is no moment between them at which an event
could be lost or sent twice. Each page is a read transaction of its own that ends
before the page is sent, so a slow replay does not keep a purge from cleaning the
files.

## The workspace

The profile, agents, channels, projects, sessions and API keys. The parameters
and answers are the types in `workspace.ts`.

| Method | Parameters | Answers with |
|---|---|---|
| `profile.get` | | `Versioned<Profile>` |
| `profile.update` | `UpdateProfile` | `Versioned<Profile>` |
| `agent.create`, `agent.update` | `CreateAgent`, `UpdateAgent` | `Versioned<AgentDetails>` |
| `agent.get`, `agent.archive` | `ById` | `Versioned<AgentDetails>` |
| `agent.list` | `ListAll` | `Page<Agent>` |
| `channel.create`, `channel.set_agents` | `CreateChannel`, `SetChannelAgents` | `Versioned<ChatChannel>` |
| `channel.get` | `ById` | `Versioned<ChatChannel>` |
| `channel.list` | `ListAll` | `Page<ChatChannel>` |
| `project.create`, `project.rename` | `CreateProject`, `RenameProject` | `Versioned<Project>` |
| `project.get`, `project.close` | `ById` | `Versioned<Project>` |
| `project.list` | `ListProjects` | `Page<Project>` |
| `project.purge` | `ById` | `Versioned<ProjectPurge>` |
| `session.create`, `session.rename` | `CreateSession`, `RenameSession` | `Versioned<Session>` |
| `session.get`, `session.close`, `session.archive` | `ById` | `Versioned<Session>` |
| `session.list` | `ListSessions` | `Page<Session>` |
| `secrets.set` | `SetSecret` | `Empty` |
| `secrets.exists` | `SecretName` | `SecretExists` |

### State and events

Each answer has a `seq`, read in the same transaction as the rest of it. A client
that subscribes from there is told of every later change and of none that it has
already seen. An event names what changed in `entity_type` and `entity_id`. The
client asks for that one thing again with its `get` method.

Lists include what is archived or closed. They come in pages of at most 500
items, and `next` leads to the following page. Each page has a `seq` of its own.
Subscribe from the first one's. Then something can be both in a later page and
in an event, and asking for it again does no harm.

Asking for what is already so, such as closing a closed session, is not an error
and writes no event.

### Names and other text

- A handle is 2 to 32 of `a-z`, `0-9`, `-` and `_`, the first a letter. No two
  agents have the same one, also when one of them is archived. `goober` is taken.
- Names and titles lose the space around them. Line breaks, control characters
  and characters that hide or reorder text are refused. The joiners that some
  scripts and emoji need are allowed where those use them.
- The persona, the text about the user and what something is for are kept exactly
  as they came.
- A text that was purged is sent as `"purged"`. One that never was is null.

`LIMITS` in the generated constants has the longest texts and lists.

### Folders

`project.create` takes the path of a folder that exists and stores the one path
that macOS gives for it: without links, `..` and a slash at the end, and spelled
as it is on the drive. Two folders are compared by what they are and not only by
their names. Refused are:

- a folder that another project uses, one inside it and one around it. A closed
  project keeps its folder until it is purged;
- the place where Goober makes worktrees, and everything inside and around it;
- `/`, everything in `/System`, the home folder and everything around it, and
  the data directory with everything inside and around it.

The folder of a project can be moved later, and a drive can go away. The stored
path does not change then. Whoever starts something there has to look again.

### Purging a project

`project.purge` takes a closed project and deletes, for good, what says what it
is called and where it is: its names and purpose, the names, paths and branches
of its workspace and build worktrees, the folders its terminals and coding runs
worked in, the review comments on its files, and the titles of threads that a
review opened. That includes texts that have been replaced since.

What was written in its sessions stays, with their titles, and so do the
instructions that coding runs were given. Any of it can repeat the project's
name. `kept` says how much there is.

While `finished` is false the purge is not done: nothing shows the text any more,
but a file still holds some of it, and `blocked_by` says why. The engine keeps
trying. Ask again to learn whether it is done.

### API keys

A key is stored under the name of its provider. There is no method that gives one
back. `secrets.exists` only says whether there is one.

### Errors

| Code | When |
|---|---|
| `agent_not_found`, `channel_not_found`, `project_not_found`, `session_not_found` | There is none with this id, or it is not an id |
| `name_empty`, `name_characters`, `text_too_long` | The message says which field |
| `handle_invalid`, `handle_reserved`, `handle_taken` | `handle_taken` says so when the other agent is archived |
| `provider_unknown`, `model_invalid` | |
| `identifier_unknown` | Not one of `COLORS` or `ICONS` |
| `too_many_agents`, `agent_twice`, `agent_archived`, `agents_required`, `lead_not_in_agents` | About a list of agents |
| `channel_archived`, `project_closed`, `project_open` | It has to be in another state for this |
| `workspace_kind_unavailable` | This engine cannot make worktrees |
| `folder_not_absolute`, `folder_not_found`, `folder_not_a_folder`, `folder_link_loop`, `folder_not_readable`, `folder_characters`, `folder_path_too_long` | The path does not lead to a folder that can be used |
| `folder_in_workspace`, `folder_contains_workspace`, `folder_in_workspaces_root`, `folder_contains_workspaces_root`, `folder_reserved` | See [Folders](#folders) |
| `folder_changed` | The folder was replaced while the engine looked at it. Try again |
| `key_invalid` | A key is 1 to 4,096 printable ASCII characters without spaces |
| `keychain_denied`, `keychain`, `secret_store_failed` | The Keychain is locked, the user said no, or it failed |

## Terminals

Shells and other programs of the user. The types are in `terminal.ts`.

| Method | Parameters | Answers with |
|---|---|---|
| `terminal.bind_stream` | | `StreamBinding` |
| `terminal.spawn` | `SpawnTerminal` | `Versioned<Terminal>` |
| `terminal.get` | `ById` | `Versioned<Terminal>` |
| `terminal.list` | `ListTerminals` | `Page<Terminal>`, newest first |
| `terminal.attach` | `AttachTerminal` | `Attached` |
| `terminal.detach` | `DetachTerminal` | `Empty` |
| `terminal.input` | `TerminalInput` | `Empty`, once the program's terminal has taken it |
| `terminal.resize` | `ResizeTerminal` | `Empty` |
| `terminal.kill` | `ById` | `Versioned<Terminal>`, once the program has ended |
| `terminal.close` | `ById` | `Empty`, once the program has ended |

A terminal belongs to the engine. It goes on when the app quits, and the app
finds it in `terminal.list` when it comes back. It dies with the engine: one that
was running when the engine was killed is `lost` after the next start.

The events are `terminal.started`, `terminal.exited` (with `exit_code`, or the
name of the `signal`) and `terminal.lost`. `terminal.not_started` takes back a
`terminal.started` whose program could not be started. None of them says what was
started or where.

While the connection that last used a terminal is open, every other connection
gets `terminal_in_use` for everything but `get` and `list`.

### Starting a program

`argv` is the program and its arguments. It is started by the user's shell, as

```
$SHELL -l -i -c 'exec "$@"' goober <argv>
```

so the program is found where the user's own start-up files say, and nothing in
`argv` is read by the shell. Without `argv` it is the shell itself, as a login
shell. `SHELL` is the engine's, or else the one the system has on record. A shell
that does not understand `"$@"`, such as `fish` or `tcsh`, starts itself, but
other programs are started by `/bin/zsh` then.

The start-up files run in the terminal, where the user sees them. They can print,
ask and fail. When they leave, the terminal ends with their exit status. There is
no limit on their time, because they can be waiting for an answer;
`terminal.kill` ends them. A program that is not found is the shell's message and
status 127.

A program starts with these variables and no others. The shell's start-up files
can add more.

| Variable | |
|---|---|
| `HOME`, `USER`, `LOGNAME`, `SHELL` | The user's |
| `PATH` | The system's folders. The start-up files add the rest |
| `LANG`, `LC_ALL`, `LC_CTYPE` | The engine's. `LANG` is `en_US.UTF-8` when it has none of them |
| `TMPDIR`, `SSH_AUTH_SOCK`, `__CF_USER_TEXT_ENCODING` | The engine's, where it has them |
| `TERM`, `COLORTERM`, `TERM_PROGRAM`, `TERM_PROGRAM_VERSION` | `xterm-256color`, `truecolor`, `goober` and the engine's version |
| `GOOBER_TERMINAL_ID` | The terminal's id |
| `GOOBER_HOOK_SOCKET`, `GOOBER_HOOK_TOKEN` | Where hooks report to, and with what. The token is the only secret, belongs to this terminal and is worth nothing once the program has ended |
| Those in `env_allowlist` | The engine's. Names that sound like a secret are refused, and so are Goober's own and the loader's |

It starts in `cwd`, or else in the folder of `project_id`, or else in the home
folder. The folder is opened once and looked at. A terminal cannot start in a
workspace that is not `ready`, nor anywhere inside one, also when `cwd` names the
folder.

### Looking at a terminal

1. Choose a number for the view, larger than every one used before on this
   connection, and call `terminal.attach`. The client chooses it so that it knows
   the frames however early they come: they travel on the other connection and
   can overtake the answer.
2. The answer has the size, and `snapshot_bytes`. The first so many bytes of
   output for that view are the snapshot. They need no credit. Write them to an
   emulator of that size. They begin with a full reset.
3. What follows is live output, from exactly where the snapshot ends. It uses up
   credit. `credit` in the request is the first, and credit frames add to it.
   Grant more as the emulator finishes with what it has.
4. An output frame without output ends the view: the program has ended and the
   client has everything it printed. `terminal.detach` ends it without one.

Output is sent at once after a pause, and otherwise every 16 ms or 128 KiB.

Without credit the engine keeps up to 1 MiB for the view. Then it stops reading
the terminal, and the program waits in its next print. That is all a slow view
does. The engine, other terminals and other clients go on. Other views of the
same terminal wait with the program.

Credit adds up and cannot run over. Credit for a view that has ended, or that
does not exist yet, does nothing. So send the first in the request, and more only
for output that has come.

A client that does not read its stream connection at all gets `stream_stalled`
for a new view while four snapshots are waiting to be read.

### The last output

A program cannot finish leaving before everything it printed has been read. So
one that has ended stays `running` while a view without credit is far behind, or
while Ctrl-S has stopped the output. `screen.finishing` in `terminal.get` is true
then. Granting credit, detaching the view or Ctrl-Q lets it go, and its exit
status comes after its last output. `terminal.kill` waits for none of that.

A terminal whose program has ended can still be attached to, until
`terminal.close`.

### Ending a program

`terminal.kill` and `terminal.close` send SIGHUP to the program's process group
and SIGKILL after three seconds. When the program ends, what is left of its group
is killed and the system hangs up the group in the foreground. A job that a shell
put into a group of its own and that ignores the hangup lives on, as `nohup` is
meant to.

### Escape sequences

Programs also write sequences that ask the terminal something or want it to do
something. Exactly one side answers, and that is the engine's own screen, whether
or not anybody is looking.

| Sequence | The engine |
|---|---|
| Device attributes, status, cursor position, modes, colours, the size in cells | Answers. The answers hold nothing but numbers |
| Reading the clipboard (OSC 52), the window's title, its place, state and size in pixels, answerback, settings (DECRQSS), capabilities (XTGETTCAP) | Does not answer |
| Writing the clipboard, titles, window operations, notifications, the current folder, images, the bell | Does nothing |
| Links (OSC 8) | Keeps them with their text, whatever they point to |

The snapshot is drawn from that screen. It has the links in it and none of the
rest: no question, no clipboard, no title.

Live output is passed on as it is. So **a client must**:

- drop whatever its emulator sends in reply to a question. Otherwise the program
  gets two answers, or the answer to a question from long ago as if it was typed;
- leave the clipboard and the window alone;
- look at the scheme of a link before it opens it.

### Limits

`TERMINAL_LIMITS` in the generated constants. At most 400 terminals, those that
have ended and were not closed included, and 400 views for a connection.

### Errors

| Code | When |
|---|---|
| `terminal_not_found` | There is none with this id, or it was closed |
| `terminal_in_use` | Another connection uses it |
| `terminal_ended` | Nobody reads what is typed any more |
| `pty_unavailable` | The system has no terminal, descriptor, process or thread left |
| `too_many_terminals`, `too_many_views` | See above |
| `size_out_of_range` | |
| `arguments_too_long`, `argument_characters`, `program_invalid` | `argument_characters` is a zero byte. A program's name cannot be empty or start with a dash |
| `variable_refused`, `secret_in_environment`, `environment_too_large` | About `env_allowlist` |
| `project_not_found`, `project_closed` | |
| `workspace_not_ready` | The folder is in a workspace that cannot be used now |
| `folder_...` | As for [folders](#folders) of projects. `folder_changed`: the project's folder was moved, or there is a link in its place |
| `input_too_large`, `input_stalled` | `input_stalled`: the program has read nothing for five seconds. Part of the input may have arrived, and everything that was waiting behind it was dropped |
| `no_stream`, `stream_stalled` | There is no stream connection, or it is not being read |
| `view_number_used` | The number is not larger than every one before it |

## Connections and child processes

The engine starts shells, agents and git. None of them may get hold of the app's
connection, the listening socket or the database, which is what happens when a
process starts while one of their descriptors is not marked close-on-exec. macOS
cannot accept a connection and mark it in one step, so there is always a moment
when it is not.

The engine does not try to close that gap. `crates/goober-engine/src/spawn.rs`
starts every process with `posix_spawn` and `POSIX_SPAWN_CLOEXEC_DEFAULT`, which
makes the kernel close every descriptor in the new process that was not named for
it, marked or not, before the program runs. Only standard input, output and error
are named. So it does not matter what any other thread is opening at that moment:
a connection, the listener, the database and its log, a pipe, a file. Accepting
takes no lock and waits for no child.

A program in a terminal has to take the terminal by itself, or Ctrl-C, `/dev/tty`
and job control do not work, and macOS throws its last output away. `posix_spawn`
cannot ask for that. So for these the engine forks, the copy takes the terminal,
and then it turns into the program with that same call and the same flag. Until
then, for about a millisecond, the copy has what the engine has, and runs only
the engine's code. `goober-pty` opens terminals and looks after the programs on
them, and starts none.

There is one owner of each process. `spawn.rs` signals it and collects its exit
status, under one lock, so a signal never reaches a process id that was given
back. `goober-pty` only says when: it reads the last output first and then asks
for the status.

### File modes

A child inherits the file mode mask of the process that starts it, and macOS
cannot give it another one. So the engine keeps the mask it was started with,
which is the user's. What a shell, a setup command or git creates has the
permissions it would have outside Goober.

What the engine creates itself never relies on that mask. Each file is created
with mode 0600 and each directory with 0700, so there is no moment at which
anybody else could open one. SQLite gives its log files the mode of the database,
and the copy taken before a migration is made in a file that is private already.
The socket is the one thing that cannot be created with a mode. The engine makes
it at the very start, while it has one thread and no child, under a mask of 077,
and puts the user's mask back before it goes on.

### Environment and process group

A child starts with only the environment it is given, with default signal
handling, and as the leader of its own process group. `scripts/check-spawn-helper.sh`
fails when code starts a process in another way. Its few exceptions are listed in
it, each with the reason.
