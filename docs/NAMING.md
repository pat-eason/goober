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
- "LiteLLM" may name the place in the settings where a user sets up their own
  proxy, and the provider in the code that talks to it. It must not be in Goober's
  product name, app id, window title or package names.

`scripts/check-naming.sh` enforces the code side of this rule and runs as part
of `pnpm check`.
