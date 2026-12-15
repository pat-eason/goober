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
three seconds, removes the socket and the token, and exits 0.

## Frames

| Bytes | Meaning |
|---|---|
| 4 | Length of the payload, big-endian |
| 1 | Type |
| length | Payload |

| Type | Payload | Largest payload | Direction |
|---|---|---|---|
| `0x01` control | JSON | 4 MiB | both |
| `0x02` output | 4-byte big-endian terminal id, then terminal output | 256 KiB | engine to client |
| `0x03` credit | 4-byte big-endian terminal id, 4-byte big-endian byte count | 8 bytes | client to engine |

A larger frame, an unknown type, or a type in the wrong place closes the
connection, without an answer. The length is checked before any memory is set
aside for the payload.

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

Nothing is read from a peer that fails 1 to 3. A connection that fails 1 to 5 is
closed without a word; the engine's log has the reason. Until the token is right,
`unauthorized` is the only answer there is, whatever else is wrong.

A token is only good for one engine. After `unauthorized` or a lost connection,
read it again.

A client should try again, with a growing pause, when it cannot connect or is
closed without a word. macOS also answers "connection refused" when many
connections are waiting to be accepted, so that error does not prove that the
engine is gone. Starting an engine settles it: code 75 means one is running.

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
they are `engine.ping`, which does nothing, and the two that follow the event
log.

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

## Terminal output

No terminal service exists yet. The engine checks credit frames and ignores them.

Output flows on credit. The client says how many more bytes of a terminal it will
take, and the engine stops reading that terminal when the credit is used up.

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

`goober-pty` starts programs in terminals with a library of its own, which closes
every descriptor above 2 in the child before the program runs. No service uses it
yet.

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
