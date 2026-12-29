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
  no spaces, and at most 64 characters. All of them have to be ones that you can see, so
  that two names that look the same are the same.
- One with `user-invocable: false` isn't in it, because its author wants no person to
  choose it.
- Skills that come with a plugin aren't in it yet.
- One that git ignores is there too. It is in your folder.
- Goober looks at 300 at most, and says so when there are more.
- A project whose folder isn't ready has none for the moment.

### When your skills are somewhere else

Many people keep their skills in a folder of their own, and have a link to it in the home
folder. That works for a single skill and for a whole place: `~/.claude/skills` can be a
link to `~/dotfiles/claude/skills`, or to `~/.agents/skills`.

A link can't lead to anything that belongs to the tools. If one leads to your home folder,
to `~/.claude`, `~/.codex` or `~/.agents`, or to something in those that isn't one of the
places above, Goober doesn't follow it. A single skill is then counted below the list as
one that can't be used, and a whole place has none.

In a project no link can lead out of the project's folder.

## Using one

Choose it, and its name is in the message. If the skill says what it wants to be told, you
see that in gray behind the name. Write on, and send.

Before you send it, a line in the box says what is about to happen: "create-plan from this
project: 6 KB of instructions go to Anthropic with this message."

- **Where it is from.** A skill of the project may have been written by somebody else, so
  the line always says when it is from there. For one of your own it says so when there is
  another one with that name.
- **How much is sent.** That is the text with what you wrote in it, so it can be more than
  the file. The size is in the line while you write.
- **Who gets it.**

Nothing goes along that this line hasn't told you. If you press Return before Goober has
found the skill, or if it has changed meanwhile, the message stays in the box, the line
says what there is now, and you press Return once more. The meter of the conversation
counts the skill from the moment that it is sent.

You can write the name yourself too. If two have it, the first in the list is taken, and
the line says which one that is. One that you chose from the list is never replaced by
another with the same name. If it isn't there any more, the box says so, and you click its
name to choose again.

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
- **What you wouldn't see in the file.** A character that no editor shows, or one that
  turns the order of the letters around, is written out as `<U+200B>`. So are those that
  an agent finds when it reads a file.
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
- No link makes Goober read a file outside of the project, or one that a tool keeps for
  itself in your home folder.
- What looks like a key is hidden before the text goes anywhere, as in every file. A skill
  with a private key in it isn't sent at all.
- One that is longer than 64 KB isn't sent, and neither is one that has more than 256 KB
  with what you wrote in it.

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
