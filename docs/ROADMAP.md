# Roadmap

Goober is early, and there is nothing to install yet. This page says what
version one is, and what is deliberately left for later so the design can leave
room for it. There are no dates.

## Version one

Built in six stages. Each one after the first ends in something you can run.

1. **Know the stack.** A benchmark that can overturn the technology choice
   (Rust engine, Electron UI) before anything depends on it. *Done:* the choice
   held. See the [decision](decisions/0001-stack.md) and the
   [numbers](../bench/RESULTS.md).
2. **Talk.** *In progress:* the engine and its local storage are built, and chat
   is next. Agents on more than one provider, streaming multi-agent chat, and
   spend limits you set. Channels, projects and sessions, where a project can be
   its own copy of a repository on its own git branch. Search over an index kept
   on your Mac, settings for how everything looks, a first-run setup, message
   text you can purge, and a local build you can install.
3. **Branch.** Fork a context thread from any message, including one inside
   another thread. Park it, let it go, or bring it back as a recap, in full, or
   as a new session.
4. **Hand off and watch.** Terminals, your own coding CLI started from a handoff
   you have read, a basic Mission Control showing which sessions need you, and
   macOS notifications.
5. **Review.** A read-only file browser for each project, the git diff, and
   comments on any line that go to the coding CLI or to a chat agent. A guided
   tour of the app on a sample project.
6. **Ask.** A built-in assistant that finds things, changes how the app looks,
   and prepares replies and new work for you to approve. An optional MCP server,
   off by default, that lets your own tools look things up and ask for changes.

Everything runs locally. There is no telemetry.

## Later versions

| Version | Scope |
|---|---|
| v1.1 Know the cost | Reports view (tokens, sessions, cost over time); remaining subscription windows; live cost for a running coding session; automatic parking of idle sessions; detecting a hand-typed coding CLI in a plain shell; editable provider base URLs; context compaction as a view |
| v2 More agents | Adapters for more coding CLIs; sending instructions into a running session, approval-gated; Allow and Deny buttons in Mission Control if the terminal dialog stays usable while a hook waits |
| v3 Project work | Issue tracker and GitHub integration with a rate-limit-aware cache; a readiness profile before handoff; existing-worktree option; pull request flow |
| v4 Factory | A blueprint engine: user-defined stages, plan mode and build mode, gates, round caps and typed stage outputs |
| v5 Workspace | Reconfigurable tabs and splits; a built-in browser pane; editing files and side-by-side diffs; a fuller visual Mission Control; reordering parked threads |
| v6 Away | Push notifications and remote control, in the order: push, read-only, approve or deny, send an instruction. Never opening a new shell from a phone |
| v7 Ship | Developer ID signing and notarization; auto-update; release pipeline; launch at login; sandboxed workspaces, if they prove possible; Linux and Windows feasibility |

Version one leaves room for these: usage events can carry subscription
snapshots, messages are immutable so compaction can be a view, the adapter
interface is a trait, protocol scopes are reserved in the handshake, layout
state has typed pane kinds, and macOS-specific code sits behind traits.

## Not planned

Telemetry of any kind, tools for chat agents in channels (the assistant is the
one exception, with a short fixed list), driving a CLI headlessly on a
subscription plan, a TCP or HTTP listener, and editing another tool's settings
files.
