# Naming

"Goober" is a working title. No trademark search has been done, so check before
relying on it, and expect it may change before a public release.

## Rules

- Goober may say that it runs Claude Code, in documentation and in text that
  describes what a session does.
- "Claude Code" must not appear in Goober's own product name, app id, window
  title, package names, or the names of its features and constants, and
  Goober's look must not imitate it. Refer to the tool generically, for example
  as a coding session or coding CLI, in names.
- The same applies to other vendors' product names.
- "Codex" may be used where Goober describes: in documentation, in text about a
  session that runs it, and in the code that starts it. It must not be in
  Goober's product name, app id, window title, package names, or the names of its
  features. No logo or brand look of its maker is used either. Whether the maker
  has rules of its own for apps that name it has not been checked. Do that before
  a public release.
- A sentence in the app never has the name of a coding tool written out. It
  takes the name from the run or the setting that it is about, through
  `app/src/renderer/tools/names.ts`. `names.test.ts` beside it fails when it finds
  one in a sentence of the app or the engine, and `scripts/check-tool-registry.sh`
  when one is in the tool registry.
- "LiteLLM" may name the place in the settings where a user sets up their own
  proxy, and the provider in the code that talks to it. It must not be in Goober's
  product name, app id, window title or package names.

`scripts/check-naming.sh` enforces the code side of this rule and runs as part
of `pnpm check`.
