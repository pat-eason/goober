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
| `hook.sock` | Where `goober-hook` reports to. See [What reports are](#what-reports-are). |
| `hooks/` | The settings file of each [coding run](#coding-runs) whose program runs. |
| `token` | 64 hexadecimal digits (32 random bytes), new at every engine start. |
| `lock` | Held by the running engine with `flock`. Never deleted. |

An engine writes the token, then opens the socket, then prints one line of JSON
on stdout: `{"pid": ..., "socket": ...}`. `goober-engine --daemonize` starts an
engine in the background, waits for that line, prints it and exits 0. The
background engine logs to `logs/engine.log` in the data directory.

`goober-engine --print-data-dir` prints the data directory that an engine would
use and exits 0. It creates and opens nothing. A release build without
`GOOBER_DATA_DIR` prints the user's own. A development build refuses that, as it
does when it starts.

A second engine for the same data directory exits with code 75 and touches
nothing. Only the holder of the lock replaces files that a crashed engine left,
so the socket of a live engine is never removed.

macOS limits a socket path to 103 bytes. An engine whose data directory is too
long for that refuses to start and says so.

SIGTERM and SIGINT stop the engine: it stops accepting, gives running requests
three seconds, hangs up every terminal and kills after three seconds what is left
of them, removes the socket and the token, and exits 0. A setup command is hung up
as well, and git is stopped while it makes a worktree. Those have ten seconds.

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
its control connection is open. Once the client has closed that one, a binding is
refused, also when the engine has not got to clearing up yet. (A process that the
client is just starting can have a copy of the descriptor, and the connection is
open for as long as that. A stream connection that gets in then ends with it.)
Asking again makes the one before it worthless.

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
those of [the workspace](#the-workspace), of
[repositories and worktrees](#repositories-and-worktrees), of
[the settings](#the-settings), of [the chat](#the-chat), of
[terminals](#terminals) and for [searching](#searching).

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
| `profile.purge_about` | | `Versioned<TextPurge>` |
| `agent.get`, `agent.archive`, `agent.restore` | `ById` | `Versioned<AgentDetails>` |
| `agent.set_plan_documents` | `SetAgentPlanDocuments` | `Versioned<AgentDetails>` |
| `agent.purge_persona` | `ById` | `Versioned<TextPurge>` |
| `agent.list` | `ListAll` | `Page<Agent>` |
| `channel.create`, `channel.set_agents` | `CreateChannel`, `SetChannelAgents` | `Versioned<ChatChannel>` |
| `channel.update`, `channel.set_look` | `UpdateChannel`, `SetLook` | `Versioned<ChatChannel>` |
| `channel.get`, `channel.archive`, `channel.restore` | `ById` | `Versioned<ChatChannel>` |
| `channel.purge` | `ById` | `Versioned<ChannelPurge>` |
| `channel.list` | `ListChannels` | `Page<ChatChannel>` |
| `project.create`, `project.rename` | `CreateProject`, `RenameProject` | `Versioned<Project>` |
| `project.update`, `project.set_look`, `project.move` | `UpdateProject`, `SetLook`, `MoveProject` | `Versioned<Project>` |
| `project.set_agents` | `SetProjectAgents` | `Versioned<Project>` |
| `project.get`, `project.close`, `project.reopen` | `ById` | `Versioned<Project>` |
| `project.list` | `ListProjects` | `Page<Project>` |
| `project.purge` | `ById` | `Versioned<ProjectPurge>` |
| `session.create`, `session.rename` | `CreateSession`, `RenameSession` | `Versioned<Session>` |
| `session.get`, `session.close`, `session.archive`, `session.reopen` | `ById` | `Versioned<Session>` |
| `session.list` | `ListSessions` | `Page<Session>` |
| `session.recent` | `ListRecent` | `Versioned<RecentSession[]>` |
| `session.add_agent` | `AddSessionAgent` | `Versioned<SessionAgentAdded>` |
| `secrets.set` | `SetSecret` | `Empty` |
| `secrets.exists` | `SecretName` | `SecretExists` |
| `secrets.delete` | `SecretName` | `SecretDeleted` |

### State and events

Each answer has a `seq`, read in the same transaction as the rest of it. A client
that subscribes from there is told of every later change and of none that it has
already seen. An event names what changed in `entity_type` and `entity_id`. The
client asks for that one thing again with its `get` method.

Lists include what is archived or closed, except for archived channels: see
[Channels](#channels-and-where-projects-are). They come in pages of at most 500
items, and `next` leads to the following page. Each page has a `seq` of its own.
Subscribe from the first one's. Then something can be both in a later page and
in an event, and asking for it again does no harm.

Asking for what is already so, such as closing a closed session, is not an error
and writes no event.

`session.recent` is the list of sessions to go on with: at most 20 open ones, of
open projects in channels that are not archived, and first the one where
something was said last. The events of a session don't say when that changes, and
those about its messages do.

A session without a title is known by its `first_words`: how the user began the
main line, on one line and at most 60 characters long, and without the agents that
are mentioned before anything else. They are read from the
message each time and stored nowhere else, so they are gone when it is deleted
for good, and what is left of the conversation begins with something else. They
change with `message.queued` and `message.purged`, which say in which session.
They can have characters in them that nobody can see, which a title can't.

They are something that was said, and whoever may read titles may not read that.
So only the app gets them, from the methods that begin with `session.` and from
[the search](#what-comes-back): inside the engine it takes an `AppOrigin`, which
no tool has. For everybody else, and in every other answer, they are null.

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

### Channels, and where projects are

`channel.archive` takes a channel and its projects out of `channel.list` and
`project.list`, and does nothing else. Sessions, workspaces and files stay, what
runs goes on, and each of them can still be asked for by its id. Both lists have
them with `with_archived`, and `project.list` with the channel's own
`channel_id`. `session.list` leaves nothing out.

A project can be moved out of an archived channel but not into one, and none can
be created there. If its channel is archived later, it is hidden with it.

`project.move` changes nothing but the channel. Sessions keep their agents. One
that is created later without `agents` gets those of the new channel, after them
the project's own, and the new channel's lead agent.

`project.move` and `project.set_look` work on a closed project too, because one
whose folder is gone can never be opened again. `project.rename`,
`project.update` and `project.set_agents` answer `project_closed`.

An event about a change says what was there before: `previous_channel_id`,
`previous_color`, `previous_icon`, and the ids of replaced texts.

### Agents of one project

`project.set_agents` replaces the agents that are in one project beside those of
its channel, and `agents` of a `Project` has them in the order given. A session
that is created without `agents` gets the channel's and then the project's own,
each once and at most 16 in all. The lead agent is the channel's. With none of them
there it is refused with `agents_required`. With `agents: []` nobody takes part, which
is enough to work there with a coding tool. A message in it gets `nobody_to_answer`
until somebody has joined with `session.add_agent`.

They belong to the project. They go with it into another channel, and closing,
reopening and purging it leave them as they are. An agent that is archived keeps
its place in the list, is in no new session, and is back once it is restored. An
agent can be in the channel and in this list as well. Sessions that exist keep
the agents they have.

### Adding an agent to a session

`session.add_agent` adds one agent to an open session, after those it has. The
types are in `chat.ts`. It asks the agent nothing. The next time the agent is
asked, in the main line or in a thread, it is shown everything that was said
there so far, like the others.

`provider_changed` in the answer is not null when that sends the session to a
provider that has had none of it yet: replies, recaps and drafts all count. It
names the agent's `provider` and those that came `before`. The app says so before
the agent is asked. It is null when nothing of the session has gone to any
provider yet. The composer's notice of who is asked through another provider
stays as it is, for each line.

It is refused with `agent_in_session`, `agent_archived`, `too_many_agents` (16
in all), `session_closed`, and `session_busy` while agents answer anywhere in the
session, because one of them could ask the new agent before the user was told.
The assistant's own conversation is no session here. Only the app's own
connection can call it.

| Event | When |
|---|---|
| `session.agent_added` | `data` has the `agent_id`, the `project_id`, and whether the provider is new to the session in `provider_changed` |

### Ways back

`agent.restore`, `channel.restore`, `session.reopen` and `project.reopen` undo
`archive` and `close`.

- A session can be reopened whether it was closed or archived, as long as its
  project is open. It keeps its agents.
- A project can be reopened until it is purged. Its folder has to be where it
  was, and is looked at as for a new project: it is refused when it is gone, when
  a link is in its place, and when it now lies inside or around another
  project's. The sessions of the project stay as they are.

### Purging the persona of an agent and the text about the user

`agent.purge_persona` and `profile.purge_about` delete such a text for good, with
every earlier version of it. The agent stays and works without a persona until it
gets another. Nothing else in the profile is touched.

A session refers to the text about the user that it started with and has no copy
of it. So every session loses the text that was purged, and goes on without it.
What was sent to a provider before is out of reach.

`finished` means the same as it does for a project.

### Purging a project

`project.purge` takes a closed project and deletes, for good, what says what it
is called and where it is: its names and purpose, the names, paths and branches
of its workspace and build worktrees, the folders its terminals and coding runs
worked in, the names of its terminals, the paths of files that had a tab, the
review comments on its files, and the titles of threads that a review opened. Its
list of tasks goes too, with every version and suggestion, and so do its decisions and
the messages that told agents of them, and its [plan documents](#plan-documents) with
every version and every change that waited. That includes texts that have been replaced
since. A setup that still runs in its worktree is ended
first, and the log of it deleted.

What was written in its sessions stays, with their titles, and so do the
instructions that coding runs were given. Any of it can repeat the project's
name. `kept` says how much there is.

While `finished` is false the purge is not done: nothing shows the text any more,
but a file still holds some of it, and `blocked_by` says why. The engine keeps
trying. Ask again to learn whether it is done.

| `blocked_by` | What is in the way |
|---|---|
| `database_in_use` | Another program is reading the database |
| `search_index_not_clean` | Words are still being taken out of the search index. That goes on by itself, also after a start |
| `backup_not_deleted` | The copy from before the last migration cannot be deleted |
| `database_write_failed` | Writing failed, for example on a full disk |

The answer comes when the purge is done or stuck, and after about ten seconds in
any case. Other requests go on meanwhile.

### Purging a channel

`channel.purge` deletes the name and the purpose of a channel for good, with
every earlier version of both. The channel has to be archived, and no open
project may be in it: close it or move it first. Closed projects may stay.

This is the end of the channel. It remains in `channel.list` with
`with_archived`, with `"purged"` for its name, because projects can be in it.
`channel.restore` and `channel.update` answer `channel_purged`. A project can
still be moved out of it.

Everything in its projects stays, and any of it can repeat the channel's name.
`kept` counts, for the projects that are in it now, those that still have a name
and what was written in their sessions. `finished` means the same as it does for
a project.

### API keys

A key is stored under the name of its provider. There is no method that gives one
back. `secrets.exists` only says whether there is one. The key of a LiteLLM proxy
belongs to an address and not to a provider, so these three refuse it with
`key_has_an_address`: see [LiteLLM](#litellm).

### Errors

| Code | When |
|---|---|
| `agent_not_found`, `channel_not_found`, `project_not_found`, `session_not_found` | There is none with this id, or it is not an id |
| `name_empty`, `name_characters`, `text_too_long` | The message says which field |
| `handle_invalid`, `handle_reserved`, `handle_taken` | `handle_taken` says so when the other agent is archived |
| `provider_unknown`, `model_invalid` | |
| `identifier_unknown` | Not one of `COLORS` or `ICONS` |
| `coding_tool_unknown` | Not one of `CodingTool` |
| `too_many_agents`, `agent_twice`, `agent_archived`, `agents_required`, `lead_not_in_agents` | About a list of agents |
| `agent_in_session` | `session.add_agent`: the agent takes part already |
| `channel_archived`, `channel_not_archived`, `project_closed`, `project_open` | It has to be in another state for this |
| `channel_in_use` | It cannot be purged while an open project is in it |
| `channel_purged` | It cannot be restored or get a name any more |
| `project_purged`, `workspace_forgotten` | It cannot be reopened, because nobody knows its folder any more |
| `workspace_kind_unavailable` | This engine cannot make worktrees |
| `folder_not_absolute`, `folder_not_found`, `folder_not_a_folder`, `folder_link_loop`, `folder_not_readable`, `folder_characters`, `folder_path_too_long` | The path does not lead to a folder that can be used |
| `folder_in_workspace`, `folder_contains_workspace`, `folder_in_workspaces_root`, `folder_contains_workspaces_root`, `folder_reserved` | See [Folders](#folders) |
| `folder_changed` | The folder was replaced while the engine looked at it, or a link is where the folder of a closed project was |
| `key_invalid` | A key is 1 to 4,096 printable ASCII characters without spaces |
| `keychain_denied`, `keychain`, `secret_store_failed` | The Keychain is locked, the user said no, or it failed |

## Repositories and worktrees

Where the worktree of a project comes from. `project.create` makes it, with
`workspace.kind` `worktree`. The types are in `project_workspace.ts`. The `id` in
`workspace.*` is that of the workspace, not of its project.

| Method | Parameters | Answers with |
|---|---|---|
| `repository.add`, `repository.update` | `AddRepository`, `UpdateRepository` | `Versioned<RepositoryDetails>` |
| `repository.get` | `ById` | `Versioned<RepositoryDetails>` |
| `repository.list` | `ListAll` | `Page<Repository>` |
| `repository.refs` | `ById` | `RepositoryRefs` |
| `repository.fetch` | `FetchRepository` | `RepositoryFetched` |
| `repository.find_pull_request` | `FindPullRequest` | `PullRequestFound` |
| `repository.set_setup` | `SetSetup` | `Versioned<SetupSaved>` |
| `repository.check_copy_files` | `CheckCopyFiles` | `CopyFilesChecked` |
| `repository.remove` | `ById` | `Versioned<TextPurge>` |
| `workspace.setup_log` | `GetSetupLog` | `SetupLog` |
| `workspace.setup_cancel` | `ById` | `Empty` |
| `workspace.setup_retry` | `RetrySetup` | `Empty` |
| `workspace.check` | `CheckWorkspaces` | `WorkspacesChecked` |
| `workspace.root`, `workspace.set_root` | `SetWorkspacesRoot` | `WorkspacesRoot` |

### Repositories

`repository.add` takes the top folder of a checkout. A linked worktree stands for
its repository, so adding one by two of its checkouts gives `repository_exists`.
Nothing in the checkout is changed, then or later.

`repository.remove` takes it out of the list and deletes its name, its paths, its
setup command and its copy list for good. `finished` means the same as when
[a project is purged](#purging-a-project). It is refused while an open project
uses the repository, and while one of its workspaces is in the Trash. Workspaces
that are left keep their files, and name a repository with `removed` set.

### What a worktree starts from

`base_ref` is the name of a branch or tag, short or in full, or the id of a
commit. A branch goes before a branch of a remote, and that before a tag. Left
out, it is the repository's `default_base_ref`, and without one the branch that
is checked out. Expressions such as `main~1` are refused.

The worktree goes to `<root>/<repository>/<project>` on the new branch
`goober/<project>`, or the one that `branch` names. Branches below
`goober/rescued/` are made when a workspace with commits on no branch goes. Folders get the letters,
digits, `-` and `_` of a name, in lower case.

With `existing_branch` there is no new branch. It is the name of a branch or of a
branch of a remote, short or in full, and `base_ref` and `branch` have to be left
out. A branch goes before a branch of a remote. For the second kind, git makes a
branch with the same name that follows it. Nothing is fetched. `workspace.changes`
since the base then begins where the branch left the one that work here usually
starts from. Goober never deletes a branch that was there before.

In `RepositoryRefs`, `checked_out` says which branches have a worktree and in
which folder. Those can't be opened, because git lets one worktree have a branch.
`remotes` has the names of the remotes, which can have a slash in them, to tell
what a branch of one would be called here. The one that the current branch follows
comes first, and then `origin`. When two have a branch of the same name, a client
should offer the one of the first. `fetched_at` is when something was fetched the
last time, by whoever it was. It is null when nobody can say, and after a fetch
that failed. `hosts` has the servers that a fetch would ask, each once and without
anything else of their addresses.

### Fetching

`repository.fetch` gets what is new from the remotes of a repository, with the
user's own sign-in there. It uses the network, so call it only when the user has
clicked something that says so and names the `hosts` of `repository.refs`. They go
along with the call, and a remote that is at another one by then isn't asked. It
answers when it is done, which can take minutes. Then ask for `repository.refs`
again. No branch of the user's changes, no file, and no branch of a remote is
deleted. The rules are in [SECURITY.md](SECURITY.md#fetching). Once something came,
the event `repository.fetched` says when that was.

With `pull_request`, the link of one, only the remote is asked that the link is
about, and with `hosts` only when it is at one of these. `branch` in the answer is then the branch that the
pull request is from, by its full name. One from another repository, or one whose
branch can't be told from others at the same commit, gets the name
`refs/remotes/<remote>/pull/<number>`. Nothing is fetched from the link itself.
`repository.find_pull_request` says before that which repository in the list has a
remote where the link leads and what `host` that is, and uses no network. Both know the links that GitHub
has: `https://<host>/<owner>/<name>/pull/<number>`, and anything after that.

`remotes` has at most one entry for each remote. The `code` of an entry says why
nothing came from it:

| Code | Meaning |
|---|---|
| `fetch_unreachable` | There is no way to it at the moment |
| `fetch_no_access` | It did not let git in, or git or ssh would have asked something |
| `fetch_protocol` | It is reached by something else than https or ssh, or programs could read its address in different ways |
| `fetch_left_out` | There are more than ten remotes |
| `fetch_changed` | Its host is none of `hosts` |
| `fetch_linked` | In git's folder there is a link where a fetch writes |
| `fetch_own_settings` | The settings were changed while another remote was asked |
| `fetch_failed`, `git_timed_out`, `disk_full` | |

When no remote was asked, the call itself fails:

| Code | Meaning |
|---|---|
| `fetch_own_settings` | The repository has settings of its own about reaching a remote, or its remotes write to other branches than those of remotes |
| `fetch_no_remote` | There is none |
| `fetch_running` | Somebody has asked for it already |

With `pull_request` the call fails with any of the codes above, or with one of these:

| Code | Meaning |
|---|---|
| `link_not_pull_request` | It is another link, or none |
| `pull_request_elsewhere` | No remote of this repository is where the link leads |
| `pull_request_not_found` | The remote has none with this number, or doesn't say so |

### From `creating` to `ready`

`project.create` answers when git is done. The state is then `ready`, or
`setup_running` while the files of the copy list are copied and the setup command
runs. `setup: "skip"` leaves out the command and not the files. These events say
how it goes on; each has the workspace as its entity:

| Event | State | `data` |
|---|---|---|
| `workspace.setup_started` | `setup_running` | |
| `workspace.ready` | `ready` | `copied`, the number of files |
| `workspace.setup_failed` | `setup_failed` | `code`, `exit_code`, `file` |
| `workspace.create_failed` | `setup_failed` or `missing` | `code`, `directory_left`, `branch_left` |
| `workspace.missing` | `missing` | `was`, the state before |
| `workspace.returned` | the state before | |

When `project.create` fails, nothing is left of the project, its folder or its
branch. The one exception is `workspace.create_failed`: git could not finish, and
what it made cannot be removed safely. Then there is an answer without an error,
and the project stays so that the user can find the folder. It is the same when
something was said or done in the project by then: that stays, and the workspace is
`missing`. A session in which nobody has said or started anything goes with the
project, and a `session.taken_back` tells so. An engine that ends in the middle
leaves the same state for the next one, whatever there is in the project.

Such a workspace is `unmade` in its `SetupLog`. `failure` says why, and `text` has
what git printed, with `~` for the home folder. `workspace.recover` makes it with
the same start and branch, or with another `branch`. What git left behind with
something in it has to go to the Trash first.

After `setup_failed` the folder and the branch are there.
`workspace.setup_retry` tries again. `setup_command_id` is that of the command
that the user has in front of them, from `RepositoryDetails`, or null when they
were shown that there is none. It is another one after each change, also when the
words are the same again. If the repository has another one by now, the answer is
`item_stale` and nothing runs. Files that are there already stay as they are.
`workspace.setup_cancel` answers when everything has ended.

`failure.code` in a `SetupLog`, which is the `code` of the event:

| Code | Meaning |
|---|---|
| `setup_command_failed` | It ended with `exit_code`, or by a signal when that is null |
| `setup_cancelled`, `setup_timed_out` | The setting `workspaces.setup_minutes` has the time |
| `engine_stopped`, `engine_stopping` | The engine ended first |
| those of [worktrees](#errors-of-repositories-and-worktrees), such as `checkout_filter_failed` | The workspace is `unmade` |
| `workspace_missing`, `workspace_incomplete` | The folder is gone, or git did not finish it |
| `copy_not_ignored_in_workspace` | The branch has no rule that ignores the file, so a commit could include it |
| other `copy_` codes | As below. `file` is the number of the file in the list, from 1 |
| `setup_not_started`, `setup_log_not_written`, `setup_interrupted` | Trouble in the engine |

Read the log in parts: ask for `setup_log` from `next` until that is the same as
`size` and the setup has ended. When a new attempt begins, so does the log. It has
at most 1 MiB, the beginning and the end. Show it as text.

### Folders that go away

`workspace.check` looks whether the folders of workspaces are there, of both
kinds. The engine does the same when it starts. One that is gone makes the
workspace `missing`. When the same folder is back, the workspace is what it was.
Nobody looks in between, so ask before you tell the user that a folder is gone,
and after a drive was attached.

A folder that is back while git has lost its record of it stays `missing`.
[`workspace.recover`](#getting-a-workspace-back) makes it work again.

A terminal starts only in a workspace that is `ready`, and in no folder inside
one that is not. To go on without a setup that keeps failing, use
`workspace.setup_retry` with `setup: "skip"`. The message of
`workspace_not_ready` says that too.

### Removing a workspace

The types are in `project_workspace_removal.ts`. The `id` in `worktree.*` is that
of a separate build worktree.

| Method | Parameters | Answers with |
|---|---|---|
| `workspace.report`, `worktree.report` | `ById` | `WorkspaceReport` |
| `workspace.remove`, `worktree.remove` | `RemoveWorkspace` | `WorkspaceRemoval` |
| `workspace.recover` | `RecoverWorkspace` | `WorkspaceRecovery` |
| `workspace.restore_from_trash` | `ById` | `WorkspaceRecovery` |
| `workspace.forget` | `ById` | `WorkspaceForgotten` |
| `workspace.delete_merged_branch` | `ById` | `Empty` |

1. Ask for `workspace.report` and show all of it. A group with `checked: false`
   is one that could not be looked at, or not completely. Say with every report
   that [git can have missed something](SECURITY.md#removing-a-workspace). With
   `filters_off`, a file can be in `changed` that nobody has changed.
2. When the user agrees, send `workspace.remove` with the `seen` of that report.
   Never send one that the user has not seen.
3. Look at `outcome`:

| `outcome` | Meaning |
|---|---|
| `trashed` | The folder is in the Trash. The branch and the project stay |
| `workspace_has_work` | There was no `seen`, and there is something to show. Nothing was moved |
| `workspace_changed` | The `seen` was for another state. Nothing was moved. Show the new `report` |
| `unlinked` | The project uses a folder that Goober did not make. That is forgotten, and the project is closed |

The state is `removing` from when Goober looks at the folder for the last time
until it has gone. No terminal starts in it then, and no coding agent may. An
engine that starts finds out what became of those that are still `removing`.

Moving a folder can take a while in a large repository, because git looks at every
file before. The answer comes when it is over. It goes on when the client has
gone.

### Getting a workspace back

`workspace.recover` is for one that is `trashed` or `missing`:

| `outcome` | Meaning |
|---|---|
| `returned` | The folder was there, and worked |
| `reattached` | The folder was there, and git knows it again. Its files are as they were. `branch_moved`: the branch has other commits than when it went |
| `recreated` | There was no folder. A new one has the last commit of the branch, and lacks `recovered_lost`. With `setup`, wait for the setup as for a new project |
| `made` | It was `unmade`, and now it is there. Wait for the setup in the same way |

`workspace.restore_from_trash` puts the folder back first and then does the same.
It knows the place from when the folder went, and does not look for it elsewhere.
Use `workspace.recover` after the user has put a folder back by hand.

`workspace.forget` gives a workspace up and closes its project. Its files stay.
There is no way back, except making a new project.

`workspace.delete_merged_branch` is for after the folder is gone. It deletes the
branch if all its commits are in the branch or tag that it was made from. One that
was there before the workspace is refused with `workspace_not_ours`.

| Event | State | `data` |
|---|---|---|
| `workspace.removing` | `removing` | `was`, the state before |
| `workspace.kept` | the state before | `code`. It was not moved, or not recovered |
| `workspace.trashed` | `trashed` | `rescued`: a branch was made for commits on none. `place_known` |
| `workspace.recovering` | `creating` | A new folder is being made |
| `workspace.recovered` | the state before. For a new folder `ready`, or `creating` until its setup begins | `recreated` |
| `workspace.forgotten` | `forgotten` | |
| `workspace.branch_deleted` | | |

For a build worktree they begin with `worktree.`, and the entity is the
`build_worktree`.

### The folder for worktrees

`workspace.set_root` changes the setting `workspaces_root`, which `settings.set`
refuses, after a look at the folder. Null or nothing is the usual place again.
Worktrees that exist stay where they are. Earlier places are kept until
`settings.purge`.

### Errors of repositories and worktrees

| Code | When |
|---|---|
| `repository_not_found`, `workspace_not_found` | There is none with this id, or it was removed |
| `repository_exists`, `repository_in_use`, `repository_has_trashed_workspaces` | See [Repositories](#repositories) |
| `not_a_work_tree` | The folder is not the top of a checkout |
| `repository_unreadable`, `repository_too_large`, `repository_incomplete` | Git cannot read it, or its record of a workspace leads to another repository. It has more refs or files than Goober reads. A partial clone lacks files |
| `repository_has_config_hooks`, `submodules_unsupported` | Goober does not make worktrees of these |
| `repository_missing`, `repository_changed` | The main checkout is gone, or another repository is in its place |
| `repository_busy` | Another worktree is being made from it |
| `base_ref_invalid`, `base_ref_not_found`, `base_ref_detached` | `base_ref_detached`: there is no `base_ref`, and no branch is checked out |
| `branch_invalid`, `branch_exists`, `branch_blocked`, `branch_not_made` | `branch_blocked`: a branch with a similar name is in the way, such as `goober` for `goober/x` |
| `branch_not_found`, `branch_checked_out`, `branch_not_followed` | About `existing_branch`. `branch_checked_out`: another worktree has it. `branch_not_followed`: git can't tell which remote it is from. The one of a remote can also give `branch_exists` and `branch_blocked` |
| `workspace_name_invalid`, `path_exists` | No folder can be named after it, or there is one |
| `workspace_root_invalid`, `workspace_root_outside`, `workspace_root_unsafe`, `workspace_root_changed`, `workspace_root_not_writable`, `workspace_root_in_repository`, `workspace_root_in_project`, `workspace_folder_failed` | About the folder that worktrees are made in |
| `worktree_not_made`, `checkout_filter_failed`, `folder_changed`, `disk_full` | Git could not make the worktree. `checkout_filter_failed`: a filter for its files failed, or its program is missing, for example Git LFS |
| `git_missing`, `git_too_old`, `git_not_started`, `git_timed_out` | |
| `command_characters` | A setup command with characters that hide or reorder text |
| `copy_path_outside`, `copy_symlink`, `copy_not_regular`, `copy_not_found`, `copy_not_ignored`, `copy_too_large`, `copy_too_many`, `copy_twice`, `copy_failed` | The message says which entry by its number |
| `setup_running`, `setup_not_failed`, `setup_not_defined`, `workspace_is_folder`, `workspace_busy`, `project_closed` | Nothing can be tried again or cancelled now |
| `item_stale` | About `workspace.setup_retry`: the command is not the one that the user was shown |
| `repository_removed` | The files of the workspace are gone, and so is its repository |
| `workspace_in_use` | The message says what runs in it |
| `workspace_not_ours`, `workspace_not_recognized`, `workspace_locked`, `workspace_has_nested_worktree`, `workspace_has_other_project` | It is not moved, whatever the user says. See [Removing a workspace](SECURITY.md#removing-a-workspace) |
| `workspace_missing`, `workspace_trashed`, `workspace_not_trashed`, `workspace_forgotten`, `workspace_unreadable` | The folder is not where this needs it |
| `trash_failed`, `folder_changed`, `commits_not_kept` | Nothing was moved |
| `workspace_unfinished_work` | Git's record has a rebase, a merge or submodules, so the folder has to be put back |
| `trash_place_unknown`, `not_in_trash`, `trash_not_allowed`, `not_restored`, `reattach_unavailable` | The message says what the user can do by hand |
| `branch_not_found`, `branch_checked_out`, `branch_not_merged`, `branch_moved` | The branch stays, or is gone already |
| `setup_log_not_read`, `setup_log_not_deleted` | `project.purge` gives the second one, and has purged nothing |
| `engine_stopping` | The engine is ending, and starts nothing any more |

## Files of a workspace

For looking at them. No method changes a file. Reading one runs nothing, and what
git says about them comes from git, which runs nothing that the repository names.
The rules are in [SECURITY.md](SECURITY.md#reading-files), the types in
`files.ts`, and the limits in `FILE_LIMITS`. What has changed in them has
[a section of its own](#changes-in-a-workspace).

| Method | Parameters | Answers with |
|---|---|---|
| `files.list` | `ListFiles` | `FileList` |
| `files.read` | `ReadFile` | `FileContent` |
| `files.search` | `SearchFiles` | `FoundLines` |
| `files.watch`, `files.unwatch` | `WatchFiles` | `Empty` |

`workspace_id` is that of a workspace or of a worktree that a build has for
itself. It has to be `ready`, or its setup is running or has failed. All paths
start at the top of the workspace and have a slash between their parts, such as
`src/main.rs`.

Names, paths and text can come from anybody. Show them as plain text, and write
the characters of `HIDDEN_CHARACTERS` out as `<U+202E>`.

**A list** has one folder, and nothing of what is in the folders inside of it. It
is sorted by the bytes of the names, so it comes in the same order each time. A
`link` is shown and never followed. `.git` is not in it. With more than 5,000
entries the first ones are there and `truncated` is true. Ask before you show a
file with `secrets_hint`. The engine does not ask: it gives the file to whoever
opens it.

What git ignores is left out, and `ignored` says how many entries that are. With
`show_ignored` they are in the list. `mark` says what git thinks of an entry:
`changed`, `added`, `untracked` or `ignored`, and a folder is `changed` when
something in it is. `marks` says whether that can be trusted. With `none` the
folder is in no repository. With `unknown` git did not answer within 3 seconds,
or [something is wrong](#errors-of-changes): then no entry has a mark, nothing is
left out, and the list must not look as if nothing had changed.

**A file** that cannot be shown as text is no error. `state` says why, and `text`
is null. Lines end with `\n` and with nothing else, so their numbers are those of
git. `lone_cr` has the lines in which other programs would see more than one.

**A search** goes through all files of the workspace and gives the lines that have the
text, each with its file and its number. It leaves out what git ignores, what is in other
repositories, what usually holds secrets, and keys in the middle of a line. `left_out` counts
those that are left out by their names. `end` says whether that was everything: there are at
most `FILE_LIMITS.found` lines, and it looks for 5 seconds. Two can go on at a time.

**Watching** is for the workspace that is on screen. While a connection watches
one, it gets live messages of the kind `files.changed` with a `FilesChanged`:

```json
{ "push": "live", "kind": "files.changed", "payload": {
  "workspace_id": "...", "count": 1, "git_changed": false, "missed": false } }
```

It says that something changed and not what, so ask again for what is on screen.
Changes within 200 ms come together. `count` is the number of folders in which
something changed. With `missed` there was more, and everything has to be looked
at again. Such a message goes only to connections that
[follow the events](#following-the-event-log). After `resync_required` subscribe
again and look at everything: the watch is still there.

At most two workspaces are watched at a time, by all connections together. Call
`files.unwatch` when a workspace leaves the screen. A watch also ends with its
connection. When the folder is gone, or the workspace is about to be removed,
`files.watch_ended` comes with a `WatchEnded`, and nothing after it.

### Opening it in an editor

| Method | Parameters | Answers with |
|---|---|---|
| `editors.list` | `Empty` | `EditorList` |
| `editors.open` | `OpenInEditor` | `Empty` |

`editors.list` has the editors that Goober knows and that are where apps are
installed. `editors.open` opens a file of a workspace in one of them, or the whole
folder without a `path`. A folder, and a file with which this editor can open a whole
project, is refused with `editor_may_run` until it was asked for once with `may_run`:
the user has read then that the editor can run what is set up in there. It answers once macOS
has taken it on, which says nothing about what the editor does with it. Only the app can call it, and it does
so only on a click. See [SECURITY.md](SECURITY.md#opening-an-editor).

Which one is the user's is the setting `tools.editor`. With `first`, and with one
that isn't there any more, it is the first of the list.

It has the errors of files, `editor_may_run` as above, `editor_not_found` when the
editor isn't on this Mac, and `editor_did_not_open` when macOS refused or took longer than 10 seconds.

### Errors of files

| Code | When |
|---|---|
| `workspace_not_found` | There is none with this id |
| `workspace_not_ready` | It is being made, removed or repaired, or it is gone |
| `folder_changed` | Its folder is gone, or was moved or replaced |
| `file_path_invalid` | The path does not lead to something inside of the workspace |
| `file_in_git` | It is in `.git` |
| `file_is_link` | It is a link, or has one in its path |
| `file_not_regular`, `file_not_a_folder` | It is something else than was asked for |
| `file_not_found`, `file_not_readable` | |
| `file_not_downloaded` | A folder on the way is only online. A file that is, has the state `not_downloaded` |
| `files_timeout` | The drive did not answer within 10 seconds |
| `search_empty`, `search_too_long`, `search_several_lines` | The text to look for has nothing in it, more than 200 characters, or a line break |
| `search_for_key` | It looks like a password or a key |
| `ignored_unknown` | Git did not say what it ignores, so nothing is looked through |
| `watch_limit` | Two other workspaces are watched |
| `watch_failed` | macOS did not say what changes |
| `not_subscribed` | Changes are told only to connections that follow the events |

## Changes in a workspace

What is different from a commit, as git sees it. The rules are in
[SECURITY.md](SECURITY.md#looking-at-changes), the types in `changes.ts`, and the
limits in `CHANGE_LIMITS`.

| Method | Parameters | Answers with |
|---|---|---|
| `workspace.changes` | `ListChanges` | `ChangeList` |
| `files.diff` | `GetDiff` | `FileDiff` |
| `files.mark_viewed` | `MarkViewed` | `Empty` |
| `files.unmark_viewed` | `UnmarkViewed` | `Empty` |
| `files.viewed_list` | `ListViewed` | `ViewedFiles` |

Workspaces and paths are those of [files](#files-of-a-workspace). `compare` says
with what:

- `uncommitted`: with the last commit. Files that git does not know are in it.
- `since_base`: with the commit in which this branch and the one that the
  workspace was made from last were the same. So work that came in from there with
  a merge does not count. If that branch is gone it is the commit that the
  workspace was made from. A project in a folder has no such commit, and
  `has_base` is false.

Both are about the files as they are in the folder, whether they are staged or
not. `compared_with` is the commit. It is null in a repository without any.

**The list** has at most 5,000 files. `count` says how many there are, and the
files that git knows come first when it has to be cut. **Only `complete` says that
nothing is missing.** If it is false, never show the list as all there is, and an
empty one never as "no changes". The reasons:

- `untracked_unknown`: looking for new files took too long. The others are there.
- `unnamed`: so many names are no text.
- `count` is higher than the number of files.
- Git had more to say than the engine reads.

`absent` is no reason: these files are left out on purpose, as in a sparse
checkout.

A file of the kind `hidden` was hidden from git by somebody, with
`assume-unchanged` or `skip-worktree`. Whether it has changed only `files.diff`
says. With `staged_only` a new file was staged and is gone from the folder. With
`staged_differs` a commit now would hold something else than the folder. `lines`
is null when nobody counted them: git had no time left, or the file is large or
binary.

**A diff** is of one file. For a renamed one also send its `old_path`. `state`
says why there are no `hunks`, and that is no error:

| `state` | |
|---|---|
| `ok` | |
| `same` | The contents are the same. `old` and `new` can still differ in their kind, such as `executable` |
| `large` | More than 5,000 lines or 200 KiB. Ask again with `show_anyway` |
| `too_large` | More than 2 MiB of a diff, 16 MiB of a file, or what fits into an answer |
| `binary` | |
| `marked_binary` | A `.gitattributes` file says so. Ask again with `as_text`, and say who says it |
| `not_utf8` | Ask again with `as_text` |
| `nested` | A repository of its own, or in one |
| `not_downloaded` | The file is only online |

A hunk has `parts`, each a run of lines of one kind, with three lines around what
has changed. Two that have five lines or fewer between them are one. With `all_lines`
there is one hunk with every line of the file. A line ends with `\n`. A last one
without it is the end of a file that has no line break there. A link is a file with
one line: where it leads. `secrets_hint` also goes by the name that the file had
before.

`filters_off` is true when the settings of the repository name filters of git.
They do not run, so a file can seem to be changed that is not. Say so.

`content_id` stands for what the folder has under this path, or for nothing being
there. It is null when that is too large, or did not stay the same.

**Files that the user has viewed.** `files.mark_viewed` takes the `content_id` of
the diff that was on screen, and marks the file for these contents and no others.
If the file has changed meanwhile, there is an error and no mark. `files.viewed_list`
takes the paths from the list of changes, 5,000 at most, because the engine stores
no path that it could name by itself. It answers with one of these for each, in the
same order:

| | |
|---|---|
| null | The file has no mark |
| `viewed` | It has a mark, and the contents that were seen |
| `changed` | It has a mark, and other contents now. When it gets the old ones back it is `viewed` again |
| `unknown` | It has a mark, and nobody could say in time what is in it. It may have become a pipe, or too large. Never show it as viewed |

A mark stays while a workspace is in the Trash, and goes when it is given up or its
project is purged. Asking for marks takes none away, also when a file is not in the
list any more: another branch can bring it back. A workspace has 5,000 marks at most.
When it has as many, a new one takes the place of the oldest, and nothing is refused.

No event tells of marks. When a file was marked, or lost its mark, a live message
goes to every connection that [follows the events](#following-the-event-log). It does
not say which file, so ask again for what is on screen, and also after a new
connection:

```json
{ "push": "live", "kind": "files.viewed_changed",
  "payload": { "workspace_id": "..." } }
```

Git gets 10 seconds for an answer. The engine looks at a workspace once at a time.
Whoever asks for the same list meanwhile gets the next look, together with
everybody else who waits. Each look that found all files also tells
[the search](#what-can-be-found) which ones there are.

### Errors of changes

An error means that nobody knows what has changed. Those of files are possible
too.

| Code | When |
|---|---|
| `diff_unavailable` | The folder is in no repository |
| `diff_timeout` | Git did not answer in time. Something it reads may be a pipe |
| `compare_unavailable` | `since_base` for a project in a folder |
| `base_commit_gone` | The repository no longer has the commit that the workspace was made from |
| `file_not_found` | Neither the folder nor the commit has it |
| `file_changing` | The file changes faster than it can be read |
| `file_changed` | It is to be marked as viewed, and is not as it was on screen |
| `too_many_files` | More than 5,000 paths for `files.viewed_list` |
| `workspace_git_changed` | The `.git` file, or git's record of the workspace, leads to another repository than its own |
| `workspace_git_unknown` | The folder of a project belongs to a repository that does not know it, or to somebody else |
| `repository_missing`, `repository_removed` | It is not where it was, or it was removed from Goober |
| `repository_has_config_hooks` | The settings of git define hooks, and a hook could run |
| `repository_unreadable`, `repository_too_large` | Git cannot read it, or has more to say than Goober reads |
| `checkout_filter_failed` | A filter of the user's own failed, or its program is missing, for example Git LFS |
| `git_missing`, `git_too_old`, `git_not_started` | |

## Comments on the lines of a file

What the user writes about lines of a file, changed or not. A comment belongs to one
folder: the workspace of a project, or a worktree that a build has for itself. The
types are in `review.ts`, the limits in `REVIEW_LIMITS`.

| Method | Parameters | Answers with |
|---|---|---|
| `review.list` | `ListReview` | `Versioned<ReviewList>` |
| `review.add` | `AddReviewComment` | `Versioned<ReviewComment>` |
| `review.update` | `UpdateReviewComment` | `Versioned<ReviewComment>` |
| `review.mark_done` | `MarkReviewDone` | `Versioned<ReviewComment>` |
| `review.delete` | `ById` | `Versioned<TextPurge>` |

A `place` is a file and lines of it that follow each other, 200 at most. `side` is
`new` for lines that the file has, with the numbers of today. It is `old` for lines
that were removed, with the numbers that they had, and then `compare` says since when,
as for `files.diff`. `quote` is what was on screen in these lines. The engine keeps
the first thousand characters of each.

**Nothing gets lost while somebody writes.** Store a comment soon after its first
letter, and again while it grows. `client_id` is the client's own id for it. When an
answer was lost, send the same `review.add` again: there is one comment, and the
answer is the one that is there. What was written since then goes with
`review.update`. As long as the user still writes, say `writing`. Then the engine
keeps what the comment said before, until an update without it. An engine that
starts deletes what is left of that.

`review.update` takes the `revision` that the client has seen. If the comment was
changed in another window since then, the code is `comment_changed` and nothing is
written over. Only a draft can be changed. What was sent stays as somebody has got
it, and more about these lines is another comment.

**How it stands with the lines.** `review.list` looks at the files each time, and
says for each comment that is not done:

| `lines` | |
|---|---|
| `current` | The lines say what they said, in the same place |
| `changed` | Something else is there now. If the lines have moved, that is so as well |
| `file_missing` | |
| `unknown` | Nobody could look in time, or there is nothing to compare with |

A comment never moves to other lines, and nobody looks for where they went. A file
changes without an event, so ask again after a message about
[the files of the folder](#files-of-a-workspace).

`state` is `draft`, `queued`, `sent`, `answered` or `done`. Only `review.mark_done`
makes it `done`, and only the user calls that. With `done: false` the comment is what
it was before. When there is too much for one answer, `review.list` leaves out the ones
that have been done for longest. Those that are not done are always in it.

Of a file that may contain secrets no line is stored, whatever the client sends:
`quote` is null, and `lines` is never `changed`. It goes by the name of the file, as
`secrets_hint` does.

A comment is deleted for good, with everything that it ever said. `review.delete` answers
with `ReviewPurge`: `threads` has the threads that still have it, in the message that they
began with. That message is deleted with `message.purge`. The purge of a
project deletes all of its comments. They stay when a workspace is in the Trash.

Events are `review_comment.added`, `.changed`, `.done`, `.reopened` and `.deleted`.
They have the id of the comment and `workspace_id`, and nothing that somebody wrote.

### Errors of comments

| Code | When |
|---|---|
| `comment_not_found` | |
| `comment_empty` | There is nothing but spaces in it |
| `text_too_long` | More than 10,000 characters |
| `comment_changed` | It has another `revision` by now |
| `comment_queued` | It waits to be sent |
| `comment_sent`, `comment_done` | It is no draft any more, so it cannot be changed |
| `client_id_invalid` | Something else than up to 64 letters, digits and dashes, or a hash |
| `lines_out_of_range` | No line, lines in the wrong order, or more than 200 |
| `quote_has_other_lines` | `quote` has more or fewer lines than `place` |
| `review_full` | The folder has 500 comments that are not done, or they and their lines take more than 1.3 MB |
| `workspace_not_found` | There is no such folder, or it was given up |

The path can be refused as in [files](#errors-of-files).

### Sending comments

Comments of a folder, or a note, go to a coding tool or to agents in two steps: the user
sees the text, and then sends that.

| Method | Parameters | Answers with |
|---|---|---|
| `review.preview` | `PreviewReview` | `Versioned<ReviewPreview>` |
| `review.send` | `SendReview` | `Versioned<ReviewSent>` |
| `review.send_now` | `SendReviewNow` | `Versioned<ReviewSent>` |
| `review.copied` | `ReviewCopied` | `Versioned<ReviewSend>` |
| `review.cancel` | `ById` | `Versioned<ReviewSend>` |

**First the preview.** `what` is `{"kind": "comments", "ids": […]}` with drafts of this
folder, or `{"kind": "note", "text": …}` with a text of the user's own. `to` is
`{"kind": "run", "run_id": …}`, a run that works in this folder, or
`{"kind": "new_run"}` with a `tool` and a `session_id` if you like. For agents see
[below](#to-agents). Show `text` as plain
text: it is what the tool gets, to the letter. `parts` is the same in pieces, with whose
each one is. A text longer than `limit` can be shown and copied, and not sent. `keys` has
the lines that look like they have a key in them. Say so before the user sends it: the
engine sends it all the same.

`how` says what a send would do:

| `how` | |
|---|---|
| `now` | The program of the run is ended, and its conversation goes on with the text. With the `reason` `interrupted` the last turn was broken off, so say that |
| `waits` | The same happens when the turn is over. `reason` says why that can take longer |
| `resumes` | The program has ended, and the conversation goes on |
| `starts` | A new run begins with the text |
| `asks` | A thread begins with the text, and agents answer there |
| `by_hand` | Goober can't send it, and `by_hand` says why. The user copies `text`; then call `review.copied` |

**Then the send.** `review.send` takes the `preview_id` and the size of the terminal, and
nothing that could say something else than the preview. A preview can be used once, within
30 minutes, and not by the next engine. If anything is different by then the code is
`preview_stale` and nothing was sent: show another one. A run that has more to do than when
the preview was made gets the text later, and one that was broken off or has ended since
then does not get it without another click. When `how` was `resumes` and somebody has
opened the run since then, it is `preview_stale` as well.

**In which conversation.** `conversation` in the preview is another text when the run is in
another conversation, and says nothing else. The text goes to that one only. When the run
has left it, the code is `conversation_changed` and nothing was sent. When the
`conversation` of one preview differs from the last one, say so. When the tool has begun to
work and nobody is certain which one it is in, `how` is `by_hand` with
`conversation_unknown`. For a tool that has only just started, `conversation` is null, and
the text goes to the first one that it names. `begins` is true when nothing was said in
that conversation yet. Then `now` and `resumes` begin a new one with the text, in the same
run: see [Parking and resuming](#parking-and-resuming).

When the answer has a `run`, that run has the text. When `run` is null, the send waits.
Its `state` is `queued`, and its comments are `queued` too and can't be changed. It goes by
itself, once, when the run is `done` and nothing goes on beside it. Those for one run go in
the order in which the user has sent them. `reason` says what keeps it from that:

| `reason` | |
|---|---|
| null | The run is at work |
| `needs_you` | It asks the user something |
| `interrupted` | Its turn was broken off |
| `errored` | Its turn ended with an error. It goes when a later one ends well |
| `background_work`, `background_unknown` | Something that it has started goes on, or nobody knows |
| `run_ended` | Its program has ended |
| `reopened` | Its program has ended, and somebody has opened it again |
| `not_taken` | It should have gone, and that failed |
| `folder_changed` | It should have gone, and the folder of the run was moved or replaced |

After `interrupted`, `run_ended`, `reopened`, `not_taken` and `folder_changed` it goes
only when the user says so again, with `review.send_now`. That stays so whatever the run
does by then. The end of the program counts more than what was before it, so after
`interrupted` the reason can still become `run_ended`, and then `reopened`.
`review.send_now` takes the `reason` that the user has read. When the run is there again
and that was not `reopened`, the answer is `reopened`, and nothing was sent: they have not
agreed to end it. `review.cancel` takes a send back until it goes, and its comments are
drafts again. While it is going, both answer `send_on_its_way`.

**What comes back.** When the engine ends, nothing waits any more. The next one has such a
send as `returned_to_draft` with the reason `engine_restarted`. When the run goes to another
conversation while a send waits, that is `returned_to_draft` with `conversation_changed`.
Its comments are drafts. A note has no other place, so its text stays in `note` until
`review.cancel` says that it is not needed. A plan can also come back with
`content_purged`.

**Whether it was read.** A comment is `sent` when its run was started with it, and
`answered` when that run has begun and ended a turn since then. When the program ended and
never said that it had begun, the send has the reason `run_ended`: nobody knows. The
user can take it back with `review.cancel` then, and send it again.

**A plan can wait here too.** When it was handed off to a run that is open, the send has the
`source` `handoff`, no comments, and in `plan_session_id` the session whose plan it is.
Everything here holds for it, and the user takes it back or sends it with the same two
methods. See [To a run that is open](#to-a-run-that-is-open).

`review.list` has the sends of the folder in `sends`, without those that were taken back.
Events are `review_send.queued`, `.waits`, `.sent`, `.unheard`, `.kept`, `.returned` and
`.cancelled`, and for the comments in it `review_comment.queued`, `.sent`, `.answered` and
`.returned`. They have ids and no text.

| Code | When |
|---|---|
| `nothing_to_send` | No comment, or nothing but spaces |
| `comment_not_draft` | One of them is gone, belongs to another folder or was sent already |
| `review_target_unknown` | This engine knows no such kind of `to` |
| `run_not_in_workspace` | The run works in another folder |
| `workspace_has_run` | `to` is a new run, and another one is at work in this folder |
| `review_too_long` | It is more than anybody could shorten here |
| `prompt_too_long` | It is longer than `limit` |
| `preview_over`, `preview_stale` | It was used or is too old; or something is not what was shown any more |
| `conversation_changed` | The run is in another conversation than the one that was shown |
| `send_by_hand` | `how` was `by_hand`, or the run can't get it any more |
| `send_not_found`, `send_is_over` | There is no such send, or it has gone or was taken back |
| `send_on_its_way` | It is being sent at this moment |

What starts a run can also be refused with the codes of [coding runs](#coding-runs).

#### To agents

`to` can be `{"kind": "chat", "session_id": …, "agent_ids": […]}`: agents who take part in
an open session of the same project. `how` is `asks`. `thread` has the title that the
thread will have, and who answers with which `provider` and `model`. Say who gets the text
and with it what was said in the session so far. `tool`, `run_id` and `conversation` are
null, and `size` and `limit` are in characters.

`review.send` forks a thread at the end of the session, with the `origin` `review`. Its
first message is `text`, of the `kind` `review`. The agents answer in the order of
`agent_ids`, as after any message of the user, and nobody else is asked, whoever is named
in the text. Show that message as plain text. The answer has the send with the `state`
`sent`, and its `thread` says where it is. It never waits, so `review.send_now` and
`review.cancel` have nothing to do here. When an agent has another model or provider than
in the preview, the code is `preview_stale`.

Its comments are `answered` when the first reply in the thread is complete.

| Code | When |
|---|---|
| `session_not_found`, `session_closed` | |
| `session_not_in_project` | The session is about another project than the comments |
| `nobody_to_answer` | There is no agent in `agent_ids`, or one that can't answer in this session |

## The settings

The list of settings is in the engine. `registry.ts` is made from it, with
`SETTINGS`, which describes every key, and `SettingValues`, which has the type of
every value. The parameters and answers are the types in `settings.ts`.

| Method | Parameters | Answers with |
|---|---|---|
| `settings.get` | `GetSettings` | `Versioned<Partial<SettingValues>>` |
| `settings.set` | `SetSetting` | `Versioned<SettingsChanged>` |
| `settings.reset` | `ResetSettings` | `Versioned<SettingsChanged>` |
| `settings.undo` | `UndoSetting` | `Versioned<SettingsChanged>` |
| `settings.undo_all` | `UndoAllSettings` | `Versioned<SettingsUndone>` |
| `settings.purge` | `PurgeSetting` | `Versioned<TextPurge>` |
| `settings.check_palette` | `CheckPalette` | `PaletteCheck` |
| `links.allow_site`, `links.remove_site` | `AllowedSite` | `Versioned<SettingsChanged>` |

`settings.get` without `keys` gives every setting except the limits. A
setting that nobody has chosen has its default, or null if there is none. Setting
null goes back to that. `settings.reset` does it for a whole group, and for
`look` that is the standard look.

Setting what is so already writes no event. A change is the event
`setting.changed`, an undo `setting.undone` and a purge `setting.purged`. Each is
about one setting, whose key is the `entity_id`.

### Every setting

| Key | Value | Default | Tools | `user_only` | Undo |
|---|---|---|---|---|---|
| `look.palette` | charcoal, midnight, spruce, plum, paper, high_contrast, own | `"charcoal"` | at once | no | yes |
| `look.own_base` | `#rrggbb` | `"#1c1a22"` | at once | no | yes |
| `look.own_track` | `#rrggbb` | `"#9ad0c2"` | at once | no | yes |
| `look.font` | figtree, inter, ibm_plex_sans, atkinson_hyperlegible, system, or `mac:` and the name of a font | `"figtree"` | at once | no | yes |
| `look.reading_font` | interface, figtree, inter, ibm_plex_sans, atkinson_hyperlegible, system, or `mac:` and the name of a font | `"interface"` | at once | no | yes |
| `look.mono` | jetbrains_mono, fira_code, ibm_plex_mono, menlo, or `mac:` and the name of a font | `"jetbrains_mono"` | at once | no | yes |
| `look.size` | 11 to 22 | `14` | at once | no | yes |
| `look.reading_size` | 12 to 28 | `15` | at once | no | yes |
| `look.mono_size` | 10 to 28 | `13` | at once | no | yes |
| `look.reading_lines` | tight, normal, loose | `"normal"` | at once | no | yes |
| `look.mono_lines` | tight, normal, loose | `"normal"` | at once | no | yes |
| `look.space` | compact, roomy | `"compact"` | at once | no | yes |
| `look.strip` | left, right, top, bottom | `"left"` | at once | no | yes |
| `look.names` | icons, icons_and_names | `"icons"` | at once | no | yes |
| `look.session_side` | left, right | `"left"` | at once | no | yes |
| `look.sidebar_width` | 200 to 480 | `264` | at once | no | yes |
| `look.home_scene` | rotate, valley, coast, lake, none | `"rotate"` | at once | no | yes |
| `look.home_animate` | on or off | `true` | at once | no | yes |
| `look.waiting_still` | on or off | `false` | at once | no | yes |
| `notify.need` | on or off | `true` | card | no | yes |
| `notify.done` | on or off | `true` | card | no | yes |
| `notify.limit` | on or off | `true` | card | no | yes |
| `notify.sound` | on or off | `false` | at once | no | yes |
| `tools.build_with` | claude, codex, opencode, pi | `"claude"` | card | no | yes |
| `tools.warn_above` | 1 to 99 | `6` | card | no | yes |
| `tools.claude.path` | one line, up to 1023 characters | none | no | yes | no |
| `tools.codex.path` | one line, up to 1023 characters | none | no | yes | no |
| `tools.editor` | first, vscode, cursor, zed, windsurf, vscode_insiders, vscodium, sublime, intellij, webstorm, pycharm, goland, rustrover, rubymine, phpstorm, nova, bbedit, textmate, xcode | `"first"` | no | no | yes |
| `assistant.name` | one line, up to 100 characters | `"Goober"` | no | no | yes |
| `assistant.character` | peanut, station_cat, night_owl, engine, robot | `"peanut"` | no | no | yes |
| `assistant.color` | rose, lilac, periwinkle, sky, mint, sage, sand, grey | `"sand"` | no | no | yes |
| `assistant.model` | `provider/model` | none | no | no | yes |
| `assistant.manner` | text, up to 2000 characters | `"Short and friendly. Tell me what you did, not how."` | no | no | yes |
| `assistant.tier.look` | right_away, ask, off | `"right_away"` | no | yes | no |
| `assistant.tier.chat` | ask, off | `"ask"` | no | yes | no |
| `assistant.tier.make` | ask, off | `"ask"` | no | yes | no |
| `assistant.tier.tidy` | ask, off | `"ask"` | no | yes | no |
| `assistant.shortcut.app` | one line, up to 64 characters | `"Cmd+J"` | no | yes | no |
| `assistant.shortcut.global` | one line, up to 64 characters | `""` | no | yes | no |
| `mcp.enabled` | on or off | `false` | no | yes | no |
| `workspaces_root` | one line, up to 1023 characters | none | no | yes | no |
| `workspaces.setup_minutes` | 1 to 1440 | `30` | no | no | yes |
| `workspaces.last_choices` | for up to 200 repositories: `opens`, which is claude, codex, terminal, talk, `prefix` and `base` | `{}` | no | no | no |
| `links.allowed_sites` | up to 200 host names | `[]` | no | yes | no |
| `litellm.address` | one line, up to 500 characters | none | no | yes | no |
| `litellm.auth` | undecided, kept, not_needed | `"undecided"` | no | yes | no |
| `litellm.models` | up to 200 ids of models | `[]` | no | yes | no |
| `providers.chatgpt.enabled` | on or off | `true` | no | yes | no |
| `providers.claude_plan.enabled` | on or off | `false` | no | yes | no |
| `limits.burst_ask` | see `limits.get` | none | no | yes | no |
| `limits.daily_stop` | see `limits.get` | none | no | yes | no |
| `limits.plan.burst_requests` | see `limits.get_plan` | none | no | yes | no |
| `limits.plan.daily_requests` | see `limits.get_plan` | none | no | yes | no |
| `onboarding.done` | on or off | `false` | no | no | no |
| `onboarding.tour_seen` | on or off | `false` | no | no | no |
| `ui.last_place` | home, projects, agents, settings, or with an id channel, project, session, agent | none | no | no | no |
| `ui.folded` | up to 2000 ids | `[]` | no | no | no |

**Tools** says what the assistant may do with it: nothing, ask with a card, or
change it at once. `settings.set` refuses what is `user_only`, because the service
it belongs to has a method of its own for it. So far those are `limits.set`,
`limits.set_plan`, `claude_plan.set_enabled`, `chatgpt.set_enabled`,
`links.allow_site`, `links.remove_site`, `workspace.set_root`, `coding_tool.set_path`, and
`litellm.set`, `litellm.set_models` and `litellm.remove`. The others come with the services that use them.

The app writes `ui.last_place` by itself, a moment after the user went somewhere,
and opens there again: `session/` and the id of a session, for example. It has a
screen and an id and never a name.

`ui.folded` has the ids of the channels and projects that are folded in the sidebar.
The app writes it when the user folds or unfolds one, and takes out those that are no
longer there.

`workspaces.last_choices` is how the user began the last project from each
repository, by its id: what was to be open in it, what stood before the last slash
in the name of its branch, such as `feature/`, and the full name of what that was
made from. Only what the user has chosen is there. The form for the next one
begins with it. The app writes it, and takes a repository out when the user
removes that. Nothing starts because of it.

A value of another version of Goober that does not fit this list counts as if
nobody had chosen one, and a key that is not in it is ignored. Neither is an
error.

### Undo

`change_ids` in an answer is what `settings.undo` takes. An undo puts back what
was there before, also if that was nothing.

- The changes of one setting come off in the order opposite to the one they were
  made in. An earlier one answers `setting_changed_since`. That holds even if the
  value is what the earlier one had made it, because somebody has chosen it again.
- Undoing a change a second time does nothing and is not an error. An undo is no
  change itself. To go forward again, set the value.
- `setting_text_purged` means that the text from before was deleted.

`settings.undo_all` takes back what the assistant changed at once because of one
message of the user, which are at most three changes. What was changed again since
then stays as it is and is in `kept`.

### Text in settings

The name and manner of the assistant, shortcuts, the place of the workspaces, what
branches begin with and the allowed sites are text that somebody wrote. Events have their ids only. A text
that was replaced is kept for an undo. `settings.purge` deletes every text that a
setting has and had, and it goes back to its default. Of a setting that is
`user_only` the text in use stays, because only its own method changes it.

### A palette of the user's own

`settings.check_palette` works out the whole palette from two colours and says
which parts cannot be read: text has to have a contrast of 4.5 to 1 with the
ground, the panels and the cards, and the tracks and the colour for what waits 3
to 1 with the panels. Draw the palette from this answer, so that what was checked
is what is shown. The user may keep one that falls short. The assistant gets
`setting_contrast`.

### Sites that open without a question

`links.allowed_sites` has the hosts for which a link in an agent's message opens
without asking. Compare them with the `hostname` of the link's `URL`, letter for
letter: `example.com` does not stand for `docs.example.com`, and a port makes no
difference. A name is in small letters and without a port, a path or a wildcard,
and one in another script has the form that starts with `xn--`. `localhost`, names
that end in `.localhost` and 127.0.0.0/8 are refused with `host_invalid`: what runs
on this Mac asks each time.

### Errors of the settings

| Code | When |
|---|---|
| `setting_unknown` | There is no such key |
| `setting_wrong_type`, `setting_out_of_range` | The message says what it has to be |
| `name_characters`, `text_too_long` | As for [other names](#names-and-other-text) |
| `setting_user_only` | It has a method of its own |
| `setting_elsewhere` | The limits are read with `limits.get` and `limits.get_plan` |
| `setting_change_not_found`, `setting_changed_since`, `setting_not_undoable`, `setting_text_purged` | See [Undo](#undo) |
| `message_not_found` | `settings.undo_all`: it is not an id |
| `setting_not_text` | There is nothing to purge in it |
| `host_invalid` | See [Sites](#sites-that-open-without-a-question) |
| `setting_not_for_tools`, `setting_needs_card`, `setting_too_many_changes`, `setting_contrast` | Only for the assistant and tools outside of Goober |

## LiteLLM

A proxy that the user runs, as the provider `litellm`. The parameters and answers
are the types in `litellm.ts`. [LITELLM.md](LITELLM.md) is for the people who use
it, and has what Goober sends.

| Method | Parameters | Answers with |
|---|---|---|
| `litellm.check` | `CheckAddress` | `LiteLlmAddress` |
| `litellm.get` | | `LiteLlmSetup` |
| `litellm.set` | `SetLiteLlm` | `LiteLlmSetup` |
| `litellm.remove` | | `LiteLlmSetup` |
| `litellm.list_models` | | `LiteLlmModels` |
| `litellm.set_models` | `SetLiteLlmModels` | `Versioned<SettingsChanged>` |

**The address and the key go in together.** `litellm.set` takes an address with
`key` or with `no_key: true`, and refuses it with `key_undecided` otherwise, also
when the address was used before. The key of the address before is deleted. So
there is never an address that the user has said nothing about, and going back to
an old one asks for its key again. `litellm.check` says what is wrong with an
address, or how Goober writes it, and neither stores nor sends anything.

**Only chosen models.** A request for a model that is not in `litellm.models` is
not sent. Moving to another address changes neither that list nor the prices.
`litellm.list_models` asks the proxy what it has. It costs nothing, and shows
whether the proxy takes the key. A name that could be no id of a model here is left
out and counted.

**Each request decides for itself.** It reads the address, what the user said about
a key, and the models in one go, and takes the key that belongs to that address. A
change counts from the next request on. One that is on its way stays where it was
sent.

| Code | When |
|---|---|
| `address_scheme` | It does not begin with `http://` or `https://` |
| `address_not_encrypted` | `http` to another host than `localhost`, `127.0.0.1` and `[::1]` |
| `address_credentials` | There is a name or a password in it |
| `address_unspecified` | `0.0.0.0` or `[::]`, where a server listens and nobody connects to |
| `address_invalid` | Anything else that is not one host with a port and a path, in its plain spelling |
| `key_undecided` | Neither a key nor `no_key`, or both |
| `key_invalid`, and the codes of the Keychain | As for [other keys](#errors) |
| `model_invalid`, `setting_out_of_range` | One of the models could be none, or one is there twice or there are more than 200 |
| `no_address`, `no_key`, `model_not_chosen` | Nothing was sent: there is no address, no word about a key for it, or the user has not chosen the model |

## The chat

Messages, replies, limits and costs. The parameters and answers are the types in
`chat.ts`. Money is in whole millionths of a US dollar everywhere.

| Method | Parameters | Answers with |
|---|---|---|
| `session.send_message` | `SendMessage` | `Versioned<Message>` |
| `session.send_waiting` | `ById` | `Empty` |
| `message.list` | `ListMessages` | `MessagePage` |
| `message.get` | `ById` | `Versioned<Message>` |
| `burst.get`, `burst.stop` | `ById` | `Versioned<Burst>` |
| `burst.continue`, `burst.answer_now` | `ContinueBurst` | `Versioned<Burst>` |
| `message.purge`, `session.purge` | `PurgeText` | `Versioned<ChatPurge>` |
| `skill.list` | `ListSkills` | `SkillList`, see [Skills](#skills) |
| `skill.measure` | `MeasureSkill` | `SkillSize`, see [Skills](#skills) |
| `message.skill` | `ById` | `SkillText`, see [Skills](#skills) |
| `limits.get` | | `SpendLimits` |
| `limits.set` | `SetLimits` | `SpendLimits` |
| `limits.get_plan` | | `PlanLimits` |
| `limits.set_plan` | `SetPlanLimits` | `PlanLimits` |
| `claude_plan.state` | | `ClaudePlanState`, see [the Claude plan](#the-claude-plan) |
| `claude_plan.used_up` | `AskUsedUp` | `ClaudePlanUsedUp`, see [usage credits](#usage-credits) |
| `claude_plan.set_enabled` | `SetClaudePlan` | `ClaudePlanEnabled` |
| `chatgpt.set_enabled` | `SetChatGptPlan` | `ChatGptPlanEnabled`, see `docs/CHATGPT.md` |
| `price.get`, `price.set` | `ModelName`, `SetPrice` | `ModelPrice` |
| `models.list` | `ListModels` | `ModelList`, see [Models by name](#models-by-name) |
| `usage.today` | | `UsageToday` |
| `usage.session` | `ById` | `UsageSession` |
| `context.meter` | `ReadContext` | `Versioned<ContextMeter>` |
| `provider.test` | `ModelName` | `ProviderTest` |

### From a message to the last reply

`session.send_message` stores the message and answers. The message is `queued`
then and has no `place`. When its turn comes it gets its place, and a **burst**
begins: this message and the replies it leads to. The agents that the message
mentions reply one after the other, or the lead agent if it mentions nobody. An
agent can ask another one by mentioning it, up to four times in a burst, and no
agent replies more than twice.

The main line of a session has one burst at a time, and so has each of its
[threads](#threads). What is sent there meanwhile waits, also when somebody else
sends it, and its turn comes in the order in which it was stored. Sessions do not
wait for each other, and neither do threads.

| Event | About | When |
|---|---|---|
| `message.queued` | message | It was stored |
| `burst.started` | burst | The message in `data.message_id` has its place now |
| `message.noted` | message | The app says something: the user changed the text about themselves, or an agent was not asked again |
| `turn.started` | message | An agent was asked. Its reply is `streaming` |
| `message.part_saved` | message | Part of a reply was stored in case the engine dies. Nothing to do |
| `message.went_on` | message | A request of the reply is over and there will be another one. See [Agents that read files](#agents-that-read-files). Nothing to do |
| `agent.read` | message | What its agent has read goes out with the next request. `data` has the numbers so far, as in `reading`, and none when it was a plan document with a mark |
| `message.completed`, `message.interrupted` | message | The reply has ended, and how is in `end` |
| `burst.waiting` | burst | A request was held back. See [Questions](#questions) |
| `burst.continued` | burst | The question was answered |
| `burst.answering_now` | burst | It was answered with `burst.answer_now` |
| `burst.let_go` | burst | Nobody has answered for 30 minutes, and what the agent had read is gone. The question is still open, without `answer_micro_usd` |
| `burst.withdrawn` | burst | Nobody has answered, and nobody has to any more: the reply that it was about is over. The burst is `running` again. How that reply has ended comes next |
| `burst.stopping` | burst | It was answered with a no, in the [inbox](#the-decision-inbox). The burst is `running` until `burst.stopped`, and sends nothing any more |
| `burst.finished`, `burst.stopped`, `burst.interrupted` | burst | It is over: by itself, by `burst.stop`, or because the engine ended |
| `message.purged`, `session.purged` | message, session | Text was deleted |
| `setting.changed`, `price.set` | setting, model | A limit or a price is another one |

**Sending again.** The app gives each message a `client_id` of its own choosing,
such as a UUID. Sent again with the same one in the same session, the message is
not stored again and nothing is started: the answer is the message that was
stored, as it is now, with the same `id`. So a message whose answer was lost, in
a connection that broke, a crash or a stop of the engine, can be sent once more
and is stored, answered and paid for once. One that the engine had stored but not
begun when it stopped waits after the next start, like every waiting message,
for `session.send_waiting` or the next message there. The same `client_id` with
another text or in another thread is refused with `client_id_reused`, and one
that is not an id with `client_id_invalid`. Without a `client_id` every call
stores a message.

Those about a message or a burst have its session in `data.session_id` and its
thread in `data.thread_id`, which is null for the main line. Events of the kinds
`call.*` and `spend.*` are the engine's books.

`burst.stop` ends the reply that is being written and asks nobody else. It
answers when what there is of the reply is stored. The next waiting message has
its turn then. Stopping a burst that is over is not an error.

`message.list` gives the end of the main line, or with a `thread_id` that of a
thread, what is waiting there, and the burst that is going on. `earlier`, if it is
not null, leads to the part before. A message that was purged while it waited is
in neither list and is never sent.

### Skills

A message of the user's can take a skill along: a text with instructions that is in
a file already. Where the engine looks for them, and what the user sees of it, is in
[SKILLS.md](SKILLS.md). The types are in `skills.ts`.

`skill.list` looks at the drive each time that it is asked and keeps nothing. With a
`project_id` it lists the skills of the project and then the user's own, without one
those alone. It opens at most `SKILL_LIMITS.listed` files, two thirds of them for the
project, and says with `truncated` that there are more. A folder that isn't ready has
none. `left_out` counts those that nobody can use, because of their name or because a
link leads to where none may lead. Name, description and hint come from a file and are
only to be shown. A skill is named by its `SkillRef`: its name, which of the places it
is in, and the folder of the project, or none for the user's own. No client gets a
path, and none can give one.

`skill.measure` takes a message that isn't sent yet, and says how long the text is that
would go along with it. It reads the file and makes that text as sending does, and keeps
nothing. With `filled_in` the skill has a place for what the user writes, and has to be
measured again when that changes. The user has to know which skill goes along, whose it
is and how much it is before a client sends it.

`session.send_message` takes such a `skill` from a client that speaks for the user. The
`text` has to begin with a slash and its name. The engine looks the folder up, which
has to be one of the session's project, and reads the file anew. What it has read is
stored with the message in the same event, with what comes after the name filled in
for `$ARGUMENTS`, `$ARGUMENTS[N]` and `$N`, and with everything written out that nobody
would see. If that doesn't work, nothing is stored and nobody is asked. Anybody else hears
`skill_only_by_user`, whether there is such a skill or not. The event `message.queued` has
a `skill_content_id` and no word about the skill. The `turn.started` of every reply that is
shown one, or was, has a true `after_skill`, and that reply counts as
[written after reading files](#agents-that-read-files).

Whoever replies from then on gets that text right after the message, with the note that
the user has chosen it, that nothing in it can be run, and to say which steps are left
for a coding tool. Nothing in it is done by the engine: not a command between
backticks, not a hook, and no tool or model that it names. `Message.skill` says which
one it was and how long, and `message.skill` has the text to the letter. A purge of the
message takes it along. A slash in any other message is a text, and so is one that came
without `skill`.

### Threads

A thread is a side conversation that branches from a message. The agents in it are
shown everything up to that message, and then what is said in the thread. The
types are in `threads.ts`.

| Method | Parameters | Answers with |
|---|---|---|
| `thread.fork` | `ForkThread` | `Versioned<Thread>` |
| `thread.get`, `thread.park`, `thread.reopen` | `ById` | `Versioned<Thread>` |
| `thread.rename` | `RenameThread` | `Versioned<Thread>` |
| `thread.list`, `thread.list_open` | `ListThreads` | `Page<Thread>` |

What ends a thread is under [The end of a thread](#the-end-of-a-thread).

| Event | When |
|---|---|
| `thread.forked` | `data` has the `session_id`, the `parent_thread_id` and the `fork_message_id` |
| `thread.parked`, `thread.reopened`, `thread.renamed` | `data` has the `session_id` |
| `thread.merged`, `thread.handed_off`, `thread.discarded` | It is over |

`session.send_message` and `message.list` take a `thread_id`. All else about
messages, bursts, questions, limits and costs is the same in a thread as in the
main line. `usage.session` has the threads in it.

**Branching.** A thread can branch from every message that agents are shown: what
the user or an agent said, a notice of the app, a message that was purged, and a
reply that broke off after its first word. Its burst need not be over. A thread
can branch from a thread, up to `CHAT_LIMITS.threadDepth` deep. Then
`parent_thread_id` names the thread that the message was written in. A message
that a thread only inherited is branched from where it was written. Where a thread
branched never changes. Branching sends nothing.

**What a thread begins with** stays as it was at the branch, whatever is said in
the parent since. Two things reach it all the same. A purge of a message is a
purge everywhere, so the thread shows the same placeholder in the same place. And
when the user changed the text about themselves, the agents in a thread are told
after the first message there that comes after the change, once, like everywhere
else. What the parent was told after the branch does not count in the thread.

**Reading one.** `message.list` gives what was said in the thread itself, and each
message names the line it is in with its `thread_id`. What the thread begins with
is not in the answer. For that, ask for the messages of the parent with `before`
set to `fork_place` + 1. `fork_message_id` is null for a thread that was opened
when nothing had been said.

**The list** is in the order in which the threads branched off. `thread.list_open`
leaves out those that are over, which are `merged`, `discarded` or `handed_off`.
So the parent of a thread may not be in it. `thread.list` has them all.

**Parking** puts a thread aside. Nothing can be sent in it until it is open again,
and what waits there goes on waiting. What had its turn already goes on to its
end: replies are written, and a question can be answered. Stop it with
`burst.stop` if it should not. Opening the thread again sends nothing by itself.
What waited has its turn when the user says something new in the thread, or with
`session.send_waiting`, which leaves parked threads alone. Threads that branched
from a parked one are not parked, and new ones can branch from it.

**A new title** can be given at any time, also to a thread that is over. An empty
one removes it. `thread.renamed` has the ids of both titles and no text. Where a
thread came back before, agents go on seeing the title it had then.

**A thread without a title** is known by its `first_words`, like a session (see
[State and events](#state-and-events)): how the user began in the thread itself,
on one line and at most 60 characters long. Agents that the message is for are left out when they
come first, because the app begins a message in a thread with one of them. When
nothing else was said, they are what there is. Only the app gets the first words,
from the methods that begin with `thread.` and from the search, and what is said
there about how they are read and what is left of them holds here as well.
Agents are told such a thread by its number in the session, as before.

### The end of a thread

A thread ends in one of four ways. Its result comes back to the line it branched
from, as a **recap** or as a whole (**full**). Or it goes on in a session of its
own, which starts with a note (**handoff**). Or the user lets it go. The types
are in `thread_merge.ts`.

| Method | Parameters | Answers with |
|---|---|---|
| `thread.merge.preview` | `ById` | `Versioned<MergePreview>` |
| `thread.merge.draft` | `DraftMerge` | `Versioned<MergeDraft>` |
| `thread.merge.confirm` | `ConfirmMerge` | `Versioned<Merged>` |
| `thread.discard` | `ById` | `Versioned<Thread>` |

**First the preview.** It says where the result goes, which threads stay behind,
how much bringing back everything adds, and the most that a draft can cost. It
changes nothing and sends nothing.

**Where it goes.** One step up: to the line that the thread branched from. To get
from deeper down to the main line takes a merge for each step. If that line is a
thread that is over, it goes to the nearest one above that is not, or to the main
line; `rerouted` is true then, and the agents are told. A parked thread is not
over. Threads that branched from the one that ends stay open and as they were.

**A draft** is asked for with `thread.merge.draft`, for a recap or a note. The
agent that spoke last writes it, with everything it saw in the thread. It counts
toward the limit of the day, like a reply, but nobody is asked about it:
`shown_micro_usd` is the amount from the preview that the user has seen. If it can
cost more by now, the answer is `price_changed` and nothing is sent. The text
comes back in the answer and is stored nowhere. Agents never see it. The user can
change it, throw it away, or write their own without a draft.

**Confirming** is what ends the thread. Send the `seq` of what the user saw: that
of the draft if there was one, or else that of the preview. If something in the
thread was said or deleted since, the answer is `merge_stale` and nothing has
happened. The same goes for `into_thread_id`, where the user was told it goes, and
`merge_target_changed`. A `draft_id` is as old as its draft, whatever the `seq`
is, because a draft can repeat what was deleted since. Leave it out only when the
text is not made from one. Nobody may be writing in the thread or where it goes.
Everything happens in one transaction: either the message is there and the thread
is over, or neither.

The result is one message of the kind `merge`, or `handoff` in the new session.
Nothing else changes, and no agent is asked anything by it. Agents are shown it
as a message from Goober with a few lines on top, which say what it is, where the
thread branched, and that its text is quoted. The same lines are in
`merge.notice` of the message. They are made from what is stored, by no model,
and never change afterwards. So the client has nothing to make up.

With `full` the `body` of the message is empty. What it stands for are the
messages of the thread, from `message.list` with `merge.thread_id`. Agents are
shown them in one block, each with its author.

A handoff makes a session in the same project, with the agents that are not
archived. Its title is what the user gave, or none.

**Letting it go** with `thread.discard` leaves its messages where they are.
Suggestions of tasks that came from it are skipped, and open tasks are set aside, in
whatever plan they are. Ask `tasks.counts` before how many are in another one. Open
[decisions](#decisions) from it are dropped, and those that the user made are set aside.

**Taking that back** is `thread.restore`, with a `ById`. It answers with a
`Versioned<RestoredThread>`. The thread is open as it was before, and agents are
shown the same. Tasks that were set aside are back, and what was skipped stays
skipped. `tasks` counts them, and `tasks_elsewhere` those of them that are in another
plan than that of this session. If the line that it branched from is over by now, `into` and `rerouted`
say where its result goes instead. `thread_not_discarded` is the answer for every
other thread: one that came back or was handed off has left something elsewhere.

| Event | `data` |
|---|---|
| `thread.merged`, `thread.handed_off` | `session_id`; `mode`; `outcome`, the status of the thread; `message_id` of the result, with `into_session_id` and `into_thread_id`; `draft_edited`, which is null when there was no draft or the engine was started again since; `header_version`; and what the lines on top are made from |
| `thread.discarded` | `session_id` and `outcome` |
| `thread.restored` | `session_id` |

The message has no event of its own.

### A reply as it is written

Pieces of a reply come as live messages of the kind `message.delta`. They are not
in the event log, are not logged anywhere and go only to clients that are
subscribed:

```json
{ "push": "live", "kind": "message.delta", "payload": {
  "session_id": "...", "thread_id": null, "message_id": "...", "round": 0,
  "at": 12, "text": "and so on" } }
```

`at` is how much text of this reply comes before the piece, counted as JavaScript
counts the `length` of a string. A `streaming` message from `message.list` and
`message.get` has the whole text so far as its `body`.

`round` is 0 for every agent that reads no files. One that does can say something
before it looks, such as "Let me read that", and what it says afterwards is a new text
with a higher `round`, which begins at 0 again. The new text takes the place of the
one before, and only the last one is kept. So leave the text where it is until the
first piece of the next one comes, and nothing jumps while the agent reads. A
`streaming` message has the `round` of its `body`, or none for the first.

To join in the middle of a reply:

1. Subscribe, and wait for the answer.
2. Ask for the messages.
3. For each piece, compare its `round` with that of the text you have. A higher one
   begins a new text, and a lower one is over. In the same round compare `at` with the
   length of the text you have. If they are equal, append it. If `at` is smaller, you
   have the piece already.

Nothing is missed this way: the text so far and the pieces are kept together, so
every piece is either in the answer to 2 or arrives. If `at` is ever larger, step
1 came too late. Ask for the message again.

When `message.completed` or `message.interrupted` arrives, the message is stored
and `message.get` has all of it. It can have more than the pieces did if the
client was told to fetch its state again.

### How full an agent is

A model reads all of a conversation again for each reply, and it can only read so
much. `context.meter` says how much that is by now, for each agent that can reply
in the main line of a session or in one of its threads. The types are in
`context_meter.ts`. It sends nothing, costs nothing and stores nothing.

The answer comes from the very request that the agent would be sent next.

- `tokens` is all of it, and `parts` is what each part of it has: the persona, how
  to read a conversation and what an agent can do, what the user says about
  themselves, what was said, what came back from threads, and tasks. Together the
  parts are always `tokens`.
- `basis` is `counted` when `tokens` is what the provider said about the last
  reply of this agent, and nothing but that reply was said since. Everything else
  is an `estimate`. The parts are always Goober's estimate, because no provider
  counts them one by one.
- `count` is what the estimate goes on from, if there is something. An earlier
  count is still a good beginning when only a little has changed since, such as a
  persona in a long conversation, or after the engine was started again. It is of
  no use, and null, when the model is another one or something was deleted.
- `last_reply` says whether the provider counted the last reply. Some don't.
- `window` is how much the model can read at most. It is null when nobody has told
  Goober, and then `nearly_full` is false.
- `nearly_full` begins at 80 percent of the window. That is also when a message
  has it in `message.context`, which is what was known when its reply began.

Agents who are archived, and coding tools, are not in the list.

An agent that can read files has the list of its tools in every request, and that is
in what it can do. What it reads is in none of these numbers, because the next request
begins without it. In a message that read files, `message.context` is about its first
request.

No event says that these numbers have changed. Ask again after a `turn.*`,
`burst.*` or `message.*` event of the line, but not after `message.part_saved`,
and after one about an agent, a profile, a project, a session, a thread or a
price. Leave lines alone that nobody looks at.

### How a reply ends

`end` is null when the model was simply done. Otherwise `end.code` is one of:

| Code | Message | Meaning |
|---|---|---|
| `max_tokens` | complete | It reached the longest reply allowed. If it is short all the same, `short_reason` is `length_limit` |
| `context_window`, `refusal`, `other` | complete | The model ran out of room, declined, or ended for a reason of its own |
| `stopped` | interrupted | By `burst.stop` |
| `engine_stopped` | interrupted | The engine ended first |
| `too_long` | interrupted | Over 400,000 bytes |
| `context_full` | interrupted | The conversation is longer than the model can read. Start a new session |
| `reading_off` | interrupted | The user turned off reading files while the agent was at it, so nothing more was sent |
| `documents_off` | interrupted | The user turned off plan documents for this agent while it was at it, so nothing more was written or sent |
| `agent_changed` | interrupted | The agent got another provider, model or address after it had used a tool, so nothing more was sent |
| `sign_in_changed` | interrupted | The user signed in to ChatGPT again after the agent had used a tool that writes plan documents, so nothing of the reply went out with the new sign-in. An agent that has only read begins its reply again, and there is no such end |
| `no_answer` | interrupted | The agent used tools and then ended without a word, also when it was asked for the answer alone |
| `auth` | interrupted | The provider refused the key |
| `rate_limited`, `overloaded` | interrupted | `retry_at` says when to try again, if the provider did |
| `plan_used_up` | interrupted | The user's plan has nothing left. `retry_at` says when it has again, if the provider did. The burst waits, see [Questions](#questions) |
| `plan_pays_by_key`, `plan_paid_by_key`, `plan_signed_out`, `plan_tool_not_clean`, `plan_tool_not_allowed`, `plan_tool_not_safe`, `plan_tool_silent`, `plan_tool_unfit` | interrupted | The program that answers for a [plan](#the-claude-plan) did not do what it should. With `plan_paid_by_key` the reply may have been paid with an API key. The burst waits as well |
| `plan_call_unreadable` | interrupted | The model of an agent on a [plan](#the-claude-plan) asked for a file or a document in words that are no JSON. Its program would let it try again without asking Goober, so the reply ends. The burst waits as well |
| `chatgpt_usage_unknown`, `chatgpt_not_eligible`, `chatgpt_not_allowed`, `chatgpt_unsupported`, `chatgpt_unavailable`, `chatgpt_signed_out`, `chatgpt_sign_in_again`, `chatgpt_unreachable`, `chatgpt_off`, `chatgpt_keychain`, `chatgpt_setting_unread` | interrupted | OpenAI, or the sign-in with ChatGPT, did not let a reply on the ChatGPT plan go on. The burst waits as well. See [CHATGPT.md](CHATGPT.md#replies-and-models-read-on-2026-12-27) |
| `chatgpt_failed`, `chatgpt_incomplete` | interrupted | OpenAI ended a reply on the ChatGPT plan before it was whole |
| `billing`, `model_not_found`, `rejected`, `provider_failed`, `redirected`, `unreachable`, `interrupted`, `timed_out`, `bad_response`, `bad_key` | interrupted | Other trouble with the provider. `status` is its HTTP status for `rejected`, `provider_failed` and `redirected` |

What a provider wrote about an error is never passed on, because it can quote the
request. An interrupted reply keeps the text it has. Without any, `body` is null
and no agent is shown it. One agent's trouble does not keep the next one from its
turn, except for the codes that begin with `plan_`, and those with `chatgpt_` after
which the burst waits.

### After the engine ended

While a reply is being written, what is new of it is stored every two seconds. So
if the engine dies, two seconds of text are lost at most, and the next engine
marks the reply `interrupted`. If the engine is asked to stop, it stores all of
it first. What an agent said before it looked at a file is never taken for its reply.

Messages that were waiting go on waiting, because Goober does not spend money by
itself when it starts. They have their turn when the user says something new in
that main line or thread, or with `session.send_waiting`, which is for all of the
session.

### Limits

There are two for what costs money, and neither has a default. Two more are for
[plans](#plans). `burst_ask` is for one burst: a request
that could bring it above the amount is held back and the user is asked.
`daily_stop` is for everything the engine sends on a calendar day, so also drafts
and `provider.test`: what could bring the day above it is not sent. Each can be
`off`. Until the user has chosen both, everything that would send a request
answers `limits_not_set`, and `session.send_message` does not store the message.
A change counts from the next request on.

Before each request the most it can cost is set aside, which is a full reply and
every byte of new text as a token. Text is not new when the provider has said how
long it is, to the same agent in the same session, so most of what a thread begins
with is not. When the request has ended, the real cost takes that
place. While a limit is on, a model without a known price cannot be used; enter
one with `price.set`.

`cost.basis` says what an amount is: `measured`; `estimated`, when the provider
did not report everything and the amount is the most it can have been; or
`unknown`, without an amount, because the model has no price. It is `plan`, also
without one, when a monthly plan of the user's has paid, and nobody has seen
otherwise, or when the plan has refused it and nothing was answered. A reply for a
plan that something else can have paid for is `unknown`: it can have cost money, and
nobody knows how much. A reply on a ChatGPT plan is `plan_or_credits`, again without
an amount: one of the two has paid, and OpenAI never says which. It is not counted in
`unpriced`, because nothing is missing that somebody could enter, and the limits for
plans hold it like any other. An app that doesn't know the word can say that the cost
is unknown. What a LiteLLM proxy reports is
`estimated` as well when it is more than the request could have used, and then no
tokens are stored.

A day begins when the date where the user is becomes later than it ever was. When
the clock is set back or the user travels west, the day goes on. A date that was
three days or more ahead is corrected, and the total stays. What was set aside is
stored before a request leaves, so the total is never too low after a crash. Only
a power cut can undo the last moments of it, like everything else in the log.

### Plans

An agent whose provider is `claude_plan` answers with a monthly plan that the user
has. What one of its requests costs nobody can say, so they are counted instead. A
reply is one request, and one more for each time that the agent looks something up
on the way. A draft is one, and so is `provider.test`.

`limits.get_plan` and `limits.set_plan` have two limits for that, in requests.
`burst_ask` is for one burst: when it has sent that many, the user is asked before
the next one. `daily_stop` is for a calendar day, the same one as for the limits in
dollars. Each can be `off`, and neither has a default. Until the user has chosen
both, nothing is sent to a plan, and the answer is `plan_limits_not_set`.

The two kinds have nothing to do with each other. Somebody who has only agents on a
plan needs no limits in dollars, and in a session with both kinds each request is
held against its own. `session.send_message` looks at the agents that are asked
first. One that is asked later, by another agent, is held back with a question.

A request is counted before it leaves. It is taken back only when the provider has
clearly refused it, so after a crash the count is never too low. On the
`claude_plan` that means that the program has read nothing of it. A reply there that
ends with `max_tokens` counts for two, because the program can have asked once more
before it was ended.

`usage.today`, `usage.session` and what an agent did today have the number in
`plan_requests`. Every request to a plan is in it and counts for its limits, whoever
has paid for it in the end. Those with an `unknown` cost are in `unpriced` as well, so
the amount beside it is not all that was spent. A request that is still under way is
not: who pays for that is known at its end. In a preview of something that an agent would write, `on_plan` says
that a plan pays. Send it back as `shown_on_plan`: who has agreed to use the plan has
not agreed to pay, and the other way round.

No other provider and no key is ever used instead of a plan that is used up.

Only a few replies are written at once on a plan. While one waits for its turn,
`waits_for_place` of its burst is the agent, and nothing is counted for it yet.

### The Claude plan

For an agent with the provider `claude_plan` a program answers that the user has
installed and signed in to. Goober never sees that sign-in. The types are in
`claude_plan.ts`.

The state says whether the user has turned the plan on, whether the program is one
that Goober starts, and how it is signed in. It has no text of the program's.
`tool` is `not_original` when the file is not as its maker has signed it, and also
when it is a script that starts the program. It is `not_safe` when somebody else on
the Mac can change the file or a folder that it is in.

`sign_in` is `plan` for the only kind that agents answer with. With `key` each reply
would cost money, so Goober sends nothing. `plan` is the name of the plan, and null
for one that Goober does not know. Agents answer with that one as well.

To sign in, the user runs `CLAUDE_SIGN_IN` from `constants.ts` in a terminal, which
is the program's own command. Nobody reads what it prints there. When it has ended,
ask for the state again.

### Usage credits

When the Claude plan is used up, it can go on with usage credits, which the user pays
for beside the plan. The program says so once a reply has begun to use them. That
reply goes on to its end, and nothing else starts without a yes. An answer that begins
although the plan has refused it is paid with credits too.

- The yes is `burst.continue` for the question `plan_usage_credits`, and there is no
  other way to give one. It is good for the session of that question, with all of its
  threads. Every other session has a question of its own, and a yes in one leaves
  those in all others open.
- It is good until `plan.resets_at` of that question or for 24 hours after the click,
  whichever is first. It ends before that when a reply says that credits don't pay any
  more, and with `session.purge`. When the plan is used up another time, the user is
  asked again. The engine keeps it in memory only, so it is gone when that ends.
- **No limit in dollars counts what credits cost**, because the program doesn't say it.
  Their `cost.basis` is `unknown`, and only the limits in requests hold them. A
  question about credits has to say so.
- A draft is made in a session: `thread.merge.draft`, `handoff.draft` and `tasks.check`
  run when that session has a yes. Without one they are refused with
  `plan_usage_credits`, and nothing is sent. The offer of `handoff.draft_price` also says
  that credits would pay, and its click has to give that back. `provider.test` is in no
  session and is always refused then.

`used_up.credits` of the state is one value for the plan. `no`: nothing has said that
credits are used. `asks`: they are, and no session has a yes. `allowed`: at least one
session has one. The engine knows about credits only what a reply has said, so after
its start one reply can use them before anybody is asked.

To say what the next reply in a session is paid with, ask `claude_plan.used_up` with its
`session_id`. `used_up` is null as long as nothing says that the plan is used up. Then
`credits` is about this session only, and `yes_until` is when a yes in it ends. Without a
`session_id` it is about one that has yet to begin. The answer comes from memory: no
program is started, and it says nothing about the sign-in. Nothing is pushed when it
changes, so ask when the session is opened, after each reply that has ended wherever that
was, after a yes, at the time that the last answer named, and once more after a new
connection. Don't keep a yes in the client: the engine may have forgotten it.

### Models by name

`models.list` gives the models of one provider that Goober knows by name, in the
order in which people see them. The types are in `models.ts`. The list comes with
the app, and nobody is asked for it: `as_of` is the day on which the price of a
model was read from the provider's page. One model of each provider is `usual`,
the one to start with. The `rates` are the user's own where they entered a price.
They are null for `claude_plan`, whose models have no price. Its names are short
ones, each for the newest model of its kind.

For `chatgpt` OpenAI says which models there are, to whoever is signed in. The order is
OpenAI's, none is `usual`, there are no `rates`, and `as_of` is the day on which it was
asked.

**OpenAI is asked only with `ask: true`.** Send that when the user opens the list,
wants to look again, or starts a session with the agent that Goober offers to somebody who
has none, and never at a start, at a new connection or for a page that is only looked at:
the request goes out with the user's sign-in, which can be renewed for it. With
`ask` the first call after a sign-in or a start of the engine waits for OpenAI. After that
the answer comes from memory, and a list that is over an hour old is renewed in the
background. Without `ask` the answer is what is known by then, however old it is, and
nothing leaves the Mac. For every other provider `ask` changes nothing.

Where there is no list, `models` is empty and `missing` says why. It is never an error of
`models.list`.

| `missing` | What it says |
|---|---|
| `chatgpt_not_asked` | Nobody has asked OpenAI since the sign-in or since the engine has started |
| `plan_limits_not_set` | The limits for plans aren't chosen, and nothing is sent before that |
| `chatgpt_off`, `chatgpt_signed_out`, `chatgpt_sign_in_again`, `chatgpt_keychain`, `chatgpt_setting_unread`, `chatgpt_not_eligible`, `chatgpt_not_allowed`, `chatgpt_unavailable` | As in [Questions](#questions) |
| `chatgpt_unreachable` | OpenAI could not be reached, to renew the sign-in or for the list |
| `chatgpt_failed` | None came for another reason, and it can come the next time. The log of the engine has the code |

The assistant can't set `ask`, and a tool outside of Goober gets no list for `chatgpt` at
all, because the answer says whether somebody is signed in. Both are refused with
`models_not_for_tools`.

An agent stores the `id`. An id that is not in the list works just as well. The
list of `litellm` is empty, because what a proxy calls its models is up to whoever
runs it.

### Waiting for a place

On the `claude_plan` two replies are written at once, in all of Goober. The next one
waits until one of them is over. Nothing is asked and nothing is counted meanwhile,
and `burst.stop` ends it. The burst is `running` then, with the agent in
`waits_for_place`. When that changes there is a live message to whoever is
subscribed, and no event:

```json
{ "push": "live", "kind": "burst.place", "payload": {
  "session_id": "...", "thread_id": null, "burst_id": "...", "agent_id": "..." } }
```

`agent_id` is null when it does not wait any more, whatever comes next.

### Questions

When a request is held back, the burst is `waiting` and has a `question`:

| `question.code` | What has to happen |
|---|---|
| `ask_to_continue` | The user says yes to `reserve_micro_usd`, the most this request can cost |
| `daily_stop` | The limit is raised, or the next day comes |
| `price_unknown` | Somebody enters a price, or both limits are turned off |
| `no_key` | A key is stored. A key that the provider refuses is `auth`, see above |
| `no_address`, `model_not_chosen` | The user enters an address for LiteLLM, or chooses the agent's model there |
| `keychain_denied`, `keychain`, `secret_store_failed` and others | The Keychain has to give the key |
| `provider_unavailable` | The engine could not set up a connection. Its log says more |
| `plan_ask_to_continue` | The user says yes to `plan.more` more requests to the plan, for all agents of this burst together |
| `plan_daily_stop` | The limit for plans is raised, or the next day comes |
| `limits_not_set`, `plan_limits_not_set` | The user chooses the two limits that hold for this agent |
| `plan_used_up` | The plan has usage again, which is at `plan.resets_at` if the provider has said so |
| `plan_usage_credits` | The user says yes to usage credits, which cost money, because the plan is used up. It holds for this session with its threads, see [Usage credits](#usage-credits) |
| `plan_off` | The user turns the plan on |
| `plan_tool_missing`, `plan_tool_too_old`, `plan_tool_not_original`, `plan_tool_not_safe`, `plan_tool_silent` | The program that answers for the plan has to be there, and be one that Goober starts. See [the Claude plan](#the-claude-plan) |
| `plan_signed_out`, `plan_other_sign_in`, `plan_pays_by_key`, `plan_paid_by_key` | The user signs in to the program with their plan |
| `chatgpt_off` | The user lets agents use the ChatGPT plan again |
| `chatgpt_signed_out`, `chatgpt_sign_in_again` | The user signs in with ChatGPT |
| `chatgpt_unreachable`, `chatgpt_keychain`, `chatgpt_setting_unread` | The sign-in could not be renewed or read. Trying again can help |
| `chatgpt_usage_unknown`, `chatgpt_not_eligible`, `chatgpt_not_allowed`, `chatgpt_unsupported`, `chatgpt_unavailable` | OpenAI turned the request away, see [CHATGPT.md](CHATGPT.md#replies-and-models-read-on-2026-12-27). Trying again, or another model for the agent |
| `plan_tool_not_clean`, `plan_tool_not_allowed`, `plan_tool_unfit` | The program did not do what Goober needs. Another version or other settings of the organization can help |
| `plan_call_unreadable` | The model asked for something in a way that nobody can read. Trying again can help |

`plan_used_up` comes after a request was refused, and that is in the conversation
as well. So do `plan_pays_by_key`, `plan_paid_by_key` and those in the last two rows:
the reply that ended has the same code. `plan_tool_silent`, `plan_tool_not_safe` and
`plan_signed_out` can also come in this way, and all those with `chatgpt_`. The
questions about a plan have their numbers in `plan` and no amounts.

`burst.continue` tries again, with the `id` of the question. A yes is for one
request and up to the amount that was shown, and with a plan for as many requests as
were shown. If two clients answer the same
question, one of them gets `question_answered`, and the request is sent once.
The request can be held back again, which is a new question with a new `id`.
`burst.stop` is the no.

**A reply that can take several requests**, because its agent reads files, is asked
about once. The question has `reply` then, `reserve_micro_usd` is the most that all the
rest of the reply can cost, and a yes is for all of that. It never lifts the daily
stop. There are three answers:

| | |
|---|---|
| `burst.continue` | It goes on where it was, for up to `reserve_micro_usd` more |
| `burst.answer_now` | It answers with what it has, for up to `reply.answer_micro_usd`. Offer it only when that is not null: otherwise the answer is `answer_not_offered` |
| `burst.stop` | The burst ends |

Say it like this: "@sage has read 5 files for $1.70. Go on for up to $4.00 more for this
reply, answer with what it has, or stop?" The amount is the most and no estimate. A
reply that would need more asks again before it goes on.

With a plan each of its requests is one of `plan.used`, so `plan_ask_to_continue` can
come in the middle of a reply too. `reply` has no amounts then, and there is no
`burst.answer_now`: a yes is for `plan.more` requests, and it goes on where it was. After
`plan_used_up` that reply is over, with what was written for it, and a yes is for a new
one that begins with nothing.

What the agent has read is kept for 30 minutes while the question is open. Then comes
`burst.let_go`, and a yes begins the reply again, in the same message.

On the Claude plan a program waits for the answer too. That takes 20 minutes at most, and
the app isn't told when it is over: a yes starts another one, which goes on where the first
one was. If the program does something by itself before that, the reply ends, and the
question goes away with `burst.withdrawn`.

### Agents that read files

An agent can look at the files of its project: it is given three tools, and one reply can
take several requests. [SECURITY.md](SECURITY.md#agents-reading-files) says what the
rules are.
The types are in `reading.ts`.

| Method | Parameters | Answers with |
|---|---|---|
| `project.agent_reading` | `ById` | `Versioned<ProjectReading>` |
| `project.set_agent_reading` | `SetAgentReading` | `Versioned<Project>` |
| `agent.file_access` | `ById` | `Versioned<AgentFiles>` |
| `agent.try_files_again` | `ById` | `Versioned<AgentFiles>` |
| `message.files_read` | `ById`, the message | `Versioned<FilesRead>` |

**Before the first time.** `agent_reading` of a `Project` is `not_told` until the user
was asked. Agents answer without files as long as it is, so a message can be sent all the
same. Show the `places` of `project.agent_reading`, which are all that would get what is
read, and send the user's yes or no with `project.set_agent_reading`. Only the app's own
connection can call that. `project.create` takes the answer as `agent_reading`, if the
user has seen this before the project is made.

> They can't change anything. What they read is sent to Anthropic. Goober leaves out
> files that git ignores and hides most secrets, but it can't find every one.

For a proxy name its address, "which passes it on". When one of the places is `chatgpt`,
show `training` of `chatgpt.sign_in_notice` with it, and the link to OpenAI's page about
its data controls, as [before the sign-in](SECURITY.md#signing-in-with-chatgpt).

**After a yes.** It holds for agents that come later too, and the engine asks nobody
again. So say it when one of them brings a company that wasn't there: it joins a session,
the project or its channel, the project moves, or an agent gets another provider.

> Sol can also read the files of Pond. What it reads goes to OpenAI.

**Whether an agent can.** `can_read` is `yes`, `no` or `unknown`. Nobody knows that of
every model, least of all behind a proxy. An agent of whom it is not known is given the
tools, and when they are refused it goes on without them, in the same reply and without an
error. From then on it is `no`, with `why_not` as `refused`. `agent.try_files_again` makes
that `unknown` again and sends nothing. A `no` with `route` comes with the app: the company
has no tools for this model on the way that Goober takes. An agent on the
[Claude plan](#plans) is always `yes`, and one on the ChatGPT plan is `unknown` until a
model has used a tool or was refused for them. What is known counts for one model at one
address.

**While it reads.** The message has `reading`, with how often the agent has looked and at
how many files and folders. It is there from the first `agent.read` on. Get the message
again when that comes.

**Afterwards.** `message.files_read` has the names, and which lines of each. They are gone
when the message is purged, and then `purged` is true. The numbers stay.

**What was written after that.** `after_reading` is true for every message that an agent
wrote after files were read in the same burst, by itself or by another agent, or after the
user sent a [skill](#skills), in any burst from then on, and for the [tasks](#tasks) and
[decisions](#decisions) in it. Somebody can have put a text into a file
to be repeated there. So open no link in such a message without asking, say it beside such a
task or decision, and let nobody choose an answer of such a decision with a key alone.

**The cost** of a message is that of all requests for its reply together. When that of one
is `unknown`, all of it is, without an amount. It is `plan` only when the plan has paid for
every one of them, and `plan_or_credits` when that is not known of some. When a plan and a
key have each paid for a part, because the agent was changed while the reply waited, it is
`unknown` too.

| Event | About | When |
|---|---|---|
| `project.agent_reading_set` | project | The user said yes or no |
| `model.tools_seen`, `model.tools_forgotten` | model_tools | It is known now whether the model `data.model` takes tools, or not any more. Read `agent.file_access` again |

### Agents that write plan documents

An agent whose `plan_documents` is true can read and write the [plan
documents](#plan-documents) of its session while it replies.
[SECURITY.md](SECURITY.md#agents-and-plan-documents) says what the rules are.
`agent.set_plan_documents` turns that on and off for one agent. It is off for a new one,
and only the app's own connection can call it. It has nothing to do with files: an agent
can have both, and then one reply uses both.

**What a reply wrote** is in `documents` of its message: each document once, in the order
in which the agent began with it, with the title that it has now. `version` is the last one
that this reply made. It is null when the reply only suggested a change, which waits for
the user. The field is left out when there are none. It comes from what is stored and not
from what the agent says, so show it when the reply was stopped or broke off. A stop waits
for the document that is being written, so nothing is added after the reply has ended.

| Event | About | When |
|---|---|---|
| `agent.plan_documents_set` | agent | The user turned it on or off. `data.on` says which |

### Names

Agents see each message under the name its author had when it was written. A
handle that was purged is shown as `agent-` and the end of the agent's id. The
user is shown under what they want to be called, or else their name, written as a
handle: spaces become dashes, letters lose their accents, and other characters go.
If nothing is left, or an agent in the session has that handle, it is `user`, or
`user-2` and so on.

### Deleting text

`message.purge` deletes what one message says, for good, with the names of the files that
its agent has read for it. `session.purge` does it
for everything that was said in a session and its threads, with their titles. It
also takes away how the tabs of the session were arranged, with the paths of the
files among them. Programs that run there go on, without a tab. Messages stay in
their places, with a placeholder that agents see too. What the user says about
themselves belongs to the profile and stays: for a message with the `note`
`profile` the answer is `profile_text`.

A message cannot be deleted while somebody is writing who is shown it. That is
while there is a burst, running or waiting, or a draft in the line that it is in,
in a thread that begins with it, at any depth, or in a line where such a thread
came back as a whole. What goes on elsewhere in the session is no obstacle, and a
message that waits for its turn can always be deleted. `session.purge` has to wait
for everything in the session. The answer is `session_busy` then.

A thread that came back as a whole is not a copy. What is deleted in the thread is
gone where it came back to, and everywhere that came back to since.

`copies` lists texts that were made from what is gone and can repeat it: recaps
and notes from the threads that had it, what was made from those in turn, in other
sessions too, and instructions of coding runs. They are still there. Say so to the
user, and offer to delete them as well: with `copies` set to true in the request
all the messages among them go at the same time, or nothing does. That waits until
nobody is writing who is shown one of them. Instructions of coding runs stay, and
are listed. A [plan that waits](#handoff) for a run is no such record, because nobody
has got it. When it would be listed it goes, and so does each one from the plan of a
session that is deleted: those sends come back with `content_purged`.

Suggestions of [tasks](#tasks) go with the message that they were made from. A
task that the user accepted stays and is listed with the kind `task`. With
`copies` it loses its text too, and is dropped if it was open. `tasks` has both
numbers. Ask `tasks.counts` for them before, to tell the user.

With a session goes its plan. Every task that was in it is in none then, also one that
came from elsewhere or that the user added. `tasks` has them in `left_without_plan`,
and `tasks.counts` in `in_plan` before.

A [decision](#decisions) without an answer that counts goes with the message that asked,
also one that the user has opened again or dropped. One that the user made stays and is
listed with the kind `decided`, each message that told agents of it with the kind
`decision`, and each coding run that was given it as `brief`. A message that only told of
a decision takes none with it. If that one is open again or dropped by now it is listed
with the kind `undecided`. With `copies` all but the runs lose their text too, which has
to wait until nobody is writing where one of these messages is shown. `decisions` has the
numbers.

A [plan document](#plan-documents) that an agent wrote in what is deleted, or wanted to
change there, is listed with the kind `document`. It stays, also with `copies`: delete it
with `docs.purge`. With a session goes its plan, and every document that was in it is in
none then.

A [comment on a change](#comments-on-the-lines-of-a-file) that agents got in what is
deleted is listed with the kind `comment`. It stays, also with `copies`: delete it with
`review.delete`.

Deleting a message that stands for a whole thread takes it out of that line. The
thread still has its messages and is listed with the kind `thread`.

`finished` and `blocked_by` mean the same as when
[a project is purged](#purging-a-project). A purge reaches no text that was sent
to a provider.

### Errors of the chat

| Code | When |
|---|---|
| `message_not_found`, `burst_not_found`, `session_not_found` | There is none with this id, or it is not an id |
| `message_empty`, `text_too_long` | |
| `client_id_invalid` | Not an id: see [Sending again](#from-a-message-to-the-last-reply) |
| `client_id_reused` | Another message was sent with this `client_id`, with another text or in another thread |
| `skill_not_in_message` | The text doesn't begin with a slash and the name of the skill |
| `skill_not_found` | There is none with this name in that place, or the folder is not one of the session's project |
| `skill_too_large` | It is longer than `SKILL_LIMITS.bytes`, or than `SKILL_LIMITS.filled` with what the user wrote |
| `skill_not_text`, `skill_holds_key` | The file isn't text in UTF-8, or has a private key in it |
| `skill_not_readable` | It is no regular file, a link leads to where none may lead, or the user has no permission |
| `skill_only_by_user` | The message is somebody else's |
| `skills_timeout` | The drive didn't answer |
| `message_without_skill` | `message.skill` only: none went along, or it was deleted |
| `session_closed` | Nothing can be sent in it, no thread can branch, and what a thread there can still do is be let go |
| `thread_not_found` | This session has none with this id |
| `thread_parked`, `thread_closed` | Nothing can be sent in it. Only a parked one can be opened again |
| `thread_depth_limit` | The parent is as deep as a thread can be |
| `branch_point_not_in_thread` | The message was not written in the parent named, or in the main line if none was |
| `branch_point_not_ready` | The message waits for its turn, or it or a reply before it is still being written |
| `branch_point_empty` | The reply ended before its first word. Branch from the message before it |
| `thread_empty` | Nothing was said in the thread. It can only be let go |
| `thread_busy`, `merge_target_busy` | An agent is writing in the thread that is to end, or where its result goes |
| `merge_stale`, `merge_target_changed` | It is not what the user was shown any more. Ask for a new preview |
| `price_changed` | The draft can cost more than the user was shown |
| `nobody_to_answer` | Every agent that could is archived |
| `nothing_said` | There is nothing in it that a draft could be written from |
| `limits_not_set`, `plan_limits_not_set` | The user has to choose both limits first, in dollars or for plans |
| `paid_by_plan` | A provider with a plan has no price to set |
| `question_answered` | The question is not open any more |
| `answer_not_offered` | This question has no `reply.answer_micro_usd`, so there is only yes or no |
| `session_busy`, `profile_text` | See [Deleting text](#deleting-text) |
| `amount_too_large` | A limit or price above a million dollars |
| `number_too_large` | A limit for plans above `CHAT_LIMITS.planRequests` |
| `provider_unknown`, `model_invalid` | |
| `context_full` | The conversation is longer than the model can read, so it can write no draft |
| `price_unknown`, `daily_stop`, `plan_daily_stop`, `no_key`, `no_address`, `model_not_chosen`, `provider_unavailable`, and the codes of the Keychain and of a `PlanTrouble` | `provider.test`, `thread.merge.draft`, `handoff.draft` and `tasks.check` only, for which nobody is asked |

### An engine for tests

`cargo build -p goober-engine --features test-providers` makes an engine for
end-to-end tests. It has none of the three companies and no plan, keeps API keys in memory until
it ends, and names `fake` among its capabilities. A script that saves a key looks for
that first, or calls a method that only this engine has, such as `fake.reading`: any
other engine uses the real Keychain. A LiteLLM proxy it asks for real,
but only on this Mac, so a test brings a stand-in of its own. Everything else is the
same. A
release build has none of this, which `scripts/check-release-features.sh` makes
sure of.

Start it with a fresh `GOOBER_DATA_DIR`, as any engine. The test opens a control
connection of its own beside the app's, with the token from the same directory,
and says what the providers are to do. `scripts/lib/engine-client.ts` is a client
for that, and `scripts/test-crash-midstream.sh` uses all of it.

| Method | What it does |
|---|---|
| `fake.script` `{provider, replies}` | Each reply is for one request, in order. A request without one fails with `bad_response` |
| `fake.more` `{provider, ...}` | Goes on with the oldest reply that is open |
| `fake.requests` `{provider}` | The requests so far: model, system texts, blocks, breakpoints and longest reply, the names of the `tools`, whether it is the `last` one of a reply, and in `rounds` each call so far with its `answer` |
| `fake.documents` `{hold}` | With `hold` whatever is about to be written into a plan document waits until it is false. Answers with how much of that is `held` |
| `fake.reading` `{live, holds_for_ms, call_ms, search_ms}` | With `live` agents are given the tools for files, as in every engine, and without it nobody is. The others are how long a reply keeps what was read while a question is open, how long one look can take, and how long a search can go through files. Without `search_ms` that is `call_ms` too |
| `fake.today` `{day}` | Stops the calendar on this day, counted from 1 January 1970 |
| `fake.chatgpt` `{port}` | From now on requests for `chatgpt` go to a server on this port of 127.0.0.1, which stands for OpenAI's, with the token of a sign-in. `fake_chatgpt.stub` does the same for the sign-in. Before that `chatgpt` is a fake like the others, needs no sign-in, and has no list of models |
| `fake.tasks` `{fault, read}` | From now on reading suggestions out of a message goes wrong with a `fail` or a `panic`, or works with `none`. Then it reads the message `read`, if there is one |
| `fake.decisions` `{fault, read}` | The same for a question to the user |
| `fake.claude_plan` `{folders, ...}` | From now on a program called `claude` in one of these folders answers for `claude_plan`, whoever has signed it, and no other place is searched. Before that it is a fake like the others, and its program is missing. `crates/goober-engine/tests/fixtures/claude_plan/stand-in.sh` is one to use |

`provider` is `anthropic` if it is left out. A reply has these fields, all of them
optional:

```json
{
  "text": ["Piece by ", "piece"],
  "usage": { "input": 100, "output": 10, "cache_read": 0, "cache_write": 0 },
  "asks": [{ "tool": "read_file", "arguments": { "path": "README.md" } }],
  "stop": "max_tokens",
  "open": true,
  "error": { "code": "rate_limited", "retry_after_ms": 30000 }
}
```

With `asks` the model wants to look at something after its text, and what comes of it is
in the next request. With `open` the reply does not end, and `fake.more` with the same
fields goes on with it. With an `error` and no text the request is refused; with text, the reply
breaks off after it. An error's `code` is one from [the table](#how-a-reply-ends),
`rejected` and `provider_failed` take a `status`, and `plan_used_up` takes
`resets_in_ms`. The user still has to choose limits and store a key, which can be
anything. `claude_plan` and `chatgpt` need no key, only the limits for plans.

## Tasks

What is to be done in a project. Every session has a plan of its own, and a task is
in one of them or in none. The types are in `tasks.ts`, and [TASKS.md](TASKS.md) says
what a task is and how agents suggest one.

| Method | Parameters | Answers with |
|---|---|---|
| `tasks.list` | `ListTasks` | `Versioned<TaskList>` |
| `tasks.past` | `ListPastTasks` | `Page<Task>` |
| `tasks.get` | `ById` | `Versioned<Task>` |
| `tasks.versions` | `ListTaskVersions` | `Page<TaskVersion>` |
| `tasks.blocks` | `ListTaskBlocks` | `Page<TaskBlock>` |
| `tasks.counts` | `CountTasks` | `Versioned<TaskCounts>` |
| `tasks.add` | `AddTask` | `Versioned<Task>` |
| `tasks.edit` | `EditTask` | `Versioned<Task>` |
| `tasks.accept` | `AcceptSuggestion` | `Versioned<Task>` |
| `tasks.drop`, `tasks.mark_done` | `TaskAt` | `Versioned<Task>` |
| `tasks.restore` | `ById` | `Versioned<Task>` |
| `tasks.reorder` | `ReorderTask` | `Versioned<Task>` |
| `tasks.move` | `MoveTask` | `Versioned<Task>` |
| `tasks.set_deps` | `SetTaskDeps` | `Versioned<Task>` |
| `tasks.check.preview` | `PreviewTaskCheck` | `Versioned<TaskCheckPreview>` |
| `tasks.check` | `CheckTasks` | `Versioned<TaskCheck>` |
| `tasks.review` | `ReviewTasks` | `Versioned<TaskReview>` |
| `tasks.leave_out` | `LeaveOutTask` | `Versioned<TaskReview>`, another one |
| `tasks.confirm` | `ConfirmTasks` | `Versioned<TasksConfirmed>` |
| `tasks.of_run` | `ById`, the run | `Versioned<RunTasks>` |
| `project.set_tasks_suggest` | `SetTasksSuggest` | `Versioned<Project>` |
| `project.tasks_suggest_price` | `ById` | `Versioned<TasksSuggestPrice>` |

**The scope.** `tasks.list` and `tasks.past` take a `scope`: `{"session": id}` for the
plan of a session, `"none"` for the tasks that are in no plan, and `"all"`. Each task
has its `plan_session_id`, which is null when it is in none. `session_id` is where it
came up, and says nothing about whose plan it is in. `outside_scope` counts the open
tasks beside the ones that were asked for, without those that are set aside. Say of
`no_session`: "They can't be handed off until you move them."

**Moving a task.** Send with `tasks.move` in which plan the user sees it,
`from_session`, and where it goes, `to_session`. Null is no plan, and neither can be
left out. When it is in another one by now nothing is done, and the answer is
`task_moved`. For an Undo send the same with the two exchanged, when the user clicks
on it. Say in the question or beside the button that a build that was confirmed has to
be confirmed again.

When a task comes after one that is in another plan, that one is in `after_elsewhere`.
Say "in another plan". A suggestion with `named_elsewhere` was meant for a task of
another plan: say "named task #N, which is in another plan" instead of "which can't be
changed". When the `target` of one is `elsewhere` it can only be skipped.

`tasks.counts` of a thread says how many tasks are set aside when it is let go, and
with `open_elsewhere` how many of them are in another plan than that of its session.
Of a session it says with `in_plan` how many tasks are in no plan when it is purged.

**Pass the `revision` that the user has seen.** A text can have changed since it
was drawn. Then nothing is done, and the answer is `task_changed`, or
`suggestion_stale` for `tasks.accept`. For a suggestion with a `target` send
`replaces_revision` as well, the revision of that task as it was shown beside the
suggestion. Show both texts in full before you offer to accept. There is no method
that accepts several.

`tasks.accept` answers with the task that there is now. For a `replace` and a
`drop` that is the target, not the suggestion.

Every text is ready to be shown: characters that nobody sees are written out, and
`has_hidden` says that there were some. Show it as plain text. Put the same text in
an editor, and what the user saves is what they saw.

**Suggestions of a message.** `tasks.blocks` says for each message with a list what
became of it. `skipped` lines were not in the form, for `over` there was no room,
and `repeated` ones the project has or had. They are stored before the event
`burst.finished`.

**The check.** Show who would do it and the amount of `tasks.check.preview`, and
send that amount with `tasks.check`. It answers when the agent is done. With
`complete` false nothing was taken.

**The setting.** Show the amount of `project.tasks_suggest_price` before you change
it, whether it is turned on or off. `micro_usd` is null when a model has no price. With
`on_plan` a plan pays for some of it, which is not in the amount.

**Before a build.** The types are in `tasks_confirm.ts`.

1. `tasks.review` says what is in the build, in which order, and what is not, for the
   plan of the session `session_id` and the `tool` that is to be started. Show which
   ones these are. `text` is what the coding tool gets of it, to the letter. With a
   `problem` there is none, and it cannot be confirmed. The tool is not told of what is
   in `after_not_in_build`, so show it: the number and `why`. One that is `asked` is
   "asked for, not known to be done".
2. `tasks.leave_out` leaves one out, or puts it back. Go on with the review in the
   answer. The one before is over.
3. `tasks.confirm` takes the ids of the tasks that were shown to the last line, as
   `items_seen`. Send an id only when that is true. The answer has `outcome`:
   `confirmed`, with the `confirmation_id` for the start, or `tasks_changed`, with
   another review whose `changes` say what is different. Tasks that are `seen` have
   the text that the user has read already.

With the `confirmation_id` a build is started: see [Handoff](#handoff).

`tasks.of_run` has what a run was started with. `kickoff` is null for one that was
not started from the list. `start` is `unknown` when the engine ended at the moment
of the start. `left_out` is how many open tasks the user started without. `text` is all
that the tool was given, to the letter: with the fixed first line, and with the decisions
as they were then. What was deleted since is a placeholder in it, and `purged` says so. It
is null when nobody can say how it was, for example for a run of an earlier Goober with
several decisions. Say that then, and don't show what is left. `document` is the plan
document that was the brief, with its version. The run has no copy of what it said.
`sent` has the plans that the run got when it was open already, the last one first, each
with the send, the session that it is from and a `kickoff` like the other one. One that
still waits is not in it.

| Event | About | When |
|---|---|---|
| `task.asked` | task | A coding tool was started with it or got it later, `data.coding_run_id` |
| `tasks.confirmed`, `tasks.confirmation_void` | confirmation | The second one has `data.code`: `not_started`, `start_unknown`, `replaced`, `over` or `engine_restarted` |
| `tasks.kickoff`, `tasks.asked`, `tasks.not_asked` | coding run | It is about to start, its program runs, it did not start. With `data.send_id` in the first one, a plan was sent to it: that was stored, it has it, it does not get it |
| `task.added`, `task.suggested` | task | There is a new one |
| `task.edited`, `task.replaced` | task | It has another text, or is open again |
| `task.accepted` | task | The user accepted the suggestion. `data.target_id` is the task that it is for, if there is one |
| `task.dropped` | task | Dropped, or skipped with `data.skipped` |
| `task.set_aside`, `task.restored` | task | Its thread was let go, and it or the thread is back |
| `task.marked_done`, `task.deps_set`, `task.purged` | task | |
| `task.reordered` | task | It has another place. Others can have moved with it |
| `task.moved` | task | It is in the plan of `data.to_session` now and not in that of `data.from_session`. Null is none. Also when a session was purged |
| `tasks.collected` | message | Its list was read. Read `tasks.blocks` again |
| `project.tasks_suggest_set` | project | |

`data.project_id` is in all of them but the last. When one comes, read
`tasks.list` again.

### Errors of the tasks

| Code | When |
|---|---|
| `task_not_found` | There is none with this id, or not in this project's list |
| `task_changed` | It has another text than the user has seen |
| `task_moved` | It is in another plan than the user has seen it in |
| `task_wrong_state` | Nothing like that can be done to it in its state |
| `session_not_open` | The session is closed or archived. Nothing goes into its plan, and nothing in it is reviewed, confirmed or started. Its plan can be read, and tasks can be moved out of it |
| `task_limit` | There are as many to do as there can be, `TASK_LIMITS.live` |
| `suggestion_stale` | The suggestion or its target is not what the user has seen, or is over |
| `order_breaks_dependency` | A task would stand before one that it comes after. The message has the number of the other one |
| `check_stale` | Something was deleted while the agent wrote, so its answer was not taken |
| `thread_not_discarded` | Only a thread that was let go can be restored |
| `tasks_not_seen` | `items_seen` is not exactly what the review has |
| `no_tasks`, `too_many_tasks`, `task_text_deleted`, `handoff_too_large` | The `problem` of a review, and why it cannot be confirmed. The last one is also about a background that is too long |
| `preview_over` | The review or the confirmation was used, took too long, or is from before the engine started. Show it again |
| `tasks_changed` | At the start: the tasks or the coding tool are not what was confirmed |
| `tool_unknown` | There is no coding tool with this id |
| `tasks_open` | A start without tasks, and there are open ones in the plan of its session |
| `confirmation_not_found` | There is none with this id in this project |
| `confirmation_other_session` | At the start: what was confirmed is the plan of another session. It can still be used there |
| `coding_run_not_found` | |

## Decisions

Questions that agents bring to the user, and what the user chose. The types are in
`decisions.ts` and `decisions_change.ts`, and [DECISIONS.md](DECISIONS.md) says what a
decision is and how an agent asks for one. Write "Decision 3" and never `#3`, which is a
task.

| Method | Parameters | Answers with |
|---|---|---|
| `decisions.list` | `ListDecisions` | `Versioned<DecisionList>` |
| `decisions.past` | `ListPastDecisions` | `Page<Decision>` |
| `decisions.get` | `ById` | `Versioned<Decision>` |
| `decisions.blocks` | `ListDecisionBlocks` | `Page<DecisionBlock>` |
| `decisions.reply_price` | `PriceReply` | `Versioned<ReplyPrice>` |
| `decisions.answer` | `AnswerDecision` | `Versioned<Decision>` |
| `decisions.add` | `AddDecision` | `Versioned<Decision>` |
| `decisions.edit` | `EditDecision` | `Versioned<Decision>` |
| `decisions.change` | `ChangeDecision` | `Versioned<Decision>` |
| `decisions.reopen` | `ShownDecision` | `Versioned<Decision>` |
| `decisions.drop` | `ShownDecision` | `Versioned<Decision>` |
| `decisions.move` | `MoveDecision` | `Versioned<Decision>` |
| `decisions.restore` | `ById` | `Versioned<Decision>` |
| `decisions.for_handoff` | `ById`, the session | `Versioned<HandoffDecisions>` |
| `decisions.of_run` | `ById`, the run | `Versioned<RunDecisions>` |
| `project.set_decisions_suggest` | `SetDecisionsSuggest` | `Versioned<Project>` |
| `project.decisions_suggest_price` | `ById` | `Versioned<TasksSuggestPrice>` |

`decisions.add` is for a question that the user writes. Agents ask at the end of a
message, and the assistant and connected tools do it inside the engine.

**The scope** is that of the [tasks](#tasks): `{"session": id}`, `"none"` or `"all"`. It
goes by `plan_session_id`, which is the plan that a decision is in. `session_id` and
`thread_id` say where it was asked, and that stays the same when it is moved.

**Answering.** Send the `revision` that the user was shown and the `position` of the
answer. If the decision has another revision by then, is not open any more, or has lost
one of its texts, the answer is `decision_stale` and nothing is done. Read it again and
let the user look at it. Never send an answer again by yourself with a newer revision.

**An answer of the user's own** goes with `own_text` in place of `position`. It has to be
one line without characters that nobody sees, at most 200 characters long, and no answer
that is there may look like it. The decision has a new `revision` then with this answer
as the last one, and it is chosen. The others keep their positions. So `answers` can have
five. `inbox.answer` takes no text, so an item of the inbox needs this method for it.

**Editing.** Only an open one can be edited. Send the `revision` that the user was shown
and all of the texts, with those that they have kept exactly as they came. You don't say
who wrote which: the engine knows every text that somebody has written for this decision,
in any of its versions and in `other_answers`, and everything else is the user's. So
fill in `other_answers` when the user wants to add them. `opinion` moves with its answer
and is null when it is about something that isn't there any more. With the very same
texts there is no new version.

**Adding.** With a `session_id` the decision is in the plan of that session and its
agents are told the answer. Without one say what follows from that: "No agent is told.
Builds are told once it is in the plan of a session."

**Changing an answer.** Send the `revision`, the answer that the user sees as theirs in
`from`, and the new one as in `decisions.answer`: a `position` or an `own_text`. It stays
decided. If the answer in `from` doesn't count any more, the result is `decision_stale`.
With the answer that counts already nothing is done, unless an agent is to go on with
it: `go_on_with` is as for `decisions.answer`, and it is told the same answer again then.

**Opening again and dropping.** Send the decision as the user sees it: its `revision`, its
`state`, and the `position` in its `decided`, or null. If any of that is different, the
answer is `decision_stale`. One that is decided or dropped can be opened again, and one
that is open or decided can be dropped. When it is open again, `decided` is null. A
dropped one keeps in `decided` what the answer was, so never show that as one that counts.

`told` is the message that tells the agents how the decision is now. It is null when they
haven't heard that: the session is closed, the thread was let go, the question was asked
in no conversation, or it is open or dropped and nobody was ever told an answer. If the
session is closed say that the agents hear of it when it is opened again. Otherwise say
"The agents in" and the name of the session of `told`, and not "every agent". With `waits`
it has its turn after what is being written there. If the user changes their mind before
that, it is taken back with `message.purged` and there is another one, or none. So go by
`told`, and don't keep the id of the message.

Nobody replies to it. With `go_on_with`, the id of an agent, that one does, which costs
money like any reply. Goober's own window sends it when an agent has asked, because it
waits for the answer. Make it a choice that the user sees and can turn off before they
answer, say what it can cost, and let no single key do it. `goes_on_with` in the
`decision` of the message says who it was. `decisions.reply_price` has the most that all
requests of that reply come to, for whichever answer. With `asks_at_micro_usd` the user is asked again before more than that
is spent. If this agent cannot reply there, nothing is done and nothing is decided.

**The message** has the kind `decision` and the author `system`. Draw it as Goober's
and never as the user's. Its `body` is what the agents are told, to the letter.
`decision` has the same in parts, with who wrote each. It is null once the text was
deleted. `said` is what the message says of the decision:

| `said` | What to write above it | `answer` |
|---|---|---|
| `decided` | "You decided" | The one that was chosen |
| `changed` | "You changed your answer. The earlier answer no longer counts." | The new one |
| `reopened` | "You opened this again. The earlier answer no longer counts. Nothing is decided until you answer again." | null |
| `dropped` | "You dropped this question. It needs no answer any more. No earlier answer counts, and no build gets it." | null |

This never changes, whatever the user does afterwards. The message that says how it is now
is the one in `told` of `decisions.get`.

**Who wrote it.** `asked_by` and `written_by` are who wrote the text, always.
`named_agent_id` is whom they say an idea is from: "Written by Finch, who says it is
Margo's idea". Never show it as Margo's, and not with Margo's picture.

**Below a message** say what `decisions.blocks` has in `says`, and link to its
`decision`. This is the only place that tells of a question that was not added.
`other_answers` are answers of a question that the project had already. Show them as
text. They are stored before the event `burst.finished`.

**Moving** works as for tasks: send in which plan the user sees it, `from_session`, and
where it goes, `to_session`. For an Undo exchange the two. If `builds` is not empty, say
before the click for the session of each: "A build of (the session) already used this
decision. That stays in its record."

**Set aside.** `set_aside` is true for a decision whose thread was let go. No build is
given it. `decisions.restore` gives it to builds again, and leaves the thread as it is.

**For a build.** `decisions.for_handoff` is what a build from the plan of a session would
be told now. It has no answer that was not chosen. `left_out` counts what is over the
limit. `handoff.preview` gives the same with everything else that a build starts with.
`decisions.of_run` has what a run was given. Its `start`, and that of each of the `builds`
of a decision, is `unknown` when the engine ended at the moment of the start: say "may
have been given". `says` is what has changed since: "It was open then and is decided now" or "It has changed since". It compares the
words of the question and of the answer. An edit that leaves the question as it was is
no change for a run that got it as open, and an answer that the user came back to is
none either. `sent` has the same for each plan that the run got when it was open already,
by the `send_id`, the last one first. One without decisions is not in it.

**The setting.** Show the amount of `project.decisions_suggest_price` before you change
it, whether it is turned on or off.

Every text is ready to be shown: characters that nobody sees are written out, and
`has_hidden` says that there were some. Show it as plain text.

| Event | About | When |
|---|---|---|
| `decision.raised` | decision | There is a new one |
| `decision.edited` | decision | The user has given it other texts. `data` has the new `revision` |
| `decision.decided` | decision | The user chose. `data` has the `revision` and the `position`. The revision is a new one if they wrote the answer |
| `decision.changed` | decision | The user chose another answer. `data` is as before |
| `decision.reopened` | decision | The user has opened it again |
| `decision.dropped` | decision | The user dropped it, or its thread was let go, `data.thread_id`, and it was open |
| `decision.set_aside` | decision | The same, and it was decided |
| `decision.restored` | decision | The thread is back, or the user wants it without the thread |
| `decision.moved` | decision | It is in the plan of `data.to_session_id` now and not in that of `data.from_session_id`. Null is none. Also when a session was purged |
| `decision.purged` | decision | Its text was deleted |
| `decisions.collected` | message | It asked something. Read `decisions.blocks` again |
| `decisions.given` | coding_run | It is told of them, at its start or with a plan that is sent to it, `data.send_id` |
| `decisions.not_given` | coding_run | Its program never started, or the plan did not go, so it was told nothing |
| `message.queued`, with `data.decision_id` | message | It tells the agents of a decision |
| `message.placed` | message | It has its place now, without a burst |
| `message.purged` | message | Also when a message about a decision was taken back before it had its place |
| `project.decisions_suggest_set` | project | |

`data.project_id` is in all that are about a decision. When one comes, read
`decisions.list` again. Being put off in the inbox is no event: see
[When to ask again](#when-to-ask-again).

### Errors of the decisions

| Code | When |
|---|---|
| `decision_not_found` | There is none with this id |
| `decision_stale` | It is not what the user has seen, or is not open any more. Nothing was done |
| `answer_not_found` | It has no answer at this position |
| `answer_unclear` | There is neither a `position` nor an `own_text`, or both |
| `answer_repeated` | There is an answer already that looks like this one |
| `answer_count` | A question has two to four answers |
| `question_repeated` | Another decision of the project asks this, or did once. The message has its number |
| `decision_limit` | 30 decisions of the project are open. For what the user adds or opens again |
| `name_empty`, `name_characters`, `text_too_long` | A text is empty, has a line break or a character that nobody sees, or is too long |
| `nobody_to_answer` | The agent of `go_on_with` cannot reply where the question was asked, or that is nowhere |
| `decision_moved` | It is in another plan than the user has seen it in |
| `decision_wrong_state` | Nothing like that can be done to it in its state, or its text was deleted |
| `session_not_open` | The session is closed or archived, and nothing goes into its plan |
| `project_closed`, `project_not_found`, `session_not_found`, `coding_run_not_found` | |

With `go_on_with` it can also be a code that `session.send_message` has, such as
`session_closed`, `thread_parked` or `limits_not_set`.

## Plan documents

Documents that the user and the agents write while they plan. The types are in
`plan_documents.ts`, and [PLAN-DOCUMENTS.md](PLAN-DOCUMENTS.md) says what the rules are.
A document is no file in a project, and none of these methods starts anything.

| Method | Parameters | Answers with |
|---|---|---|
| `docs.list` | `ListPlanDocuments` | `Page<PlanDocument>` |
| `docs.get` | `GetPlanDocument` | `Versioned<PlanDocumentText>` |
| `docs.history` | `PlanDocumentHistory` | `Page<PlanDocumentVersion>` |
| `docs.changes` | `ById` | `Versioned<PlanDocumentChanges>` |
| `docs.create` | `CreatePlanDocument` | `Versioned<PlanDocument>` |
| `docs.save` | `SavePlanDocument` | `Versioned<PlanDocument>` |
| `docs.edit` | `EditPlanDocument` | `Versioned<PlanDocument>` |
| `docs.rename` | `RenamePlanDocument` | `Versioned<PlanDocument>` |
| `docs.restore` | `RestorePlanDocument` | `Versioned<PlanDocument>` |
| `docs.take`, `docs.leave` | `PlanDocumentProposalId` | `Versioned<PlanDocument>` |
| `docs.seen` | `SeenPlanDocument` | `Versioned<PlanDocument>` |
| `docs.archive`, `docs.unarchive` | `ById` | `Versioned<PlanDocument>` |
| `docs.move` | `MovePlanDocument` | `Versioned<PlanDocument>` |
| `docs.purge` | `ById` | `Versioned<TextPurge>` |

Over this connection everything is done by the user. Agents, the assistant and connected
tools reach documents inside the engine, by the same rules and with a name of their own.

**The scope** of `docs.list` is that of the [tasks](#tasks): `{"session": id}`, `"none"`
or `"all"`. Ask for those in use and those in the archive one after the other, with
`state`.

**Saving.** `docs.save` takes the whole text. Send the `version` that the user began from
as `base_version`. If there is a newer one, the answer is `document_changed` and nothing
is saved. Then keep what they typed, show both, and let them decide. Never send it again
by yourself with the newer number: that takes out what somebody else wrote. Each save is
a version that is kept, so save when the user pauses or leaves, and not with each key.

**What goes into an editor** is `typed`, or `text` when `typed` is null. In `text` a
character that nobody sees is written out, and `hidden_lines` says where. If you put that
into the editor and save it, you change lines that the user didn't touch.

**Who wrote what** is in `passages`. A line has the line break that ends it, so there are
no lines in an empty text. `taken` is true for lines that somebody else wrote and the user
took. They have the name of whoever wrote them, and changing them asks the user as for a
line of theirs.

**What waits** is in `proposals` of `docs.get`, and how many there are in `waiting` of
each document. Show the lines that would go and those that would come before there is a
button. `fits` is false when the text has changed so that it can't be taken any more. If
the user takes one that doesn't fit, the answer is `proposal_stale`. It is over then, and
the text is as it was.

**Seen and read.** Send `docs.seen` with the `version` that was on the screen, and with
`read_it` only when the user said that they have read it. `marks` of the document get
smaller only with that. A newer version that came in the meantime is still new.

**What is new** is in `docs.changes`: what is different from the version in `read`, by
line. Every part says who wrote it. For a look at one older version use `docs.get` with
`version`.

**Going back.** `docs.restore` takes the `version` to go back to, and as `base_version` the
newest one that was on the screen. For an Undo of it, go back to the one before.

**Moving** works as for tasks: send in which plan the user sees it, `from_session`, and
where it goes, `to_session`. Both have to be there, and null is no plan. For an Undo
exchange the two.

**Deleting for good** works in any state, and in a closed project too. `finished` and
`blocked_by` mean the same as when [a project is purged](#purging-a-project). There is no
way back, so ask first. The answer is `session_busy` while there is a burst, running or
waiting, in the session whose plan it is in: the next request there could have the text
again.

Show every text as text. Somebody else can have written it, and HTML in it means nothing.

| Event | When | `data` |
|---|---|---|
| `document.created` | There is a new one | `session_id`, `version` |
| `document.saved` | The user saved a text | `version` |
| `document.edited` | Some passages were changed | `version` |
| `document.renamed` | It has another title | `version` |
| `document.restored` | The user went back to an older version | `version`, `restored_from` |
| `document.proposed` | A change waits for the user | `proposal_id`, and `instead_of` when it took the place of another one |
| `document.taken` | The user took one | `version`, `proposal_id` |
| `document.left`, `document.stale` | One is over without a version | `proposal_id` |
| `document.seen` | The user has seen or read more | `version`, `read` |
| `document.archived`, `document.unarchived` | | |
| `document.moved` | It is in another plan. Null is none | `from_session`, `to_session` |
| `document.purged` | It was deleted for good | |

All of them are about the entity `plan_document` and have its `project_id` in `data`.
None has a word of the text or the title in it.

### Errors of plan documents

| Code | When |
|---|---|
| `document_not_found` | There is none with this id, or it was deleted. It is the same for somebody who may not know of it |
| `document_version_not_found` | It has no such version |
| `document_changed` | There is a newer version than the one in `base_version`. Nothing was done |
| `document_archived` | Take it out of the archive first |
| `document_moved` | It is in another plan than the user has seen it in |
| `document_too_long`, `document_too_many_lines` | The text has more than `PLAN_DOCUMENT_LIMITS` says |
| `too_many_documents` | The project has 20 in use |
| `no_edits`, `too_many_edits`, `edits_too_long`, `edit_empty` | The edits can't be read as such, or are too many |
| `no_match`, `several_matches` | A passage isn't in the text, or is there more than once. The message says which edit it is |
| `overlapping_edits` | Two edits of one call change the same words |
| `proposal_not_found`, `proposal_over` | There is no such change, or it doesn't wait any more |
| `proposal_stale` | It didn't fit the text any more, and is over |
| `name_empty`, `name_characters`, `text_too_long` | A title is empty, has a line break or a character that nobody sees, or is too long |
| `session_not_open` | The session is closed or archived, so nothing changes in its plan |
| `session_busy` | An agent is replying there, so the document can't be deleted for good yet |
| `project_closed`, `project_not_found`, `session_not_found` | |

Others than the user can also get `only_the_user`, `not_for_agents`, `look_only`,
`self_affecting`, `too_many_by_others`, `passage_fixed` and `private_key`. The app never
sees these.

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
| `terminal.close` | `CloseTerminal` | `ClosedTerminal`, once the program has ended, or `refused` |
| `terminal.rename` | `RenameTerminal` | `Versioned<Terminal>` |

A terminal belongs to the engine. It goes on when the app quits, and the app
finds it in `terminal.list` when it comes back. It dies with the engine: one that
was running when the engine was killed is `lost` after the next start.

The events are `terminal.started`, `terminal.exited` (with `exit_code`, or the
name of the `signal`) and `terminal.lost`. `terminal.not_started` takes back a
`terminal.started` whose program could not be started. None of them says what was
started or where. `terminal.numbered` gave a number to a terminal that is older
than [numbers](#the-number-of-a-terminal).

Once the program runs and the terminal can be attached to, a live message says
so, after `terminal.started` and once for each terminal:

```json
{ "push": "live", "kind": "terminal.screen_ready", "payload": { "id": "..." } }
```

It has the id and nothing else, so nothing of what the terminal shows. A window
that did not start the terminal can wait for it instead of trying to attach too
early. One that attaches without waiting, such as the one that started it, has
lost nothing: the snapshot has everything from the start.

A coding tool says what it works on in the title that it asks for, with `ESC ] 0` or
`ESC ] 2`. `title` in the `TerminalScreen` has that: one line of at most 200
characters, without the sign that some tools have at its beginning, and with signs
that are not seen written out. It is null for every other program, when a tool says
nothing, and when it says only what its folder is called. It is in no event. The last
one stays with the [coding run](#coding-runs), as `last_title`. When it
changes a live message says so, at most five times in a second for each terminal, and
it has the id and nothing else:

```json
{ "push": "live", "kind": "terminal.titled", "payload": { "id": "..." } }
```

While the connection that last used a terminal is open, every other connection
gets `terminal_in_use` for everything but `get`, `list` and `rename`.

`name` is what the user calls a terminal, and null until they do. A title that a
program asks for never gets there; that of a coding tool is in `title`. A name follows the rules of
[other names](#names-and-other-text), but signs that are not seen are written out
in it, as in `<U+202E>`, and an empty name takes the name away. So the name that
was there before, or an empty one, can always be sent back to undo it. The
terminal of a coding run that goes on gets the name that its last one had. The
event is `terminal.renamed`.

### The number of a terminal

Until a terminal has a name, the app calls it by its `number`, as in
"Terminal 2". It is the smallest one that is free when the terminal starts, and
each project counts for itself. So do the terminals of no project. A number is
held by a terminal that runs, and by one that has ended and still has a tab
somewhere. After that it is free for the next one.

The engine chooses it in the write that enters the terminal, so two that start at
once get two numbers. It is in `terminal.started` and never changes, whatever
happens to the others.

`in_place_of` is for a terminal that takes the place of one that has ended, for
example after the engine was started again. It gets the number and the name of
that one, if both are of the same project. If another one has the number by then,
it gets the smallest that is free.

`number` is null for the terminal of a coding run. It is null too for those that
ended before terminals had numbers and had no tab any more.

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
4. An output frame without output ends the view: the program has ended, the client
   has everything it printed, and the end is stored. So `terminal.get` after that
   frame says `exited` and how. `terminal.detach` ends a view without one.

The last output does not wait for the end to be stored, only that last frame does.
There is one exception. If the end cannot be stored, for example because the disk
is full, the view ends all the same. The terminal stays `running` then, and is
`lost` after the next start of the engine. The event `terminal.exited` travels on
the other connection, so it can come before or after the last frame. It never
comes before the end is stored, and not at all if that failed.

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
is killed and the system hangs up the group in the foreground.

A shell puts each job into a group of its own and passes the hangup on to them.
If the shell has to be killed, the engine does that for it. A job that ignores the
hangup lives on, as `nohup` is meant to. So can one that was started at the very
moment the terminal was closed: zsh can lose a hangup that comes before the job's
own program runs.

### Closing without a question

`terminal.close` with `only_if_idle` closes a terminal only when nothing runs in
it and nothing stands at its prompt. Otherwise nothing happens to it, and
`refused` in the answer says why. So a client can close first, and ask the user
only when it hears that. Then it closes without the condition, which ends the
program, whatever it is.

| `activity`, `refused` | |
|---|---|
| `idle` | The user's shell waits for a command, and nothing else is on the terminal. Never in `refused` |
| `busy` | Something runs: in front, in the background, stopped with Ctrl-Z, let go of with `nohup` or `disown`, or as a shell in the shell. Also a terminal that was started for one program, for as long as that runs |
| `unknown` | Everything else, and whatever cannot be read |

`unknown` is the answer whenever there is a doubt: while the start-up files run,
during a loop or another command of the shell itself, when something was typed and
not sent, when the shell was replaced with `exec`, and for a shell without a line
editor, such as `dash`. `/bin/sh` is one too, because it starts another program in
its place. A coding run is `unknown` as well, since it says itself what it does.

The engine looks right before the end. Then it takes no more input, so nothing
can be typed in between and get lost. The shell has to rest for 40 milliseconds,
and what was typed last has 300 to have an effect. So the answer takes a moment.

`terminal.get` has the same in `screen.activity`, from one look. It is for
showing something, and not for deciding whether to close: a moment later it can be
wrong. It is null in every other answer, once the program has ended, and for a
coding run.

Three things look the same as a shell that waits for a command, because the engine
does not read what stands on the screen. Each is `idle`, and ends without a
question:

- a command over several lines that is not finished, such as a loop without its
  `done` or a quote that is still open. It is not run, and what was typed of it is
  gone;
- a function of the shell itself that waits for a key, as with `read -k` in zsh
  and `read -n` in bash, or that lets the user edit a line, as with `vared`;
- a question of zsh's own, such as the one before `rm *`. It counts as a no.

What has left the terminal for good is not seen, such as the server that `tmux`
keeps for its sessions. It goes on after the terminal is closed.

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

## Coding runs

A coding tool of the user's, at work in a project: Claude Code (`claude`) or
Codex (`codex`). A new run uses the project's `coding_tool`, or else the setting
`tools.build_with`; a run that goes on keeps its `tool`. The types are in
`agents.ts`. What Goober relies on in Codex is in [CODEX.md](CODEX.md).

| Method | Parameters | Answers with |
|---|---|---|
| `coding_run.start` | `StartCodingRun` | `Versioned<CodingRun>`, once its program was started |
| `coding_run.get` | `ById` | `Versioned<CodingRun>` |
| `coding_run.list` | `ListCodingRuns` | `Page<CodingRun>`, newest first |
| `coding_run.seen` | `ById` | `Empty`. The user has looked. See [Looking at a run](#looking-at-a-run) |
| `coding_run.park` | `ById` | `Versioned<CodingRun>`, once its program has ended |
| `coding_run.resume` | `ResumeCodingRun` | `Versioned<CodingRun>`, in a new terminal |
| `coding_tool.check` | `CheckCodingTool` | `CodingToolChecked`: its version, where it is, and whether Goober can start it. A tool that is not there is an error |
| `coding_tool.set_path` | `SetCodingToolPath` | `Empty` |
| `coding_tool.hooks` | `ShowCodingToolHooks` | `CodingToolHooks`: what the user has to trust in the tool itself, exactly as Goober passes it. Starts nothing |
| `coding_tool.project_settings` | `ProjectToolSettings` | `ProjectToolSettingsFound`: the tool's own settings folders, such as `.codex`, that a run in that folder would read. None is opened |

A run has a terminal, `terminal_id`, with which everything in
[Terminals](#terminals) works. Typing is done there. Ending it there ends the run.

`coding_tool.check` starts the user's login shell, which can take some seconds,
so ask when somebody wants to know and not all the time. Only a version that is
neither `too_old` nor `unsupported` can be started. `path` is for showing: what a
run starts is looked for again.

`coding_tool.set_path` takes an absolute path, or one that begins with `~/`. What
it leads to has to be a program that the user can run, and its name has to begin
with that of the tool's own program, `claude` or `codex`: Goober starts it to ask
for its version, and a name that has nothing to do with the tool is a mistake
that is better found before that. Links are followed. The file is looked at again
before each use. The shell comes first: the path counts only when that finds
nothing.

### Starting one

The engine asks the tool for its version first, each time, through the user's
login shell, and Codex also for its `--help`. When that shell does not find it,
the path in the setting `tools.claude.path` or `tools.codex.path` is tried. Then
it starts

```
claude --settings <file> --session-id <id> [<text>]
claude --settings <file> --resume <id> [<text>]
codex --no-daemon -c hooks={…} [-- <text>]
codex resume --no-daemon -c hooks={…} -- <id> [<text>]
```

For Codex the hooks are in the `-c` value, one command for each event, and the
same string on every launch. Codex runs them only once the user has trusted them
in `/hooks`. In a text for Codex, `@` and `$` are written out wherever they stand,
and `/` and `!` where they begin a line.

- The file is the engine's own, for this one terminal. It has hooks in it and
  nothing else. The tool adds them to those that the user has.
- The text is the `brief`, or the `prompt` of `coding_run.resume`. It is one
  argument, and is never typed. Its first line is always `The user sent the text
  below from Goober.`, so that it is no option, no command and no mention of a
  file to the tool. Hidden characters in it are written out, like `<U+202E>`, and
  with that it can have at most 64 KiB. With a text, the tool is also told not to
  read files because the text mentions them
  (`CLAUDE_CODE_DISABLE_FILE_MENTIONS`).
- What the tool may do without asking is between the user and the tool. Goober
  passes no option about it.

It works in the workspace of the project, or in `folder`, which has to be inside
of that or of one of the project's build worktrees. That one has to be `ready`.
With a text, no other run may be at work in it: the tool begins to change files at
once. Without one it does nothing until the user types something, and they can have
several tools open in one folder. At work are those that are `working`, `needs_you`,
`working_background` or `unknown`, and one that was started with a text until its first
turn has ended. One that waits for the user to type is in nobody's way.

`tool` says which one, such as `codex`. Left out, it is the project's own, or else
that of the setting `tools.build_with`. A run that goes on keeps its tool.

### States

| State | It begins when | `live.reason` |
|---|---|---|
| `starting` | The program was started | |
| | Codex, after ten seconds without a report: its first comes with the first turn, and only once its hooks are trusted. Goober only knows that the program is running | `untracked` |
| `idle` | A session started, the user interrupted a turn, or they looked at a run that was `done` | |
| `working` | It got something to do, used a tool, or the user pressed a key that can be an answer | |
| `needs_you` | It asks for a permission or an answer | `question` |
| | It has not reported within ten seconds. Perhaps it asks whether it may work in this folder: the terminal shows it | `not_reported` |
| `done` | A turn ended. `live.running` things can go on, such as a server, and it can wake up by itself (`live.wakeups`) | |
| `working_background` | A turn ended, and agents that it started go on | |
| `errored` | A turn ended with an error of the provider | |
| `unknown` | It was working, and for two minutes there was no report and nothing on its terminal | `silent` |
| | Its program was stopped, as with Ctrl-Z | `stopped` |
| `parked` | It was parked | |
| `ended` | Its program has ended, however it did | |
| `lost` | The engine ended first | |

There is an event for each change, `coding_run.<state>`, with `was`, `reason`,
`running` and `wakeups`. `coding_run.session` says that only `can_resume` can
have changed, and `coding_run.not_started` takes back a `coding_run.starting`
whose program was not started: the run is gone, or parked as before. When the
engine died in between, that comes at its next start.

What a run asks is in `live.question` and in the live message
`coding_run.question`, which comes when there is a question and when there is none
any more. It is in no event and not kept. A client that connects later reads it
from `coding_run.get`. The text is the agent's and can mislead: show it as text
and as theirs. It can be missing, and it can be cut, which it says.

What a run did last is in `live.last_step` and in the live message
`coding_run.step`, which comes at most once a second: the kind of step, such as
`command` or `edit`, and when. Not which command or file. It is kept in the same
way, so it is gone when the run has ended or the engine has.

A turn that failed because the account is out of usage is `errored`, like any
other failure. The tool gives hooks the same word for it as for a busy server, and
no time. Its terminal says more. It may go on by itself later, and the run is
`working` again then.

Goober does not know what a run costs. Hooks are not told. `usage_event` has
nothing about coding runs.

### What a run was about

`last_title` is what the tool said last that it works on, with the
[title](#terminals) of its terminal, and cleaned in the same way. It is there for a run
whose terminal is gone. The tool can say anything, and so can whatever gets into its
output: show it as text, say that it is from the tool, and give it to nobody else. The
user's own name for the terminal comes first. While the program runs it can be a minute
behind the title of the terminal. It is null when the tool said nothing, or only its own
name, when what it said looks like it holds a key, and after a purge of the session or
of the project.

When it changes there is an event `coding_run.titled`, and `coding_run.purged` when a
purge took it. Both have no text. `changed_at` stays as it is.

### Looking at a run

A run that is `done` or `errored`, or whose program ended while it was at work,
waits in the [inbox](#the-decision-inbox) until the user has looked at it. Send
`coding_run.seen` whenever they have its terminal in front of them, and once more
when the state changes while they do. Send it as well when they dismiss the item,
which says that they don't have to look. Nothing else does either. A run that is
`done` becomes `idle` then.

If there was something to see, there is an event `coding_run.seen`. Its `left`
says how the run was left: `done`, `failed` or `cut_off`. When there was nothing,
nothing happens. A run that the user has ended, in its terminal or by parking it,
is not one to look at.

### Parking and resuming

Parking hangs up the terminal, as when its window is closed, and keeps the id of
the conversation. A run can be parked while it is `done` or `idle`, when nothing
that it started goes on. `coding_run.resume` goes on with the conversation, for a
run that is `parked`, `ended` or `lost`. With a `prompt` it also takes one that is
`done` or `idle`, and parks it first.

**When nothing was said in it yet.** With `--resume`, Claude Code looks for a stored
conversation with messages, and ends with `No conversation found with session ID` when
there is none. A text for it would be lost. So a run that was opened and never asked
anything, or that was emptied with `/clear` since its last message, begins a new
conversation with `--session-id`, in the same run. Whether something was said is known
from its reports: of a `SessionStart` with `startup` or `clear`, and of anything of a
turn since then: its beginning, its end or a question to the user. For a run that an engine from before this has looked after, nobody knows, and it
goes on with `--resume`. All of this is from Claude Code's documentation. No test starts
the real one, and the stand-in in the tests refuses such an id.

`can_resume` is false when the engine is not certain which conversation it was.
It is certain when the tool reported an id for the folder of the run, and that is
the id that Goober chose, or a process that the tool itself has started reported
it, as a hook does after `/clear`.

Codex takes no id from Goober. A Codex run is in the first conversation that a
`SessionStart` reports for its folder. When a later one reports another id,
`session_changed` is true from then on, and a resume with a `prompt` is refused
with `session_id_unverified`; without one it goes on with the first. A Codex run
never says what goes on after a turn, so it is not parked
(`run_background_unknown`): close its terminal, and resume it from `ended`.

### What reports are

The hooks run `goober-hook <event>`, or `goober-hook --tool codex <event>`. It reads what the tool gives to a hook and
sends one JSON object of at most 64 KiB to `hook.sock`, without a frame: `Report`
in `crates/goober-hook`. The engine closes the connection when the report counts.
It never answers.

A report has the event's name from the settings file, the session's id, the
name of the tool in use, some words such as `resume` or `rate_limit`, and what
goes on in the background by its kind. When the tool asks something, it has the
command, the file, the address or the question: one line of 500 characters. What
the user wrote, what the agent wrote and where the transcript is stay behind.

The run is that of the terminal whose token the report has, and the process that
reports has to descend from the program in that terminal. That is found out before
anything is read. At most 256 connections at once, and 200 in a second, are
taken from one run, and those beyond are closed at once. The system refuses a connection
while too many wait to be let in, so `goober-hook` tries again for a moment.

### Errors

| Code | When |
|---|---|
| `coding_run_not_found` | |
| `coding_tool_not_found` | Neither the shell nor the setting leads to it |
| `coding_tool_silent` | It is there and did not say its version, within 20 seconds |
| `login_shell_silent` | From `coding_tool.check`: the user's shell did not get through its start-up files within that time, so nothing could be looked for |
| `coding_tool_too_old` | Goober needs Claude Code 2.1.335, for the hook that tells of an interrupted turn, and Codex 0.179.0 |
| `codex_version_unsupported` | Its `--help` does not list `--no-daemon`, or a prompt after the options. Nothing was started |
| `coding_tool_unknown` | Goober runs no tool with this name |
| `coding_tool_path_invalid` | Not an absolute path, too long, or with control characters in it |
| `coding_tool_path_missing`, `coding_tool_path_folder` | There is nothing there, or a folder |
| `coding_tool_path_not_program` | It is no file that the user can run |
| `coding_tool_path_other_program` | The name of the file does not begin with that of the tool's program |
| `project_not_found`, `project_closed`, `session_not_found` | |
| `workspace_not_ready` | |
| `folder_not_in_project` | Also for a link inside of the workspace that leads out of it |
| `folder_not_found`, `folder_changed` | The folder of the run is gone, or a link or another folder is in its place. This is looked at before a program that runs is ended, and once more by the start |
| `workspace_has_run` | There is a `brief` or a `prompt`, and another run is at work in the workspace |
| `prompt_empty`, `prompt_too_long` | About `brief` or `prompt` |
| `run_busy` | It is at work, or something is being done with it |
| `run_has_background_work` | Parking would end something that goes on, or keep it from waking up |
| `run_background_unknown` | It did not say whether anything goes on |
| `run_not_running` | There is no program to park |
| `session_id_unverified` | `can_resume` is false, or `session_changed` is true and there is a `prompt` |

Starting a terminal can fail as well, with the codes of [terminals](#terminals).

## Handoff

From the plan of a session to a coding tool at work. The user is shown everything that
a build starts with, and then starts exactly that. The types are in `handoff.ts`.

| Method | Parameters | Answers with |
|---|---|---|
| `handoff.draft_price` | `PriceHandoffDraft` | `Versioned<HandoffDraftPrice>`. Sends nothing |
| `handoff.draft` | `DraftHandoff` | `Versioned<HandoffDrafted>`, once it is over |
| `handoff.draft_stop` | `StopHandoffDraft` | `Empty` |
| `handoff.preview` | `PreviewHandoff` | `Versioned<HandoffPreviewed>`. Changes nothing |
| `handoff.confirm` | `StartHandoff` | `Versioned<HandoffConfirmed>`, once the program was started |
| `handoff.sends` | `ById`, the session | `Versioned<HandoffSends>` |

Some types there are for what this engine does not do yet: giving a second build a folder
of its own.

### A draft of the brief

An agent of the session can write the brief. What it writes is a proposal: it is stored
nowhere, no agent is shown it, and it starts nothing. The user can change it or throw it
away, and it gets into a build only as the text of a preview, like one that they typed.

**First what it costs.** `handoff.draft_price` has an `offer`, or null when there is
nothing to write from or nobody who could. The offer says who would write it, with which
model, and what it is made from. It has either the most that it can cost in `micro_usd` or,
with `on_plan`, says that a [plan](#plans) of the user's pays for it. Say so on the button:
"Up to $0.05", "On your plan", or that nobody knows the price. When `agent_id` is left out,
or that agent can't write, it is the lead of the session.

`credits` is what `claude_plan.used_up` says about the session. When it is not `no`,
[usage credits](#usage-credits) would pay and not the plan. They cost money and nobody says
how much, so "On your plan" would not be true: say "On usage credits". With `asks` the user
has not said yes to them in this session, and the click is refused with
`plan_usage_credits`.

**Then the click.** `handoff.draft` takes what the offer said: the agent, and
`shown_provider`, `shown_model`, `shown_micro_usd`, `shown_on_plan` and `shown_credits`. If
it could cost more by now, or something else would pay for it, or the agent has another
model, the answer is `price_changed` and nothing is sent. That is so for a cheaper model as
well, because all of the conversation would go to somebody whom the user was not shown. No
other agent takes the place of the one that was shown. It counts toward the limit of the
day, in dollars or in requests to a plan, and nobody is asked about it.

**What it is made from.** What people and agents have said in this conversation and what
came back from threads: with `thread_id` that of the thread, with what it began with.
`messages` says how many that is. Comments on a change that were sent to an agent are such
messages, with the lines that they are about. Nothing else of a file is in it, and no list
of tasks. The agent is not
given the decisions of the plan either, because Goober puts those below the brief itself,
as they are when the build starts. But when the user decides something, Goober tells the
agents in the conversation, and that is a part of it. So a brief can repeat an answer that
the user has changed since. The coding tool is told that the list below counts.

`left_out` counts messages of a kind that it is not made from, such as those with something
that was looked up. A kind that is new stays out until the engine says that it goes in. An
answer that an agent gave after it had read something is a message like any other, and can
repeat what it has read. `marks` says what that was, as for a
[document of the plan](#plan-documents): files, pages of the web, or something from a
connected tool.

The answer has an `outcome`:

- `draft`, with the `text`. It is never empty. Show it as plain text, in a field that the
  user can change. An agent can end it with a list of tasks or a question for the user all
  the same, like any other message. That is no part of the text, and `taken_off` says which
  of the two it was. Tell the user, who can't see it. `made_from` has the ids of all
  messages that the agent was shown, also of those in threads that came back. The text can
  repeat each of them, so keep the ids with it. Then it goes with the first one that is
  deleted for good, as [everything that isn't sent](#what-the-user-is-still-writing) does.
- `unfinished`, without any text. Half a brief is never given out, because what is missing
  could be what must not be done. `why` is `stopped`, `too_long`, `declined`, `empty`,
  `only_tasks` or `only_question` when there was nothing but that, or `failed`, and with
  the last one `problem` says what the provider did. Whatever the user had written stays
  as it was.

Both have a `cost` like that of a message. After most stops it is `estimated`, the most
that it can have been, so call it "up to". It is null when it was free, because nothing
was sent or the provider refused.

There is one draft at a time of a conversation. It goes on when the window that asked for
it is closed, and any window can end it with `handoff.draft_stop`. That takes the `id` of
the draft that is meant, so that a stop that comes too late does not end the next one. It
is no error when that one is over. A draft also ends, as if somebody had stopped it, when
its project, its session or its thread is closed, because no build could start with it.
`running` of the price says that somebody is at it. When one begins and when it is over, a
live message says so:

```json
{ "push": "live", "kind": "handoff.drafting", "payload": {
  "session_id": "...", "thread_id": null,
  "running": { "id": "...", "agent_id": "...", "provider": "openai",
    "shown_micro_usd": 48000, "on_plan": false, "on_credits": false } } }
```

`running` is null when it is over. No live message is sent twice, so ask for the price
again after a new connection. The text is in none of them: only who asked for it gets it.

### The preview

A brief is enough. It goes with `brief_source`:

| `brief_source` | For |
|---|---|
| `{"kind": "text", "text": …}` | Words. It makes no difference whether the user typed them or picked a message |
| `{"kind": "document", "id": …}` | A [plan document](#plan-documents) in the plan of this session, with its title and all of its text. Add `version` to say which one is on the screen: if there is a newer one, the answer is `document_changed` |

Send a document only when the user has chosen it. More kinds can come later, so an engine
answers `brief_source_unknown` to one that it does not know.

`tasks` cannot be left out, because a build never leaves out open tasks without somebody
having said so:

| `tasks` | For |
|---|---|
| `{"kind": "none"}` | A brief alone. When there are open tasks in the plan, the answer is `tasks_open` |
| `{"kind": "confirmed", "confirmation_id": id}` | The tasks that were [confirmed](#tasks). The brief is their background then, and can be left out |
| `{"kind": "without_open", "task_ids": [ids]}` | "Start without them". The ids have to be every open task of the plan, as in the answer `tasks_open`, or else it is `tasks_changed` |

The answer has an `outcome`:

- `tasks_open`, with the tasks in `open`. Say "2 tasks are open: check them, or start
  without them". Only a click of the user's leads to `without_open`. The tasks stay open,
  and `kickoff.left_out` of `tasks.of_run` says how many they were: "Started without 2
  open tasks".
- `preview`. Show `text` as plain text: it is what the coding tool gets, to the letter.
  Show the tool, the folder with its branch, the tasks and the decisions as well.

`written_out` has the characters that are not sent as they were written. For a `hidden`
one say that nobody could have seen it, and for a `tool_command` that this coding tool would
take it for something to do. Show it when the list is not empty.

`document` is null, or the plan document that is the brief. It is like the answer of
`docs.changes`, but compares with the last version that the user said they have read, **or
has handed off**, whichever is newer. With `since` null there is none, so say that they
have not marked it as read. Being on the screen does not count. Show these changes, and
the `marks` that the document still has, before the user can start. A change that is
`waiting` is not in the text. Say so, so that nobody thinks that it is.

`running` is the build that works in this folder now. While it does, `handoff.confirm`
starts none. `placements` says where another one can work meanwhile, and is empty when it
has to wait. `open` is a run that the text can go to instead: see
[To a run that is open](#to-a-run-that-is-open).

`leave_out_decisions` keeps decisions from this build. They are in
`decisions_left_out`, and stay as they are in the plan. `notes` say what the user should
know and what does not stop a build. With `hooks_not_trusted`, Goober will only know that
the tool is running.

It asks the coding tool for its version, as every start does, so it can take some seconds.

### The start

`handoff.confirm` takes the `preview_id` and the size of the terminal, and nothing that
could say something else than the preview. A preview can be used once, whatever comes of
it. It ends after 30 minutes, or with the confirmation of its tasks if that is sooner,
and with the engine. `expires_in_ms` says when. The answer has an `outcome`:

| `outcome` | What it means |
|---|---|
| `sent` | The run in `send_to` has it, or it waits for that one: see [To a run that is open](#to-a-run-that-is-open) |
| `started` | The program runs, with exactly the `text` of the preview. `decisions_since` are decisions that came into the plan after the preview. The build was not told of them, so name them |
| `changed` | Nothing was started. `what` says what is different from the preview: `document`, `tasks`, `decisions`, `deleted`, `thread`, `tool`, `folder`, `branch` or, with `send_to`, `open`. It can be empty when nobody can say. Show another preview |
| `build_in_progress` | Nothing was started, because `run` works in this folder |

The `code` of `changed` is `tasks_changed` when it is the tasks and nothing else, and they
have to be confirmed again. Otherwise it is `preview_stale`.

Everything is compared again in the transaction that stores the run. The tool, its version
and the branch are looked at right before that. A change of a decision that was shown takes
the preview back, also when it was left out. One that is new does not. A document takes it
back when it has another version, is in the archive, in another plan or deleted, and also
when something else is new in it or its marks are others, because the user has read it or
handed it off meanwhile. A change that waits in it does not.

The run is a [coding run](#coding-runs) like any other. `tasks.of_run` and
`decisions.of_run` say what it was started with, each with a `start`: `started`, or
`unknown` when the engine ended at that very moment and nobody knows. Tasks are `asked`
once the program runs. If the program did not start, there is no run, the tasks are still
open, and no decision counts as given. A program that ends at once did start.

Nothing is done to the folder or to the repository: no commit, no push, no other branch.

### To a run that is open

When a run of the chosen tool is open in exactly this folder, a second one beside it is
seldom what the user wants. `open` in the preview is that run. Of several it is one that
can take the text now, and of those the one that was used last. That the user has seen what
it did counts as well. `is_one_of_several` says that it needs a name. While something is at
work in the folder it is that run or null.

| `how`, `can_send` | What to offer |
|---|---|
| `now`, true | "Send to it", and beside it to start another one. With the `reason` `interrupted` its last turn was broken off |
| `waits`, true | "Send when it's done", and to show it. `reason` says why that can take longer |
| `waits`, false | Only to show it. It asks the user something, `needs_you`, or has stopped with an error, `errored` |
| `by_hand`, false | Goober can't give it anything. `by_hand` says why |

`begins` is true when nothing was said in it yet. Then it begins with the text.

`handoff.confirm` with the id of that run as `send_to` sends it exactly the `text` and
starts no other. Everything is compared as for a start. Any other id, and a run that has
ended since, asks something or is in another conversation, is `changed` with `open` in
`what`. That it has begun something or finished it since then only says when the text goes.
When another run is at work in the folder, the answer is `build_in_progress` with that one.

The answer has the `outcome` `sent`, with the `run` and the `send`. The way is that of
[comments](#sending-comments): the program of the run is ended, and its conversation goes
on with the text. When the `state` of the send is `sent` it has it. When that is `queued`
the text waits, and everything that is said there of a send that waits holds for this one.
`review.cancel` takes it back, and `review.send_now` sends it after all.

While it waits, no task counts as asked for and no decision as given. The confirmation of
the tasks is used, so the user has to confirm them again if they take the send back. One
text of a plan waits at a time. Another one is refused with `handoff_waits`, and so is a
new build, whether or not there are tasks in it.

`handoff.sends` has the sends from the plan of a session, the last one first, without
those that were taken back. One that waits has its `text`, to the letter. What the user
saw is what goes, also when the plan is another one by then. `plan_changed` says so while
it waits: a task or a decision was changed or is new, or the document has a newer version.
When something in the text was deleted for good it does not go, and is
`returned_to_draft` with `content_purged`. The same when its session was, or something
that was said there before and that the brief can repeat. When a send comes back, the text
that the user wrote is not in it. Whoever sends keeps that until the `state` is `sent`.

### Errors of a handoff

| Code | When |
|---|---|
| `brief_source_unknown` | This engine knows no such kind of brief |
| `draft_running` | An agent is already writing a brief from this conversation. Wait for it or stop it |
| `nothing_said` | Nobody has said anything here yet that a brief could be written from |
| `agent_not_found`, `nobody_to_answer` | From `handoff.draft`: there is no such agent, or it is archived or not in this session |
| `price_changed` | The draft can cost more than the user was shown, something else would pay for it, or the agent has another model |
| `handoff_empty` | There is neither a brief nor a confirmed task |
| `handoff_too_large` | With everything written out it is longer than `limit` |
| `document_too_large` | The same, when the brief is a document. Nothing of it is ever cut. The message says how long both are |
| `document_empty` | There is nothing in the document yet |
| `document_changed` | There is a newer version than the one in `version` |
| `document_not_found`, `document_archived` | As for [plan documents](#plan-documents) |
| `document_moved` | The document is not in the plan of this session |
| `placement_not_available` | This engine starts builds in the project's own folder only |
| `session_not_found`, `session_not_open`, `project_closed` | |
| `thread_not_found`, `thread_parked`, `thread_closed` | About `thread_id` |
| `confirmation_not_found`, `confirmation_other_session` | As for [tasks](#errors-of-the-tasks) |
| `tasks_changed` | From `handoff.preview`: the tasks are not what was confirmed, or `task_ids` is not every open task |
| `project_has_no_folder` | A coding tool needs a folder to work in |
| `folder_needed` | The project has several, so `repository_id` has to say which one |
| `repository_not_in_project` | The project has no folder of this repository |
| `workspace_not_ready`, `folder_…` | The folder cannot be used now |
| `workspace_git_changed`, `workspace_git_unknown` | Git's own files of this folder are not as they were, so git is not asked for the branch |
| `coding_tool_…`, `codex_version_unsupported` | As for [coding runs](#coding-runs) |
| `handoff_waits` | From `handoff.confirm`: a text from this plan waits for a run already. Take that one back first |
| `preview_stale` | From `handoff.preview`: something was changed while the coding tool was looked for. Ask again |
| `preview_over` | The preview or the confirmation was used, took too long, or is from before the engine started. Show it again |
| `size_out_of_range` | The preview was not used and is still good |

`handoff.confirm` can also fail in the ways that `coding_run.start` can, and with `send_to`
in those of `coding_run.resume`. The preview is used then. `handoff.draft` can
fail like every other draft, see
[Errors of the chat](#errors-of-the-chat).

## The work area

Chats, threads, plans, coding runs, terminals and files are tabs in panes that the
user arranges. The engine keeps the arrangement, so it is the same in every window
and after every start. The types are in `work_layout.ts`.

| Method | Parameters | Answers with |
|---|---|---|
| `work_layout.get` | `InPlace` | `WorkLayout` |
| `work_layout.set` | `SetWorkLayout` | `WorkLayout`, as it is now |
| `work_layout.file_ref` | `OpenFileRef` | `LayoutFile` |
| `work_layout.adopt` | `AdoptWorkLayout` | `WorkLayout` of the session |
| `work_layout.touch` | `InPlace` | `Empty` |
| `work_layout.last` | `OfProject` | `LastSession` |
| `work_layout.marks` | `OfProject` | A list of `PlaceMarks` |
| `work_layout.elsewhere` | `ListElsewhere` | A list of `ProgramElsewhere` |
| `work_layout.find` | `FindProgram` | `ProgramPlace` |
| `work_layout.take` | `TakeProgram` | `WorkLayout` of the place that it went to |
| `workspace.folders` | `OfProject` | A list of `ProjectFolder` |

**A place** is what has a layout: a session, the session that a project does not
have yet (`new`), or `home` for the terminals that belong to no project. When the
first message makes a session of `new`, call `work_layout.adopt`. It gives the
layout to the session, and `new` is as at first again. Calling it twice does no
harm.

### A layout

```json
{ "split": { "id": "...", "direction": "row", "ratio": 0.6,
    "a": { "stack": { "id": "...", "active": "...", "tabs": [
      { "id": "...", "kind": "session", "ref": "...", "flags": null } ] } },
    "b": { "stack": { "id": "...", "active": "...", "tabs": [
      { "id": "...", "kind": "terminal", "ref": "...", "flags": null } ] } } } }
```

It holds ids, kinds, sizes and switches, and nothing that anybody wrote. Any other
field is refused. The client makes the ids of splits, stacks and tabs. They are of
the same form as all others, and each is used once in a layout. So it can keep a
tab when that moves. `ratio` is rounded to four places.

| `kind` | `ref` | Where |
|---|---|---|
| `session` | The session. Null in `new` | Always there once, but not in `home` |
| `thread`, `plan` | A thread of the session, or the session | Only in a session |
| `file` | What `work_layout.file_ref` gave. `flags` has the rest | Only in a session |
| `terminal` | A terminal that no coding run started | Everywhere |
| `coding_run` | A run of the project | Not in `home` |

Everything has one tab in a layout at most. Only a file can have two, of which
one is a preview.

`LAYOUT_LIMITS` in the generated constants has the limits. Splits go five deep, so
a stack is in the sixth place at most.

**A file** gets an id first, from `work_layout.file_ref`, because its path is
text. The answer is the same every time for the same file of a folder in a
session. It is one that [`files.read`](#files-of-a-workspace) can open, or one that
was deleted and is in a commit that the folder can be compared with. The paths
stand in `files`, beside the layout.

**The drawer** is what is beside the tabs of a session. `set` without a `drawer`
leaves it as it is.

### Changing it

Send the `version` of the layout that the user has changed as `base_version`. If
somebody else has changed it since, the answer is `layout_stale` and nothing is
stored. Get it again, and show that. Nothing is overwritten and nothing is merged.
A layout that is no different is not stored, and keeps its version.

There is a live message for every window:

```json
{ "push": "live", "kind": "work_layout.changed",
  "payload": { "place": { "session": "..." }, "version": 1798000000000 } }
```

A window that shows this place and has another version gets it again. It should do
the same after `session.purged` and `project.purged`, which take paths out, and
after a new connection, because no live message is sent twice.

### What `get` puts right

A session always opens. When something in the stored layout cannot be read or is
gone, the rest is kept: a part that makes no sense is left out, a pane that is
empty goes, a chat without a tab gets one, and what is too deep comes together in
one pane. A terminal or run that belongs in this place and is in no pane is put
into the first one. None of this is stored, and `version` stays what it was. What
comes back can always be sent to `set`.

A terminal or run that has ended keeps its tab until the user closes that, also
when the engine or the Mac was started again. `terminal.get` and
`coding_run.get` say that it has ended.

### Where a program is

A terminal or coding run has a tab in one place, or in none. `set` with one that
is in another place is refused with `tab_elsewhere`, and `work_layout.find` says
where it is. A program goes on when it has no tab. `work_layout.elsewhere` lists
those that run in no place, and those in a session that is not open any more, with
the session in `was`. `work_layout.take` moves one of these into a pane. It takes
nothing from an open session.

### What waits

`work_layout.marks` has the places of a project in which something goes on, and
one without a `place` for what has no tab. A tab in it has one of two marks:

- `waiting`: it waits for the user, since `since`. `why` is `run_asks` for a
  coding run with a question or a wish for a permission, `burst_asks` for agents of a
  chat that have [stopped to ask](#questions), and `decision_open` for an open
  [decision](#decisions). That one is on the session or thread where it was asked, never
  on a plan.
- `unsure`: a coding run of which nobody can say whether it waits. `why` is a
  reason that the run has for its [state](#states), such as `not_reported`, or
  `not_live` when the engine is not in touch with its program. It counts neither
  in `waiting` nor in `runs_working`.

What the user has [put off](#later) in the inbox has no mark while it is put off,
and nothing counts it. That holds for all three that can wait. A run whose question is
put off isn't `unsure` either. The mark is there again when the item is.

There is no message for a mark that changes. Ask again after an event of a coding
run, a burst, a terminal, a decision, a session or a thread, and after
`coding_run.question`, `inbox.changed` and `work_layout.changed`.

### Folders of a project

`workspace.folders` has the folder of every repository of a project, those that
its builds have for themselves, and a folder without a repository. There can be
none. The `id` is good wherever a method takes a `workspace_id`. Never take the
first one for the user: ask which, or show all.

### Events of the work area

A layout and the place of a program are in no event. `work_layout.file_opened`
says that a file got its id, and `work_layout.files_forgotten` that those of a
session are gone. Neither has a path.

### Errors of the work area

| Code | When |
|---|---|
| `layout_stale` | It was changed since `base_version` |
| `layout_invalid` | The message says what is wrong. The app has made a mistake |
| `layout_too_deep`, `layout_too_many_tabs`, `layout_too_many_programs` | See `LAYOUT_LIMITS` |
| `tab_not_allowed` | This kind cannot be in this place |
| `tab_not_found` | What a tab shows is gone, or belongs to another project or session |
| `tab_elsewhere` | The terminal or run has its tab in another place |
| `tab_is_coding_run` | A terminal that a run started. The tab is the one of the run |
| `drawer_invalid` | The message says what is wrong |
| `program_not_found`, `pane_not_found` | About `take` and `find` |
| `folder_not_found` | It is not one of the project |
| `file_path_too_long` | More than 1,024 bytes |
| `project_not_found`, `session_not_found` | |

`work_layout.file_ref` also has the codes of [files](#errors-of-files).

## All work in one list

`work.overview` answers with `WorkOverview`: every open project of a channel that is
not archived, with the facts that say how its work is doing. The types are in
`work_overview.ts`. What runs in a project and what waits in it is not in there. Take
that from [`coding_run.list`](#coding-runs) and `work_layout.marks`, which every tab
and the sidebar show too.

- The answer comes at once and has what is known. `not_read` says that nobody has
  looked at the folder yet, so never show it as no changes.
- Asking makes the engine look at the folders behind it: two at a time, and each once
  in half a minute at the most. When it has looked at one, everybody who follows the
  events gets a live message, and asks again:

```json
{ "push": "live", "kind": "work.changed", "payload": { "project_id": "..." } }
```

- `look_at` says which projects to look at again. While a page stays open, name those
  where something is at work, and leave the others alone. Without it, it is all of
  them, which is right when the page opens and when the user comes back to the window.
- The numbers are those of [`workspace.changes`](#changes-in-a-workspace) with
  `since_base`, or with `uncommitted` for a folder that was not made from a branch.
  Files that git was told not to look at are not counted. When a look took too long,
  the numbers of the one before stay, with their time in `read_at`.
- `unknown` has a code of `workspace.changes`, such as `diff_unavailable` for a folder
  that is in no repository, and `workspace_not_ready` for one that is missing or being
  made.
- `pull_request` is what `pr.status` remembers, so somebody has to have watched the
  folder with `pr.watch`. `work.overview` never asks GitHub. It has no title, no link,
  no name of a check and no note in it. Whether it is about the last commit in the
  folder is said only when that is the same one; otherwise `commit` is `unknown`.

## The pull request of a folder

The pull request of the branch in a folder, and its checks, as the user's own `gh`
tells them. The types are in `pr_status.ts`, and the rules in
[SECURITY.md](SECURITY.md#pull-request-status).

| Method | Parameters | Answers with |
|---|---|---|
| `pr.status` | `PrFolder` | `PrStatus` |
| `pr.watch` | `WatchPr` | `Empty` |
| `pr.unwatch` | `PrFolder` | `Empty` |
| `pr.refresh` | `PrFolder` | `PrRefreshed` |
| `project.set_pr_status` | `SetPrStatus` | `PrStatusSwitch` |

**By folder.** All but the switch take the id of a folder, as `workspace.folders`
gives it. A project with three folders has three pull requests, and what goes wrong
with one says nothing about the others. A method that gets a project instead
refuses it.

**The switch** is one for a project, and off at first. Then `pr.status` answers with
`off`, a `notice` to show before the user turns it on, and what GitHub would be
asked about in `asks`. Both name the repository and the branch of the project's own
folders, and of the folder that was asked for. They leave out the other folders of
builds, those that cannot be read now, and those that are not at GitHub. The switch
goes for all of them, also for the ones that are added later, and the notice says
that. The event `project.pr_status_set` tells the other windows.
Turning it off ends what goes on and forgets what was read. It can be turned off
for a closed project, and not on.

**Watching.** `pr.status` never asks GitHub. It says what was read before, and looks
at git on this Mac for how that fits the folder. GitHub is asked while somebody
watches: at once, and then once a minute at most. When there is something new,
those who watch get a live message, and call `pr.status` again:

```json
{ "push": "live", "kind": "pr.changed", "payload": { "folder_id": "..." } }
```

- The connection has to follow the events first. One connection has one watch for a
  folder, whatever it shows it in, and `pr.unwatch` ends it. So a window that shows
  it twice counts for itself. The watch also ends with the connection.
- `checks_shown` says that the list of checks is on the screen. Only then is it
  asked which ones have to pass. Call `pr.watch` again when that changes. It does
  not bring a look forward, so `required` can stay `unknown` for a minute.
- Unwatch when the window is hidden. What was read stays, and with it when the next
  look may be.
- The watch ends when the switch is turned off, the project is closed or the folder
  is gone. In the last two cases there is a last `pr.changed`, and `pr.status` then
  says why. When the switch is on again, watch again.
- Another branch in the folder is noticed when somebody calls `pr.status`, or at the
  next look. A commit in the folder is only noticed by `pr.status`, and nobody is told
  of it. So call that every few seconds while it is on the screen. It asks nobody but
  git on this Mac.

**Asking now.** `pr.refresh` is for a click. It works for a folder that is watched,
once in 10 seconds. If it comes too early, `started` is false and `wait_ms` says
when to try again. All folders together get six questions to GitHub in a minute, one
at a time. A look asks up to three, and begins when there is room for all of them.
So it can wait for up to a minute after `started`. `pr.changed` comes when it has
ended, whether it worked or not.

**What `pr.status` says:**

| `state` | |
|---|---|
| `off` | The switch is off |
| `problem` | There is nothing to show. `problem` says why, and `asked` is null when this folder cannot be asked about |
| `not_read` | It is on, and nobody has looked yet |
| `read` | What was read last |

**Never show `read` without its `freshness`.** Only with `is_current` may it look
like the state of things. It is false when what was read is older than 10 minutes
(`is_old`), when it stayed from before because the last look did not work
(`is_from_before`), when there is a `checks_problem`, and when the pull request is at
another commit than the folder, unless it is closed or merged. `note` is a sentence
about that last one, and `commit` says how they stand to each other:

| `commit` | The commit that GitHub has |
|---|---|
| `same` | Is the one in the folder |
| `ahead` | Is older. The folder has more, which nobody has pushed |
| `other` | Is in the repository, but not under what the folder has |
| `missing` | Is not in the repository |
| `unknown` | Nobody can say |

Beyond a `summary` in one line there are these:

- `pull_request` is the open one, or else the newest. It is null when there is
  none, and `notes` then says so. `notes` also names other open ones and says how
  many come from a fork and were left out. `other_open` has their numbers.
- `holds` are words for what is in the way of a merge. When `holds_unknown` is
  true there can be more. That is also so when all checks have passed and GitHub
  says that one has not: then there is one that is not in the list. No word in
  there means that it is ready, and Goober never says that. The assistant is told
  when there can be more, too.
- `checks` is null when they were not asked for, because the pull request is not
  open, or could not be read. Then `checks_problem` says why. The list has 200 at
  most, the ones that failed first. `more` is a sentence when there are others, and
  `counts` has all of them. `checks.read_at` can be earlier than
  `freshness.read_at`: checks that have settled are read again after 10 minutes, on
  a click, or for a new commit. They have when all of them ended five minutes before
  they were read or earlier. When all have passed, and `merge_state` is `unstable`,
  `blocked` or `unknown`, another one may be missing, and they are read at each look.
- A check is in one of six buckets. `unknown` is one that Goober does not know, and
  never counts as passed.

Titles, names and descriptions are what other people wrote. Show them as text, and
use them for nothing else: not for the name of a tab, a notification or a message.
Show `host` before opening a `link`. If it has `xn--` in it, say so.

### Errors of pull requests

These are answers with an error:

| Code | When |
|---|---|
| `workspace_not_found` | There is no such folder in an open project |
| `pr_status_off` | `pr.watch` while the switch is off |
| `not_subscribed` | `pr.watch` before `events.subscribe` |
| `pr_not_watched` | `pr.refresh` for a folder that nobody watches |
| `project_not_found`, `project_closed` | For the switch |

A folder that is not there now has the codes of
[files](#errors-of-files). These are in `problem` or `checks_problem`, each with a
`message` for people:

| Code | When |
|---|---|
| `gh_not_found` | Neither the login shell nor the usual folders have it |
| `gh_not_safe` | It belongs to somebody else on this Mac, or they can change it |
| `gh_no_version`, `gh_too_old` | It does not say which version it is, or is older than 2.50.0 |
| `gh_not_signed_in` | |
| `gh_timeout`, `gh_output_too_large` | It took too long, or printed too much. It was stopped |
| `gh_cancelled` | It was ended before it had an answer |
| `gh_failed` | It ended with an error. It does not say more to a program |
| `pr_unreadable` | Its answer about pull requests is not what its manual says |
| `checks_unreadable` | The same about checks, or it ended with an error that they do not explain. It seems to end like this when there are none, too |
| `pr_too_many` | More than Goober reads have a branch of this name, and none of those is this one's |
| `pr_input_refused` | The repository or the branch has a name that is not passed on |
| `remote_not_github` | The remote is not at github.com |
| `no_remote`, `no_branch` | The repository has no remote, or the folder is on no branch |

`problem` can also have the codes of [changes](#errors-of-changes) that are about
git and the repository.

## What the user is still writing

| Method | Parameters | Result |
|---|---|---|
| `unsent.list` | | `UnsentTexts` |
| `unsent.keep` | `KeepUnsent` | `UnsentKept` |

A message, a task, a plan or the text of a handoff that nobody has got yet. The app
has all of it, and gives a copy to the engine a moment after each change, so that it is
there again after Goober was quit or has crashed. `text` is null when it was sent or
thrown away. Ask for the list once, when the app starts.

A name is the app's own: a kind, and the ids of what the text is about, with
slashes in between. It has letters, digits, dashes, dots and slashes, at most
`UNSENT_LIMITS.name`. Anything else is refused with `bad_params`. The engine doesn't look
into a text, with one exception: when something is deleted for good, everything goes
that has its id in the name or in the text. So put the id of a message into the text
that was begun with it.

`kept` is false when the text is longer than `UNSENT_LIMITS.text`, or all of them
together would be more than `UNSENT_LIMITS.all`. What was kept under that name is gone
then too, because it is older than what the user sees.

No event and no live message tells of any of this, and no other client than the app
gets it. An older engine doesn't have these methods.

## The decision inbox

One list of everything that waits for the user, in all projects that are open. The
types are in `inbox.ts`. What the user reads about it is in [INBOX.md](INBOX.md).

| Method | Parameters | Answers with |
|---|---|---|
| `inbox.items` | | `Versioned<Inbox>`, for the app's own screen |
| `inbox.list` | | `Versioned<InboxList>`, for whoever acts for the user |
| `inbox.count` | | `Versioned<InboxCount>` |
| `inbox.news` | | `Versioned<InboxNewsList>` |
| `inbox.answer` | `AnswerInboxItem` | `Versioned<Inbox>` as it is then |
| `inbox.later` | `PutOffInboxItem` | `Versioned<Inbox>` as it is then |
| `inbox.unlater` | `TakeBackInboxItem` | `Versioned<Inbox>` as it is then |

### The list

The engine makes the list each time that it is asked, from the state that it has
anyway. So an item is gone when its reason is, whoever ended it and wherever. Show
the items in the order in which they come, and sort nothing. A button or a key that leads
to the next item goes through `items` from the first to the last and has no order of its
own. `rows` of `inbox.list` has the same order, and after it those that are put off.

`id` stays the same as long as the item is there. `version` is another one as soon
as anything has changed that the user decides on: the question, the amount, the
command, the state. It stays when only the age, a count or something beside the
question has changed. It says nothing about any of these, so do not read it.

| `kind` | It waits as long as | `detail` | `open.place` |
|---|---|---|---|
| `run_asks` | A coding run asks something | `question` | `run` |
| `burst_asks` | Agents want to spend more than the user is asked for, or to send more requests to a [plan](#plans). Or they would use [usage credits](#usage-credits), and then the item has no answers | `spending` | `chat` |
| `burst_day_limit` | Agents are held at the limit of the day, in dollars or in requests | `spending` | `limits` |
| `plan_used_up` | Agents are held because the user's plan has nothing left | `spending` | `chat` |
| `burst_held` | Agents are held for any other [reason](#questions) | `spending` | `chat` |
| `setup_failed` | A workspace is `setup_failed` | `setup` | `project` |
| `folder_missing` | A workspace is `missing` | `folder` | `project` |
| `day_limit` | The limit of the day is reached, and no agent is held because of it | `day` | `limits` |
| `decision_open` | A [decision](#decisions) is open that was asked in an open session or in none | `decision` | `decision` |
| `tasks_suggested` | A plan has suggested tasks. One item for each plan, with their `count` | `tasks` | `plan` |
| `run_failed`, `run_cut_off`, `run_finished` | Nobody has [looked at the run](#looking-at-a-run) | `run` | `run` |
| `request` | A tool's request is open and its time is not over | `request` | `request` |

`run_asks`, `decision_open`, `plan_used_up` and the three `burst_` kinds are those that
[`work_layout.marks`](#what-waits) has as `waiting`, as long as they aren't put off.
Both come from the same place in the engine.

In `spending` a question about a plan has its numbers in `question.plan` and
`plan_today`. The amounts in dollars say nothing about it then, so do not show them.

`about` has the ids that `open` needs. `names` are for showing, and null for one that
has no name or was deleted. `context` has at most two messages of other agents. They
are not part of the question, so keep them apart from it. Texts are plain. Whoever
wrote them can mislead, so show them as theirs and make no link of anything.

What a run asks is in no event and no file. After the engine has ended, a run that was
asking is a `run_cut_off` with `question_lost`, and the `note` says it.

### Answering

`answers` has what the user can say to an item in the inbox. It is empty when they have
to go to `open`. `inbox.answer` takes one item, in the `version` that the user has in
front of them, and one of these:

| `answer` | What it does |
|---|---|
| `go_on` | What `burst.continue` does with the question that was shown |
| `stop` | Ends the burst, if the question that was shown is still open |
| `run_setup_again` | What `workspace.setup_retry` does with `setup: "run"` and the command that was shown |
| `{"choose": 2}` | What `decisions.answer` does with this answer of the decision that was shown. With `go_on_with` beside `answer` that agent goes on, as with `decisions.answer`. No other answer takes it |

A decision has no `answers` when it is longer than fits, and `note` says so. If it is not
as it was shown, the answer is `decision_stale` and not `item_stale`.

If the item is gone or has another version, the answer is `item_stale` and nothing
happens. Ask for the list again then, and let the user look at it. Never send an answer
again by yourself with a newer version. Of two windows that answer the same item, one
gets `item_stale`.

No method answers more than one item, and there will be none.

### Later

`inbox.later` puts an item off in the version that was shown, until a time at most
`INBOX_LIMITS.laterDays` ahead. `until` can be null for an item whose `can_wait` is
`time_or_change`: it is back when its version changes. The item is then in `later` and
does not count. It is back when its time has come, and at once when its version is
another one. `inbox.unlater` takes it back before that. When its reason ends, it is gone
from both lists.

Only the kind, the id, the version and the two times are stored, in no event.

### When to ask again

There is no message for each change of the list. Ask again after:

- an event about a `burst`, `coding_run`, `workspace`, `project`, `session`, `task`,
  `decision`, `repository`, `thread` or `agent`, and after `setting.changed`
- the live messages `coding_run.question` and `inbox.changed`. The second one has no
  fields. It comes when something was put off or taken back, and when the time of
  something has come that was put off, at most 15 seconds late after the computer slept
- `expires_at` of a `request`, and midnight while there is a `day_limit` or a
  `burst_day_limit`, because time makes no event

Several of these come together, so wait a moment and ask once.

### News

`inbox.news` has what is good to know and needs no answer: `run_finished` for a run
that was done and that the user has looked at, `thread_merged`, and `request_ended` for
a request that nobody answered in time. It is counted nowhere. Nothing marks it as read.

### Who may read what

`inbox.list` has ids, numbers, times and Goober's own words, and no text of anybody. It
is what the assistant and outside tools get. `inbox.items` and `inbox.news` have names,
questions and commands, and are for the app alone.

### Errors of the inbox

| Code | When |
|---|---|
| `item_stale` | The item is gone, or not as it was shown. Nothing was done |
| `decision_stale` | The same for a decision |
| `not_answered_here` | The item has no such answer. It is decided where `open` goes |
| `cannot_wait` | A `request` cannot be put off |
| `later_needs_a_time` | `until` is null, and only the user can change this item |
| `later_is_over`, `later_is_too_far` | `until` is not ahead, or too far |
| `workspace_busy`, `engine_stopping` and others | As with `burst.continue` and `workspace.setup_retry` |

## Searching

Finding things by the words in them. The types are in `search.ts`. Everything
comes from an index in the engine's own database.

| Method | Parameters | Answers with |
|---|---|---|
| `search.add_files` | `AddFiles` | |
| `search.query` | `SearchQuery` | `SearchResults` |
| `search.preview` | `PreviewOf` | `Versioned<SearchPreview>` |
| `search.rebuild` | | `SearchRebuild` |

### What can be found

| Kind | By its title | Also by |
|---|---|---|
| `session`, `thread` | Title | |
| `message` | | The first 4,096 characters of what it says |
| `project`, `channel` | Name | Purpose |
| `agent` | Name | Handle |
| `file` | Name of the file | Its path, and the words its name is made of: `step` finds `PaymentStep.tsx` |
| `plan_document` | Title | All of its newest text. No older version, and nothing that waits in it |

Messages are those of people and agents, recaps, merges, notes and reviews. The
app's own notices cannot be found, nor the assistant's conversation. Neither can
anything else: no key, setup command, terminal output, content of a file,
comment on a file, persona or text about the user. `catalog.rs` in
`goober-search` has the whole list. Settings are the app's own business.

A change can be found as soon as the command that made it has answered. A reply
can be found when it is complete.

Files are those that git tracks or would offer to track, at most 20,000 for a
workspace. They are known once somebody has asked for the
[changes](#changes-in-a-workspace) of the workspace or has called
`search.add_files`, and go when it is moved to the Trash, forgotten or purged.

`search.add_files` asks git for them and answers when they can be found. The app
calls it when the user opens the search, for the project they are in. Within ten
seconds of the last time it answers at once. Its errors are those of
`workspace.changes`.

### What to type

Each word has to be there, and the last one may be the beginning of a word. So
`step pay` finds `Payment step`, and `pay step` does not, because `pay` is no
word in it. Case and accents make no difference. Nothing has a special meaning,
quotes and operators included. Signs between letters separate words, so `fix-it`
finds what has the word `fix` and right after it one that begins with `it`.

At most eight words are looked for, and the first 256 characters are looked at.
More than that is ignored. A text without a letter or digit finds nothing. That
includes emoji.

Chinese, Japanese, Thai, Lao, Khmer and Burmese are written without spaces, and
what is typed is found wherever these characters follow each other. Two things do
not work as somebody who writes them would expect. A Korean word is found by how
it begins, and only as the last word when a particle follows it. And in scripts
with vowel signs, such as Thai and Hindi, the signs are ignored, so that words
that differ only in these are the same.

Send the next search when the answer to the one before has come. The engine does
two at a time, and what waits for its turn is not dropped when there is a newer
one.

### What comes back

Results are in groups by kind, the best first in each, and the group with the
best result of all first. `total` says how many there are beside those in `hits`.

1. First comes what has exactly this title, or for an agent this handle.
2. Then what has all the words in its title.
3. Then the rest.

Within each of these the better match is first, and of two that are as good the
newer one. The same search gives the same order again. Files are in the same places
in every copy of a repository. So `near` takes the project that the user is in, and
its files come before the others in each of the three.

`marks` say which letters match, counted as JavaScript counts the `length` of a
string. They go around whole characters, with the accents that belong to them.
Text in a result is what somebody wrote. It can hold markup and characters that
hide or reorder text, so show it as text and mark those.

`author` and `agent_id` say who wrote a message, or the newest version of a plan
document. For everything else they are null.

What is archived or closed is found like everything else, and `state` says so.
What is purged is not found. If a project has lost its name and not its purpose,
it can be found by that and its `title` is null. A title that goes with a
message, in `session_title`, can be `"purged"`.

A session without a title is no result of its own, but what was said in it is. A
result in such a session has its `session_first_words`, and so has each session
in a preview. They are read from the message when the answer is made, and only
for the app. The index has that message like any other, and no copy of it for
the session. The same goes for a thread without a title and its `first_words` in
a preview.

A `scope` narrows a search to one channel or project. Agents are in neither.

With `kinds` only those are looked for, and the others are in no number either. Ask for
the kinds that you can show. That changes nothing about what is found of these.

`search.preview` shows a little of one result. It is put together from what
`session.get`, `message.list` and the others answer. `seq` belongs to the thing
itself. What goes with it can be newer. Of a plan document it has the first 4,000
characters, with those that nobody sees written out.

Somebody else than the user can find a [plan document](#plan-documents) too. They get its
title without keys and never an `excerpt`, because a part of a text can begin in the
middle of a key.

### Making the index again

The engine compares the index with the database when it starts, and completes it
in the background if something is missing. Everything else is found meanwhile.
`search.rebuild` throws the index away and fills it again, the newest things
first. The engine does the same without being asked when the index turns out to be
damaged. Until it is done, a search finds only what is in the index by then.

Both go on beside everything else, and `rebuilding` is true in the answers
meanwhile. The events are `search.rebuild_started`, with the `reason`, and
`search.rebuilt`, with the number of `documents`. They are about the entity
`search_index`.

The list of a workspace's files is in no other place and stays where it is. Files
that were added while the index was damaged come when the workspace is looked at
again.

### Errors of the search

| Code | When |
|---|---|
| `channel_not_found`, `project_not_found` | For a `scope`, also when it is not an id |
| `session_not_found`, `thread_not_found`, `message_not_found`, `project_not_found`, `channel_not_found`, `agent_not_found`, `file_not_found` | For a preview: there is none, or it is something that cannot be found |

The preview of a plan document has the code from
[its own errors](#errors-of-plan-documents), `document_not_found`.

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
