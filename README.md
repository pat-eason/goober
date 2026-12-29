# Goober

A local, open-source agentic development environment for macOS.

**[See what it will look like, and read the manual](https://pat-eason.github.io/goober-web/)**

Chat with several AI agents inside a project, branch a side conversation into a
thread and merge it back, then hand the plan to your own coding CLI in a git
worktree and terminal, and watch it from one place. A Rust engine owns
terminals, sessions, storage and secrets in a background process; an Electron
app is the UI. Everything runs on your machine, and there is no telemetry.

**Status: early.** There is nothing to download yet, but you can
[build and install it yourself](docs/INSTALL.md). What works so far:
channels, projects and agents; chat with several agents, with spending limits;
and terminals. Threads, search and a git worktree for each project are in the
engine, and their screens are being built. Handing a plan to a coding CLI comes
after that. See [docs/ROADMAP.md](docs/ROADMAP.md).

## Documentation

- [Website and manual](https://pat-eason.github.io/goober-web/), describing
  version one as it is designed
- [Installing, updating and removing it](docs/INSTALL.md)
- What a channel, a project and a session are: in the app, under Help > How
  Goober works
- [Keys](docs/KEYS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Security model](docs/SECURITY.md)
- [Roadmap](docs/ROADMAP.md)
- [Naming](docs/NAMING.md)

## Develop

Requires Rust (pinned in `rust-toolchain.toml`), Node 24 and pnpm 10.

```sh
scripts/install-tools.sh            # pinned tools into ./.tools (not global)
cargo build --workspace
pnpm install --frozen-lockfile
scripts/get-electron.sh             # fetch the Electron binary on demand
pnpm check                          # typecheck, lint, tests, repository gates
```

Development builds refuse to run unless `GOOBER_DATA_DIR` points at a
throwaway directory, so they cannot touch real data:

```sh
GOOBER_DATA_DIR="$(mktemp -d /tmp/goober.XXXX)" cargo run -p goober-engine
```

See [AGENTS.md](AGENTS.md) for contribution rules.

## Licence

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
