# Architecture

Goober is a local, open-source agentic development environment: chat with
several AI agents in a project, branch a side conversation and merge it back,
then hand the plan to your own coding CLI in a worktree and terminal, and watch
it from one place. Everything runs on your machine.

This document describes the design. Version one is being built in stages; the
repository currently holds the scaffold, so most of what follows is the target,
not shipped behaviour. See [ROADMAP.md](ROADMAP.md) for what comes when and
[SECURITY.md](SECURITY.md) for the rules every part must keep.

## Processes

Three kinds of process:

1. **`goober-engine`** (Rust, tokio). One per user and data directory,
   detached from the UI and started by the app when absent (a single-instance
   `flock`). It owns pseudo-terminals, terminal state, the database, provider
   calls, Keychain access and the hook socket. Quitting the app leaves the
   engine and its sessions running. If the engine dies its terminals die with
   it; on restart they are marked `lost`, and a coding session can be resumed
   with the CLI's own resume command.
2. **The Electron app.** A main process that holds the only engine connection,
   and a sandboxed renderer (React, Vite, TypeScript) with no direct access to
   the engine.
3. **`goober-hook`**. A tiny binary that a coding CLI's hooks call to report
   status. It prints nothing, exits 0 quickly, and cannot approve or deny
   anything.

Shells and coding CLIs are children of the engine inside pseudo-terminals. Each
chat session and provider call runs in its own task with a panic boundary, so a
fault in one cannot take the process down.

## Data directory

Every path comes from the `goober-paths` crate. `GOOBER_DATA_DIR` selects the
data directory. Release builds default to the per-user application support
directory. Debug builds require the variable and refuse to start if it is unset
or points at the real directory, so development and tests can never touch live
data. This is the only crate that names the real directory; a repository check
enforces it.

## Engine to UI protocol

- **Transport:** a Unix domain socket in a private directory (mode 0700, socket
  0600). No TCP listener. Two connections per client: one for control messages
  (JSON frames) and one for terminal bytes (binary frames).
- **Framing:** 4-byte big-endian length, 1-byte frame type, payload. Oversize
  or unknown frames close the connection.
- **Handshake:** `Hello` then `Welcome`, with an exact protocol version match, a
  per-start random token, a peer user-id check, and refusal of any peer that
  descends from the engine's own process.
- **Requests** are `{id, method, params}` and get `{id, result | error}`.
  Subscriptions take a sequence number and replay missed events, so restarting
  the UI loses nothing. Each subscriber has a bounded queue; overflow tells the
  client to resync from a snapshot.
- **Terminal backpressure** is credit based: the client grants byte credit and
  the engine stops reading a terminal when credit runs out.
- **Types:** TypeScript types are generated from the Rust types and CI fails if
  they are stale.

Operations that start a process or send input to a terminal take an
`AppOrigin` value that only the connection module can create, so the compiler
enforces that they originate from the app and not from a hook or a provider.

## Data model

SQLite in WAL mode. An append-only event log is the source of truth; the
tables the app reads are projections written in the same transaction and
rebuildable from the log.

- Event payloads carry identifiers and metadata only. They contain no message
  text and no hash of it.
- All text that people or agents write (messages, recaps, handoff notes,
  titles, agent personas, the profile "about you" text) lives in one `content`
  table, and what can be searched for also [beside the index](#search). Text can
  be purged; events cannot be edited or deleted. A purge cannot
  reach backups outside Goober, or text already sent to a provider.
- Usage (tokens, cost, session lifecycle) is recorded from the first message so
  later reports have history. Cost carries a basis: measured, estimated,
  subscription-equivalent or unknown.
- Terminal output is not stored in the database.
- Which files of a workspace you have viewed is in no event, only in the table
  `file_viewed`, as digests. A rebuild leaves it alone. It has the 5,000 newest
  marks of each workspace.
- How tabs are arranged is in no event either. `work_layout` has the layout of
  each place, with ids and no text, and `work_layout_ref` the one place that a
  terminal or coding run is in. A rebuild leaves both alone. The path of a file in
  a tab is a text like any other, and `work_layout_file` is a projection.
- The [decision inbox](INBOX.md) is no table. It is made from all of this each time
  that somebody asks, so it can never say something else than the screens. Only what
  the user has put off is stored, in `inbox_later`. A rebuild leaves that alone.
- A message that tells the agents what the user [decided](DECISIONS.md) has no text.
  It says which version of the decision and which answer it is about, and what the
  agents read is made from those each time.
- A [plan document](PLAN-DOCUMENTS.md) has each version of its text whole, and beside it
  which lines were written in which version. That is noted with the version and never
  found by comparing. Whoever changes one, and whatever they change, goes through one
  function, `change` in `services/plan_documents/change.rs`, that knows who asks.

## Workspaces

A project has exactly one workspace: a folder the user chose, or a git worktree
that Goober makes on a new branch, at `<workspaces root>/<repository>/<project>`.
The root is `Goober/workspaces` in the home folder for the live data directory,
`workspaces` inside any other data directory, or what the user chose.
`goober-paths` is the only crate that names it.

- `goober-worktree` looks at repositories, makes worktrees and copies ignored
  files. It runs the system's `git` by argument vector, through a `Runner` that
  the engine provides, so every process still starts in one place. Its module
  `git.rs` is the only one that builds git commands.
- `services/project_workspace` has the list of repositories, runs the user's
  setup command, and notices folders that went away. It implements the
  `Provisioner` that `project.create` asks for a worktree.
- `services/project_workspace_removal` tells what is in a workspace, moves it to
  the Trash, and gets it back. The table at the top of it says what an engine
  leaves at each step, and what the next one does.
- `goober-trash` moves a folder to the Trash and does nothing else. The engine is
  given a `Trash` when it starts, as it is given a place for secrets. Only
  `main.rs` names the user's own, and only for release builds.
- One change to a repository happens at a time, with a lock for each repository.
  No transaction of the database is open while git runs.
- Neither knows about terminals, agents or the chat. Whether something runs in a
  workspace is read from the rows of those services.

A worktree is made in steps that can each be taken back: its folder, its branch,
its files. The rows are stored first, in the state `creating`. If it fails, they
go again, unless something is left that cannot be removed safely. What a
workspace is isolated from, and what not, is in
[SECURITY.md](SECURITY.md#workspace-isolation).

### Looking at the files

- `goober-files` lists a folder, reads a file, looks for a text in files and
  watches a folder. It goes from an open folder to one name at a time, so no link
  and no swap leads it outside. What an agent gets has a door of its own there.
  `goober-worktree` opens what it copies with the same code. It knows nothing of
  git, and nothing in it writes or starts anything.
- `services/files` says which folder belongs to a workspace and whether it can be
  looked at now, and passes on what `goober-files` found. Whoever knows what git
  ignores gives it an `IgnoreProvider`.
- A watch is the system's own: macOS tells which folders changed, and when it has
  lost track. The engine looks at nothing by itself, so a workspace costs nothing
  while nothing happens in it or nobody has it on screen. One watch serves all
  connections that look at the same workspace, and ends with the last of them.
- `goober-text` has the one list of characters that nobody sees, and the rules for
  them. The engine refuses them in names, the chat looks through them for forged
  speakers, and the app gets a generated copy to write them out.

### The pull request of a folder

- GitHub is asked through the user's own `gh`. `goober-pr` makes its three lists of
  arguments and reads what it answers. It starts nothing, opens no file and knows
  no network, so all of it is tested with texts.
- `services/pr_status` finds the program, starts it, and says how often. There is
  one look for each folder, however many windows show it, and none when nobody
  does. What was read is kept in memory.
- Which repository and branch it is, `goober-worktree` reads from the settings of
  the repository. It also says how the folder stands to the commit that the checks
  are for.
- In the app, `drawer/pull-request` has the part of the drawer and the button in the
  top bar. Both read the same `PullRequestStatus`, one for each folder. It tells the
  engine for how long somebody can see something of it. `words.ts` puts what is known
  in order, so the button and the first line can't say different things. After
  everything that can make an answer an old one it is drawn as old, until the next one
  is there: when the window was hidden, when the Mac slept, when the user was in
  another app.
- What this keeps apart, and what it cannot, is in
  [SECURITY.md](SECURITY.md#pull-request-status).

## Terminals

`goober-pty` opens pseudo-terminals, reads them and keeps their screens. The
engine's `spawn.rs` starts the programs, as it starts everything else, and
`services/terminal` connects the two with the protocol: which folder a terminal
may start in, what a program gets to know, and which connection sees the output.
A stream connection belongs to one control connection, and only that one can
attach its views.

Each terminal has a headless grid (`alacritty_terminal`) that keeps the visible
screen but no history, plus a 512 KiB ring of raw output. On attach the engine
feeds the ring through a temporary grid with 2,000 lines of history, serializes
the result as terminal sequences, discards it, then streams live frames. After
a reattach, scrollback therefore reaches back only as far as the ring.

When nobody reads a terminal, macOS discards what a program printed 0.6 seconds
after the program exits. The engine therefore keeps the program's side of every
terminal open as well, at the cost of a second descriptor per terminal. The
program then cannot finish exiting until the engine has read everything it
printed, however far behind a view is. Its exit status is reported after that.
The same holds for output stopped with Ctrl-S: the program stays until output
resumes or the terminal is closed.

The engine's grid is the only component that answers terminal queries, and it
drops clipboard requests. Attach and replay write nothing to the terminal. In
the renderer, xterm.js is a view that swallows replies to device queries.

Each terminal has one thread, which reads it. Each view has a task, which waits
for output and credit, then for its turn on the socket, and takes the output only
then. So output that a client is slow to read stays in the terminal's queue,
which is limited to 1 MiB for each view. `scripts/smoke-300.sh` measures an
engine with 300 terminals, and with `--soak` whether it grows over hours.

## Chat

- **Providers** implement a `ChatProvider` trait that streams text, usage and
  errors. Version one targets Anthropic, OpenAI, an OpenAI-compatible provider,
  and a LiteLLM proxy of the user's own. Origins are compiled in, except for that
  of the proxy; redirects are off.
- **A plan of the user's** can answer too. What more it needs than a key is behind one
  interface of the till (`PlanRoute` in `services/chat/till.rs`): a place, because only
  a few may write at once, and a pass, once it is certain that the plan can be used.
  The Claude plan is reached by the user's own signed-in program.
  `goober-chat/src/provider/claude_plan` writes what the program is given and reads
  what it says, and starts nothing. `services/chat/claude_plan` finds it, starts it and
  ends it. Between two requests of a reply the program waits. `Parked` in the till holds
  it, so that the loop for all tools can listen to it, go on with it or end it. See
  [CLAUDE-PLAN.md](CLAUDE-PLAN.md). The ChatGPT plan is reached over HTTPS
  with a sign-in that Goober keeps. `goober-chat/src/provider/chatgpt.rs` has the
  requests, and `services/providers_chatgpt.rs` the sign-in for one of them. See
  [CHATGPT.md](CHATGPT.md).
- **Agents have no tools that start a program or change a file.** Text goes in
  and text comes out; nothing parses agent output into commands. Each agent is told
  so in a fixed text (`goober-chat/src/abilities.rs`), so that it promises nothing
  it can't do.
- **The tools** are a closed list (`goober-chat/src/tools.rs`): to look at the files
  of the project, and to read and write [plan documents](PLAN-DOCUMENTS.md). A reply
  with tools takes several requests, its rounds: the agent asks, the engine answers,
  and the agent goes on. Each request is one of its own for the spending limits, and
  one function (`reply_ceiling`) says what all of them can cost together. In the last
  one the agent can't ask any more, so a reply always ends with an answer. Rounds are
  in memory only.
  In the engine, `chat/reply.rs` goes from one request to the next, in one loop for
  all tools. `chat/reading` has who may (`access.rs`), how a file is looked at, and
  what is written down of what was read (`kept.rs`), and `chat/documents.rs` has what
  an agent does with plan documents. A round in which it wrote stays in the request
  whatever happens, and what was read is the first to go. Files are for each project
  and documents for each agent to turn on. `AGENT_READING_LIVE` in `chat/reading` is
  true only as long as the app shows what was read. The rules are in SECURITY.md, for
  [files](SECURITY.md#agents-reading-files) and for
  [plan documents](SECURITY.md#agents-and-plan-documents).
  Which models can use tools stands beside the prices, in `prices.toml`. A model
  that refuses them gets the same request once more without, and that is remembered
  for the place where it is, so that not every reply begins with a refusal.
- **Context assembly.** The transcript is append-only and each agent has a seen
  cursor. The view for one agent is a pure function of the events up to a
  sequence number: its persona in `system`, its own turns as assistant turns,
  everyone else's as tagged user text. Rendering at sequence n+1 keeps the
  rendering at n as a prefix, which keeps provider prompt caches warm. Speaker
  tags inside message bodies are escaped so an agent cannot forge another.
- **How full an agent is** is read from the same view. Each text in it is marked
  with what it is where it is written, so the parts of the meter are the request
  and cannot drift away from it. The same estimate decides whether a request still
  fits. Nothing of this is stored; it is made when a screen asks.
  `scripts/measure-context.sh` measures how long that takes.
- **Threads** branch from any message, also from one in a thread. A thread has
  only its own messages. What it begins with is read from the line it branched
  from, up to the branch, in one query at any depth. So the view of a thread
  starts with the same blocks as that of its parent, and a provider's cache of
  them serves both. Each line has its own queue and its own burst.
- **Merges** add one message to the line that the thread branched from, and end
  the thread, in one transaction. No message is changed or moved, so what agents
  saw before stays the beginning of what they see. A recap is the text of that
  message. A thread that comes back as a whole is not copied: the message refers
  to it, and it is read again for each view. What the header says was stored when
  the thread ended, with the version of its words, so it never changes either.
- **Turn taking.** An agent replies when mentioned; with no mention the
  session's lead agent replies. Agent-to-agent replies are capped per message.
- **Spend limits** are user settings: an amount to ask before continuing, and a
  daily stop. The first run asks for both and either can be changed or turned
  off at any time. Before each call the engine reserves the estimated cost; if
  a limit is on and the reserve would pass it, nothing is sent and the user is
  asked.

## Coding sessions

A coding session runs the user's installed coding CLI in a real terminal, with
hooks reporting status through `goober-hook` over a separate, report-only Unix
socket. Hook settings are passed on the command line; Goober does not edit the
CLI's own settings files. The adapter interface (`CodingAgentAdapter`) builds
the launch command, writes the hook settings and turns reports into status
events, so more CLIs can be added behind the same trait. One table, in
`goober-agents/src/status.rs`, makes the state of a run from those events, from
what its terminal prints and from keys that the user presses. What a run costs is
not known: the CLI documents no way to tell that a program beside it could use.

In the app, `app/src/renderer/tools` has what every screen says about a coding
tool: its name, whether it is here and will do, what the user has to allow in it,
and what a run of it cannot tell. A tool that is added gets its words there.

### From a plan to a run

- `services/handoff` shows what a build starts with, and starts it. What that is stands
  in one struct, `Facts` in `facts.rs`. It is read for the preview and again in the
  transaction that stores the run, and the two have to be the same to the byte.
- The brief can come from an agent. `services/handoff/draft.rs` has what it is asked, and
  `Chat::draft_until` asks it like for every other draft. What a purpose is not made from
  stands in `DraftPurpose::leaves_out`: a new kind of message that carries the text of a
  file or a page belongs in there.
- A run can be started for something: an `Errand`, in `services/agents/errand.rs`. It
  writes what it has to say in the transaction of the run, and hears whether the program
  started. `services/agents` starts runs and does not know what they are for. A later
  engine asks the same errand about a run that the last one did not get to start.
- `bound.rs` keeps what the user was shown, for one use, and is the only place that says
  that something is not what they saw.
- Tasks and decisions each write their own rows. `services/tasks/confirm` makes the text
  of both, from a template with a number that is stored with the run.

## Search

`goober-search` keeps a full-text index (SQLite FTS5) in the engine's database.
It is a sink of the store: it is told which rows a command changed and writes
their documents in the same transaction, whatever the command was. Everything an
answer shows is read from the projections.

Which texts can be found is one list, `catalog.rs`. A test compares it with the
schema, so a new text column, kind of message or kind of session fails the tests
until somebody has decided about it there.

SQLite's tokenizer takes a stretch of Chinese or Thai for one word. The texts are
therefore given to it with a space between the letters of such scripts, and so is
what is searched for. To say which letters of a result match, the engine puts the
few texts of an answer into a second index, in memory and with the same
tokenizer, and asks it. Nothing in Goober imitates the tokenizer.

The index itself only knows which words are in which document. To take a document
out of it, SQLite has to be told the words that were put in, so the store keeps
what was indexed in a table beside it, `search_text`, and goes by that. The schema
refuses to delete this text while its words are in the index, and to delete the
text in `content` while there is a document for it. So words cannot be left
behind, whatever a later version does with a text before it is indexed.

Taking the words out of every page is quick for one message and slow for
thousands of files. When a command removes a lot, only the documents go with it.
The store then takes out their words in short transactions, with other commands
between them. A purge also finishes the merges that SQLite has begun by itself,
because a half-done merge keeps the beginnings of some words. What is left to do
is in the database, so a crash does not lose it, and a purge is called finished
when nothing is left.

Marking documents as removed and merging the whole index would be less work for
thousands of them. It leaves words behind: the marks contain them, and after some
merges even SQLite's `optimize` keeps the marks.

If the index is damaged, commands go through without it. The store empties it,
the engine makes it again from the projections and logs that it did.

### How long a search takes

Searching for the first two letters of a word takes the longest, and the time
grows with the index, because every document with such a word is looked at to find
the best ones. The aim is 100 ms for 19 of 20 searches. It is met with 200,000
documents and not with 500,000. `bench/results/search-latency.json` has the
numbers for these and for commands, purges and making the index again.

### Colours for code

Code has colours in messages, files and changes. `app/src/renderer/highlight` makes
them: it goes over each line once and says where a word, a text or a comment begins
and ends, for seventeen languages that are tables in `languages.ts`. It gives numbers
and never markup, so whoever draws the code still draws text. A language comes only
from that list, its steps are counted, and a text over 200 KiB or a line over 2,000
characters has no colours. A new language is one table and one sample.

### The search in the app

Command K opens one field over any screen. `app/src/renderer/search` has all of
it. The engine finds what is in its database. The app adds what only it knows:
its settings with their other names, its actions, and sessions without a title,
whose first words it has from the engine and the index does not have. Then it
says which of all these is the best match. The order depends on nothing but the
words and what there is, so the same words give the same list. Only where nothing
matches, one wrong letter in a word of five or more is forgiven, and only for
settings and actions. Those come under "Did you mean".

One question is under way at a time, and then the newest words are asked. The
list follows with each answer, and an answer to older words never takes the place
of a newer list. When the list is 200 ms behind the keys, it shows what the app
finds by itself and says that it is still looking. From then on what is
highlighted stays, whatever comes, because somebody can be about to press Return.
Without an engine it is the same, with a line that says so: settings, actions and
everything that has a name are found, and nothing that was said. Return pressed
before everything is there waits for it.

Return does what the bottom line says. It opens a place, or it turns a switch
that the engine lists as harmless (`tool_access` is `right_away`). Other settings
are changed on their page, where it says what comes with the change. No row
spends money, sends anything or deletes. Over another dialog the search does not
open, because a result would lead away from a question without an answer.

How long it takes from a key to the list on the screen is in
`bench/results/search-app.json`.

## Repository layout

| Path | Purpose |
|---|---|
| `crates/goober-paths` | Data directory resolution (real) |
| `crates/goober-protocol` | Wire types |
| `crates/goober-store` | Event log and projections |
| `crates/goober-search` | The search index |
| `crates/goober-secrets` | Secret types and Keychain access |
| `crates/goober-pty` | Pseudo-terminal hosting and grids |
| `crates/goober-chat` | Chat providers and context assembly |
| `crates/goober-agents` | Coding-agent adapters |
| `crates/goober-worktree` | Git repositories, worktrees and copied files |
| `crates/goober-trash` | Moving a folder to the Trash |
| `crates/goober-files` | Reading, searching and watching the files of a folder |
| `crates/goober-pr` | What `gh` is asked about a pull request, and what its answers say |
| `crates/goober-text` | Characters that nobody sees, and letters that look alike |
| `crates/goober-tasks` | Reading suggestions of tasks and questions to the user out of text, and the text for a coding tool |
| `crates/goober-engine` | The engine binary |
| `crates/goober-hook` | The hook binary |
| `app/` | Electron app |
| `packages/protocol/` | Generated TypeScript protocol types |
| `scripts/` | Repository checks and tooling |
| `docs/` | This documentation |

`goober-chat` must never depend on `goober-pty` or `goober-agents`; this keeps
chat output from ever reaching a terminal.

## Supply chain

`cargo deny` checks licences and advisories. Both ecosystems use lockfiles. No
dependency may run an install script, and the allowlist is empty. CI uses
read-only token permissions, no secrets, no `pull_request_target`, and actions
pinned by commit.
