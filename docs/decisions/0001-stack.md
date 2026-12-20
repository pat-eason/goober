# 0001: Rust engine, Electron window

**Status:** accepted. A Rust engine in its own process, with an Electron window
that uses xterm.js for terminals.

Approved: Pat, 2026-12-15

The benchmark decided it: `VERDICT-ENGINE: PASS`, `VERDICT-UI:
PASS-WITH-CHANGES`. Two limits were missed and changed with the results known;
[bench/RESULTS.md](../../bench/RESULTS.md) has the numbers, the misses and why
they were accepted. See `bench/README.md` and `bench/shell/README.md` for how it
is measured. The probes below are still open and do not hold up the engine.

## Terminals in the window

xterm.js keeps a picture of every character in every style and never drops one,
and its WebGL add-on has two defects that show when there are many. Three things
keep a program from getting there, all in `app/src/renderer/terminal/emulator`:

- **The colour guard** (`color-guard.ts`). When a pane uses more than 1,024
  combinations of text, background and underline colour within a second, it
  rounds each component of a 24-bit colour to 8 steps, then 4, then 2.
- **A limit on the pictures** (`graphics.ts`). Colours that come more slowly than
  that fill the cache as well, after hours. When the sheets of pictures of all
  panes together are larger than 25 million pixels, every pane starts over with
  a new WebGL context.
- **A patch** (`patches/@xterm__addon-webgl@0.19.0.patch`, MIT as the add-on
  itself). Every sheet gets a version number that no other sheet has. Before, a
  merged sheet could have the same number as the one whose place it took, the
  new picture was not uploaded, and a few characters in 10,000 stayed blank. The
  patch also merges sheets without passing every picture as an argument of one
  call, which throws at about 120,000.

To take a newer version of the add-on, run `pnpm patch` for it, make the same two
changes in `TextureAtlas.ts` and in the built `lib/addon-webgl.mjs`, and run
`pnpm -C app e2e terminal` and `pnpm -C app bench:prod`. The test
`no_dropped_characters` reads the drawn picture back. If it passes without the
patch, the patch can go.

`@xterm/addon-unicode11` is there for the widths of characters. Without it an
emoji is one cell wide here and two in the engine and in most programs.

The sections below are filled in by a person, because macOS asks for permission
and only a person can answer that. `scripts/verify-probes.sh` fails while a line
still says TODO.

## notification_probe

Run `scripts/probe-notification.sh`. It packages the benchmark app ad-hoc signed
with the bundle id and entitlements of the product, shows a notification, then
does the same with a changed build.

- run 1: TODO appears: yes|no, click_reaches_app: yes|no
- run 2: TODO appears: yes|no, click_reaches_app: yes|no

## keychain_probe

Run `scripts/probe-keychain.sh`. Two ad-hoc signed builds each write, read and
delete one entry. The third line is the case that an update creates: the new
build reads what the old one wrote.

- run 1: TODO prompted: yes|no
- run 2: TODO prompted: yes|no
- build 2 reads the entry of build 1: TODO prompted: yes|no

If a run stops half-way, remove its entry with
`security delete-generic-password -s app.goober.bench`.
