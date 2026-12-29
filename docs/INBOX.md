# The decision inbox

The inbox is one list of everything that waits for you, in all of your projects. For
each item it shows what there is to decide, what waits because of it, and where to go.
A few questions can be answered right there.

How a client works with it is in [PROTOCOL.md](PROTOCOL.md#the-decision-inbox), and
what keeps it safe in [SECURITY.md](SECURITY.md#decision-inbox).

## What comes first

The order follows fixed rules. No AI model sorts the list or reads it, and nothing is
sent anywhere for it.

1. Group 1 comes first: work that was going on has stopped.
2. Group 2 is next: you can't plan or build somewhere until this is dealt with.
3. Group 3 is the rest, and it can wait: nothing has stopped because of it.

Within a group, what has waited the longest is on top.

<!-- order -->
| Group | What it says | What waits |
|---|---|---|
| 1 | A coding agent waits for your answer | It has stopped until you answer in its terminal. |
| 1 | Agents wait for your yes to go on | The agents have stopped until you answer. |
| 1 | Your limit for today stops the agents | The agents have stopped until you raise the limit or a new day begins. |
| 1 | Out of usage on your plan | The agents have stopped until the plan has usage again. |
| 1 | Agents can't go on without something from you | The agents have stopped until it is there. |
| 2 | The setup of a workspace failed | Terminals and coding agents wait until the setup works. |
| 2 | The folder of a workspace is gone | Nothing can run in it until the folder is back. |
| 2 | Your limit for today is reached | Agents reply again when you raise the limit or a new day begins. |
| 3 | A decision waits for you | It stays open until you choose. |
| 3 | Suggested tasks wait for you | They aren't in the plan until you accept them. |
| 3 | A coding agent stopped with an error | Nothing else waits for it. |
| 3 | A coding agent ended in the middle of its work | Nothing else waits for it. |
| 3 | A coding agent is finished | Nothing else waits for it. |
| 3 | A tool asks for something | It ends by itself when you don't answer. |
<!-- end of order -->

Each decision is an item of its own. A project has 30 of them open at most, and while
five wait no agent can add one. If you [open one again](DECISIONS.md#changing-your-mind)
it waits from then on, like a new one. When you close a session, what was asked in it
leaves the list until you open the session again. You can still find it in the plan of
that session.

Suggested tasks are one item for each session, however many there are. A coding
agent that stopped, ended or finished leaves the list when you open it. A thread that you
parked isn't in the inbox. It stays in the parking lot.

## What you can answer there

| Item | Answers |
|---|---|
| Agents wait for your yes to go on | **Go on** sends the one reply that waits, for up to the amount shown. If your plan pays, it lets the agents of this round send up to the number of requests shown. **Stop** ends the round |
| Your limit for today stops the agents | **Try again** asks once more, which helps after you raise the limit. **Stop** ends the round |
| Out of usage on your plan | **Try again** asks for the reply once more, which helps once your plan has usage again. Goober never uses a key or another plan instead. **Stop** ends the round |
| The setup of a workspace failed | **Run setup again** runs exactly the command that you see |
| A decision waits for you | **Choose answer 1**, **Choose answer 2** and so on. Goober tells the agents who talk there what you decided, and the one that asked goes on with it unless you untick that |

You can only choose an answer here when the question, every answer and the reason fit
into the item. **More ways to answer** leads to the message that asked, or to the plan if
no message did. There you can write an
[answer of your own](DECISIONS.md#an-answer-of-your-own) or drop the question. If you had written an answer before you opened the question again, it is
there with the others, as the fifth.

Where no agent is told, the item says so: nobody in a session has asked, or you let go of
the thread that did.

Everything else opens the place where you can see all of it:

- Goober never answers a coding agent for you. It waits in its terminal, and so does its
  question.
- Usage credits cost money, and nobody can say how much. So you say yes to them in the
  chat, where you see the session that your yes is for.
- Tasks, a handoff, a merge and moving something to the Trash each have a screen of
  their own.
- There is no button that answers several items at once.

An answer counts only for what you had in front of you. If the question, the answers,
the amount or the command has changed since then, nothing happens, and you see the new one. That also
holds when you have two windows open and answer in one of them.

## What stands beside a question

When agents wait for your yes, the item also shows what the other agents said last. It
follows a rule too: the last message of each of at most two other agents in the same
conversation, the newest first, and at most 280 characters of each. A mark shows that
one was cut. These are quotes. They aren't part of the question.

With a decision you see who asked it and who wrote each answer.

Some of what you read comes from an agent or a tool, such as the title of a suggested
task. Goober shows it as plain text and writes out characters that would be invisible,
like `<U+202E>`.

## The next one

Command and U takes you to the next thing that waits, from every screen and also while
you type in a terminal. **Next** at the top and the View menu do the same. It follows
the order of the list, and after the last one comes the first.

It leads to where you answer:

- a coding agent that waits: its terminal, with the keyboard in it. Nothing is typed there.
- agents that wait for your yes to go on: their chat.
- suggested tasks: the plan of their session.
- everything else: Home, with that item open.

**Back** at the top, or Command and [, takes you to where you were, with what you had
typed there still in place. If a window of the app asks you something, that comes
first, and Command and U says so.

## Marks in the sidebar

What waits in a tab has a mark on that tab and on the row of its session. What has no
such row, for example a setup that failed, is marked on the row of its project. A click
on that mark opens it on Home. Nothing is marked in both places.

The mark is amber when somebody waits for you. Nobody waits for you to look at
one that has ended or at suggested tasks, so their mark is an empty ring.

## Later

**Later** takes an item off the list for a while, for a week at most.

- It is always there under Later, and it doesn't count until it is back. No tab and no
  session says that it waits. In its chat or its terminal you can still answer it.
- It comes back at the time you chose. If your Mac was asleep then, it is back soon
  after it wakes up. Restarting Goober changes nothing about it.
- It comes back at once when there is something new, such as another question from the
  same coding agent, or a decision that you have edited or opened again.
- If the reason ends while it is put off, it is gone and doesn't come back.
- A coding agent that waits for an answer and suggested tasks can also wait until something
  about them changes. For everything else only you can change something, so you choose a
  time.
- A request from a tool can't be put off, because it ends by itself after a few minutes.

## After a restart

Goober makes the list again from what it has stored. It never stores what a
coding agent asked. So if one was waiting for an answer when Goober ended, the item
says: "The question was not kept. Open the terminal."

## News

News is what you may want to know and don't have to answer: a coding agent that
finished and that you have looked at, a thread that was merged, and a request that ended
unanswered.
It is kept apart from the list and never counted.

## Who can read the inbox

Goober's assistant, and outside tools that you have connected, can see which items there
are, in the words of the table above, with their times and how many there are. They
can't see a question, a command, the output of a setup, or the name of anything.
