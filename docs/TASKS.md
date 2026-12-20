# The tasks of a project

While people and agents plan, a project keeps one list of what is to be done. All
its sessions and threads add to the same list. Only the user decides what is on it.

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
mark, and is left out of a build until the user wants it or the thread back.

## Fields

| Field | Meaning |
|---|---|
| `id` | Never changes |
| `number` | What people call it, as `#3`. Given once, and to no other task of the project |
| `project_id` | The list it is on |
| `session_id`, `thread_id` | Where it came up. None for what the user added |
| `state` | As above |
| `added_by`, `agent_id` | `user`, `agent`, or `draft` for an agent that compared the list, and which agent |
| `position` | Its place in the list |
| `current_revision` | Which of its versions counts |
| `suggestion_kind` | `add`, `replace` or `drop`. None for what the user added |
| `replaces_task_id`, `replaces_revision` | The task that a suggestion is about, and the version of it that the agent was shown |
| `named_number` | The number of a task that the agent wanted to change and could not |
| `accepted_seq`, `set_aside_seq`, `done_seq` | When that happened, as the number of the event |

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
- Only a message that an agent wrote in a conversation counts. Not what the user
  or the assistant wrote, and not what came out of a thread.

The message is stored first and read afterwards, so no list can keep it from being
stored.

## Checking the list

The user can let the agent that spoke last compare the list with a conversation.
That costs about as much as a reply, and the amount is shown before. The agent is
shown the list with its numbers, and can answer with three kinds of lines:

```text
TASKS:
- Water the beans | Every evening | done when: the soil is wet
- replace #3 | Plant the beans | Three rows | done when: they are in the ground
- drop #4 | There is no greenhouse
```

They become suggestions under the same limits. Only an `open` task can be replaced
or dropped. A new text for any other becomes a new task that names the number.

## Order

A task can come after others. They always stand before it in the list, so no task
can wait for itself. A change of the order that would break that is refused, and so
is a wish to come after something further down.

## The setting

Each project can turn the collecting off. It stops at once. The text that agents are
told changes with it, so each agent reads its open conversations again from the
start at its next reply. The app says about what that costs.

## Deleting

| What is deleted | What goes with it | What stays, and is listed |
|---|---|---|
| A message | Suggestions from it that were never accepted, in every version | Tasks that were accepted, what an agent wrote that had read it when it compared the list, and the instructions of every coding run that was asked for one of those |
| A session | The same for all its messages and checks | The same |
| A project | Everything that was ever on the list | Messages and instructions of coding runs, which are counted |

With "delete the copies too" the tasks that are listed lose their text as well. An
open one is dropped then.
