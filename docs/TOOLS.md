# What tools may do

The assistant in Goober, and tools connected over MCP, are meant to work with every
part of Goober that you can work with yourself. Neither is there yet. What each may
do is decided already, for every method of the engine, in
[tools/registry](../tools/registry/README.md).

## Three answers

**1. It does it.** Reading, and small things that cost nothing, send nothing and can
be taken back in Goober: a name, a color, how Goober looks.

**2. It prepares it and you click.** Whatever spends money, sends text to an agent,
starts or ends a program, changes files or folders, or is your decision. You get a
card that says what happens and what does not. Nothing happens without your click on
that card, and no setting changes that. For some, such as tasks, the card opens the
real screen, and the click there counts.

What is neither reading nor small enough to take back is here too, also when it costs
nothing. Closing a session and putting a thread aside are examples.

**3. It takes you there.** You do this one yourself. The tool can open the right
place and say why:

- your keys, also whether there is one
- how much may be spent: limits, prices, and the question whether to go on
- what the assistant and other tools may do, and which links open without a question
- a yes to a tool's own card
- what a coding tool asks for permission, and so all typing into a terminal
- a folder that you choose in the dialog of your Mac
- everything that is deleted for good, even a single message

Each method has one answer. The settings are the one case with a second list: the
engine knows for each setting whether the assistant may change it at once, with a
card, or not at all. That list can only be stricter. It is in
[PROTOCOL.md](PROTOCOL.md#every-setting).

A few methods have no answer, because there is nothing to offer: they only keep a
screen up to date, such as telling a program how large its window is. The registry
names each of them with the reason.

## Reading

Reading changes nothing, and still it is not harmless. What a tool reads goes to the
provider of its model, and can tell that model to do something. So the registry says
for each thing who may read it.

The assistant can read what you can see, except for keys and the amounts of your
limits. Files and the logs of setups are still open, because both can have keys in
them. Until that is decided it reads neither.

In a list, a session or a thread without a title has no name for a tool. You see how
you began it instead, and that is something you said, not a title. The engine gives
it to the app alone.

## Outside tools

An outside tool gets less, and what it does not get has a reason in the registry.

- It only gets what belongs to the projects that you shared with it.
- To look things up it gets names, titles, states, the list of tasks, the
  [plan documents](PLAN-DOCUMENTS.md) without what looks like a key, and the last
  messages cut short.
- It never reads files or their names, output of terminals, logs, keys or whether
  there are any, amounts of money, personas, what you say about yourself, or places
  on your Mac.
- It changes nothing at once. What the assistant may do in class 1 is a card for an
  outside tool.
- If you let it ask for changes, it can prepare most of what the assistant can in a
  project: a message, the end of a thread, a move to the Trash. The card says which
  tool asks. A security review still has to confirm these.
- It cannot prepare a new project, or anything that is for all of Goober: agents,
  what you say about yourself, repositories, keys, limits, and links.

## What holds this up

The registry is data, and nothing can be called through it. The engine decides again
on each call. `scripts/check-tool-registry.sh` fails when a method has no entry, and
when an entry would give a tool something that is always yours. A person has to look
at the rest: no check can tell whether a class is right.
