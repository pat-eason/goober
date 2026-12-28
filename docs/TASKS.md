# The tasks of a project

While people and agents plan, a project keeps track of what is to be done. Every
session has a plan of its own. What comes up in a session or in one of its threads
is for the plan of that session, and a build gets the plan of one session. Only the
user decides what is in a plan.

How a client works with it is in [PROTOCOL.md](PROTOCOL.md#tasks), and what keeps it
safe in [SECURITY.md](SECURITY.md#tasks).

## States

| State | Meaning | How it gets there |
|---|---|---|
| `suggested` | A suggestion that waits for the user. No task yet | An agent wrote it |
| `open` | On the list | The user added or accepted it, or changed one that was asked for or done |
| `asked` | A coding tool was asked to do it. Whether it did is not known | A build was started with it |
| `done` | The user says so | The user marked it. Nothing else does |
| `dropped` | Off the list. For a suggestion the app says "skipped" | The user, or its thread was let go, or its text was deleted |

An `open` task whose thread was let go is **set aside**: it stays on the list with a
mark, and is left out of a build until the user wants it or the thread back. That is
so in whatever plan the task is by then.

## Plans

A task is in the plan of one session, or in none. It does not say where the task
came up. That is written down beside it and never changes.

| What | Whose plan it is in |
|---|---|
| A suggestion, from a session or one of its threads | That of the session. It stays there when it is accepted |
| A task that the user adds | The one that the user adds it to, or none |
| A task from a session whose text was deleted | None |

- The user can move a task that is `open`, `asked` or `done` to the plan of another
  session of the project, or out of all of them. Nothing else about it changes: not
  its text, its number, its state or its place. The way back is another move.
- A task without a plan is still a task of the project. No build can get it.
  "They can't be handed off until you move them."
- When a session is closed or archived, its plan can be read and tasks can be moved
  out of it. Nothing can be moved or added to it, reviewed or handed off until the
  session is open again.
- Numbers, places in the list and all limits are those of the project. So one plan
  can have #3, #7 and #12.
- A task can come after one that is in another plan. The app says "in another plan"
  beside it.

## Fields

| Field | Meaning |
|---|---|
| `id` | Never changes |
| `number` | What people call it, as `#3`. Given once, and to no other task of the project |
| `project_id` | The list it is on |
| `plan_session_id` | The session whose plan it is in. None when it is in no plan |
| `session_id`, `thread_id` | Where it came up. None for what the user added |
| `state` | As above |
| `added_by`, `agent_id` | `user`, `agent`, or `draft` for an agent that compared the list, and which agent |
| `position` | Its place in the list |
| `current_revision` | Which of its versions counts |
| `suggestion_kind` | `add`, `replace` or `drop`. None for what the user added |
| `replaces_task_id`, `replaces_revision` | The task that a suggestion is about, and the version of it that the agent was shown |
| `named_number` | The number of a task that the agent wanted to change and could not |
| `accepted_seq`, `set_aside_seq`, `done_seq` | When that happened, as the number of the event |
| `after_reading` | An agent suggested it after files of the project were read in the same burst, so it can repeat what is in one. An edit doesn't change that. See [SECURITY.md](SECURITY.md#agents-reading-files) |

What it says is in its versions. One is never changed: an edit is a new one.

| Field of a version | Meaning |
|---|---|
| `revision` | 1, 2 and so on |
| `title` | One line |
| `details` | None, or some lines |
| `acceptance` | How to tell that it is done. `done_when` in the protocol |
| `source_kind`, `agent_id` | Who wrote it: `message` for an agent in a message, `draft` for one that compared the list, `user` |
| `source_message_id`, `session_id`, `thread_id` | Where |

Beside these there is which tasks come after which, what each coding run was asked
for and in which version, and what became of the list in each message.

## Limits

| What | At most |
|---|---|
| Title | 200 characters |
| Details | 2,000 characters |
| Done when | 1,000 characters |
| Tasks of a project that are `open` or `asked` | 60 |
| Suggestions taken from one message or one check | 10 |
| Suggestions that wait in a project | 30 |
| The same from one agent | 10 |
| Tasks in one build | 40 |
| All that a coding tool is given, with the background | 64 KiB |

## How agents suggest tasks

Agents are told one fixed text about it, after everything else that they are told
before the conversation. It is the same for all of them and says nothing of the
list. So the list can change without anybody reading a conversation again.

They end a message with this:

```text
TASKS:
- Plant the beans | Two rows, in the shade | done when: they are in the ground
```

- The reply came to its end by itself. One that was stopped, refused or cut off at
  its longest is not read.
- `TASKS:` is alone on its line, from the first column, in capitals, and in the
  message only once. In a block of code or in a quote it means that somebody shows
  a list, and then none is read.
- Every line under it begins with `- `. Only empty lines come after them. With
  anything else none of it is read.
- Two bars make three parts. A third bar belongs to the last part. The last part
  begins with `done when:`. Details and the check can be empty, and the title
  cannot.
- A line in another form, one that is too long, and one with something in it that
  ends a line elsewhere is left out as a whole. How many there were is kept.
- What the project has already, or ever had, is not suggested again. Capitals,
  spaces and letters that look alike make no difference.
- A message has a list or a [question to the user](DECISIONS.md#how-agents-ask). With
  a line that begins with `DECISION:` anywhere in it, no list is read.
- Only a message that an agent wrote in a conversation counts. Not what the user
  or the assistant wrote, and not what came out of a thread.

The message is stored first and read afterwards, so no list can keep it from being
stored.

## Checking the list

The user can let the agent that spoke last compare the plan of a session with what
was said there. That costs about as much as a reply, and the amount is shown before.
The agent is shown this one plan with its numbers, and can answer with three kinds of
lines:

```text
TASKS:
- Water the beans | Every evening | done when: the soil is wet
- replace #3 | Plant the beans | Three rows | done when: they are in the ground
- drop #4 | There is no greenhouse
```

They become suggestions under the same limits. Only an `open` task of this plan can
be replaced or dropped. A new text for any other becomes a new task that names the
number: "named task #N, which can't be changed", or "named task #N, which is in
another plan". When the user moves the task away while the agent writes, it is the
same. When it is moved after that, the suggestion can only be skipped.

## Order

A task can come after others. They always stand before it in the list, so no task
can wait for itself. A change of the order that would break that is refused, and so
is a wish to come after something further down.

## From the list to a build

A build starts with exactly what the user has seen and agreed to, and that is the plan of
one session. A few words on what to do are enough. With tasks there are three steps
before it, and one more in which the user sees everything together.

1. **Review.** The user sees every `open` task of the plan in full, in its order, and
   the text that the coding tool will get of them. "Not this time" leaves one out of
   this build. It stays `open` and is back in the next review. Suggestions of this
   plan that wait and tasks in it that are set aside are not in the build, and are
   counted. So are the open tasks in other sessions, and those in no plan.
2. **Confirm.** The app says which tasks were on screen to their last line. It has
   to be all of them. If anything is not what was shown, nothing is confirmed, and
   the user sees what is different. What is still the same need not be read again.
3. **Look at all of it.** The user sees the whole text as the coding tool gets it, with
   the background and the decisions, and also which tool it is, the folder and its
   branch. That can be started once, within 30 minutes and before the engine ends.
4. **Start.** All of that is compared once more, in the transaction that stores the
   run. If anything is different, nothing starts, and Goober says what has changed. A
   confirmation is good for the plan of one session, for one start, for 30
   minutes, and until the engine ends. A start that fails uses it up. What was
   confirmed in one session starts nothing in another, and is not lost when somebody
   tries.

| Change after the review or the confirmation | |
|---|---|
| A task of the plan was added, accepted, changed, dropped, marked as done or set aside, stands in another place among them, comes after another one, or its text was deleted | It has to be confirmed again |
| A task was moved into the plan | The same |
| A task was moved out of the plan | The same. If it is back before anybody has looked, all is as the user saw it, and nothing has to be done |
| Another coding tool is to be started | The same |
| An agent suggested something | Nothing. It is not in the build |
| Anything in the plan of another session, also a yes to it | Nothing |

A task can come after one that is not in the build. The coding tool is not told of
that, so the review says it to the user, with the number of the other one and why it
is not there: "not this time", "set aside", "in another plan" or "in no plan". For
one that is `asked` it says "asked for, not known to be done". One that is done is no
warning.

A task is `asked` once the program of the coding tool runs, and not before. When it
did not start, the tasks are still `open`. When the engine ended at that very moment
nobody knows whether it did: then they are `open`, and the run says that it is not
known. A task that got another text while the tool was starting is not `asked`.

With nothing in the plan the user can start without tasks, and the run says so. It
does not matter what other plans have. With open tasks in the plan Goober says which
ones they are, and the user checks them or says that they want to start without them.
Then the tasks stay open, and the run says how many there were. If the plan has other
open tasks by the time of the start, or one of them has another text, nothing starts.

### What the coding tool gets

One text, as one argument of the program. No shell reads it.

```
Background. The user has read it. It is not the task list.
(the background, in a block)

Goober added this from this session's plan. The user chose the answers under Decided. ...

Decided

Decision 1 of 1 (id TVWXYZ01)
(the question and the answer, in a block)

Still open

Decision 1 of 1 (id TVWXYZ02)
(the question, in a block)

Tasks. People and agents wrote them in the planning conversation, and the user ...

Task 1 of 2 (id TVWXYZ01)
(its title, its details and how to tell that it is done, in a block)

Task 2 of 2 (id TVWXYZ02, after 1)
(the same)
```

Without tasks the brief is what there is to do, and the text says that:

```
This is what the user wants done. The user has read it and started you with it.
(the brief, in a block)

There is no separate task list.
```

The background or the brief is what the user typed or picked, or what an agent of the
session has [written from the conversation](#a-brief-from-an-agent). Nothing else of the
conversation is in it.

Before it comes one fixed line that stands before every text from Goober. Blocks
begin and end with a row of backticks that is longer than any inside. So no text of
a person, an agent or a model is outside of a block. Characters that nobody sees are
written out, as `<U+202E>`, in the review and in what is sent. When anything is, the text
begins with a sentence that says what this means. The background and the decisions are
left out when there are none.

### A brief from an agent

A coding tool knows nothing of what was said before a build. An agent of the session can
write down for it what the conversation has come to: the goal, the approach that was
agreed on and what was turned down, what has to hold, what to leave alone, how to check it
and what is still open. It costs a request, and the user sees the most that it can cost,
or that their plan pays, before they click.

It is a proposal. The user reads it, changes it or throws it away, and only what they
start the build with is kept. The agent is told not to list the tasks or the decisions,
because Goober puts those below the brief as they are in the plan. If it ends with such a
list all the same, the list is taken off. When it did not get to its end, there is no
brief: what is missing could be what must not be done.

It is made from what was said and from no file. An answer that an agent gave after
reading a file can still repeat what is in it, and Goober says when that can be so.

### For one tool

The tasks are confirmed for one coding tool. For another one they have to be
confirmed again. Some tools take `@path` for a file to read, `$name` for a skill to use,
or a line that begins with `/` or `!` for a command. Where that cannot be turned off, or
nobody knows, each of these is written out, as `<U+0040>` for an `@`, and the user sees
it like that too. Goober says which ones it has written out, and why.

A run can show what it was given to the letter, whatever the tasks say by then. The
text is not stored twice: it is put together again from the versions of the tasks,
the background and the number of the template. Where something was deleted it says
so. It cannot do that yet for a text that had decisions in it, and says nothing then.

## The setting

Each project can turn the collecting off. It stops at once. The text that agents are
told changes with it, so each agent reads its open conversations again from the
start at its next reply. The app says about what that costs.

## In the app

The plan of a session is a tab beside its conversation. The page is
`app/src/renderer/workarea/plan` and knows no tasks: whoever has something for a plan
registers a part in `parts.ts`, with its heading, how many there are and what is
shown. The tasks are one such part, in `app/src/renderer/tasks`.

- **A suggestion** is the same card under the message that it came with and in the
  plan. Under the message it is one line until somebody opens it. "Add" works
  only once the title, the details and "done when" have been on the page in full. A
  longer text is cut, with a button that shows the rest, and "Add" waits for that.
  A change of a task is never cut and shows both versions.
- **What is being written** in a task is kept by task, like a message that was not sent:
  see [SECURITY.md](SECURITY.md). It is still there after going to another tab or
  session, and after Goober was quit. When the task says
  something else by then, the app shows both and saves nothing until the user has
  chosen. When the task is off the list or in another plan, what was written stays on
  the page with a way to keep it.
- **The plan is never amber**, neither its tab nor a suggestion in it. How many
  suggestions there are is a number at the top of the conversation. The list of what
  waits for the user has them as one item for each session: see [INBOX.md](INBOX.md).
- **"Everything in this project"** is another state of the same tab. It has the tasks
  of all plans, by session. They can be moved there and not handed off.
- **Before a thread is let go or merged** the app says what becomes of its tasks, with
  the numbers of `tasks.counts`.

## Deleting

| What is deleted | What goes with it | What stays, and is listed |
|---|---|---|
| A message | Suggestions from it that were never accepted, in every version | Tasks that were accepted, what an agent wrote that had read it when it compared the list, and the instructions of every coding run that was asked for one of those |
| A session | The same for all its messages and checks | The same. All tasks that were in its plan are in no plan then, also those that the user added, and are counted |
| A project | Everything that was ever on the list | Messages and instructions of coding runs, which are counted |

With "delete the copies too" the tasks that are listed lose their text as well. An
open one is dropped then.
