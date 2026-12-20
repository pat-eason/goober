# The tool registry

The assistant, and tools connected over MCP, can work with every part of Goober.
This folder says what they may do with each method of the engine. Every method has
exactly one entry, or a line that says why only the app uses it.
[docs/TOOLS.md](../../docs/TOOLS.md) explains the three classes, and
[schema.md](schema.md) every field.

## When you add a method to the engine

1. Make `U<n>.toml` for your unit, if there is none yet. One unit writes one file,
   so no two units ever change the same one.
2. Write an entry for each new method. The class is a decision about security:
   take the stricter one when two would fit, and say in your report which ones you
   were not sure about.
3. Write what a card says as if you read it to somebody. Say what happens and what
   does not, in whole sentences, with American spelling.
4. Run `scripts/check-tool-registry.sh`. It is part of `pnpm gates` too.

When a method is gone or has another name, change its entry wherever it is. That is
the one reason to touch the file of another unit.

## The backlog

`BACKLOG.toml` has the methods whose answer is open, each with the reason. No tool
gets them. Nothing new goes in there: the check has the names of those that may be
open, in `STILL_OPEN` of `scripts/lib/tool-registry.ts`. When you decide one, move
it into the file of your unit and take its name out of that list. Both have to be
empty before tools are made from the registry.

## It is data

Nothing here runs and nothing can be called through it. An entry has no field for
code, the folder has no program in it, and only `crates/goober-tools`, which
describes tools to a model, may read it. The engine decides what a call may do and
looks at everything again, whatever an entry says.
