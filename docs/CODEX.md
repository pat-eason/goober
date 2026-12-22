# Codex

Goober can run OpenAI's Codex CLI as a coding tool, the same way it runs Claude
Code: your own installed `codex`, in a real terminal, signed in by you with Codex
itself. Goober adds one hook for that launch, so that it can say what the run is
doing. It reads, writes and trusts nothing in `~/.codex`.

This page says what Goober relies on, and where in Codex's source each fact is.
Every fact was read in the source of Codex 0.179.0, at the tag
[`rust-v0.179.0`](https://github.com/openai/codex/tree/rust-v0.179.0) (commit
`def35dcf1e9d26e96d542cbe87d9db15d088cb6b`). Nothing here was found by running
Codex: only `codex --version` and `codex --help` were run. A newer Codex can
behave in another way, so Goober asks for the version each time and keeps the
guards below even where 0.179.0 would not need them.

Links below start at `codex-rs/` unless they say otherwise.

## What Goober starts

A new run:

```
codex --no-daemon -c hooks={…} -- "<the fixed first line, then your text>"
```

A run that goes on with its conversation:

```
codex resume --no-daemon -c hooks={…} -- <session id> "<the fixed first line, then your text>"
```

Without text, the last element is left out, and a new run has no `--` either.
That is the whole list. Goober passes no other option: none about approvals,
the sandbox, a profile, features, extra folders, a local model, the cloud or a
remote server, and it never starts `codex exec`, `review`, `app-server` or
`remote-control`. If `codex --help` does not list `--no-daemon`, or does not take
a prompt as `codex [OPTIONS] [PROMPT]`, Goober starts nothing and says
`codex_version_unsupported`. A Codex older than 0.179.0 is refused with
`coding_tool_too_old`.

The `-c` value holds exactly one handler for each of six events and nothing else:

```
hooks={SessionStart=[{hooks=[{type="command",command="'<app>/goober-hook' --tool codex SessionStart",timeout=2}]}], …}
```

The events are `SessionStart`, `UserPromptSubmit`, `PermissionRequest`,
`PostToolUse` (with `async=true`), `Stop` and `Interrupt`.

## The facts

### 1. The shared background server, and `--no-daemon`

- Codex 0.179.0 starts a shared background server by itself: the feature
  `daemon_auto_start` is stable and on by default
  ([features/src/lib.rs#L1280](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/features/src/lib.rs#L1280)).
  The terminal then only talks to that server
  ([tui/src/startup_orchestration.rs#L707](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/startup_orchestration.rs#L707)),
  and a server that already runs is used again
  ([tui/src/startup_orchestration.rs#L334](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/startup_orchestration.rs#L334),
  [tui/src/lib.rs#L1096](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/lib.rs#L1096)).
  Its hooks and commands would then run in that server, with its environment and
  not as descendants of the program in Goober's terminal.
- `--no-daemon` rules the server out
  ([tui/src/daemon_startup.rs#L81](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/daemon_startup.rs#L81)):
  the session runs in the same process as the terminal's program
  (`in_process`,
  [tui/src/lib.rs#L1391](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/lib.rs#L1391)).
  `codex resume` takes it as well
  ([tui/src/cli.rs#L106](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/cli.rs#L106),
  merged at
  [cli/src/main.rs#L2739](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/cli/src/main.rs#L2739)).
- The `codex` that npm and Homebrew install is a Node script that replaces
  itself with the native program, same process and same environment
  ([codex-cli/bin/codex.js#L242](https://github.com/openai/codex/blob/rust-v0.179.0/codex-cli/bin/codex.js#L242)).

### 2. How the first prompt is read: `--`, `/`, `!`, `$` and `@`

- **`--`.** The prompt is the positional `[PROMPT]` of the command line
  ([tui/src/cli.rs#L32](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/cli.rs#L32)),
  and after `--` the command line parser takes everything as positionals. So
  `logout`, `exec` or `-csandbox_mode=…` as a text can't be a command or an
  option. Goober's text also always begins with a fixed first line. This is the
  parser's documented behaviour; Goober did not run it.
- **The prompt goes past the composer.** It is queued as `Plain` input with the
  source `StartupPrompt`
  ([tui/src/chatwidget/input_restore.rs#L222](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/chatwidget/input_restore.rs#L222),
  [tui/src/chatwidget/user_messages.rs#L161](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/chatwidget/user_messages.rs#L161)),
  and sent from
  [tui/src/chatwidget/input_flow.rs#L415](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/chatwidget/input_flow.rs#L415).
- **`!`** runs a shell command when it is the very first character of the
  whole prompt
  ([tui/src/chatwidget/input_submission.rs#L297](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/chatwidget/input_submission.rs#L297)).
  Nowhere else.
- **`/`** is not read as a command in a first prompt: commands are parsed only
  for input queued as `ParseSlash`
  ([tui/src/chatwidget/input_flow.rs#L474](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/chatwidget/input_flow.rs#L474)).
- **`$name`** anywhere in the text picks a skill or an app
  ([tui/src/chatwidget/input_submission.rs#L407](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/chatwidget/input_submission.rs#L407),
  [skills/src/mentions.rs#L88](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/skills/src/mentions.rs#L88),
  sigil at
  [utils/plugins/src/mention_syntax.rs#L4](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/utils/plugins/src/mention_syntax.rs#L4)).
- **`@`** is the sigil of plugin mentions, and a linked one acts anywhere in the
  text
  ([utils/plugins/src/mention_syntax.rs#L7](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/utils/plugins/src/mention_syntax.rs#L7),
  [core/src/plugins/mentions.rs#L100](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/core/src/plugins/mentions.rs#L100)).
  **File mentions:** no code in 0.179.0 reads a file because of `@path` in a
  submitted text; the composer's `@` only helps to type a path.

**What Goober does with them.** `@` and `$` act in the middle of a line, so
Goober writes each of them out as `<U+0040>` and `<U+0024>` wherever it stands.
`/` and `!` matter in 0.179.0 only as the first character of the whole prompt,
which is always the `T` of the fixed first line. Goober still writes them out as
`<U+002F>` and `<U+0021>` where they begin a line, because a later Codex may read
them there; a slash inside a path is unchanged. The card shows exactly what is
sent.

### 3. Hook trust, and what its hash covers

- Hooks come from several layers: system and managed ones, the user's
  `config.toml` and `hooks.json`, a trusted project's `.codex/`, plugins, and the
  session-flags layer that `-c` fills
  ([hooks/src/engine/discovery.rs#L123](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/discovery.rs#L123)).
  Hooks are on by default (`hooks`, stable,
  [features/src/lib.rs#L1735](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/features/src/lib.rs#L1735)).
- A hook that is not managed runs only when its trusted hash equals its current
  hash
  ([hooks/src/engine/discovery.rs#L1127](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/discovery.rs#L1127),
  [#L998](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/discovery.rs#L998)).
  The user trusts one in `/hooks`; Codex writes that into the user's
  `config.toml`.
- **The key** of a hook is its source, the event, and its places in the lists
  ([hooks/src/lib.rs#L126](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/lib.rs#L126),
  [hooks/src/engine/discovery.rs#L891](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/discovery.rs#L891)).
  For `-c` the source is the fixed name `/<session-flags>/config.toml`
  ([hooks/src/engine/discovery.rs#L513](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/discovery.rs#L513)).
- **The hash** covers the event, the matcher and the handler as written: its
  command, timeout, `async` and the other handler fields
  ([hooks/src/engine/discovery.rs#L1108](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/discovery.rs#L1108)).
  Not the environment. So Goober's hook is the same string on every launch, the
  token is in the environment, and the user trusts it once. If the app moves to
  another folder the command changes, and Codex asks again.
- **`-c` could write trust.** Hook state is read from the user layer and from
  the session-flags layer, which `-c` fills
  ([hooks/src/config_rules.rs#L15](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/config_rules.rs#L15),
  [#L26](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/config_rules.rs#L26)),
  and `-c` accepts `hooks.state.*.trusted_hash` and `projects.*.trust_level`
  ([utils/cli/src/legacy_fields.rs#L225](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/utils/cli/src/legacy_fields.rs#L225),
  [#L300](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/utils/cli/src/legacy_fields.rs#L300)).
  Goober never does that, and never passes `--dangerously-bypass-hook-trust`. A
  test parses Goober's `-c` value as TOML and refuses any key but the events,
  `hooks`, `type`, `command`, `timeout` and `async`.
- **Projects can't write hook state.** Project, managed and plugin layers are
  not read for it
  ([hooks/src/config_rules.rs#L12](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/config_rules.rs#L12)).
  A project's own hooks need the user's trust like any other.

### 4. What a hook gets

- **How it runs.** The command is shell text: Codex runs it with the user's
  shell and `-c`, or with `$SHELL -lc` when it knows no shell
  ([core/src/session/mod.rs#L7052](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/core/src/session/mod.rs#L7052),
  [hooks/src/engine/command_runner.rs#L456](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/command_runner.rs#L456)).
  So Goober's command is an absolute path in single quotes, with no variable and
  nothing looked up in `PATH`. What the user's own shell start-up files print
  goes to Codex as the hook's output; `goober-hook` itself prints nothing.
- **Its environment** is a copy of the Codex process's environment, taken when
  the session begins, without a few of Codex's own variables
  ([hooks/src/registry.rs#L110](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/registry.rs#L110),
  [hooks/src/engine/command_runner.rs#L535](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/command_runner.rs#L535)).
  With `--no-daemon` that is the program in Goober's terminal, so the hook has
  that terminal's `GOOBER_HOOK_TOKEN` and `GOOBER_HOOK_SOCKET`, and descends from
  that program. Its folder is the session's.
- **Its input** is one JSON object on standard input. The fields that Goober
  uses: `session_id`, `cwd` (at `SessionStart`), `source` (`startup`, `resume`,
  `clear`, `compact`, `fork`), `tool_name`, `tool_input` and `agent_id`
  ([hooks/src/schema.rs#L531](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/schema.rs#L531),
  [#L599](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/schema.rs#L599),
  [#L319](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/schema.rs#L319),
  [#L341](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/schema.rs#L341),
  [#L620](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/schema.rs#L620),
  [#L665](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/schema.rs#L665)).
  `prompt`, `last_assistant_message` and `tool_response` are passed over.
- **Tool names.** Shell commands are `Bash`, edits are `apply_patch`, typing
  into a running command is `write_stdin`
  ([core/src/tools/hook_names.rs#L34](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/core/src/tools/hook_names.rs#L34),
  [#L54](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/core/src/tools/hook_names.rs#L54)).
  For `apply_patch` the field `tool_input.command` holds the patch, which is file
  content
  ([core/src/tools/approvals.rs#L253](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/core/src/tools/approvals.rs#L253)),
  so `goober-hook --tool codex` takes a command as the question only from `Bash`.
- **The events.** There are fourteen
  ([protocol/src/hooks.rs#L9](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/protocol/src/hooks.rs#L9)):
  `PreModelRequest`, `PostModelRequest`, `PreToolUse`, `PermissionRequest`,
  `PostToolUse`, `PreCompact`, `PostCompact`, `SessionStart`, `SessionEnd`,
  `UserPromptSubmit`, `SubagentStart`, `SubagentStop`, `Stop` and `Interrupt`.
  Goober uses six. There is no notification event and no event for a failed
  turn, so a Codex run is never `errored` from a hook. `PreToolUse` and the
  model request events can decide something, so Goober uses none of them.
- **`SessionStart` comes with the first turn**, not when the program starts
  ([core/src/session/turn.rs#L402](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/core/src/session/turn.rs#L402)).
  A run started without text reports nothing until the user sends something.
- **The session id** is the thread's UUID, written in lower case
  ([protocol/src/thread_id.rs#L76](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/protocol/src/thread_id.rs#L76)),
  and `codex resume` takes it
  ([cli/src/main.rs#L357](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/cli/src/main.rs#L357)).
  Codex takes no id at the start, so Goober binds the first one that a
  `SessionStart` reports from the run's folder with the terminal's token.
- **Background work.** Commands can go on after a turn (`/ps` lists them,
  [tui/src/slash_command.rs#L136](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/slash_command.rs#L136)),
  and `Stop` does not say whether any do. So Goober never knows that a Codex run
  can be parked without ending something, and refuses with
  `run_background_unknown`. Close the terminal instead; the run can be resumed
  from `ended`.

### 5. Whether a worktree inherits trust

- A project's `.codex/` (config, hooks, rules) is loaded only when the folder, the
  project root or the main repository is trusted
  ([config/src/loader/mod.rs#L1193](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/config/src/loader/mod.rs#L1193)).
  For a linked worktree, the main repository is found from its `.git` file
  ([config/src/loader/mod.rs#L1574](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/config/src/loader/mod.rs#L1574)).
  **So a build worktree is trusted when its main checkout is.**
- In a linked worktree, project hooks are read from the main checkout's
  `.codex/` at the same place
  ([config/src/loader/mod.rs#L1208](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/config/src/loader/mod.rs#L1208)).
- Every `.codex/` from the project root down to the run's folder counts
  ([config/src/loader/mod.rs#L1935](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/config/src/loader/mod.rs#L1935)).
  `coding_tool.project_settings` lists them, without opening any, so that the
  app can say "This project has its own Codex settings".

## Without trusted hooks

Until the user trusts Goober's hook in `/hooks`, Codex skips it. Goober then
knows only that the program runs: the run stays `starting`, and after a while
says why with the reason `untracked`, never `working`, `needs_you` or `done`.
The inbox does not list it. When the program ends it is `ended`.

## Trusting the hook

1. Start a Codex run from Goober and send it something.
2. In that terminal, type `/hooks`. Codex lists the events and how many hooks
   each has. Don't press `t` on this first page: there it trusts everything that
   Codex found, also what the project brings
   ([tui/src/bottom_pane/hooks_browser_view.rs#L612](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/bottom_pane/hooks_browser_view.rs#L612)).
3. Open each of the six events. Trust the hook whose source is `Session flags`,
   and only that one. Goober passes its hooks with `-c`, so this is their source.
   Those of a project say `Project config`, and those of your own settings `User
   config`
   ([#L744](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/bottom_pane/hooks_browser_view.rs#L744)).
   A project can't change that.
4. Compare the command with the one in the settings of the app, from its first
   character to its last. A project can bring a program that is also called
   `goober-hook`, in a folder of its own, and a command can begin like Goober's
   and go on with `;`. Codex shows only three lines of a long command
   ([#L44](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/bottom_pane/hooks_browser_view.rs#L44)),
   so the source counts for more than the command.

The settings of the app show the six in full, under Coding tools, Turn on
reporting. They are the ones that the next run gets: the engine makes the list for
the page from the same code that writes the `-c` value (`to_trust` in
`goober-agents`), and a test compares the page with what a stand-in for Codex was
started with. The page starts nothing and opens no file. It copies on a click, and
only the lines for somebody who wants to put the hooks into Codex's own settings.

## What a state is worth

Everything that runs in the run's terminal has its token, and a hook of the
project that you trusted does as well. Such a program can say that the run is
done when it is not, or report a session first. Goober believes a report only
for the run's own terminal, from a descendant of its program; it never starts,
ends or answers anything because of one. If a second, different session id is
reported, the run is marked `session_changed`, and Goober refuses to send text to
it with `session_id_unverified`. Resuming without text still works.
