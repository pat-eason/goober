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
there is one, `engine.ping`, which does nothing.

### Who may call a method

Every method takes an `AppOrigin`, and one that does not cannot be registered: it
does not compile. An `AppOrigin` can only be made by the connection module, for a
request on a connection that completed the handshake above.

## Subscriptions

These messages have their types, and no service sends them yet.

A client subscribes with a topic and `since_seq`, the last sequence number it has
seen. The engine replays the events after it, then sends new ones as they happen,
so a restart of the app loses nothing. Pushed messages have no `id`:

| `push` | Meaning |
|---|---|
| `event` | An entry of the event log, with its `seq` |
| `live` | Something that is not in the event log and is not replayed |
| `resync_required` | The client read too slowly and messages were dropped. Fetch the state again and subscribe from there. |

## Terminal output

No terminal service exists yet. The engine checks credit frames and ignores them.

Output flows on credit. The client says how many more bytes of a terminal it will
take, and the engine stops reading that terminal when the credit is used up.
