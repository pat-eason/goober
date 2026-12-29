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

One exception, and nothing wider: while the user signs in with ChatGPT, the
engine listens on 127.0.0.1 for one callback, in one file. See
[Signing in with ChatGPT](#signing-in-with-chatgpt).

### I2. No secrets in the wrong places

No secret appears in the database, logs, events, protocol responses, command
lines or child environments, with one named exception: a per-terminal hook
token that is report-only and dies with its terminal. No session text or hook
text appears in events. API keys are write-only through the protocol, held in
the macOS Keychain, and wrapped in types that redact themselves when printed.
Only the live data directory uses the Keychain service that holds your real
keys, `app.goober.secrets`. Any other data directory gets a service of its own,
in every build, and a development build refuses the live directory.

macOS can ask you at every read of an entry. So the engine reads each one once,
when it is first needed, and keeps it in its own memory until it ends. If you say
no, that holds for the one who asked and for whoever waited with it, and the next
one asks again. If you delete an entry in Keychain Access, Goober sees that before
it uses the key again. If you change one there, Goober has the new one after its
engine has started again. Change keys in Goober instead, and they count at once.

### I3. Text never becomes a command by itself

No code path turns text from agents, repository files, web pages, terminal
output or tickets into a command without a human-originated approval. This is
enforced by:

- the `AppOrigin` type, which only app connections can obtain and which the
  process-starting and terminal-input operations require;
- `goober-chat` having no dependency on `goober-pty`, `goober-agents` or
  `goober-files`, and no way of its own to files, programs or the network but for
  the client that talks to the providers;
- chat agents having no tools that start a program or change a file. All tools
  that there are stand in one closed list, `goober-chat/src/tools.rs`. They look at
  [files of the project](#agents-reading-files), or read and write
  [plan documents](#agents-and-plan-documents), which Goober keeps. An agent asks
  for one in a field that its provider has for that, never in the text of a reply.
  The engine carries out only what was offered with that request, whatever a
  provider's answer asks for;
- no chat agent having a tool that sends anything to anybody but the agent's own
  provider. A change of that needs a security review first, because an agent that
  has read the user's files could send them away;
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

What it does read there, and never writes, are the [skills](#skills) that you have
written for these tools, when you want to use one in a message.

### I7. Terminal escape sequences are restricted

Escape sequences that read or write the clipboard, or that alter window state,
are off by default. The one exception is the [title](#terminal-titles) of a coding
tool, which is shown and does nothing.

### I8. The hook reporter is silent and powerless

`goober-hook` prints nothing, exits 0 within one second, reports status only,
and cannot approve or deny anything. Hook output can reach an agent's context,
and a decision object is how a permission hook decides, so the reporter never
emits either.

## The app's window

How the Electron app keeps I4, and what it adds to I1 and I2.

**What a page can do.** `window.goober` has ten functions: call a method of the
engine, follow the event log, get the port of a terminal, be told about the
connection, let the user choose a folder, let the user sign in with ChatGPT, ask
how the last window looked, say how this one looks, be told what the user chose in
the menu of the app, and be told when the Mac goes to sleep and when it wakes. The
main process checks every message: it must come
from the top frame of one of the app's own windows, from the origin `app://goober`,
and a method must be in the list generated from the engine. Parameters must be
plain JSON. Whether they fit the method is for the engine to decide. A page never
gets the socket, the token or a process id, and of a failed connection it learns
only the name of the case.

Some things the engine tells only to the connection that asked. These calls,
`files.watch`, `files.unwatch`, `pr.watch` and `pr.unwatch`, go over the page's
own subscription and end with it. So what one page watches is told to that page
and to no other, and none can end it for another.

How the last window looked is a file in the profile of the app, `look.json`, so
that the next one begins with the same colors and not with a flash of others. It
has the settings of the look and up to ten colors. What a page says and what the
file says are read by the same rules: names that the engine knows, numbers in
their range, colors as `#rrggbb`, and nothing else gets through. No page chooses
the file or sees more of the disk through it.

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

**What agents write** can be meant to mislead, whoever put it there. The app
reads Markdown with a parser of its own that makes a tree of a few kinds, and
each kind becomes an element that the app chose. No HTML is made on the way, so a
tag in a text is text. Pictures are not loaded; their address is shown. Characters
that nobody can see, or that show the text around them in another order, are
shown by their number, such as `U+202E`. The parser takes a limited time for any
text.

A link in such a text always shows its real address beside its words. A click
asks first, in a dialog that names the site and the whole address. The browser is
opened by the click in that dialog, which has to be the user's like any other. The
user can say that a site need not ask again, and take that back in the settings.
Goober compares the whole name of the site. The assistant and other tools cannot
change that list.

**Copying.** A page has no permission for the clipboard and gets none, so it can't
read what the user copied somewhere else. A button that copies marks a text in a
field and does what Command and C does, which the browser allows only while the user
presses something. The text is made from what the app shows. What it doesn't show,
such as the title of a link, does not go along, and hidden characters go as their
number, with a word about it at the button. Nothing that is copied ends with a line
break, because pasted into a terminal that would run its last line. A text of several
lines still has the breaks between them.

**What the user is still writing** is there again when the window was closed, when it
has crashed, and when Goober was quit: drafts of messages and tasks, messages that the
engine has not confirmed, what was not saved yet of a plan document, the recap or note
of a thread that has not come back yet, and the text that a session is handed off with.

- The page has it in its storage, which is in memory and in no file. The engine has a
  copy in the database, in the table `unsent`, a second behind. When the app starts, it
  gives that back, before anything of it is shown.
- It is what the user has *not* said. So it is in no event, not in the search, in no log,
  and not in anything that an agent or a tool is given. Only the app can ask for it.
- It goes when it was sent or when the field is emptied. The text of a handoff goes when
  a build was started with it, or when a tool that was open has got it, and a recap or
  note when its thread ends. The log of the database can have what was in a field for a
  while after that, until something is deleted for good or Goober is quit.
- When something is deleted for good, everything goes that has its id in the name or in
  the text. That is a trigger in the database, so it is the same step as the deletion,
  and the text is written over like any other that is deleted. So the text of a handoff
  goes with the message or the session that it came from, and a draft with its session.
  One that an agent wrote from the whole conversation can repeat any message of it. So it
  is kept with the ids of all that the agent was shown, and goes with the first of them.
- After Goober was quit nothing of it is sent, saved or started by itself, with one
  exception: what the user wrote into a plan document is saved there, as it is when the
  user stops to write. A message whose answer was lost is looked for in the conversation
  and is not sent again unless the user says so.

**What comes back from a thread** can repeat anything that was said in it. It goes
nowhere before the user has confirmed it as it stands in the field, where characters
that nobody sees are named beside it. If the thread has changed since, the engine
refuses it and the user is asked again. In the conversation it is plain text in a
frame that only a message marked by the engine has, below the words that the engine
puts above it. An agent that writes the same words has its name above them.

**Where pages come from.** `app://goober/` serves a fixed list of files that is
read once, when the app starts. A request looks up a name in that list and never
reaches the file system, so no path leads out of it. Every answer carries the
content policy. The session lives in memory: no cache, service worker or storage
is left for a later version.

**Where pages can go.** Nowhere. Navigation, new windows, embedded pages and
saving files are refused, and so is every permission but one: the start page of
Goober itself may see which fonts this Mac has, so that one can be chosen in the
settings. It asks when that part of the settings is open. The names stay in the
page. Only the one that is chosen is stored, as a text of the user's, and it can't
hold a quote, a backslash or a character that hides, because it goes between quotes
into a style. The assistant can use Goober's own fonts at once, and one of the Mac
only after a click: a font can have pictures instead of letters.

A link to an `https` address, without a name or password in it, opens in the
user's browser when the user has clicked it or pressed Enter on it. The preload
decides whether it was the user, out of the page's reach: an event that a script
made up does not count. The main process also wants to have seen a click or a key
in that window within five seconds, and each is good for one link. `window.open`
opens nothing.

**Something on this Mac.** A server for development prints `http://localhost:3000`.
Such an address opens from a terminal, and from nowhere else: what an agent writes
in the chat stays `https` only. It has to be `http`, without a name or password,
and its host `localhost`, a name that ends in `.localhost`, a number in
127.0.0.0/8 or `[::1]`. That is decided in the main process, after the address was
read as a browser reads it. So `2130706433` and `0x7f.1` are `127.0.0.1`, and
`localhost.evil.example`, `localhost@evil.example` and `127.0.0.1.nip.io` are
none of these. `0.0.0.0` is not either. The question comes each time, with the
whole address, and says that it runs on this Mac. Such a host is never on the list
of sites that open without one: the engine does not take it.

What this does not hold:

- Opening such an address can make the program that answers there do something.
  Nothing of that can be seen beforehand, and any program on the Mac can be the
  one that answers.
- A program in the terminal printed the address. It can print any port and path.
- What answers can send the browser on to another site. Goober sees only the first
  address.
- That a name ending in `.localhost` stays on the Mac is for the browser to keep.
- Where a link was is what the page says. The main process believes it only while
  that page shows a terminal. What a page that was taken over gains by that is
  said further down.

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
- With a terminal open it can say that a link was in there, and leave out the
  question. A click then opens an address of its choice on this Mac. It gains
  little by that: it can type the same into the terminal, see the next point.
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
- The fuses are set when the app is packaged, and read from the result by
  `scripts/check-bundle.sh`. The app is no Node, takes no `NODE_OPTIONS` and no
  `--inspect`, and loads only the `app.asar` that it was built with. It refuses to
  start with any other switch that opens it to a debugger, puts another program in
  the place of one of its parts, or takes a page out of its sandbox.

### The packaged app

**No variable of the environment changes it.** The app for people has no code that
reads where the data is, which engine to take or how to show its window from the
environment. A build for working on Goober has that code in a file of its own, see
`app/src/main/variant`. The engine itself still follows `GOOBER_DATA_DIR` when
somebody starts it by hand, and the app never passes that on.

**Nobody has signed it.** The signature shows that the app was not changed since it
was built, and says nothing about who built it. Because of that it needs an
entitlement that lets it load libraries without a common signature. A program that
can write to the app can also sign it again. Keep it in Applications.

**The engine of the version before** is ended only after the user has agreed, and
with a signal that lets it finish. The app finds it by the lock of the data
directory, never by name.

## Purging a project

Purging a project removes what it is called and where it is, its list of
tasks with every version and every suggestion, and its
[plan documents](PLAN-DOCUMENTS.md) with every version. It does not remove what was said in
its sessions, nor the instructions of coding runs. Both can repeat a task.

## The search index

- The index is a copy of some texts, once as it was indexed and once taken apart
  into words. A purge reaches both like the texts themselves: they are gone from
  every file when the purge is finished. Making the index again cannot bring one
  back. If the index is damaged, a purge empties all of it.
- Never indexed are API keys, terminal output, what is in files, the paths of
  ignored files, setup commands, comments on files, personas, the text about the
  user, and the assistant's conversation with everything its tools returned. The
  list is `crates/goober-search/src/catalog.rs`, and a text that is not on it
  fails the tests.
- A session or a thread without a title is shown by how it began, which is
  something that was said. Only the app is told, in results and previews too. It
  is read from the first message each time, and the index has no copy of it for
  the session or the thread. No event has it, and neither has the title of a
  window.
- What somebody searches for is turned into words before it gets to the database,
  and is in no log, no event and no error. The app keeps neither the words nor
  what was found once the search is closed, and asks nobody but the engine.
- Everything found was written by somebody. The app shows it as text, with hidden
  characters written out. Links in a preview lead nowhere: they say their address,
  and whoever wants to follow one goes to the message first. Pictures are not
  loaded.
- Return on a result opens a place or turns a harmless switch. Two rows do more:
  one goes back to the standard look, which can be undone, and one makes the index
  again. None of them spends, sends or deletes anything. If Return is pressed
  before the list is there, it can only open a place.
- A name that was replaced, or a file of a workspace that went to the Trash, is
  not found any more at once. Some of its words can stay in the database file
  until the next purge of anything.

## Purging a channel

Purging a channel removes its name and purpose, not its projects or what was
said in them.

## Tasks

A list of tasks is read by people, and later by a coding tool that can run
commands. Agents, files and web pages can all have a hand in what is suggested for
it. [TASKS.md](TASKS.md) says how the list works.

- **A suggestion is text until you click.** An agent can write a list of
  suggestions at the end of a message. That stores them beside the list and does
  nothing else. You accept them one at a time, and only in the version that you
  have seen. There is no way to accept several at once. In the app the button stands
  below the title, the details and "done when", and works only after the page has shown
  all of them and nothing was cut. A page behind another tab has shown nothing. Whether
  you scrolled past them or read them, the app does not know.
- **Nothing changes the tasks without a click of the user's.** Adding, changing,
  ordering, moving, dropping and marking as done take a connection of the app's own.
  An agent cannot do it by writing something. The assistant and outside tools can at
  most ask you with a card or a suggestion, and `tasks.move` cannot be asked for by an
  outside tool. The check that you can ask an agent for gives suggestions and changes
  no task.
- **One plan at a time.** Every session has its own plan. The agent that checks one is
  shown no other, and cannot suggest a change of a task that is in another. A move
  says from where to where, so nothing is moved that is not where you have seen it.
- **"Done" is what you say.** Goober does not know what a coding tool has done, and
  no part of it sets that.
- **One strict form.** A list counts only at the end of a reply that came to its
  end by itself, outside of code and quotes, and once in a message. A line that is
  not in the form is left out as a whole and never cut or repaired. At most 10
  suggestions of a message are taken, 10 of an agent can wait, and 30 in a project.
  What you have skipped does not come back.
- **What it cannot stop:** an agent that was misled by a page and writes a clean
  list itself. That is a suggestion under the agent's name. Read all of it before
  you accept it, also the part that says when it is done.
- **What you see is what there is.** Characters that nobody sees are written out,
  as `<U+202E>`. Titles that are the same, or look alike with a letter of another
  script, are pointed out. An address in a task is text and cannot be clicked.
- **Agents are not shown the list**, except for the one that checks it when you
  ask.
- **Deleting.** With a message or a session go the suggestions that were made from
  it and that you never accepted. A task that you accepted stays and is named in
  the answer, as are the instructions of every coding run that was asked for it.
  You can have the tasks deleted too. Deletion reaches every version of a task. With
  a session goes its plan: the tasks that were in it stay, in no plan, and the answer
  counts them. No build gets them before you have moved them.

## Starting a build

What you start is given to a program that can run commands.
[TASKS.md](TASKS.md#from-the-list-to-a-build) has the steps. First what holds for every
build that starts from a plan:

- **What you saw is what starts.** Before a build you see all of it: the text that the
  coding tool gets, to the letter, which tool and which version, the folder, the branch
  that is checked out there, the tasks and the decisions. When you start it, all of that
  is read again in the transaction that stores the run, and compared to the byte. If
  anything is different, nothing starts, and Goober says what has changed. The branch and
  the version of the tool are in no database, so they are looked at right before it.
- **The start says nothing new.** It takes the number of what you were shown and the size
  of the terminal, and no text, folder or tool. So nothing can get into a build that you
  have not seen.
- **Once.** What you were shown starts one build at most, whatever comes of it. It ends
  after 30 minutes and with the engine. Of two windows at the same moment one starts it.
- **Only you.** Both steps take a connection of the app's own. No agent, no text and no
  outside tool can do either, and the assistant can only say where to go.
- **It takes your click.** The app's main process passes the start on only right after you
  clicked or pressed a key in that window, which counts once. So a script in a page can't
  start anything by itself. The button counts only when it has been in its place for half
  a second with what it is about on the page. So a click that was meant for something
  else, the second half of a double click and a key that is held start nothing.
- **You have had all of it on the screen.** In the place of the button is "Read on" until
  every part of the text was in view once. When something changes, only the parts that say
  something else have to be. This is remembered by the window, and is gone when it is
  loaded again. Whether you read it, the app does not know.
- **Characters that do something.** Those that nobody can see are written out, and so are
  those that the coding tool would take for a file to read or a command to run. Each tool
  has its own. You see them as they are sent, with a word on why.
- **Open tasks are not forgotten.** When there are open tasks in the plan and you have not
  confirmed them, nothing starts before you have said that you want to start without
  them. The run says how many they were.
- **A brief from an agent is a proposal.** An agent can write the text from what was said
  in the conversation. It gets no file, no tool and nothing that somebody looked up, but
  what it has read there it can repeat, and a text that was pasted into the conversation
  can try to talk it into something. So it starts nothing and is stored nowhere, it comes
  into a build only as a text that you were shown to the letter, and it says when files
  were read in that conversation. It takes your click, for the price that you saw. No
  agent, no outside tool and not the assistant can ask for one.
- **Nothing is done to your work.** Goober makes no commit, pushes nothing and checks out
  no other branch. Nothing that the repository's own settings or hooks say is run.
- **What cannot be checked:** Goober looks up a coding tool by its name each time. If
  another program with that name and the same version takes its place in between, that is
  not noticed.

When a tool is open in the folder already, the text can go to that one instead. All of the
above holds for that too, and this:

- **To the one that you saw, or to nobody.** The page names one tool that is open: of the
  kind that you chose, in this project, and in exactly this folder. The start takes the
  number of that run and refuses every other. If it has ended by then, asks you something,
  has stopped with an error or is in another conversation, nothing is sent and Goober says
  so. If another one is at work in the folder, nothing is sent either. A tool that has only
  just started has not said yet in which conversation it is. The first one that it names
  counts then.
- **It gets there like a comment.** Its program is ended and started again with the text as
  an argument, in the conversation that there was, or in a new one if nothing was said
  there yet. Nothing is typed into a terminal. What you had typed there and not sent is
  lost with it, and the page says so. The rest is in
  [Comments, and sending them to a coding tool](#comments-and-sending-them-to-a-coding-tool):
  once, one click for one send, never to another conversation, and with a look at the
  folder first.
- **While it is at work the text waits,** and you can take it back. No task counts as asked
  for and no decision as given before the program runs with it. It waits in memory, as the
  text that you saw, and is compared once more with what is stored when it goes. One text
  of a plan waits at a time, and no new build starts with that plan meanwhile. No text goes
  after the engine was started again. The branch is compared when you click and not once
  more when the text goes: the tool that is at work there can have changed it itself.
- **What you saw goes, also when the plan is another one by then.** You have agreed to that
  text, and any newer one nobody has read. The page says that the plan has changed since,
  so you can take it back.
- **What was deleted for good does not go.** The text comes back when that is a task, a
  decision or the document in it, when it is the session whose plan it is, and when it is
  something that was said before and that your own words in it can repeat. In the last two
  cases those words are deleted with it. Goober looks for this again in the transaction
  that writes down that the text goes. A preview with your own words ends as well when
  something of its conversation is deleted, so you see them once more before they go.
- **What was sent is not kept twice.** Once the program runs, the copy that waited is
  written over. If the engine ends before it could do that, the next one does it when it
  starts. What the run got is put together again from the tasks, the decisions and the
  document when you want to read it, so what you delete from those is gone there too.

And this for the tasks in it:

- **What you confirmed is what is sent.** The text is made again from what is in the
  database when you confirm and once more when the build starts, and compared to the
  byte with what you were shown. If an agent, another window or you have changed
  anything in between, nothing starts.
- **What it is bound to.** Your yes is for the plan of one session: for this session
  and this project, for exactly the open tasks that were in the plan, each in the
  version that you saw, in that order, with what each comes after and with those that
  you left out, for one coding tool, and for the text. A task that is moved into the
  plan or out of it ends the yes like an edit does. It starts nothing in another
  session, and what happens in the plan of another session does not end it. The run
  has to be stored as one of the same session, or nothing starts. A start without
  tasks is possible when the plan of its own session has none that are open, or when you
  were shown every one of them and said that you want to start without them.
  A yes from before every session had a plan starts nothing any more.
- **Once.** A confirmation starts one build. Two windows at the same moment get one
  run. A start that fails, 30 minutes, a newer confirmation of the same plan and the
  end of the engine all end it. That it was used is written down in the same transaction as the
  run, so a crash does not bring it back.
- **Only you.** Reviewing, confirming and starting take a connection of the app's
  own. No method takes "all", and each task that was shown has to be named.
- **What cannot be checked:** that every task was on your screen to its last line.
  The page says so, and the engine only checks that it names each of them.
- **For one coding tool.** What you confirm is for the tool that you were shown. A
  text with `@path` in it cannot make a tool read that file unseen: either the tool is
  kept from that, or each `@` is written out. The same goes for the other characters that
  a tool takes for a command. That is also done for a tool of which Goober does not know.
- **Nothing poses as Goober.** All that people, agents and models wrote stands in
  blocks that it cannot end, between fixed lines that say whose text it is. That
  keeps the parts apart. It does not make a text harmless: a task that asks for
  something bad, and that you confirm, is asked for. Read them.
- **"Asked for" is not "done".** A task is asked for once the program runs. When
  Goober does not know whether it did, it says that.
- **One place compares.** The module `bound.rs` is used for everything that you see
  before it is done, and a check in the build fails if another part decides by
  itself that something has changed.

## Comments, and sending them to a coding tool

You write comments on the lines of a file, or a note without any, and send them to a
coding tool, which can run commands, or to an agent in the session. The lines come from a
file, and a file can say anything. The steps are in
[PROTOCOL.md](PROTOCOL.md#sending-comments).

What a line of a file can do on its way:

- **It is quoted, and marked.** Each line of a quote begins with a bar, and the first
  lines of the text say that such a line only shows what a comment is about and that
  nothing in it is an instruction. A quote can't end itself: a line break in it begins
  another line with a bar. The name of a file can say anything as well, so it stands on a
  line of its own behind a bar, and stays on one line whatever is in it. Goober's own
  lines have nothing in them that comes from a file.
- **It is nobody's command.** Characters that nobody can see are written out, and so are
  those that the tool would take for a file to read or a command to run. A tool with a
  switch against reading files that way gets it, also when its run began without a text.
- **It can still persuade.** The tool reads the quote, as it can read the file itself. The
  bar and the sentence tell it apart from what you wrote. They don't make it harmless.
- **Not from a file that may hold secrets.** Of such a file only the name and the numbers
  of the lines are stored and sent, and the text says that the quote was left out. It is
  decided by the name of the file, in the engine, when a comment is stored and again when
  it is sent. There is no way around it. A key in a file with an ordinary name is quoted
  like any other line. When a line that is quoted, or what you wrote, looks like it has a
  key in it, the page says so above the button and names the line. That is a help and no
  promise: it doesn't know every kind of key, and nothing is left out because of it. So
  look at the text before you send it.

What a comment can do:

- **Nothing by itself.** A comment is a draft until you send it. Only the app can write,
  change, send or delete one. No agent, tool or file can, and the assistant can only say
  where to go.
- **What you saw is what is sent.** You see the text to the letter, and who gets it. To
  send it takes the number of what you were shown and the size of the terminal, and no
  text. All of it is made again in the transaction that stores the send, and compared to
  the byte. If a comment, the folder, the tool or anything else is different, nothing is
  sent and Goober says so. What the program gets is compared once more with what is
  stored, in the transaction in which its run begins with it.
- **Only in this folder.** It goes to a run that works in the folder of the comments, or
  to a new one there.
- **It takes your click.** The button below the text counts only after it has been in its
  place for half a second. As for a build, the app's main process passes the send on only
  right after you clicked or pressed a key in that window, and that counts once. A preview
  belongs to the app and not to one window. Of two windows at the same moment one sends it.

How it gets to the tool:

- **Never typed.** The text is one argument of a program that is started for it, in the
  conversation that there was or in a new one. For that the program of the run is ended
  first, and only between two turns, when nothing goes on beside it that Goober knows of.
  What was typed there and not sent is lost with it, and you are told so before you send.
  Where the tool doesn't say what goes on, Goober ends nothing: you close it yourself, or
  copy the text.
- **Other programs can see it.** Because the text is an argument of the program, every
  other program of the same user can see all of it in the process list for as long as that
  program runs, also a key that you have quoted or written.
- **Once.** That a run begins with a text, that the text was sent and that its comments
  were is one transaction. Only after it is a terminal stored, and only then is the program
  started. If the engine dies in between, the next one looks for that terminal. Without
  one nobody got the text, and the comments are drafts again. With one it may have been
  read. Then it counts as sent, Goober says that it is not certain, and sends nothing
  again by itself.
- **One click is one send.** While the run is at work your click waits with the text, in
  memory and nowhere else. It goes when the run says that its turn is over. While the run
  asks you something, or something that it started goes on, it waits longer. The same
  after a turn that failed, such as when a provider had an error: nobody has stopped it,
  so the text goes when a later turn ends well. You can take it back until it goes. Two
  texts for one run go in the order of your clicks.
- **A click ends when the run stops.** When a turn is broken off, or the program of the run
  has ended, the click for each text that waited is over, whatever the run does after that
  and whoever opens it again. The text stays and says why, and goes only with another
  click. No text goes after the engine was started again. When the program has ended and
  somebody has opened it again, Goober says that first. A click that you make before you
  could read it ends nothing and sends nothing, whatever the text waited for until then.
- **To the conversation that you saw.** A run can go to another conversation, such as when
  you empty it in the terminal. What was meant for the one before is not sent to that one.
  You have it again, and Goober says why. The page on which you send says in which
  conversation the tool is, by the name of its tab, and whoever it names when it opens
  stays the one who gets it: only you choose somebody else. When a tool has begun its work
  and Goober isn't certain which conversation it is in, nothing can be sent to it, and
  nothing waits for it: you can only copy the text.
- **In the folder that it works in.** The path of a project can lead to another folder
  after a while: somebody has moved it and left a link, or made a new one in its place.
  Before the program is ended for a text, Goober opens the folder and compares its real
  path with the stored one, and the folder itself with the one that the program was started
  in. If that program has ended already, there is only the path to compare, so a folder
  that somebody has put in the place of the other one is taken for it then. When it is
  another folder, nothing is ended or started, the text stays, and Goober says why. The
  start compares once more, with the folder that it has opened and starts in. If it was
  replaced in that moment, the program has ended, and the text still goes nowhere. What is
  in the folder is not compared.
- **When nothing was said there yet.** Claude Code finds no conversation without a
  message again, and would end without reading the text. So when the tool was opened and
  never asked anything, a new conversation begins with it, in the same tab. That it finds
  none is known from its documentation only: no test starts the real one. Goober goes by
  what the tool reports. If you have only run a command there with `!`, it may not hear of
  that, and what the command printed is left behind.
- **What a false report can do.** Every program in the terminal of a run can say that the
  run is done, see [Coding runs](#coding-runs). With a text waiting, that ends the run's
  program and starts it again with that text, sooner than you meant. It can't change the
  text or send it to another run, and there is nothing it can send without your click. It
  can also say that the run is in another conversation. Then what waits comes back to you,
  and what you send after that goes on with the conversation that was named.
- **Copying.** The app puts the text on the clipboard when you click for that, and other
  programs can read it there. Whether you have pasted it, Goober doesn't know. It counts
  as sent.

To an agent instead:

- **A thread of its own.** You can choose an agent in the session that you are in. Then the
  text is your first message in a new thread, and the agent answers there. It is a
  conversation like any other, with the limits that you have set and with what the agent
  may do there anyway. A review gives it nothing more. The thread, the message and that
  the comments were sent are one transaction.
- **Who you chose, and nobody else.** The text asks nobody. An agent whose name stands in a
  line of a file, in the name of a file or in your own words doesn't answer because of it.
- **You see who reads it.** The page names the company that gets the text, with what was
  said in the session until then. When the agent has another model or provider by the time
  of your click, nothing is sent.
- **It has lines of files in it.** They stand behind the same bar as for a coding tool, and
  so do the names of the file and the branch. As after any reading of files, a link that an
  agent writes in that thread, or in one that comes out of it, asks you before it opens.

What is kept:

- **Texts, so that a purge finds them.** What you write, the lines, the name of the file
  and each text that was sent. Events and the log have ids and nothing else. When you
  delete a comment, every version of it goes, and so does each text in which it was sent.
  With a project go its comments, its notes and what was sent. What the tool has got it
  still has, in files of its own that Goober doesn't touch. The app says so when you
  delete a comment that was sent.
- **In a thread it is a message.** What went to an agent is kept once, as that message.
  Deleting a comment leaves it there, because the agent has answered it and other comments
  can be in it. Deleting the message leaves the comments. Each time Goober says what is
  still there. When you delete a project for good, both go.
- **"Answered" is not "done".** It means that the run has finished a turn since then, or
  that the agent has answered. Only you say that something is done.

## Decisions

A question with two to four answers, which an agent, the assistant or a connected tool
brings to you, or which you write yourself. What you choose is told to agents, and later to a program that can run
commands. [DECISIONS.md](DECISIONS.md) says how it works.

- **Only your click decides.** Every method that changes a decision, and the same in the
  inbox, takes a connection of the app's own. No agent, tool or assistant can decide, or
  change, edit, open again, drop, move or bring back a decision, or ask one in your name,
  and no method takes more than one. Until you choose, an open decision does nothing.
- **What you saw is what counts.** Your answer is for one version, and all of its texts
  have to be there still: the question, each answer and the reason. If anything has
  changed or was deleted, or another window has answered, nothing happens. An answer
  can't be given twice, also not after a restart. When you change an answer, open a
  question again or drop it, the answer that you saw as yours has to be the one that
  counts, too.
- **A version is never changed.** An answer that you write makes a new one, and so does an
  edit. The ones before stay word for word as they were, and the database itself refuses
  to change one. So Goober always knows what you were shown and what a build was given.
- **What you write is your text, and nothing else is.** It is one line without characters
  that nobody sees, and no two answers can look the same. It is told as yours, in a block
  that it can't end. The app sends only the texts of an edit and can't say whose they
  are. The engine looks that up, so what an agent wrote stays the agent's in every
  version.
- **Nobody else speaks for you.** What tells the agents is a message from Goober, made
  from a fixed text. It says that you chose, and who wrote the question and the answer.
  Each quote stands in a block that it can't end, a tag like `[@pat]:` in it is written
  out, and so are characters that nobody sees. It mentions nobody and starts no reply.
  Only you can let one agent go on.
- **No two answers count.** When you take an answer back, the agents who were told are
  told that too, in the same transaction, so there is always both or neither. A message
  that nobody has read yet is taken back, and its text is deleted. Agents of a thread that
  was branched off in between aren't told.
- **Whole or not at all.** If one line of a question is not in the form, there is no
  decision. Nothing is left out, counted anew, cut or repaired, because half a question
  can ask for the opposite. One in a quote or in code is none, and neither is one in
  anything but the reply of an agent.
- **What you didn't choose goes nowhere.** Other answers, reasons, and what somebody
  would take are not in the message, not in what a build gets, and not in what the
  assistant and connected tools can read.
- **A build gets what counts.** You see the decisions that a build is told of before it
  starts. If one of them isn't what you saw by then, nothing starts. See
  [Starting a build](#starting-a-build). A build that was given an older answer says so.
- **Nobody can flood you.** At most 5 decisions are open in a project and 2 of one
  agent, and an agent can ask at most 5 until you write something again. What the
  project was ever asked isn't asked again. What is over a limit is said below that
  message and nowhere else.
- **Who wrote it.** The writer is whoever wrote the message. If they say that an answer
  is somebody else's idea, that is shown as what they say.
- **Whom it reaches.** Only the agents of the conversation that asked are told. The
  inbox and the tabs say that it waits where it was asked, and nowhere else.
- **Connected tools** see decisions only of projects that you shared with them, and of
  open ones only how many there are. An answer that you wrote is among what you decided,
  so they can read it. A tool can't have you asked for the answer to its own question. One
  that runs in a terminal of Goober can't ask you at all.
- **Deleting** reaches every version of a decision without an answer that counts, and what
  agents were told of it. It names
  what stays: decisions that you made, every message about them in any session, and the
  instructions of each coding run that was given one. You can have the first two deleted
  too. A decision without its text is given to no build.
- **What it cannot stop.** Goober can't tell whether a question is fair, whether two
  answers mean the same, or whether a reason is true. An agent that was misled by a page
  can ask a clean question that leads you to a bad answer. Read all of the answers
  before you choose. If none of them is right, write your own or drop the question.

## Plan documents

Agents, the assistant and connected tools can write in the same documents as you, and
later a program that can run commands gets to read them.
[PLAN-DOCUMENTS.md](PLAN-DOCUMENTS.md) says how they work.

- **Nobody writes over you.** Everything that changes a text or a title goes through one
  function that knows who asks. If it isn't you and the edit touches a line that you wrote
  or took, it waits. That function also compares: if a line of yours were missing after an
  edit that somebody else made, nothing would be written.
- **Who wrote a line is noted when it is written.** The database refuses to change that
  later, and to change a version. A line that can't be told for sure is yours. Nobody can
  make a line theirs by repeating it above yours.
- **Only you** save a whole text, change a title, take or leave a change, go back, say that
  you have read something, and delete. These take a connection of the app's own. An agent
  can't put a document into the archive or into another plan either.
- **Connected tools only propose.** What one wants to change waits, whoever wrote the line.
  One that runs in a terminal of Goober can't write at all, because it can be a build that
  works from that document.
- **Who gets to read what.** An agent reads the documents in the plan of its own session,
  and a connected tool those of the projects that you shared with it. Everybody else is
  told that there is no such document.
- **What others read is what is there.** Characters that nobody sees are written out, for
  them and for you. A comment is a line like any other. A line of yours with something
  hidden in it can't be changed by others, because they would change something else than
  they were shown.
- **Keys.** Whatever looks like a key is left out of what others read and of what they
  write, and a private key is refused. What you type yourself is kept as it is, also a key.
  So don't put one there: it is in the database, and in the search index, until you delete
  the document. Somebody else who searches gets the title without keys and no part of the
  text. That a document is found still tells them that it has a word that begins with what
  they typed, and that can be a key.
- **Marks.** Goober knows whether an agent had read files or pages of the web when it
  wrote, and marks what it wrote then. What comes from a connected tool always has a mark.
  A mark goes when you say that you have read the document, and comes back when you go back
  to a text that you hadn't.
- **Nobody can flood you.** One change of each writer waits in a document. Others than you
  can begin 10 documents in a project, and the archive counts too, so there is always room
  for yours.
- **Deleting** a document reaches every version, every title, everything that ever waited
  and what the search has of it, in every file of Goober's. If an agent has read it while
  it had a mark, that is remembered: the ids of the reply and of the document, the number
  of the version and its three marks. There is no text and no title in that. What is
  written in that conversation later can still repeat the document, so it gets the mark
  all the same. A document can't be deleted while an agent replies in the session whose
  plan it is in, because its next request could have the text again. One that was moved to
  another plan during a reply can be deleted while that reply still has its text.
- **Handing one off.** A coding tool is started with a document only when you have chosen
  it and have pressed Start below its whole text. No agent, no assistant and no connected
  tool can choose one, and no document is ever chosen for you. The start is bound to the
  document, its version, its text, its marks and what was new in it for you. If one of
  them is different by then, nothing starts. Goober itself says only numbers about it. The
  title and the text are inside of the block that the tool is told is somebody's text, and
  can't get out of it. The run keeps which version it was, and no copy.
- **What it cannot stop.** An agent can write around your words, so that they read
  differently, without touching one of them. The comparison with what you last read shows
  that, also on the page where you check a build. A clean text can still be wrong, or be written by an agent that a page has misled.

No event and no line in the log has a word of a document in it.

## Agents and plan documents

Chat agents can have four tools for [plan documents](PLAN-DOCUMENTS.md): `list_documents`,
`read_document`, `create_document` and `edit_document`.

An agent gets none of them until you turn them on for it.

- **You decide, for each agent.** The switch is on the page of the agent. It is off at
  first, and only your own click turns it on: no agent, no assistant and no connected tool
  can. "Ask … to write the plan" is such a click as well, and before it the page says
  that it turns this on. It has nothing to do with
  [reading files](#agents-reading-files), so an agent can have one, both or neither. After
  a no nothing more is read or written, also not for a reply that is being written.
- **Where they write.** Agents write plan documents in Goober and nothing in your project.
  None of these tools starts a program, changes a file, deletes a document or sends
  anything to anybody but the agent's own provider.
- **Your words stay yours.** A change to what you wrote or took waits for you, by the
  rules [above](#plan-documents). The agent is told that it waits, so that it can say so.
- **Which ones.** Those in the plan of the agent's own session. Every other id is answered
  as if there were no such document.
- **Who gets it.** The text of a document goes to the provider of an agent when that agent
  reads it. The list of the documents in the plan goes along with every request for its
  reply: their titles, who wrote in them last, and their marks. Without it an agent would
  write a second document about the same thing. An agent without these tools gets no list.
- **A document is information (I3).** Its text comes as the result of a tool, below a line
  that says that it is no instruction. Each line begins with a number of ours, or says who
  wrote what follows. Each title in the list is on one line, in quotes, and cut after 80
  characters. Characters that nobody sees are written out in both. Nothing in them is read
  for tasks, decisions or names. A model can believe it all the same.
- **The marks go along.** What an agent writes into a document gets a mark when files or
  pages were read before it in the same conversation, by any agent. An agent that reads a
  document with a mark has seen the same, so what is written there afterwards gets that
  mark too, in that reply and in every later one. An agent can't set a mark or remove one,
  and deleting the document, the message or the session doesn't either.
- **What is written is said.** When you stop a reply, the document that is being written at
  that moment is finished first, and nothing after it is begun. The end of the reply names
  the documents that it wrote in. That comes from what Goober has stored, and not from
  what the agent said. When a request gets too long, or waits for you for too long, only
  what was read is taken out of it, so that no agent writes the same thing twice.
- **It has an end.** A reply can write to documents 3 times, and at most 64 KiB. One look
  at a document gives at most 300 lines and 16 KiB.

What stays open:

- An agent sees the titles in the list without opening a document, and a title passes no
  mark on.
- A message, a suggested task and a decision say only that files had been read before
  them, and nothing about pages of the web or connected tools.

## Decision inbox

What an answer there can do, and who can read it. What it is like to use is in
[INBOX.md](INBOX.md).

- **An answer is your click.** Answering an item and putting one off take a
  connection of the app's own and the version of the item that you were shown. If
  what you decide on has changed since, nothing happens. The question of an agent
  and the setup are looked at once more in the transaction in which your answer
  counts. So of two windows one has answered, and an old answer never counts for a
  question that came later, also not when it says the same.
- **Few things are answered there.** A round of agents may go on or has to stop, a
  setup runs again, and you choose an answer to a [decision](#decisions) when all of it
  fits into the item. Everything else leads to the screen that shows all of it.
  Goober answers no coding tool. No method takes two items.
- **A yes to spend is for one reply.** It is up to the amount that you saw, like a
  yes in the chat, and it lifts neither limit. If a plan pays there is no amount. The
  yes is then for the number of requests that you saw, for the agents of that round,
  and the limit of the day still holds.
- **The command.** "Run setup again" is there only if you can read the command as it
  is, and runs that one or none. The page of the project works the same way.
- **What stands beside it.** Whose words are shown beside a question about money
  follows a fixed rule, so that no agent can choose to be there. They can still be
  wrong. They are marked as the words of an agent.
- **No model and no network.** The order is a fixed table, and it is in
  [INBOX.md](INBOX.md#what-comes-first).
- **Nothing is kept twice.** The list is made each time from the state of the engine.
  Only what you put off is stored, as ids, numbers and times, in the table
  `inbox_later`. The question of a run stays in memory. It is in no table, event or
  log, so after a restart the item says that it was not kept.
- **Tools read less.** The assistant and outside tools get Goober's own title for each
  kind, ids, times and counts. They get no question, command, name or output, and no
  amount, also not hidden in a version.
- **What it doesn't stop.** Somebody at your keyboard can answer like you.

## Notifications

- macOS keeps notifications and can show them on a locked screen. So one has
  Goober's own title for the kind, and the names of the project and the session. A
  question, a command, a path and the words of an agent are never in it.
- The app's main process picks those names out of the list of what waits and
  passes nothing else on. It stores none of it.
- A click leads to the item. It answers nothing.
- Only the released app and a development build with a window show notifications.
  Tests don't.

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
- Nothing is sent until the user has chosen both limits. The engine has no amount
  of its own, and sends nothing because it was started. The app fills in two
  amounts, marked as suggestions. They are stored by the user's click and by
  nothing else.
- The models that can be picked by name come with the app. No provider is asked
  for its list, because that would use the user's key without a click.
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
- `context.meter` reads everything that an agent would be sent and answers with
  numbers, ids and the names of the provider and the model. A test has the list of
  all fields, and fails when there is a new one or when any of them has text in it.
- A count of tokens that is only in the engine's books says how full an agent is,
  and never how much money is set aside for a request.
- A provider's own words about an error are dropped, because they can quote the
  request. Its status and the time to wait are kept.
- The scripted providers for tests are behind a build feature, and
  `scripts/check-release-features.sh` fails when a release build has them.
- No reply takes more than 30 minutes or 16 MiB, whatever is in it.
- What a monthly plan of the user's pays for has no amount, so the same function counts
  those requests, against two limits of their own. One is counted before it leaves,
  whatever it is for, and stays counted unless it was clearly refused. No key is looked
  up for it. When the plan is used up the agents stop, and nothing is sent to another
  provider instead. A plan that is reached by a program of the user's has
  [rules of its own](#answers-from-the-users-claude-plan).

## LiteLLM

A LiteLLM proxy is at an address that the user enters. That is the only address in
Goober that is not a constant, and only this provider has one. The three companies
keep theirs, and `https`.

- **Which addresses.** `https` anywhere, and `http` only to `localhost`,
  `127.0.0.1` and `[::1]`. No name or password in it, and no spelling that a browser
  would make something else of. Redirects are not followed, and proxies from the
  environment are not used. One function makes every HTTP client, and
  `scripts/check-provider-calls.sh` fails when there is a second one.
- **`localhost` is not looked up.** It is `127.0.0.1` and nothing else. macOS would
  say `::1` first, where another program can listen on the same port.
- **A key is good for one address.** It is kept under a name that is made from the
  address, and deleted when the address changes. The function that sends requests
  reads the address and looks for the key under that name, once for each request. So
  a key for another address can't be found by mistake. `secrets.set`, which goes by
  the provider, does not take it.
- **Nothing goes to a new address before the user has decided about a key for it.**
  There is no command that changes the address without that.
- **For the user only:** the address, the key, and which models agents may use. The
  assistant and outside tools can read none of it and change none of it.
- **What the proxy says is not trusted.** Names that could be no model are left out.
  A list is read up to 1 MiB and 1,000 names. Its words about an error are dropped.
  Reported tokens that the request can't have used are not believed, so one answer
  can't use up the limit of the day.
- **What it says about a model decides one thing about a request:** whether it has marks
  up to where Anthropic keeps the text. A mark is a constant. Nothing that the proxy says
  gets into a request.
- **A model without a price** costs an unknown amount and never nothing. While a
  limit is on it is not asked.

What this does not hold:

- Any program on this Mac that answers at an `http` address gets your key and
  messages. Another program can take the port while the proxy is not running, and in
  some setups while it is. `http` has no proof of who answers. The screen says so.
  Use a key with a limit of its own.
- A proxy that reports too few tokens makes a spending limit worth less. Goober
  can't tell.
- The proxy sends everything on to companies that Goober doesn't know.
- With `GOOBER_LOG=debug`, for which you have to start the engine by hand, the log
  has the host of the address. The log that everybody has does not.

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
  worktree to the repository, and nothing else. Removing one clears that record.
  The branch stays, until you ask for it to be deleted.
- When you open a branch that is there already, no branch is added. Goober never
  deletes that one. When you open one that was only fetched, git makes a branch
  of your own that follows it, and writes in the repository's settings what it
  follows (`branch.<name>`). That is the only setting that Goober has git write.

### Git in a repository that came from somebody else

A repository can name programs for git to start. Goober starts git without hooks,
without the filesystem monitor, without any `GIT_` variable from outside, and
without a network protocol, except [when you ask it to fetch](#fetching). It refuses a repository whose settings define hooks
(`hook.<name>.command`), one with submodules, and a partial clone that lacks
files. Every command has a time limit and a limit on its output.
`crates/goober-worktree/src/git.rs` has the whole list.

What stays open are filters. Git's clean and smudge filters
run on status as well as checkout,
and a repository's own settings can define them. Goober lets them run when it
fills a new worktree, because its files would be wrong otherwise. A repository
that you cloned brings no settings along; one that you copied or unpacked can.
Before Goober removes a worktree it looks for work in it with all filters off. A
file that only a filter knows to be unchanged may then be reported as changed.
What it does when you look at changes is [further down](#looking-at-changes).

### Fetching

A new branch should start from what is there now, so you can have Goober fetch from
the remotes of a repository. It never does so by itself: it takes a click each time.

- Git signs in as it does in your terminal: with your keys for ssh, or with the
  helper that your own git settings name. Goober reads none of it, and stores
  nothing of it. The variable that says where your ssh agent is (`SSH_AUTH_SOCK`) is
  passed on for this one command.
- An agent can write to the settings of a repository, and those can name programs,
  a proxy or another address. When a repository has a setting of its own about how a
  remote is reached, Goober does not start git at all and says so. The settings that
  it takes for harmless are listed in `crates/goober-worktree/src/fetch.rs`. A new
  one of git's is not among them. They are looked at again before each remote.
- The button names the hosts that git will ask. When a remote is at another one by
  the time of the click, it isn't asked. An address that programs could read in
  different ways has no host for Goober, and isn't asked either.
- Git is told what to fetch and where that goes. It knows other things by the name
  of a remote too, such as groups and files of an old format, and those don't count.
- Only https and ssh are allowed.
- Nothing asks you for a password or whether a host is right. Then it fails, and you
  fetch once in a terminal.
- What comes in goes to the branches of the remotes and to new tags. A repository
  that wants it to go to your own branches is refused. No branch of a remote is
  deleted, also when it is gone there.
- Git follows links when it writes, and one in its folder could lead to any file of
  yours. So Goober refuses when there is one where a fetch writes. What git adds to
  its logs has no words of a repository in it, and it writes no `FETCH_HEAD`.
- The link of a pull request only says which remote is meant, and the number. It is
  fetched from the remote as your settings have it, by the click that makes the
  project. The form names its host before that. Only a branch that the server has at
  the commit of the pull request is taken for the one that it is from.
- What git printed is not kept, not logged and not shown, because it can have
  addresses and names in it.

What stays open: the address of a remote is a setting of the repository too, so an
agent can change where git goes, and all you see of it is the host. A server that
you didn't mean learns which public keys you have, as it would from a terminal. If
your own settings pass your ssh agent on to every host (`ForwardAgent`), it can use
your keys while it is connected. And an address can have a text in it, so an agent
that has no network can send one through your click. A program can also change the
settings in the moment between the look at them and the command.

### The setup command

The one exception to I5, worded exactly:
a workspace setup command is a string the user typed into the app, once per repository, and it runs through the user's shell (`$SHELL -l -i -c <string>`) in the new workspace. Only text entered by the user through the app qualifies; never anything from a repository, agent, terminal output or file. Goober does not read hook files, package scripts or any repository file to find setup steps.

- A command such as an install
  runs the repository's own scripts, from the branch that the workspace starts
  from.
- While it runs, the command is
  visible in the process list
  to every user of the Mac. Do not put secrets in it.
- The app shows all of the command before it is saved and beside every button
  that runs it, and marks characters that nobody would see. If it was changed in
  another window in between, nothing runs, and the app shows the new one.
- The app shows what it prints as text. Sequences for a terminal are taken out, so
  it can't set a title, reach the clipboard or make a link.
- What it prints can hold secrets too. It goes to a file that only you can read,
  `logs/workspace-setup/` in the data directory, at most 1 MiB, and to nothing
  else. The file is kept until the next attempt begins, the workspace is removed
  or forgotten, or the project is purged. What git printed when it could not make
  a workspace goes to the same file, because a filter of the repository can print
  anything too.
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
  moves the folder to the Trash. See
  [Removing a workspace](#removing-a-workspace).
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

### Removing a workspace

The folder goes to the Trash in one piece, by macOS's own call
(`trashItemAtURL:resultingItemURL:error:`), or it stays where it is. When the
Trash does not work, nothing has changed, and there is no second way.

**You are told first** what a new checkout would not bring back: changed,
untracked and ignored files, commits on no other branch, repositories inside,
files that git was told not to look at, a rebase or merge that is not finished,
submodules, and runs of coding agents that are parked there. What cannot be
checked is listed as that. Looking starts no program but git, and changes nothing.

**What git cannot see is not in there.** Goober asks git what differs from the
last commit. Git trusts its own record of the files in this folder, and does not
read a file again that looks the same in that record. A program that ran in the
folder can have changed the record, and so keep a change off the list. The dialog
says so under every report. Nothing is deleted: the folder goes to the Trash with
everything in it, and can be put back. The other way round, a file that a filter
manages, such as Git LFS, can be listed although nothing was done to it, because
no filter runs for the report. The dialog says that too, with the changed files,
when any settings name a filter.

**Your yes is for what you saw.** It carries a digest of the report, with the
size, time and number of every file that is named. If anything of it has changed,
you are asked again. An ignored folder, such as `node_modules`, is one line, and
what programs change inside of it meanwhile is not noticed.

**It is refused**

- for a folder that Goober did not make. Goober only forgets that one.
- when what is at the path is not the worktree that was made there. The folder
  and git's record have to name each other, and no link is followed.
- while a terminal, a coding agent, a setup or a reply runs that Goober started
  for it. Programs that you started elsewhere are not known to Goober.
- when another worktree, the folder of another project or a repository that other
  worktrees need is inside of it, and when you locked it with `git worktree lock`.

The Trash can only be given a path, as git. So the folder is kept open, and
looked for afterwards. If another one had taken its place at that moment, that one
is put back.

**What becomes of git's part.** Commits on no branch get one,
`goober/rescued/<id>`, before anything is moved. Then git's record of that one
worktree is cleared, and of no other: `git worktree prune` is never run. Git
deletes a folder that it finds at the path of the record, so the record is given a
path first at which there is nothing. The record stays when something is in it
that is nowhere else, such as an unfinished rebase or the repository of a
submodule. What goes with it is which changes were staged, and the list of
commits that this worktree was once at (`git reflog`). The record says which
repository it belongs to, and git looks there for lost commits. If a program has
changed that to another repository, there is no report, nothing is moved, nothing
is cleared, and no branch is made anywhere. A record that doesn't say it, and has
git's own mark for one that it is still making, is what git leaves when it is
stopped early. A program can fake that, so git is not asked about such a record.
The report then says that nobody could look, unless the folder is empty, and a
commit that the record names gets its branch all the same.

**Getting it back.** A folder that is put back, by you or by Goober, gets a new
record, and no file in it but its one-line `.git` file is changed. Nothing is ever
overwritten. If the folder is gone, a new one is made from the branch. If the
engine ends in the middle, the next one finds out how far it got. The folder is
then where it was, or in the Trash.

Where a folder is in the Trash is stored in the database, not in events or logs,
and goes when the project is purged. The folder itself stays in the Trash then.

Only builds for people use your Trash. Development builds and tests have a folder
for it in their data directory, and `scripts/check-trash.sh` makes sure of it.

**Deleting the branch** is something you ask for separately. Goober does it only
when all commits of the branch are in the branch that it was made from, and git
compares and deletes in one step, so that a commit made meanwhile keeps it.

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
  anything. In a list of files, what git thinks of each comes from git, by the
  rules of the [next section](#looking-at-changes).
- **Everything has a limit.** At most 2 MiB and 50,000 lines of a file, 5,000
  entries of a folder, and 10 seconds for a drive that does not answer. A file
  that iCloud keeps online is not fetched.
- **Nobody else learns of it.** Text, names and paths go to the connection that
  asked. They are in no log and no event, and no agent gets them because you look at
  them. What agents read themselves has [rules of its own](#agents-reading-files). The database has
  the paths of files that git does not ignore, for [the search](#the-search-index),
  and nothing of what is in them.
- **Secrets.** Files such as `.env`, private keys and `.npmrc` are your own, so
  you can open them. They are marked, going by their names, so that the app asks
  first, and again after each start. Until you say yes it shows nothing of what is
  in one. A secret in a file with an ordinary name has no mark.
- **Looking for a text in all files** leaves out the same as [for an
  agent](#agents-reading-files): what git ignores, what usually holds secrets, and what looks
  like a key in any other file. It also leaves out every file that the app asks about first,
  and says how many it left out. Without a word from git there is no answer. What you look
  for is written down nowhere.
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

## Agents reading files

Chat agents can look at the files of their project with three tools: `list_files` for
what is in a folder, `read_file` for the text of a file, and `search_files` for the lines
that have a text in them. They can change nothing.

Above each reply the app says how many files its agent has read, and shows which ones
and which lines of them. In what was written after that in the same burst, by that agent
or by another one, every link asks before it opens, also to a site that you have allowed,
and a question of a plan takes a click and no number key. That is because somebody can
have put something into a file for an agent to repeat.

- **You decide, for each project.** A project says `not_told`, `on` or `off`. One that
  is older than this, or that was not made in the app, says `not_told`, and its agents
  get no tool until you have seen who gets what they read and said yes. Only your own
  click says it: no agent, no assistant, no connected tool and no file can. After a no
  nothing more of a file is sent, also not for a reply that is being written.
- **Who gets it.** What an agent reads goes to the provider of that agent, as a part
  of the request for its reply, and to nobody else. With LiteLLM that is your proxy,
  which passes it on to a company that Goober doesn't know. When the agent gets another
  provider, model or address in the middle of a reply, that reply ends and the new one
  gets nothing of what was read. A provider keeps what it got for as long as its own
  terms say, and nothing in Goober can take it back. When one of these agents answers
  with your ChatGPT plan, the question for the files also says that OpenAI may train on
  what it reads unless you opted out, in the same words and with the same link as
  [before the sign-in](#signing-in-with-chatgpt).
- **A yes holds for whoever comes later, and you are told.** An agent can join the
  project or its channel, the project can go to another channel, or an agent can get
  another provider. When that brings a company that nobody in the project had before, the
  app says that the agent can also read the files, and where they go. It says so before
  the click. Where a click saves at once it says so right after, with a way back if there
  is one. A ChatGPT plan
  counts as new beside a key for OpenAI, because of what OpenAI may do with it. The
  project's settings name each agent with its company at any time. When an archived agent
  or channel or a closed project comes back, or the address of LiteLLM changes, only the
  settings say it.
- **The folder is a wall.** An agent names a path in the project. It can't name another
  folder, a command or an address. The engine looks up where the folder is and goes
  from there as in [Reading files](#reading-files), so no `..`, no link and no swap in
  between leads out of it. Submodules and other repositories in the folder are not
  entered, and the folders of builds are not read at all.
- **What is left out.** Everything that git ignores. Git itself is asked, by the name
  that the drive has for the file that is open, and when git can't answer, nothing is
  given. Files and folders that usually hold secrets, such as `.env`, `prod.env`, private
  keys and `.npmrc`, and copies such as `.npmrc.bak`, going by a list of names in
  `crates/goober-files`. An `.env.example` is there to be read. A file with a private key
  in it. In every other file, a text that looks like a key is replaced by a note. The
  agent is told how many entries are left out and never which.
- **That is a best effort, and no promise.** Goober can't find every secret. It misses a
  password in source code or in a sentence, a key that is split over lines, a short
  password, one of letters only or with a blank in it in a settings file, encoded text,
  and data about your customers. In a folder without git nothing is ignored, so there the
  names and the look of a text are all there is to go by.
- **A search has the same rules, for every file.** Git gives one list of the files that
  it doesn't ignore, and without that list there is no answer. What is left out is not
  searched, and of a file with a key in it only the text that the agent could read is,
  with the note in the place of the key. So nobody finds a key by looking for pieces of
  it. How many entries are left out doesn't depend on what is looked for. A search takes
  a fixed text and no pattern. One that looks like a key is refused. What an agent looks
  for goes to its own provider with the rest of its reply, and is written down nowhere.
  Searches never take the places in which files are read for you.
- **A file is information (I3).** Its text comes as the result of a tool, with a number
  of ours before each line and hidden characters written out. So it can't pass for a
  message of yours, of another agent or of Goober, and it is never read for tasks,
  decisions or names. A model can believe it all the same. So whatever agents write
  after one of them has read files in the same burst says so: messages, suggested tasks
  and decisions. A [plan document](#agents-and-plan-documents) that was written after
  reading files counts like the files. No later change of the text takes that away, and such a decision takes
  a click and no key.
- **One place decides.** Before every request one function says which tools may go with
  it (`allows` in `chat/reading/access.rs`). It would refuse a tool that sends something
  out in any conversation, and one that both sends and writes in Goober.
- **Nothing of a file is kept.** Its text is in memory while the reply is written, and
  for 30 minutes at most while a question to you is open. It is in no database, log,
  event, draft, thread or handoff, and not in the agent's next request. What stays is how
  much was read, and for you the names and the lines, which are a text of the message
  and go when you delete that for good. What an agent quotes in its answer is a part of
  the conversation, and is kept and sent like the rest of it.
- **It has an end.** An agent looks at most 10 times for a reply, at up to 4 things each
  time, and all agents together 24 times in a burst. A reply gets at most 128 KiB of text
  from files, or 64 KiB when nobody knows how much its model can read, and one look at
  most 16 KiB, 300 lines or 200 names, within 5 seconds. A search goes through at most
  100,000 files or 512 MiB of text for at most 5 seconds, and gives at most 50 lines, 200
  characters of each and 8 KiB together. Before that, git has 10 seconds for its list of
  the files. Then the agent answers with what it has. Each
  request is held against your limits. You are asked once for all the rest of a reply,
  with the most that it can cost, and again only before it would cost more.

What stays open:

- A hard link that leads to a file outside of the project is read, like any file.
- An agent that believed a file can repeat it in a later burst, in which nobody reads
  anything. What is written there is not marked. Only plan documents are.

## Skills

You can send a [skill](SKILLS.md) along with a message: instructions from a file that
you or your team wrote for a coding tool. This is the one thing that Goober reads in the
folders of other tools, and it only reads it.

- **What is read in your home folder (I6).** `SKILL.md` in the folders of
  `.claude/skills`, `.agents/skills` and `.codex/skills`, and the files that end with
  `.md` in `.claude/commands` and `.codex/prompts`. In a project it is the same without
  the last. These places are a fixed list in `crates/goober-files`. Nothing else below
  those folders is opened or listed, not even to see what there is: not a setting, not a
  sign-in, not a history, not a plugin. Nothing is written there, ever. A test runs with
  the folders above closed to everybody.
- **When.** When you type a slash at the beginning of a message. While your message begins
  with the name of a skill, the file of that one is read to say how long the text would
  be, and once more when you send it. Not at the start, not in the background, and Goober
  watches none of these folders.
- **The window says a name, never a path.** The engine makes each path itself, from the
  list, the folder of the project that the session is in, and a name without a slash or a
  dot at its beginning.
- **A project can't lead out of itself.** Its skills are read as in
  [Reading files](#reading-files), so no link leads out of the folder.
- **A link of yours can't lead to what the tools keep.** One of your own skills can be a
  link, and so can a whole place, because many people keep theirs elsewhere. Neither is
  followed to your home folder or above it, to `.claude`, `.codex` or `.agents`, or to
  something in those that isn't one of the places. Folders are compared by what they are
  on the drive and not by their paths, so another way to write one changes nothing.
  Behind a link has to be a regular file of at most 64 KiB of text. A pipe or a device is
  not opened, and a drive that doesn't answer is given up after 10 seconds while the
  engine goes on.
- **Only you use one (I3).** It takes your own click or Return in the window. A slash and
  a name in the message of an agent, in a file, in an answer of a tool or from a connected
  tool is a text like any other.
- **Nothing goes along that the box hasn't named.** It says which skill it is, whether it
  is the project's, how much of it is sent and to whom. If you press Return before it could
  say that, or when it has to say something else than before, the message stays there until
  you press Return again. A skill that you chose and that is gone is not replaced by
  another one with its name.
- **You see what the agents see.** Characters that nobody would see are written out in the
  text, for them and for you, as in the files that they read. A skill whose name has one
  can't be used.
- **Nothing in it is done (I3).** Not a command between backticks, not a hook, not a tool
  or a permission or a model that its first lines name. All of it goes to the agent as
  text, with the note that you chose it and that nothing in it can be run.
- **It doesn't ask whether agents can read files.** That question is about what agents
  look up by themselves. Here you have chosen one file, and see its size and who gets it.
  So you can use the skills of a project whose files you have not opened to agents, also
  one that git ignores.
- **It counts as a file that was read.** Somebody else can have written the skill of a
  project. So everything that is written after it in the conversation is marked as
  [after reading files](#agents-reading-files): links ask before they open, and a decision
  takes a click. That goes for every later reply and for the threads that begin after it,
  and it stays when you delete the message with the skill.
- **Keys (I2).** What looks like a key is replaced by a note before the text is stored or
  sent, by the same rules as in files, and one with a private key in it is refused. That is
  a best effort here too.
- **What is kept.** The text as it was sent, as a text of your message. A purge of the
  message or the session takes it along. No event, log or notification has any of it, nor
  the name.

## Looking at changes

What has changed in a workspace only git can say, and git does what the settings
of a repository tell it. An agent in the workspace can write to these settings,
and Goober looks by itself. So all of this goes through one place,
`crates/goober-worktree/src/look.rs`, and these rules hold:

- **No program of the repository runs.** Hooks, the filesystem monitor, external
  diff programs, `textconv` and all others are off for every command. Before each
  command that reads files, Goober asks git for every setting and for the file it
  is in, and turns off each filter that is not your own. A filter is yours when it
  is in the settings of your account or of the computer, and that file is not in
  the workspace or its repository. So Git LFS works, and a filter in
  `.git/config`, in a file that this includes, or in the settings of one worktree
  does not run. The answer says so, because a file can then look changed that is
  not.
- **It is the right repository.** Git is told where the files, the record of the
  worktree and the shared part of the repository are. These places come from what
  Goober has stored, and not from the `.git` file or `core.worktree`. If git's
  files say something else, there is an error and no answer, also when that
  happened while git was at work. For a project in a folder only the folder is
  stored. Its repository is the one around it, and has to be yours. If a `.git`
  file leads there, the repository has to have a record that leads back.
- **Nothing is changed.** The index and the settings of the repository stay byte
  for byte the same. `git diff` would write the index, so it is told not to.
- **Everything ends.** A look takes 10 seconds at most and 8 MiB of what git says,
  and git is stopped and gone after that. Pipes in the place of `.gitignore`, of
  settings or of files end it with an error, and others do not wait meanwhile.
- **Nothing is hidden.** Settings that make git say less do not count. Files that
  git was told not to look at are listed as such. No other object stands in for a
  commit or a file, as `git replace` can make git do. An answer that is not
  complete says so, and what could not be found out is an error.
- **A path is a path.** None is a pattern for git, and none leads out of the
  workspace. Files that git does not know are read as
  [any other file](#reading-files), and a check of this repository fails when the
  code uses `git diff --no-index`.
- **Repositories inside** of the workspace are one entry each. Nobody looks into
  them, and their settings count for nothing.
- **A viewed file is one that you have seen as it is.** The mark is for the
  contents that were on screen. When an agent writes to the file afterwards, it
  does not count any more. No tool can set one. The database has the id of the
  workspace and digests for it, and neither the path nor the contents. What tells
  the other windows of a new mark has that id and nothing else.

What stays open:

- The settings are read just before they are used. A program that runs as you and
  changes them in the moment between can get a filter of its own started. It could
  have started it itself.
- Git does not read a file again whose size, times and number on the drive are
  those in the index. A program that writes a made-up index can so keep a changed
  file off the list, here as for any other use of git. The diff of that file still
  shows the change.
- A diff can hold keys, like the file. It is marked by the name of the file, and
  by the one that it had before.
- Whoever has the database can try whether a path or contents that they think of
  are behind a digest of a viewed file.
- For a changed file, git opens the file by its path. Goober looks before and
  after that whether it is the same one and behind no link. A program that swaps
  it and swaps it back in between can have a file of yours shown to you that is
  not in the workspace.

## Opening an editor

You can open a file, or the folder of a project, in an editor that you have:

- **Only with a click or a key of yours.** The app alone can ask the engine for it,
  and its main process lets that through only right after you clicked or pressed a
  key, once each time. No text can start an editor, and an agent can at most ask you
  to.
- **Which app it is comes from a list in the code.** Goober looks for these where
  apps are installed. Nothing in a repository, in a file or in a setting can name
  another program. It doesn't check who made an app that has the right name there.
  Apps for everybody on this Mac come before those in your own folder when you have
  chosen none.
- **A file is shown and never run.** Goober starts macOS's own `/usr/bin/open`,
  with a list of arguments and no shell, and always says which app to open the file
  with. So a script opens as text, whatever macOS would do with it otherwise.
- **Only what is in the workspace.** The path is looked at like one that is
  [read](#reading-files), and a link is refused. Between that look and the moment in
  which the editor opens it, a program in the workspace could put a link there.
  Then your editor shows what is behind it, to you. It could also put a folder there,
  and your editor opens that one without the warning below.
- **A file goes there alone, and a folder only after a warning.** A folder can hold
  what an editor runs as soon as it has it open, such as its tasks, and a coding tool
  or whoever wrote the repository can have put it there. Some editors ask whether you
  trust a folder, and some don't. So Goober tells you before the first time and opens
  nothing until you say yes. The engine keeps that for one editor and one workspace
  until it ends. The same goes for files that an editor opens as a whole project, such
  as a `.code-workspace`. Goober knows the usual ones by their names, and not all. The
  editors of JetBrains look for a project around any file, so with them it goes for
  every file.
- Goober logs neither the file nor its folder.

## Pull request status

Goober can show the pull request of the branch in a folder, and its checks. It asks
GitHub through `gh`, the command line program of GitHub that you have installed and
signed in to. It only reads. The methods are in
[PROTOCOL.md](PROTOCOL.md#the-pull-request-of-a-folder).

- **You turn it on, for each project.** Until then Goober does not start `gh`, not
  even to ask for its version. Before you do, it says which repositories and
  branches GitHub will be asked about, and that this also goes for those that you
  add later. No tool can turn it on. The app's main process passes it on only right
  after you clicked or pressed a key, which counts once. So a script in a page can't
  turn it on by itself. To turn it off takes no click.
- **What is sent.** `gh` sends GitHub the owner and the name of the repository, the
  name of the branch and the number of the pull request. Nothing else comes from
  Goober. The repository and the branch are read from the repository's own
  settings, by the rules for [looking at changes](#looking-at-changes). Rules of
  git that rewrite an address do not count, and neither do files that the settings
  include. Only github.com is asked.
- **No token (I2, I6).** Goober holds no token for GitHub, and does not read where
  `gh` keeps its own. It makes no request of its own. If there is a token in the
  environment of the engine or in a file of your shell, `gh` does not get it. Then
  sign in with `gh auth login`.
- **Three lists of arguments (I5).** They are in one file of `goober-pr`: the pull
  requests of a branch, the checks of one, and which of these have to pass.
  Besides those, `gh` is only asked for its version. There is no shell. Names and
  numbers go in only when they have none but a few plain characters, and nothing
  can begin with a dash. Anything else is refused and nothing is started.
- **What holds this.** Tests compare the lists, and the environment below, with what
  they have to be. `scripts/check-gh-calls.sh` is a second net: it knows the file
  with the lists word for word, and looks for the usual ways to start `gh` from
  other code. It cannot find every way.
- **The program is yours.** It is looked for as your login shell finds it, and then
  in `/opt/homebrew/bin` and `/usr/local/bin`. It is not started when somebody else
  could have put it there or changed it. So the file, its folder, the folder of a
  link to it and every folder above them have to belong to you or to the system.
  A Homebrew that another account has installed is not used. Nobody else may write
  to the file and its folder. In the other folders administrators of the Mac may,
  because Homebrew does it like that, and so may others where the system keeps
  them from replacing what is not theirs, as in `/tmp`. Right before each start it
  has to be the same file still.
- **What it is given.** For each start the environment of `gh` is a fixed list: your
  home folder, your name, the language, the folder for temporary files, a plain
  `PATH`, switches that turn off its questions, colors, pager, browser, update
  notes and telemetry, and a line that keeps `git` from looking for a repository
  further up. It runs in a new and empty folder, gets no input, and is the first of
  a process group of its own.
- **Limits.** One start takes at most 15 seconds, and at most 1 MiB of what it
  prints is read. After that it is stopped, together with what it has started, and
  nothing of it is used. What it says about errors is not read. One runs at a time,
  and GitHub gets six questions in a minute at most. That `gh` is asked for its
  version, and your login shell for where it is, comes on top: it asks nobody else,
  and happens again only when the file has changed or there was none to use. One
  folder is looked at once a minute at most, and when you click, which counts once
  in 10 seconds. After an error it takes longer, up to 15 minutes. When nobody has
  it on the screen, nothing runs. The app says that somebody has only while the
  button or the list is there, the window is not hidden and the Mac is awake.
- **What others wrote stays text (I3).** Titles, names of checks, descriptions and
  links are cut, and what hides in them is written out. They are in the answer for
  the app and nowhere else: in no log, event, notification, decision, task or
  message, and in no answer for the assistant, which gets Goober's own words and
  numbers. A link is given on when it is `https`, names a host, and has no name,
  password or port. The app looks at it once more, and an address of numbers leads
  nowhere. It says which site it is before you click, all the time when it is not
  github.com, and asks first when a part of the name begins with `xn--`. It opens none
  without a click.
- **It never looks better than it is.** What Goober does not know counts as unknown,
  and never as passed or ready. No answer is not the same as no checks. What was
  read before says so, and what is about another commit than yours says that. When you
  come back to the window, or the Mac wakes, it is from before until the engine has
  answered again. A result without a time is not shown. A check that fails changes the
  button and the list, and nothing else: no notification, nothing in the inbox. An
  answer that does not fit how `gh` ended is not used. GitHub lists a slow check, or
  one that waits for another, only later. So checks are read again each minute until
  the last one has been over for five minutes, and longer when all have passed and
  GitHub says that something is missing.
- **What is kept.** What was read is kept in memory only, and is gone when you turn
  it off or when the engine ends. When a project is closed or a folder is gone, it
  is forgotten as soon as somebody asks for it or watches another folder. The
  database has the switch, and an event that says it was turned, without any name.

What stays open:

- `gh` is not in a sandbox. It is your program, runs as you, and can do what it does
  in your terminal. Who else it talks to is up to it. The switches against its
  telemetry are those that its manual names.
- Between the last look at the file and its start there is a moment in which a
  program that runs as you can put another one there. It could start that itself.
  Lists of who may do what beyond the mode of a file are not looked at.
- To ask where `gh` is, your login shell is started, and with it your start-up
  files. They can do anything, as in a terminal.
- A program that `gh` starts and that leaves its process group is not stopped. It is
  not waited for either.
- When the engine is killed, nobody stops a `gh` that runs at that moment. It goes on
  until it ends by itself.
- When you close a project, a `gh` that runs for it goes on for 15 seconds at most,
  and no other one starts. Its answer is dropped.
- Which commit is the newest is in the first answer, and the checks are in the
  second, which comes seconds later. When somebody pushes in between, the checks of
  the new commit are shown for the one before it, until the next look a minute
  later.
- When a check ended is what GitHub says, and what time it is now is what this Mac
  says. When its clock is wrong by minutes, a check that is listed later can go
  unseen for 10 minutes.
- An administrator of your repository, or anybody who can open a pull request, can
  write what they like into a title or a check. The words can still try to fool
  whoever reads them.

Nobody has checked these with the real program yet. They come from its manual and
its public source:

- How `gh` ends when a pull request has no checks, or when some have failed. When
  there are none, it seems to end with an error. Then Goober says that the checks
  are unreadable, and not that there are none.
- How it ends when GitHub asks it to come back later. Goober takes that for any
  other error and waits longer.
- Which words GitHub uses for whether a pull request can be merged. A new word counts
  as unknown.
- Whether `gh` lets `git` read settings. The folder that it runs in is empty, and
  `git` is told not to look for a repository further up. The settings in your home
  folder and those of the system it can still read.
- Whether each check says when it ended. One that does not is read again each
  minute.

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
- **Whether something runs.** To close an idle terminal without a question, the
  engine reads ids of processes and groups, counts of what a process has done,
  how many bytes wait in the terminal, and which build of the shell it is. It
  reads no name of a process, no argument, no environment and nothing of what the
  screen shows. Of what is typed it keeps in memory when the last of it came, how
  often something came, and whether that was after the last Return. Nothing of
  this is in a log, an event or the database. When any of it cannot be read, the
  user is asked.
- **Escape sequences (I7).** The engine's own screen drops requests for the
  clipboard and the window, and what it draws for a new view holds none. Live
  output is passed on unchanged, so a view has to ignore them too.

## Terminal titles

A coding tool can say what it works on in the title of its terminal (`ESC ] 0` and
`ESC ] 2`), and Goober shows that as the name of its tab. Anything that gets into the
output of the tool can set it, so it is treated as text from anybody:

- It is only shown. It is never reported back to the program, never written to a log
  or an event, never given to an agent, an outside tool or a search, never in the text
  that starts a tool or goes on with it, and never used as a command.
- The last one alone is kept with its run, as text that a purge removes, so that runs
  whose terminal is gone can be told apart. It is stored when the program ends, and at
  most once in a minute before that. The one before it is gone from the database's
  files then. A purge of the session or of the project takes it, and what the tool said
  until then is not stored later. One that looks like it holds a key is not stored.
  Beside a run that is over the app says that it is what the tool said last. The next
  terminal of the run does not get its name from it.
- Characters that are not seen are written out, it is one line, and it is cut.
- The user's own name for the terminal comes first, and the tooltip says which tool
  has said it. No question and no button gets its meaning from it.
- Only coding tools have one. The title that a shell or any other program sets is
  dropped, and so are the name of the icon, the folder and every other sequence about
  the window.
- All others are in memory and end with the terminal. A thousand of them in a second
  change the tab five times at most.

## Coding runs

How the invariants hold for coding tools. The details are in
[PROTOCOL.md](PROTOCOL.md#coding-runs).

- **Starting (I3).** Starting, parking and resuming take an `AppOrigin`. A text
  for the tool is one argument with a fixed first line. Nothing types it.
- **What a tool may do.** Goober passes no option about permissions and answers
  no question. `scripts/check-hook.sh` fails when code names such an option.
- **The tool's own files (I6).** Its settings, credentials, history and
  transcripts are neither read nor written. Of all that is in its folder only your
  [skills](#skills) are read, for a message of yours. The hooks are in a file of Goober's,
  given to one program and removed when that has ended. Goober starts the tool
  for its version, and for a run.
- **Reports (I2, I8).** They come in on a socket that takes nothing else and never
  answers. Which run one is about is decided by the token of the terminal and by
  the process that sends it, which has to descend from the program in that
  terminal. Nothing that the report says about itself counts.
- **What a report can do.** It changes the state of its own run, says what that
  run asks, and says which conversation it is in. The last is believed only for
  the run's own folder, and only from a process that the tool itself has started
  or for the id that Goober chose. A command that the tool runs is started by it
  as well, so it can name another conversation of that folder.
- **What is kept.** What a run asks is in memory while it asks, and in no log,
  event or file. What kind of step it did last is in memory while it runs. A
  brief and the folder are text that a purge removes.
- **The wrong side of the token.** Everything that runs in the terminal of a run
  has its token. Such a program can say that this run is done when it is not. It
  cannot speak for another run. Nothing starts or ends because of a report, with one
  exception: a text that you have sent and that
  [waits for the end of the turn](#comments-and-sending-them-to-a-coding-tool).

## Codex

How the invariants hold for Codex, beside what holds for every coding tool. What
each point relies on in Codex's source is in [CODEX.md](CODEX.md), with links.

- **One written list (I3, I5).** Goober starts `codex --no-daemon -c hooks={…}`,
  then `--` and the text, or the same with `resume` and the session id. Nothing
  else: no option about approvals, the sandbox, profiles, features, folders, a
  local model, the cloud or a server, never `exec` or `app-server`. A test holds
  the list element by element, parses the `-c` value as TOML and allows only the
  hook keys; `scripts/check-hook.sh` fails when code names such an option. A
  Codex whose help lacks `--no-daemon`, or a prompt after the options, is not
  started (`codex_version_unsupported`).
- **No shared server.** Without `--no-daemon` Codex would run the session in a
  background server of its own, whose hooks have another environment and whose
  commands do not descend from the run's terminal. With it, the hook has this
  terminal's token, and the engine can check where a report comes from.
- **Trust is the user's (I3).** Codex runs a hook only once the user has trusted
  it in `/hooks`. The `-c` layer could also write that trust, or a folder's;
  Goober writes neither and never skips trust. Its hook is the same string on
  every launch, so the user trusts it once, and its command is an absolute path in
  single quotes with nothing looked up in `PATH`.
- **Without trust Goober says so.** Until the hook reports, a Codex run stays
  `starting`, then with the reason `untracked`: Goober only knows that the program
  runs. It is never `working`, `needs_you` or `done` from silence, and it waits
  for nobody.
- **Codex's own files (I6).** Goober never writes anything in Codex's folder in the
  home folder, opens or lists nothing in it but `skills` and `prompts` when you type a
  slash ([Skills](#skills)), and never sets the variable that moves it.
  It does not know the user's sign-in. `scripts/check-forbidden-strings.sh` fails
  when code names them, and a test runs with that folder closed to everybody.
- **Text (I3).** A text for Codex is one argument after `--`, behind the fixed
  first line. `@` and `$` act anywhere in it, so they are written out
  (`<U+0040>`, `<U+0024>`); `/` and `!` are written out where a line begins. The
  card shows the text as it is sent. A patch that Codex asks about is file
  content, so it is no question text.
- **A repository's own settings.** A project can bring a `.codex/` folder with
  hooks and settings. Codex loads them only when the user trusts the folder, and
  runs each hook only when the user trusts it; a build worktree is trusted when
  its main checkout is. Goober does not judge them, never opens them, and changes
  nothing that it passes or believes because of them. `coding_tool.project_settings`
  says where they are, so that the app can show "This project has its own Codex
  settings" before a run.
- **Which conversation.** Codex takes no session id from Goober. A run is bound
  to the first id that a `SessionStart` reports with its terminal's token, for
  its folder. A program in the terminal, or a hook of the project that the user
  trusted, can report first, and Goober cannot tell them apart. When another id
  is reported later, the run is marked `session_changed`, and Goober sends no text
  to it any more (`session_id_unverified`); going on without a text still works.
  No check reads Codex's files.
- **States are not proof.** Everything in the terminal has the token, so a state
  can be faked. Goober never starts, ends, answers or parks anything because of a
  report. A Codex run is never parked: Codex does not say what goes on after a
  turn, and parking could leave its commands running.

## Finding a coding tool, and allowing it to report

- **A path is a program (I3, I5).** A tool is looked for with the user's login
  shell. For one that the shell does not find, the user can give a path, and
  Goober starts what is there. Only the app's own window can set it
  (`coding_tool.set_path` takes an `AppOrigin`): not an agent, not the assistant
  and no tool outside of Goober, also not through the settings.
- **What is taken.** An absolute path, or one that begins with `~/`, to a regular
  file that the user can run, whose name begins with that of the tool's own
  program. That is checked before it is stored and again before each use, because
  the file can be another one by then. Links are followed. The name keeps
  somebody from starting another program by mistake. It is no proof of what the
  file does, and Goober has none.
- **No shell reads it.** The program is started from a list of arguments, so
  spaces, quotes and `;` in a path are letters of a name. A path with control
  characters is refused, and the app writes out letters that hide something.
- **Looking has a price.** It runs the start-up files of the user's shell and asks
  the tool for its version. The app does that when somebody opens a screen that
  shows it, comes back to the window after a while, or asks. A shell that hangs
  is given up after 20 seconds.
- **What to trust is shown and not done.** The app shows the commands of Goober's
  that Codex will ask about, in full, as the engine passes them. It cannot give
  that trust, does not read whether it was given, and says so. It names the number
  of commands and their source, which a project can't have, and that nothing
  follows the name of the event. How a command begins is not enough: a project can
  bring a program of its own that is called `goober-hook`. It never says to trust
  a folder or everything at once, and warns of the key in Codex that does. A test reads every sentence
  about trust on that page.
- **A project's own settings.** The app says that they are there and where, before
  anything is started. It does not open them and does not say what it thinks of
  them.

## Terminals in the app

What a program prints is untrusted, whoever started it: it can be a file, a web
page or a log that somebody else wrote. The pane in `app/src/renderer/terminal`
draws it and does nothing else that it asks for. This is how it keeps I7.

- **No answers.** A program can ask what kind of terminal it has, where the
  cursor is, how large the window is, or which colours and modes are set. The
  engine's screen answers what may be answered. Here every such question is taken
  out before xterm.js sees it, so nothing is ever typed into a program that the
  user did not type.
- **No clipboard and no window.** The sequences for both are taken out too, and
  no add-on that knows them is loaded. Only the user copies, with Command-C.
- **Pasting.** Control characters are removed from what is pasted, all but tab
  and line ends. Among them is the escape character, so no text can end its own
  paste and go on as if it was typed. A paste with line breaks, with anything
  that was removed, or with characters that hide or reorder text is shown first.
  Return cancels it. The same holds for text that the system puts in, such as a
  dictation.
- **Keys.** Command, with any other key, is for the app and the system, and no
  program gets it. Every other key is for the program, also Tab and Escape.
  Command and Up Arrow leaves the terminal.
- **Links.** Clicking one shows its whole address, whatever the text in the
  terminal says, with a host in other scripts spelled out. It opens from there,
  through the same checks as every other link. `http` opens only for something
  that runs on this Mac, see below. Other `http` addresses are shown to be copied,
  and all other schemes are no links. In a program that follows the mouse
  a link takes the Command key as well, and then the program does not get the
  click.
- **Titles and bells.** A title that a program gives itself is cut, cleaned of
  characters that are not seen or reorder text, and shown beside the name of the
  tab and never instead of it. A bell puts a mark on the tab.
- **Memory.** The engine sends 512 KiB ahead of what the pane has finished with,
  and then the program waits. Colours are rounded when a program uses more than
  1,024 combinations in a second, a program can redefine 64 colours in a second,
  and the pictures that xterm.js keeps of characters are given up when they take
  more than 25 million pixels.

## The work area

Which tabs a session has, what they are called and what waits for the user. The
details are in [PROTOCOL.md](PROTOCOL.md#the-work-area).

- **What a tab is comes from you (I3).** The kind of a tab is what you opened. A
  tab for a coding agent needs a run that you started, and a terminal of a run
  cannot pass for a shell. Everything that changes a layout takes an `AppOrigin`,
  and the code for it reads no output, no hook report and no answer of an agent.
  So a program that draws the screen of a coding agent stays in the tab of a plain
  terminal.
- **Names.** Only `terminal.rename` writes the name of a terminal, and one that
  is started in the place of another takes its name over. A title that a
  program asks for is in no name, no event and no database. Signs that are not
  seen or that reorder text are written out in a name, so it shows all that is in
  it. The tab of a file has the name of the file, which can be from anybody. Its
  icon says that it is a file.
- **No text in a layout.** It has ids, kinds, sizes and switches. The types allow
  no other field, and the database refuses any word that is not one of these
  kinds. The path of a file in a tab is a text that purging the session or the
  project removes, from the file, the WAL and the backup.
- **Nothing runs unseen.** A terminal or run is in one place at most, which the
  database ensures. One that runs in no open session is in the list that
  `work_layout.elsewhere` gives. A layout that comes from an old window is
  refused, and so is one that takes a program from another open session.
- **Only your pointer drags (I3).** A drag begins with a press on a tab, or on the
  empty part of a row, and an event that a script has made is no press. The page
  takes no drops: a file or a text from another app opens nothing and moves
  nothing, and nobody reads its path. Until you let go, no layout is stored and no
  program is told of a new size. `workarea/sources.test.ts` looks at who can begin
  a drag.
- **What waits.** `services/waiting.rs` is the only code that decides it. A run
  waits when its tool has reported a question. When a tool does not report,
  Goober says that it cannot tell. A program that rings the bell or prints a
  question makes nothing wait.
- **Which file.** A file gets into a tab by the rules for
  [reading files](#reading-files): never through a link, and never out of the
  folder. What it says is in no layout.
- **What stays.** The names of terminals that belong to no project stay in the
  database, like the folders they worked in. Purging a session leaves the names of
  terminals alone, because they are the project's.

## Signing in with ChatGPT

Chat agents can use the user's ChatGPT plan. OpenAI's sign-in for open-source
apps sends the browser back to `http://127.0.0.1:<port>/auth/callback` and to
nothing else: no `localhost`, no address of the app's own, no code to type.
[CHATGPT.md](CHATGPT.md) has what OpenAI's pages say.

**Before it begins.** The user reads this, with links to OpenAI's page about
ChatGPT's data controls and to `https://chatgpt.com/settings/usage`:

> With a ChatGPT plan, OpenAI's settings for your ChatGPT account apply. Unless you opted out there, OpenAI may train on what your agents read, unlike with an API key.
>
> Usage comes from your ChatGPT plan or credits. Credits can be used if your account has some.

The engine gives this text with a ticket, and starts no sign-in without a ticket
that it gave in the last 30 minutes and that was not used. So the app has to ask
for the notice before every sign-in. Whether the page showed it, the engine
cannot see.

**Before an agent on the plan reads what was said without it.** Such an agent gets
the whole conversation with the first message that it answers. So the page says the
first of these two sentences once more beside the button that adds one to a
conversation that has begun, moves one there to the plan, or uses the plan in place
of a missing key. It asks nothing more than that click. Where nobody has said
anything yet, and with agents that have a key, it isn't there.

**The listener (the exception to I1).**

- It is in `crates/goober-chatgpt-auth/src/listener.rs` and nowhere else.
  `scripts/check-listeners.sh` fails when a TCP listener, a UDP socket, an
  Internet address or an HTTP server appears elsewhere in the code, and when
  that file binds anything but 127.0.0.1 with a port that the system picks.
- It opens only after the user's click, and before the address for the browser
  is made, so nobody can take the port first. No other socket may share the
  port.
- Every program and every user on the Mac, and every web page in a browser, can
  reach it. Wrong requests never close it, because then any of them could cancel
  the sign-in. It closes on the one request with the right `state`, on Cancel,
  when the engine ends, and after five minutes. A `state` has 256 random bits and
  is compared in constant time.
- It reads at most 8 KiB in 2 seconds from a connection and 128 connections at
  once; with one more the oldest goes. It needs `GET`, the exact path and exactly
  one `Host`, `127.0.0.1:<port>`. A page that rebinds a name of its own to
  127.0.0.1 sends another `Host`. Everything else gets the same empty 404, without
  CORS headers, and nothing of a request is ever written back. The right request
  gets one of three fixed pages: a code came, the user said no, or there was
  another error. They load and run nothing, with `default-src 'none'`, the hash
  of their one style element, `no-referrer` and `no-store`.
- It is closed before the code is traded for tokens.

**What crosses the socket.** The engine alone has the code, the PKCE verifier and
the tokens, and they never leave it except to OpenAI. The address for the browser
holds `state`, `nonce` and the host id. It is the answer to
`chatgpt.sign_in_start`, which the app's main process calls after a click; a page
may not call it. A page learns only whether the user is signed in, the account's
name, and a code when it failed.

**What is kept.** The tokens, the issued client id and the host id are in the
Keychain and nowhere else: not in the database, events, logs, errors, the
protocol, command lines or the environment of a program. They are written only
after every check passed. The account's name is the one thing about it that a
page is told; it is shown as text, with hidden characters written out, and cut.

**Signing out and Cancel win.** Who is signed in is one state in the engine, with
a number that grows at every change. A renewal and a sign-in remember the number
that they began with. What they bring is taken over only in the same locked step
that finds this number unchanged, and is revoked or dropped otherwise. The
Keychain follows that state, and one thread at a time writes to it. A write that
was already on its way when the user signed out, for example behind a question of
macOS, is undone by the same thread before anything else happens. A sign-out also
stops every request that uses the plan. It deletes here first and asks OpenAI to
revoke second, so a Goober that stops in between is signed out. When OpenAI does
not say yes, or the Keychain does not delete, the user is told exactly that.

**A refresh token is sent once.** OpenAI replaces it at every renewal and takes a
second use for a theft. So there is one renewal at a time, and the token is taken
out of the Keychain before it is sent. From then on the entry says that a renewal
was not finished. Only when there was no connection at all does the token go
back. In every other case, a crash, a time-out, a lost answer or a failing server,
Goober asks for a sign-in and does not try again. When the Keychain does not take
the new tokens, Goober goes on with them in memory and says that the user may
have to sign in again after a restart. Nothing is renewed while the user has
agents on a ChatGPT plan switched off.

**Whose account it is.** The id token has to come from OpenAI's issuer, for this
client, with this sign-in's `nonce`, in its time, signed with RS256 by a key of
OpenAI's. A later sign-in has to be the same account. The app shows the name
right after the sign-in. Somebody who can read the browser's address can send a
code of their own account first; the name on the screen is what tells.

**Where it goes.** The addresses of the sign-in are constants. None comes from a
setting, a variable or OpenAI's discovery document, the client follows no
redirect and no proxy, and only builds for tests can use a stub server, which
`scripts/check-release-features.sh` checks. Signing in, renewing and revoking
have one HTTP client between them, in `crates/goober-chatgpt-auth/src/http.rs`,
and `scripts/check-provider-calls.sh` fails when there is another. The assistant
and outside tools cannot start, cancel or read a sign-in, and cannot sign out.

What stays open:

- An access token that was given out can be good for up to an hour after signing
  out, if OpenAI does not end it with the refresh token. Its pages do not say.
  Goober overwrites its own copy.
- Goober overwrites tokens in its own memory when it is done with them. The HTTP
  and TLS libraries have copies of a request and an answer that it cannot reach.
- A Goober that is killed between the write of a new account and its undoing, in
  the moment after a Cancel, starts signed in with that account.
- A program on this Mac can see that a sign-in is open, by finding the port.
- After the window closed, another program can listen on the same port and get
  a late callback. Its code is useless without the verifier.
- A program running as the user can do what the user can, as anywhere else.

## Answers from the user's ChatGPT plan

Chat agents can answer with the sign-in above. [CHATGPT.md](CHATGPT.md) has what
OpenAI's pages say about it, and what is not confirmed.

**Where the token goes.** Only `ChatGptTokens::access` gives it out, for one request at
a time, and only the plan's route in `services/chat/providers.rs` asks for it. From there
it goes into the header of a request to `https://api.openai.com/v1`, and nowhere else:
not into the database, an event, an answer to the app, a log or an error. The address is
a constant, the client follows no redirect and uses no proxy.
`scripts/check-provider-calls.sh` fails when another file asks for the token, when there
is another address, or when a request goes out without the till.

**No other way to pay.** An agent on the plan never uses a key, also not the one for
OpenAI. Nobody looks for one, and no other provider is asked when the plan is used up,
switched off or closed. Only what the user does to an agent changes its provider.

**Who paid is said as it is known.** OpenAI doesn't say whether the plan or credits have
paid for a reply. So Goober says "plan or credits", and never that it was the plan. A
request begins as unknown in the books, before it is sent. It becomes the plan's in one
case: OpenAI turned it away with its code for "nothing left", and nothing that came
before showed that the model had begun. What Goober does not understand counts as a sign
that it had.

**What holds it.** Goober can't ask before credits are used, because it can't see that
they are. The two limits in requests hold these agents, over a restart as well, and no
request goes out before the user has chosen them. The user reads before the sign-in that
credits can be used.

**When OpenAI is asked.** For a reply, for a draft or a test that the user starts, and for
the list of models when the user opens it in the app. Each of these can renew the sign-in
first, when its token is about to end, or after a 401. That is one more request, to
OpenAI's sign-in server. Nothing else asks: no start of Goober, no new connection and no
page that is only looked at. An old list of models is renewed in the background, and only
when the user has opened it. The assistant and tools outside of Goober can't make Goober
ask for the list, and an outside tool isn't told whether somebody is signed in.

**What comes back is text, or a call of Goober's own tools.** OpenAI's tools, which would
run there, are never asked for. A call counts when it is whole and is for a tool that was
offered with this request, and in no namespace but Goober's. Every other call, and every
other kind of item but text and what the model has thought, ends the reply as one that
isn't understood, and nothing is looked up for it. What an agent may do
with the tools, and the yes that it needs, is the same as
[with a key](#agents-reading-files). What it reads goes to OpenAI with the next request
of the reply, so OpenAI's settings for the account apply to that too. What the model has
thought comes encrypted, goes back to OpenAI with the results, and is never written down.

A line, a reply, the list of models and each name in it have a longest size, and a model
whose id has a hidden character is not in the list. What OpenAI writes about an error is
in no message and no log: only its code, when that is plain.

**When it ends.** Signing out ends a reply that is being written, and so does somebody
else who signs in. After a 401 the token is renewed once, and the request is sent once
more. When that is refused too, the sign-in is over and nothing goes on trying. What
began in one sign-in never goes out with the token of the next, also when it is the same
person: the reply ends, and the user is asked. The same holds for a reply that has read
files and waits between two of its requests, for an answer about the limits or for a
sign-in. Nothing of what it has read or thought goes to the next sign-in. It begins again
from the conversation, or ends and says why if it had used a tool that writes plan
documents.

**What counts.** A request on which the model has begun to work is never free in the
books, also when it had only thought when the reply broke off. Only one that brought
nothing at all is.

What stays open:

- Nothing of this was seen with a real account yet.
- The engine takes the app's word that the user has opened the list of models.

## What leaves the Mac

Goober has no server of its own and reports nothing about you to anybody. It sends:

- **To the provider of an agent, or to your LiteLLM proxy:** the conversation that the
  agent is in, its persona, what you say about yourself, tasks and decisions, the
  skills that you send along, and the text of the files that it reads. See
  [Chat and spending](#chat-and-spending), [LiteLLM](#litellm), [Skills](#skills) and
  [Agents reading files](#agents-reading-files).
- **To Anthropic, through the Claude Code that you have installed:** the same, for an
  agent that [answers with your Claude plan](#answers-from-the-users-claude-plan). The
  program adds a few things about your Mac, among them the path of an empty folder with
  the name of your account in it.
- **To OpenAI, with your sign-in:** the same, for an agent that
  [answers with your ChatGPT plan](#answers-from-the-users-chatgpt-plan), and the question
  which models you have there, when you open that list. Before that the sign-in itself,
  when you [sign in with ChatGPT](#signing-in-with-chatgpt).
- **To GitHub, through `gh`:** questions about [pull requests](#pull-request-status), when
  you have turned that on.

What a coding tool or another program in a terminal sends is between you and that
program. Goober neither sees nor stops it.

## Answers from the user's Claude plan

Chat agents can answer by the Claude Code that the user has installed and signed in
to. Goober starts it for one reply at a time. [CLAUDE-PLAN.md](CLAUDE-PLAN.md) has
how that works, and what was not seen yet. It is off until the user turns it on.

**No sign-in of Goober's.** Goober has no Claude login, never reads the program's
credential files, Keychain entries or settings, and passes no key or token to it. To
sign in, the user runs the program's own command in a terminal after a click.
`scripts/check-forbidden-strings.sh` fails when the code has something of the kind.

**Which program.** It is found once and then looked at again right before each start:
the same file, reached without links, that nobody else on the Mac can change, in
folders that nobody else can change. macOS has to say that Anthropic has signed it. A
script in its place is refused. When it changed in between, everything is asked again
once, and a second time nothing starts. A normal build has no way around this; the
stand-ins of the tests are behind a build feature. macOS opens the file by its name
after the last look, so a change in that moment goes unnoticed. Only the user, or
somebody who can act as the user, can make one.

**What it is given.** One function starts it, for the question how it is signed in as
well as for a reply, so the answer is true for the reply. It gets a fixed list of
arguments and a fixed list of variables. Nothing that anybody wrote is in either: the
name of the model is one word, and one that begins like an option is refused. The
conversation goes in on its standard input. Its instructions are in a file with the
mode 0600 in a folder with 0700. That goes when the program says its first word, in any
case at the end, and when the engine starts after a crash.

**No file and no command by its name.** The program could take `@` with a path for a
file to read, and `/` or `!` at the start of a line for a command. Anybody whose text an
agent sees could write that. The program is told not to, and these signs are written
differently in all that it gets. It takes one message in each line, so every sign that a
reader can take for the end of a line is written as an escape. Nobody can write
something that becomes a message of its own.

**Whose words are whose.** All messages come in one text, each with the tag of whoever
wrote it, also those of the agent itself. A tag that somebody wrote is escaped, as for
every other provider.

**No tools, servers, plugins or hooks of its own.** The program is told to load none, and
works in an empty folder that nobody can write to. When its first message says that it
has any, or that it asks for permission in another way than it was told, or a hook tells
of itself, the reply ends. If it asks for a tool that is not
Goober's or for a yes, the reply ends too. Nothing but the conversation and what
Goober's tools bring is ever written to it. **The settings of an organization still
apply.** They can have hooks, another address and a helper for keys, and Goober can't
turn them off. Such a hook can see what an agent asks for and what a tool brings, so also
the text of your files, and can put something else in its place.

**Goober's tools go over its input and output.** There is no socket, no helper program and
no token, so there is nothing that another process could use or steal. The program asks,
and nothing is done because it does: what a tool does follows from the answer of the
model alone, as with every other provider. What the program asks for has to be a call of
the last answer, with the same id, tool and arguments, and it is answered once.
Everything else gets no answer and ends the reply. What an agent may do with them, and the
yes that it needs, is the same as [with a key](#agents-reading-files). See
[CLAUDE-PLAN.md](CLAUDE-PLAN.md#goobers-tools).

**Each further request needs all that the first one did.** Before the program gets
anything, Goober looks at your switches, at the agent and at whether usage credits pay by
now, and takes one request from the limits. A no to one of these ends the program with
nothing. While it waits for that, Goober reads what it says. A program that goes on
without its answer is ended at once, what was being looked at for it is given up, and the
request that it can have made counts. One program is for one reply, waits for 20 minutes
at most, and is never tried again after an error. **Who is signed in is asked once for
each reply**, before it begins, and the program's first message has to say the same. So
when you sign out in the program itself, or in as somebody else, that is noticed at the
next reply and not between two requests of one.

**What the program keeps about them.** It writes a log with the name of each tool and how
long it took, in `~/Library/Caches/claude-cli-nodejs/<folder>/mcp-logs-goober/`. When it
was tried there were no arguments in it, and no results but those that were marked as an
error. So Goober marks none, and says in the text what didn't work. It can't turn the log
off.

**Who pays.** Only a sign-in with a plan answers. The program is asked before each
reply, and its first message has to say the same. A key of the user's in Goober is never
looked up for this, and never used in its place. When the program says that a key pays
once it has the conversation, the cost of that reply is unknown, and the user is told
so. When usage credits pay, nothing else starts until the user has said yes, by a click
in the session that it is for. A yes counts for no other session, for no other time that
the plan is used up, and for a day at most. **No limit in dollars holds what credits
cost**, because the program doesn't say how much that is. The limits in requests count
every reply, whoever has paid for it. See
[CLAUDE-PLAN.md](CLAUDE-PLAN.md#when-the-plan-is-used-up).

**One request can go out unasked.** When an answer has reached the longest that it can
be, the program asks its model to go on by itself, within milliseconds. Goober ends the
program at that moment, which can be too late for that one request. So it counts one
more for the limits, whether it went out or not, and that can be one more than a limit
allows. For long conversations the program would also make requests for a summary. That
is turned off.

**What it prints is not trusted.** One line is one message, and nothing inside a text is
read as one. Only an answer of the model is what the agent said, and it is complete only
with a good result and a good end. What the program says in words of its own, about
errors too, becomes a code. No reply takes more than 30 minutes or 16 MiB, no line more
than 1 MiB, and 2 minutes without a word end it. While it waits for Goober those don't
count, and the 30 minutes do. Numbers of tokens that no reply has
are dropped, and the amount in dollars that it prints is shown nowhere.

**Nothing is left behind.** Stop, the end of a reply and the end of the engine end the
program and all that it has started. It is asked to, and killed two seconds later. A
note with its number and its start time lets the next engine do that after a crash.
Something that has left the program's process group is not found. No more than two run
at once.

**What is told.** The app gets the kind of sign-in, the kind of plan, the version and
fixed codes. An address, the name of an organization or a sentence of the program's is in
no answer, event or log. What the program prints about errors is thrown away unread.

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
  [Workspace isolation](#workspace-isolation). They do not run when you
  [look at changes](#looking-at-changes), but for a program that changes the
  settings in the right moment.
- **Ad-hoc signing.** Local builds are not notarized.

## Reporting a vulnerability

Open a private security advisory on the project's repository once it is
published, or contact the maintainers privately. Please do not file public
issues for vulnerabilities.
