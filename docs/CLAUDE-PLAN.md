# Answers from the user's Claude plan

A chat agent can answer with the Claude plan of the user, by the Claude Code that the
user has installed and signed in to. Goober starts that program for one reply, gives it
the conversation, and reads what it prints. It has no sign-in for Claude of its own, and
never sees, keeps or passes on the one there is.

This file says how that works, what was read about the program and what has not been seen
yet. [SECURITY.md](SECURITY.md#answers-from-the-users-claude-plan) has the rules that
keep it safe, and [PROTOCOL.md](PROTOCOL.md#the-claude-plan) what the app is told.

**It is off** until the user turns it on. No page of Anthropic's that was read says
whether an app may start the user's own signed-in program for a reply, so this file
doesn't say that it may.

## One reply

1. **The limits for plans.** They count requests and not dollars. What they don't allow
   starts nothing.
2. **A place.** Two replies are written at once, in all of Goober. The next one waits,
   says so, and can be stopped. It counts when it starts and not before.
3. **The program.** It is looked for in the user's login shell and then in the usual
   folders. It has to be 2.1.358 or later, signed by Anthropic, and out of reach for
   other users of the Mac.
4. **Who pays.** `claude auth status` says how it is signed in, before every reply. Only
   `claude.ai` is a plan. With a key, a token from somewhere else or no answer nothing
   is sent.
5. **The reply.** The program starts with the arguments below and gets the conversation
   on its standard input, as one message. Its first message has to say that no key pays
   (`apiKeySource` is `none`) and that it has no tools, servers or plugins. Only
   [Goober's own tools](#goobers-tools) can be there, and then exactly those. When it
   names a `permissionMode`, that has to be `dontAsk`, as it was told.
6. **The end.** The reply is complete when the program says so and ends with 0. After
   that it is gone, with everything that it has started. An answer that could be no
   longer is the end too, see [below](#an-answer-that-could-be-no-longer).

The same goes for recaps, handoffs, suggested tasks and the test in the settings.

Nobody stands in for anybody else. When the plan can't answer, no key is tried, and an
agent with a key never uses the plan.

## What it is started with

The list is one constant, `REPLY` in
`crates/goober-engine/src/services/chat/claude_plan/start.rs`, and
`crates/goober-engine/tests/golden/claude_plan_reply.txt` has it too:

```text
claude -p --input-format stream-json --output-format stream-json
  --include-partial-messages --verbose --restricted --safe-mode --setting-sources ""
  --strict-mcp-config --tools "" --disable-slash-commands --no-chrome
  --permission-mode dontAsk --no-session-persistence --max-turns 1
  --model <one name> --system-prompt-file <a file of Goober's>
```

The list belongs to the oldest version that Goober takes. A program that refuses one of
these ends before it reads anything. The user is told, the reply doesn't count, and
nobody tries again with one less.

`--bare` is not in it, because the program doesn't use its sign-in then.

Its environment has `HOME`, `USER`, `LOGNAME`, `TMPDIR`, `LANG`, `LC_ALL`, a `PATH` with
the four folders of macOS, and these, all set to `1`:

| Name | What it asks the program for |
|---|---|
| `CLAUDE_CODE_DISABLE_FILE_MENTIONS` | Not to take `@` with a path for a file to read |
| `CLAUDE_CODE_SKIP_PROMPT_HISTORY` | To keep no list of what it was asked |
| `CLAUDE_CODE_DISABLE_AUTO_MEMORY` | To remember nothing from one reply for another |
| `CLAUDE_CODE_DISABLE_CLAUDE_MDS` | Not to read what the user has written for it |
| `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` | To send nothing that it doesn't need |
| `DISABLE_AUTOUPDATER` | Not to replace itself while it answers |
| `DISABLE_AUTO_COMPACT` | Not to shorten a long conversation. It would make requests for a summary that nobody has counted |

The first one isn't trusted alone. Every `@` in the texts is written as `＠`, and a line
that begins with `/` or `!` gets a backslash.

The conversation is one line of JSON. The signs that some readers take for the end of a
line, U+2028 and its like, are written as `\u2028` in it. Version 2.1.358 doesn't take
them for one, and that isn't trusted either.

So a key, an address or a folder for settings from the user's shell has no effect here,
and `claude auth status` is asked with the same environment in the same folder. That
folder is empty, and nobody can write to it.

**The program adds something of its own.** After the first message it puts one that
begins with "# Environment": the working directory, which is that empty folder, that it is
no git repository, the platform, the shell, the version of macOS, two rules about
downloads, the model and the date. No argument that is known turns it off, so **this goes
to Anthropic with each request**. The path of that folder is in the user's home, so it has
the name of their account on this Mac in it. An agent could take it for the project and say that
there is nothing in it. So its instructions say that this is about the program and not
about the project.

## Goober's tools

An agent can have tools of Goober's, for example to look at files. The program gets none
of its own for that: `--tools ""` stays. It asks Goober for them in what it prints, and is
answered on its standard input. There is no server, no socket, no other program and no
token, so nobody but the program of this one reply can ask.

The tools are the same as for an agent with a key, with the same rules, and each needs the
same yes: [files](SECURITY.md#agents-reading-files) that of the project, and
[plan documents](SECURITY.md#agents-and-plan-documents) that of the agent. Reading files
is not turned on yet for anybody.

These arguments come after the others then, and `--max-turns` is 11, for ten rounds and
the answer. `crates/goober-engine/tests/golden/claude_plan_reply_tools.txt` has the list:

```text
  --mcp-config '{"mcpServers":{"goober":{"name":"goober","type":"sdk"}}}'
  --allowedTools mcp__goober__list_files,mcp__goober__read_file,mcp__goober__search_files
```

What goes back and forth, one message in each line:

1. Goober begins with a `control_request` with the subtype `initialize`.
2. The program sends a `control_request` with the subtype `mcp_message` for the server
   `goober` for each thing that it wants. In it is what every tool server is asked:
   `initialize`, `notifications/initialized` and `tools/list`. Goober answers each with a
   `control_response`. Before the program has asked for the list it gets no conversation.
3. Its message `system` with the subtype `init` has to name exactly these tools, and this
   one server as `connected`. Otherwise the reply ends with `plan_tool_not_clean`. **It
   comes only once the program has the conversation**, a few milliseconds before the first
   request. So nobody can wait for it, and that request can be out by then.
4. The model asks for a tool in its answer. That is the end of a request, as with every
   other provider: Goober reads the call from the answer and does what it says.
5. The program sends `tools/call` for each call, one after the other. It gets what is
   there for it once the next request may go. The id, the tool and the arguments have to
   be those of a call that the model has made in its last answer, and each is answered
   once.

Before each further request Goober looks again at the switch of the plan, at the project
and the agent, at whether the user still lets agents read files or work on documents, and
at whether [usage credits](#when-the-plan-is-used-up) pay by now. Then it takes one
request from the limits. If one of these says no, the program gets nothing. After ten
rounds there is one request for the answer. When the model asks for something in that one
too, the reply is over.

**Anything else gets no answer and ends the reply** with `plan_tool_unfit`: another
server, another method, a tool that this agent doesn't have, a call that the model has not
made, more than 16 calls that wait, more than 16 questions that are no calls. Arguments
have 2 KiB, and those with the text of a plan document 12 KiB. Arguments that are no JSON
end it with `plan_call_unreadable`: the program tells its model so by itself then, and
makes a request that nobody has let through.

**Nothing is tried twice.** An error or an answer without a word after a round is the end
of the reply. Another try would read the files again, and nobody knows what was paid for.

An at sign in what an agent gives to a tool can be `＠`, because it was shown that one. It
counts as `@`. What a tool brings isn't changed, so that an agent can name a passage
letter for letter. In the trial a line with `@` and a path, `/help` or `!ls` in it reached
the model as it was, and nothing was read or run.

### While the program waits

It waits for Goober to look at something, and for the user when a limit asks in the middle
of a reply. Its silence doesn't count then, and Goober goes on reading what it says. Every
30 seconds that is a `tool_progress` with `heartbeat`, for the call that it waits for.

**When it does something else, it is ended at once**: another answer, a result that Goober
didn't give, a task, its end. What Goober was looking at is given up, the question to the
user is taken back, and a request that the program can have made is in the books.

**It waits for 20 minutes at most**, and a whole reply has 30. Then it is ended and its
place is free. The same happens when the user turns the plan off, and after the time for
which Goober keeps what an agent has read. The question stays. A yes after that starts
another program, which finds in the conversation what was read and written so far, if
Goober still has it, and begins the reply again otherwise. That is a request like any
other, and everything is looked at again before it goes. Nothing goes on in the one that
was ended.

### What was tried

**A later version can change all of this.** Anthropic has documented this way for its own
Agent SDK and not for others. These were seen with version 2.1.358, all arguments above,
no network and a stand-in for Anthropic's API. Try them again with a new version:

- [x] One argument with commas is enough for `--allowedTools`.
- [x] The program asks for the list of the tools before it has the conversation, and says
      `init` only after that.
- [x] A call comes before the end of the model's answer. For two calls in one answer the
      second is asked for once the first is answered.
- [x] A call that is answered after 95 seconds, 150 seconds, 6 minutes and 20 minutes. The
      program waits, takes the answer and makes one request more. All that it says
      meanwhile is `tool_progress`.
- [x] Four results of 16 KiB each. They arrive whole.
- [x] A result with U+2028, U+2029 or U+0085 in it. It stays one message.
- [x] Arguments with a number in place of a text, or with a field that doesn't exist. The
      program asks Goober all the same.
- [x] Arguments that are no JSON. The program doesn't ask Goober. It answers its model and
      makes the next request at once.
- [x] A result that says of itself that it is an error (`isError`). The model gets it, and
      the program writes its text into [a log of its own](#what-stays-on-the-drive). So
      Goober never says that. The text says what didn't work.
- [x] The file with the instructions can go once the program has printed its first line.
      They are in every request all the same.
- [x] What the program adds: a tool with the name `DeferredToolPlaceholder`, which does
      nothing and isn't in `init`, and after about five rounds a message to the model that
      it should tell the user how it is going.

What the program says in all of that, and what it is told, is in two tests. If a new
version does something else, they have to say so too:

```sh
cargo test -p goober-chat --lib channel_tests
cargo test -p goober-engine --test plan_tools_channel --test plan_tools_ends
```

## An answer that could be no longer

A model can write only so much in one answer, and more than most replies ever need. When
it gets there (`max_tokens`), the program tells it to go on and makes a second request a
few milliseconds later, though it was started with `--max-turns 1`. No setting was found
that keeps it from that.

So Goober ends the program right there. The text is kept, and the message says that it
has reached the longest reply allowed, as with a key. **One more request can have gone
out by then.** Nobody can tell, so it counts for the limits as if it had. It is in the
books like a further request of the reply, and nothing of its answer is ever read. The
same goes for an answer that ends because the model can read no more
(`model_context_window_exceeded`): the program does exactly the same then.

## When the plan is used up

The program says when nothing is left, and sometimes until when. The agents stop, and
the user is asked. A time is only shown if the program gave one that can be right.

A plan can go on with **usage credits**, which cost money, if the user has turned them on
in their account (<https://claude.ai/settings/usage>). The program says so once it has
begun to use them. **Goober can't notice it any earlier**, so up to two replies can have
used credits by then. When the model begins although the plan has refused, credits pay as
well, whatever the program says about them and however much of the answer comes.

**The request in which the credits show up runs to its end**, and its text is kept. Most
of it is paid for by then. Ending it would lose the text, and asking once more would
cost the same again. Nothing else starts until the user has said yes, also no further
request of that reply or of another one that is under way.

That yes is for one session with its threads, and for this one time that the plan is
used up. It ends when the plan has usage again, as the question said, or 24 hours after
the click, whichever is first. It also ends when everything in that session is deleted.
It is in no setting, and a new start of the engine forgets it. Then up to two replies can
use credits before Goober knows of them again. Below the field a session says what its
next reply is paid with. The app asks the engine for that and remembers no yes itself, so
a page that was opened again says the same.

Every session with such a question needs a yes of its own. A recap, a handoff or
suggested tasks run when their session has one, and are refused without. The inbox shows
the question and has no button for it.

Goober believes that the plan pays again only when the program says that credits don't,
or when the time has come that it gave. That a request is allowed says nothing about who
pays for it. When the program names more than one time, the last one counts: one limit is
for some hours and another for the week.

**The limits in dollars don't count what credits cost.** The program doesn't say how
much that is. While somebody has said yes, only the limits in requests hold such
replies, and with those turned off nothing does. The question has to say so. Such a
reply has the cost "unknown", and never "on your plan".

A reply is only called paid by the plan when that is known: the program has said at its
start that no key pays, the plan has not refused it, and nobody has seen credits before
or while it was written. Every other one is "unknown": one that was stopped before the
program had said a word, for example, or that a crash of the engine has ended. All of
them count for the limits in requests, also after a new start.

When the plan refuses a reply and that is the end of it, nothing was answered and nothing
was paid for. So it stays with the plan, as long as nobody has seen credits. Once the
model has begun after a refusal, or nobody knows what came of it, the cost is "unknown".

> [!NOTE]
> The message about credits was never seen. Its names are from the texts in the program:
> `rate_limit_event` with `isUsingOverage` or `overageInUse`. Until it was seen once,
> nobody knows whether Goober notices credits at all.

## What stays on the drive

Goober asks Claude Code to keep no transcript. What it stores itself is up to Claude
Code, and Anthropic's settings for your account apply.

What Goober writes itself:

- The conversation is in Goober's database, as with every other agent. The program gets
  it on its standard input and in no file.
- The agent's instructions are in a file that only the user can read, because the
  program takes them from nowhere else. It goes when the program says its first word, in
  any case at the end, and after a crash when the engine starts again.
- For each program that runs there is an empty file with its number and when it was
  started. After a crash the next engine ends it, if both are still true.

What the program prints about errors is thrown away unread.

When an agent uses a tool of Goober's, the program writes a log of its own, in
`~/Library/Caches/claude-cli-nodejs/<folder>/mcp-logs-goober/`. It has the name of each
tool and how long it took. In the trial it had no arguments and no results, except for
those that said of themselves that they were an error. None of Goober's does.

## What can go wrong

Every reason has a code, and [PROTOCOL.md](PROTOCOL.md#questions) lists them. These
need some more words:

- **`plan_pays_by_key`.** Something that Goober can't see makes the program use a key, for
  example a helper for keys in the user's own settings. Nothing was sent.
- **`plan_paid_by_key`.** The program said so only once it had the conversation. "This
  reply may have been paid with an API key": the cost of the reply is unknown, and its
  text isn't kept.
- **`plan_tool_not_original`.** The program is a script, or was changed. Some people
  start Claude Code by a script of their own. Such a script often sets a key, so Goober
  doesn't take it.
- **`plan_tool_not_allowed`.** An organization can give the program servers of its own,
  and then the program refuses `--strict-mcp-config`. Goober knows it by the file
  `/Library/Application Support/ClaudeCode/managed-mcp.json`, which it doesn't read.

## What has to be seen once

The tests use a small script in place of the program and contact nobody. These things
only the real one can show. They belong to the oldest version above, and to be seen
again when that changes.

This starts the real program and asks it for three replies, which the plan pays for:

```sh
GOOBER_LIVE_CLAUDE_PLAN=1 cargo test -p goober-engine --test claude_plan_live \
  -- --ignored --nocapture live_claude_plan
```

It checks:

- all arguments are accepted together, `--setting-sources ""` above all;
- text arrives in pieces, with numbers of tokens;
- the first message comes, and says what it should. The test prints whether it comes
  before the conversation is sent. Version 2.1.358 never did that when it was tried
  without a network. If it doesn't here either, `head_start` in `claude_plan.rs` can be
  zero, which saves a second for each reply without tools. One with tools doesn't wait;
- a file that is named with `@` in a message and in the instructions is not known to the
  model;
- nothing of the program is left after Stop and at the end.

By hand, with a word that is nowhere else:

- [ ] In the user's own settings for the program: a hook, a plugin, a server and a
      `CLAUDE.md`, each with the word. No hook runs, and the model doesn't know the word.
- [ ] A helper for keys (`apiKeyHelper`) in the same settings. What does `claude auth
      status` say, and does the user know what to do after reading Goober's sentence?
- [ ] The names of the files below the program's own folder that have the word after one
      reply. They belong in this file.
- [ ] A program that was installed with npm, and one with Homebrew.
- [ ] The message about usage credits, on a plan that is used up. When does it come, and
      does it name the time for the hours, for the week or both? Does an ordinary reply
      say that credits don't pay (`isUsingOverage` is `false`)? Without that word a yes
      and the question stay until their time is over.
- [ ] A minute after Stop, no process of the program is left.
- [ ] The engine is killed right when a reply starts. The note about the program is
      written just after its start, so one that has none is not ended by the next engine.
- [ ] The program is killed by itself, while something that it has started goes on. The
      note is about the program alone, so the next engine leaves the rest running.
- [ ] A hook of an organization. Goober ends a reply when a hook tells of itself, and it
      isn't known whether one does without being asked. Does `--include-hook-events` make
      it, and does the program take that argument with all others?
- [ ] A reply while the connection is bad. The program can try again by itself, and then
      Goober counts one request where the plan counts more.

These were seen with version 2.1.358, and a stand-in for the model's company on the same
Mac. Try them again with a new version:

- [x] U+2028, U+2029 and U+0085 in the conversation, around something that would be a
      message of its own. The program reads one message.
- [x] An answer with `max_tokens`. The program makes a second request 2 to 8 ms later.
- [x] One message of 3.5 MB. It is sent as it is and nothing else is asked for, with
      `DISABLE_AUTO_COMPACT` and without. Without it the program begins to shorten a
      conversation once that has more than one answer in it.
