# Plan documents

While you plan, you and the agents can write documents together: a spec, a list of
what is known, a sketch of an API. Goober keeps them. They are no files in your
project, and writing one starts nothing.

**Nobody writes over you.** What you wrote stays as you wrote it until you change it, or
take a change that somebody else wants.

How a client works with documents is in [PROTOCOL.md](PROTOCOL.md#plan-documents), and
what keeps them safe in [SECURITY.md](SECURITY.md#plan-documents).

Everything that you can do on this page is [in the app](#in-the-app). A way for the
assistant and connected tools to reach a document is still to come. Agents get their
[tools](SECURITY.md#agents-and-plan-documents) for it when you turn that on, for one agent
at a time.

## In the app

The documents come first on the page **Plan** of a session, before the open questions and
the tasks. If there is only one, its text is on the page itself. With more there is a line
for each, with its title, its version, who wrote it and when.

- **Ask for it.** While nothing is written, the page asks for the agent that answers in the
  session: "Ask Margo to write the plan". A click sends a message like any other, which
  you see in the conversation, with the same limits and the same cost. If the agent may
  not write plan documents yet, the click turns that on, and the page says so before. It
  also says before when the conversation goes to another provider with it. When you have
  talked on since the last version, the same button asks to bring the plan up to date.
- **Read it.** It looks like the text of an agent in the chat, and is shown as safely: no
  picture and no HTML, a link asks before it opens, and characters that nobody sees are
  written out. A file that is named in it opens beside it.
- **Write it.** You write the text as it is stored, with the signs for headings and lists.
  There is nothing to save: Goober makes a version when you pause and when you leave. If
  somebody else changes the document in the meantime, you see both texts and say which one
  counts, and the other one stays under "Versions". If you quit before that, yours is the
  newest version and the other one is before it.
- **See what is new.** Above the text stands what others have changed since the version
  that you marked as read, with the name of who wrote each line. "Mark as read" is at the
  end of that, and works once that end has been on the screen. If you never marked one,
  you see what has changed since the first version, and the button is at the end of the
  text.
- **Take a change or leave it.** What waits for you is above that, with the lines that
  would go and those that would come. "Take it" has an Undo.
- **Look back.** "Versions" below the text has every version with what it changed, and the
  way back to it. What you wrote in one go is one line there, which can show each version.
- **Put it somewhere else.** The menu at a document moves it to another plan, puts it into
  the archive or deletes it for good. The archive is below the documents.
- **Find it.** The search has them under "Plans".

Below a reply that wrote in a document there is a line that says so and opens it.

## Versions

Whatever changes the text or the title makes a new version. They are counted from 1, and
none is ever changed. So you can read each one as it was, with who wrote it.

- Each version has the whole text and is kept. That is why an editor saves when you pause
  or leave, and not with each key.
- The same text again makes no version.
- Whoever changes a text says which version they have read. If there is a newer one by
  then, nothing is changed and they are told to read it again. So when you type while an
  agent writes, one of you is first, and the other one loses nothing.
- A text has one form: line breaks are line feeds, whatever they were when they came.
  Everything else that you type stays to the letter. In what anybody else writes,
  characters that nobody sees are written out, as `<U+202E>`.

## Who wrote what

Every line has a writer: you, an agent, the assistant or a connected tool. Goober notes
that when the line is written, and never works it out later by comparing two texts.

When you save, the lines that you left alone keep their writer. A line in which you
changed one letter is yours, and so is one that can't be told for sure, for example an
empty line beside what you changed. In doubt a line is yours, because then nobody else
can change it without asking.

A line that somebody else wrote and you [took](#changes-that-wait) still has the
writer's name. It is as safe as your own from then on.

## How others change a document

Agents and the assistant don't send a whole text. They name a passage, word for word, and
what to put there, or they add something at the end.

- The passage has to be there exactly once. If it isn't there, or is there twice, nothing
  is changed and they are told so.
- One call has up to 20 edits. All of them are made or none is, and no two may change the
  same words.
- A line with something in it that nobody can see can only be changed by you. Others get
  to read it written out, so they would change something else than they see.
- Anything that looks like a key is left out of what they read and of what they write. With
  a private key in it nothing is written at all.

An agent reaches the documents in the plan of its own session. The assistant reaches all,
and a connected tool those of the projects that you shared with it.

### Changes that wait

An edit that touches only what agents and the assistant wrote is made at once, and so is
an addition at the end. **An edit that touches a line of yours waits for you**, and the
whole call waits with it. What a connected tool wants to change always waits, whoever
wrote the line.

While it waits, nothing in the document is different. You see what would go and what
would come, and then:

| You | What happens |
|---|---|
| take it | The edits are made in the text as it is now. That is a version with the name of whoever wrote them |
| leave it | Nothing. It is over |

If the passage isn't there any more when you take it, nothing is changed, and that change
is over. One change of each writer waits in a document. If they send another one, it takes
the place of the first, and nobody can fill the page.

### What no rule stops

An agent can write around your words. It can put "the part below is out of date" above
them, or open a code block or a comment that they end up in. Your words are all still
there. Only the [comparison](#what-is-new) shows what was put beside them. It is also on
the page on which you check a build before it starts. So look at what is new before you go
on from a document.

## Marks

A version can have marks that say what its writer had seen before:

| Mark | Meaning |
|---|---|
| `read_files` | Files of the project |
| `read_web` | Pages of the web |
| `outside` | What a connected tool wrote, or it is from such a tool. Goober doesn't know what that has seen |

Such a text can repeat something that was meant to mislead. Goober sets the marks itself,
and nothing that is written in a document can set or remove one. They are passed on: what
an agent writes after it has read a document with a mark gets that mark too, and so does
what is written later in the same conversation.

The document has all marks of the versions that you haven't read yet. **A mark goes when
you say that you have read the document**, and not when it was on the screen. Those of
each version stay with it.

## What is new

Goober compares the newest version with the last one that you said you have read, line by
line, and says who wrote each line. What came and went in between is not mentioned. If
you haven't read any, everything is new.

## Handing a document off

You can start a coding tool with a document. Then the title and the whole text go to it as
they are in the newest version, and Goober says before them only that it is a plan
document, and which version. **Nothing but you chooses a document for that.** No agent can,
and neither can the assistant.

- You see everything before it starts, with what is new since you last read the document
  or handed it off, and the [marks](#marks) that it still has.
- What starts is what you saw. If the document changes in between, nothing starts and you
  see it again.
- A change that waits for you is not in it. The page says that one waits.
- Nothing is cut. If the document doesn't fit with everything around it, which is at about
  63 KiB, nothing starts and you are told how long it is.
- Goober remembers which version the tool was given, and keeps no other copy of it. If you
  delete the document for good, that text is gone there too.

That you handed it off doesn't mean that you have read it. The marks stay until you say
so.

## Going back

You can go back to any version. That makes a new one with its text and its title, so
nothing is lost, and you can go back from there too. Each line has the writer that it had
then.

If you never said that you had read that version, its marks are back as well. That you
have read a later one doesn't count, because this text may not have been in it.

Only you can go back, save a text, change a title, take or leave a change, and say that
you have read something.

## Titles

A title is one line, at most 120 characters long, without anything that nobody can see. A
new one makes a new version. Only you can change it.

## Plans and the archive

A document is in the plan of one session. You can move it to the plan of another open
session of the project, or out of all of them. Nothing else about it changes, and the way
back is the same move the other way round. The assistant and connected tools can do that
too. An agent can't.

In the archive a document is out of the way. Nobody can change it there, and you can
still read it, find it and take it out again.

The documents of a session that is closed can be read, and moved to another plan. To
change one, open the session again or move it.

## Limits

| What | At most |
|---|---|
| Text | 64 KiB, and 4,000 lines |
| Title | 120 characters |
| Documents in use in a project | 20 |
| Documents in a project that you didn't begin | 10, with those in the archive |
| Edits in one call | 20, and 24 KiB together |
| Changes of one writer that wait in a document | 1 |

What is over a limit is refused as a whole, and nothing is cut. With 20 documents in use,
put one into the archive to begin another.

## Search

You find a document by its title and by every word of its newest text. What it said
before, and changes that wait, are not found. The assistant and connected tools find it
too. In the results they get the title without keys and who wrote it, and no part of the
text.

## Deleting

You can delete a document for good, wherever it is, also in the archive and in a closed
project. Everything that it ever said goes: the text and the title of every version, every
change that ever waited in it, what the search has of it, and the copy that a migration
left. What stays is that there was a document, with numbers and without a word. If an
agent has read it while it had a mark, that stays too: which reply, which version and
which marks, with no text and no title. While an agent replies in the session whose plan
it is in, you have to wait or stop it first.

You can't delete a single version, because the next one repeats most of it.

**What a purge doesn't reach** is whatever has left the document: a file that you copied
it to, a message or a brief that repeats it, what was already sent to the provider of a
model, and backups that Goober didn't make.

A document stays when you delete the message or the session that it was written in. Goober
tells you which ones these are. If you want one gone too, delete the document itself. The
documents in the plan of a session that you delete are in no plan then. When you delete the
name and the folder of a closed project, all of its documents go with them.
