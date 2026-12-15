# Roadmap

Goober is early. This page says what version one is, and what is deliberately
left for later versions so the design can leave room for it.

## Version one: plan, branch, hand off, watch

Built in four stages, each ending in something you can run.

1. **Know the stack.** A benchmark that can overturn the technology choice
   (Rust engine, Electron UI) before anything depends on it.
2. **Talk.** Profiles, agents on more than one provider, channels, projects and
   sessions; streaming multi-agent chat with spend limits you set; message text
   you can purge; an installable local build.
3. **Branch.** Fork a context thread from a session, keep a parking lot of open
   threads, and merge back by recap, in full, or by handing off to a new
   session.
4. **Hand off and watch.** Terminals, your own coding CLI in a git worktree
   started from a handoff brief, a basic Mission Control showing which sessions
   need you, and macOS notifications.

Everything runs locally. There is no telemetry.

## Later versions

| Version | Scope |
|---|---|
| v1.1 Know the cost | Reports view (tokens, sessions, cost over time); remaining subscription windows; live cost for a running coding session; automatic parking of idle sessions; detecting a hand-typed coding CLI in a plain shell; editable provider base URLs; context compaction as a view |
| v2 More agents | Adapters for more coding CLIs; sending instructions into a running session, approval-gated; Allow and Deny buttons in Mission Control if the terminal dialog stays usable while a hook waits |
| v3 Project work | Issue tracker and GitHub integration with a rate-limit-aware cache; a readiness profile before handoff; existing-worktree option; pull request flow |
| v4 Factory | A blueprint engine: user-defined stages, plan mode and build mode, gates, round caps and typed stage outputs |
| v5 Workspace | Reconfigurable tabs and splits; a built-in browser pane; a fuller visual Mission Control; nested threads and reordering the parking lot |
| v6 Away | Push notifications and remote control, in the order: push, read-only, approve or deny, send an instruction. Never opening a new shell from a phone |
| v7 Ship | Developer ID signing and notarization; auto-update; release pipeline; launch at login; public docs site; Linux and Windows feasibility |

Version one leaves room for these: usage events can carry subscription
snapshots, messages are immutable so compaction can be a view, the adapter
interface is a trait, protocol scopes are reserved in the handshake, layout
state has typed pane kinds, and macOS-specific code sits behind traits.

## Not planned

Telemetry of any kind, tool use by chat agents, driving a CLI headlessly on a
subscription plan, a TCP or HTTP listener, and editing another tool's settings
files.
