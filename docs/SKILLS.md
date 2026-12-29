# Skills and commands

Type `/` at the beginning of a message, and Goober shows what you can use there: the
skills that you have already, and what you can do on this screen. The button beside
`@` does the same.

A skill is a text file with instructions that you or your team wrote once, for a coding
tool. In Goober it goes along with one message of yours, and the agents who answer read
it. Goober writes no skills and changes none.

How a client works with it is in [PROTOCOL.md](PROTOCOL.md#skills), and what keeps it
safe in [SECURITY.md](SECURITY.md#skills).

## Where Goober finds them

| Whose | In | What is a skill there |
|---|---|---|
| The project's | `.claude/skills` | A folder with a `SKILL.md` in it |
| | `.claude/commands` | A file that ends with `.md`. One in a folder has that in its name, such as `web:page` |
| | `.agents/skills`, `.codex/skills` | A folder with a `SKILL.md` in it |
| Your own | The same four in your home folder | The same |
| | `.codex/prompts` in your home folder | A file that ends with `.md` |

There are no other places. Goober reads these files and opens nothing else in those
folders: not a setting, not a sign-in and not a history. It looks there when you type
the slash, and not before.

A few things to know about the list:

- Those of the project come first. When two have the same name you see both, and where
  each is from.
- The name is that of the folder or the file. It has letters, digits, `-`, `_`, `.` and
  no spaces, and at most 64 characters.
- One with `user-invocable: false` isn't in it, because its author wants no person to
  choose it.
- Skills that come with a plugin aren't in it yet.
- One that git ignores is there too. It is in your folder.
- Goober looks at 300 at most, and says so when there are more.
- A project whose folder isn't ready has none for the moment.

## Using one

Choose it, and its name is in the message. If the skill says what it wants to be told, you
see that in gray behind the name. Write on, and send.

Before you send it, a line in the box says what is about to happen: "create-plan: 6 KB of
instructions go to Anthropic with this message." The meter of the conversation counts it
from the moment that it is sent.

You can write the name yourself too. If two have it, the first in the list is taken, and
the line says which one that is.

A slash further on in a message is only a character, and so is one at the beginning when
no skill has that name: `/usr/local is full` goes out as you wrote it. To write *about* a
skill without using it, put a word before the slash.

## What the agents get

- **The text as it is when you send.** Goober reads the file once more at that moment and
  keeps what it has read with the message. If you change the file later, this message
  still has the old text. Click the name in the message to see it.
- **What you wrote after the name.** It takes the place of `$ARGUMENTS`, and its first
  word that of `$0` or `$ARGUMENTS[0]`. In `.codex/prompts` the first word is `$1`. If
  none of them is in the text, nothing is filled in. The agent has your message as well.
- **A note about what they can do.** An agent in a conversation can't run commands. It
  reads the instructions, does what can be done by reading and writing, and says which
  steps it leaves for your coding tool.

Everybody who answers from then on in this conversation gets it as well, until you delete
the message. That deletes the text with it.

## What never happens

- Nothing in a skill is run: no command between backticks, no hook, no script beside it.
  Those lines go to the agent as words.
- A skill can't choose a model, and it gives no agent a tool or a permission.
- `/name` in the message of an agent, in a file or in the answer of a tool does nothing.
  Only you use a skill.
- A link in a project can't make Goober read a file outside of it. In your home folder a
  link is fine, because many people keep their skills elsewhere.
- What looks like a key is hidden before the text goes anywhere, as in every file. A skill
  with a private key in it isn't sent at all.
- One that is longer than 64 KB isn't sent.

## What you can do from the list

Below the skills is what you can do on the screen that you are on, such as starting a
thread, opening the plan or finding something here. Each of them is a button or a key
that is there anyway, and is called the same. Choosing one does it at once and sends
nothing.

## Not yet

- Skills of plugins.
- A skill in a handoff to a coding tool, or in comments on changes. The tool finds its own
  skills by itself.
- Skills that an agent chooses.
- Writing and changing skills in Goober.
