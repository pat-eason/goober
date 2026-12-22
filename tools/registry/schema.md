# Fields of an entry

```toml
[[entry]]
method = "project.move"
class = 2
group = "tidy"
exposure = { assistant = true, mcp_look = false, mcp_change = true }
does = "Moves this project to another channel."
does_not = "Moves no folder and changes no session that exists."
```

The files use a small part of TOML: comments, `[[entry]]`, and one `key = value` on
a line, with texts in double quotes and without escapes. Anything else fails.

| Field | For | Meaning |
|---|---|---|
| `method` | all | A method that `goober-engine --print-protocol` lists |
| `class` | all | 1, 2 or 3 |
| `group` | all | See below |
| `exposure` | all | Who gets it. All three are written out, so nobody gets something because a line was forgotten |
| `does` | all | What it does, in at most 140 characters. People read it on a card, and a model in the list of tools |
| `reads` | class 1 | `true` if it changes nothing |
| `undo` | class 1 | The method that takes it back, of class 1 itself. It can be the same one, called with what was there before. Class 1 has either `reads` or `undo` |
| `per_setting` | class 1, `settings.*` | `true` if the engine's list of settings decides for each setting. It can only be stricter than the class: some settings take a card, and some are for the user only |
| `does_not` | all that changes something, but class 3 | What does not happen, for the card. At most 140 characters |
| `screen`, `field` | class 3 | The place to go. For a setting the `field` is its key |
| `screen`, `field` | class 2, if it needs it | The card opens this place filled in, and the click there is the yes |
| `reason` | class 3 | See below |
| `withheld` | where the assistant or an outside tool gets less than it could | Why. At most 240 characters |
| `note` | any | What whoever builds the tool has to know, such as what to leave out of an answer. At most 240 characters. Not shown to people |

A card also shows who asks, where the request came from, and the names and amounts
it is about. The engine adds these to every card from what it knows itself. So an
entry has no field for them, and none can leave them out. No text has a
placeholder.

Class 1 has a `does_not` too, because it can become a card: for an outside tool it
always is one, and the user can ask for one from the assistant.

## Exposure

| Name | Who |
|---|---|
| `assistant` | The assistant in Goober |
| `mcp_look` | An outside tool that may look things up |
| `mcp_change` | An outside tool that may also ask for changes |

- `mcp_look` is only for reading. What it has, `mcp_change` has too, and the
  assistant has what any of them has.
- For class 3 it means that the tool may say where to go. It never gets the answer.
- No entry has to say what holds for all of them. [docs/TOOLS.md](../../docs/TOOLS.md#outside-tools)
  has the list.

## Groups

| Group | What is in it |
|---|---|
| `find` | Looking something up |
| `chat` | Messages, replies and threads |
| `make` | New channels, projects, sessions and agents |
| `tidy` | Names, looks, the archive, moving, and the Trash |
| `plan` | Tasks and decisions |
| `build` | Workspaces, terminals and builds |
| `review` | What comes out of a build or a thread |
| `settings` | How Goober is set, and how agents are |
| `go` | Class 3, and nothing else |

## Reasons for class 3

| Reason | In words |
|---|---|
| `secret` | Only you handle your keys |
| `spend_lever` | Only you decide how much may be spent |
| `self_escalation` | No tool decides what tools may do, or which questions you are asked |
| `approval_itself` | No tool says yes to its own card |
| `permission_dialog` | Only you answer what a coding tool asks |
| `irreversible_bulk` | There is no way back from this |
| `native_dialog` | You choose the folder in the dialog of your Mac |

## What only the app uses

```toml
[[app]]
method = "terminal.resize"
why = "It tells a program how large its window is, which only the window knows."
```

Some methods are of use only to a screen and do nothing for a person by themselves,
so there is nothing to offer. They have an `[[app]]` with a `method` and `why`, and
nothing else. Which ones is a fixed list, `ONLY_THE_APP` in
`scripts/lib/tool-registry.ts`, so that no feature is hidden here. What people use
gets an entry, even when no tool may have it.

## The backlog

`BACKLOG.toml` has `[[open]]` with a `method` and `why`, and nothing else.

## What else the check looks for

- A method has no entry, has two, or does not exist.
- A method that only the app uses has an entry, or another one is passed off as one.
- Keys, limits, prices, typing, sites, MCP, the assistant's own rules, or anything
  that purges or forgets is in another class than 3.
- A line has a path on somebody's Mac, something like a key, or a sign that is not
  plain ASCII.
- A text is no whole sentence, has a dash, British spelling, signs of code or the
  name of a coding tool: it has to be right for each of them.
- The folder has another file in it, a link or a program.
- Other code than `crates/goober-tools` reads the registry.
