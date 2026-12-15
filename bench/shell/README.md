# App benchmark

Measures an Electron window with xterm.js terminals against the stream server in
[`engine-bench serve`](../README.md). The app is in `app/bench/` and is
throwaway: a lint rule in `biome.json` keeps production code from importing it.

```sh
pnpm install --frozen-lockfile
scripts/get-electron.sh           # the Electron binary
pnpm -C app bench:smoke           # one short run, bench/results/dev/smoke.json
pnpm bench:all                    # engine and app, 3 runs, with verdicts
node bench/shell/run.ts latency   # one scenario
node bench/shell/calibrate.ts     # prove that the numbers move
```

`bench:all` writes `bench/results/<step>-<run>.json` and `summary.json`, and
prints each median beside its limit. While it runs, plug the computer in, close
what you can, turn on Do Not Disturb and leave the keyboard, the mouse and the
displays alone. A step is repeated, at most twice, if its window was covered or
another app took the focus.

| Option | |
|---|---|
| `--runs N`, `--out DIR` | `bench:all` only |
| `--quick` | `bench:all` only. Every step with short loads, to check the tools |
| `--background` | Never take the focus, and use the second display. To keep working while developing. Reports say `focused: false` |
| `--variant JSON` | `run.ts` only. See "Finding out why" |

## Scenarios

Files in `scenarios/`. Terminals are 120 by 40 and at most 8 are shown, all with
WebGL and all fully visible: the font is made small enough for that, so a pane
has as many cells as planned but fewer pixels than at a size one would read.

| Name | |
|---|---|
| `smoke` | 10 sessions: a 40 MB flood, then 4 streams and 100 keys for 20 s |
| `idle` | No session. Memory only |
| `parked300` | 300 sessions, 10 streaming 1 MB/s, 8 of those shown, 60 s |
| `flood` | 100 MB as fast as it goes into one pane, 7 quiet ones beside it |
| `latency` | 200 keys. 7 streams and the typed-in pane are shown. The streams are 1/7 faster, so the window gets the 8 MB/s of `parked300` |
| `restart` | 300 sessions, the app killed and started 20 times |

## What each number is

| Key | From, to, and what is left out |
|---|---|
| `frame_*_ms`, `dropped_frame_pct` | Gaps between the time stamps of successive `requestAnimationFrame` calls, the moments a frame was due. Dropped: over 25 ms. Says how often the page could draw, not when the display showed it |
| `frame_callback_*_ms` | The same between the moments the callbacks really ran |
| `input_latency_*_ms` | From the `timeStamp` of the keydown event, set when the main process creates it, to the start of the frame after the one in which xterm.js drew the echoed character. In between: renderer, main process, socket, terminal, program, and back. Left out: the keyboard, macOS handing the key to the app, and the display's own delay |
| `input_to_parsed_*_ms` | The same start, until xterm.js had parsed the echo |
| `key_stamp_gap_p95_ms` | Main process clock just before the key is sent to that `timeStamp`. Near zero, so nothing is missing at the start |
| `throughput_mb_s` | Bytes whose write callback ran, so parsed and not just received, from letting the program go to the last callback |
| `electron_total_mb` | Resident memory of every process from `app.getAppMetrics()`, median of the last 10 seconds. The threshold uses this one |
| `electron_footprint_mb` | `footprint` for the same processes at the end, what Activity Monitor shows |
| `first_paint_ms` | From just before the app's process is created to the start of the frame after the first terminal was drawn |
| `reopen_first_paint_ms` | The same for a new window in a running app |
| `screen_diff_cells` | Cells, and cursors, that differ between xterm.js and the engine's `screen` |
| `webgl_contexts_max` | WebGL contexts alive at once, counted at `getContext` |
| `renderer_errors` | Exceptions thrown in the page, in practice by xterm.js. A pane that threw stops drawing and the window then looks fast, so `bench:all` passes nothing from a report that has any |
| `idle_frame_hz`, `display_hz` | Frame rate measured with nothing to do, and the display's |
| `samples` | Fewest values behind any p95 in the report. Under 20 is an error |

The two memory numbers disagree on purpose. Resident memory counts the pages
that processes share once for each of them, and misses memory that the graphics
driver holds. `footprint` is the other way round. Look at both.

## Why a throttled window cannot produce a report

Chromium stops drawing when a window is hidden, minimized or covered. The window
stays on top, `backgroundThrottling` is left on, so the page is told when it is
hidden, and the run then ends with an error and no report. The same happens when
the screen is locked. `idle_frame_hz` shows that frames came at the display's
rate before the load, and `focused` whether the app was in front throughout.

## No input but test keys

xterm.js would answer terminal queries in live output. The engine has answered
them already, so the panes swallow them. Every scenario with keys first has a
program print such queries. At the end the input that the engine counted for
every terminal must equal the keys typed, or there is no report. A key pressed
by a person is counted, never stored, and also ends the run.

## Finding out why

A variant changes the load or the drawing. Its reports name it, and its numbers
do not count for a threshold.

- `{"few_colors": true}`: the same bytes and sequences with 512 colours instead
  of 16 million. xterm.js keeps a picture of every character in every colour and
  never throws one away, and the load generator picks a new random colour every
  8 to 12 characters, so it makes thousands of new pictures for each frame.
  `bench:all` runs this one too and prints it separately.
- `{"dom": true}`: the DOM renderer instead of WebGL.

## Probes

`scripts/probe-notification.sh` and `scripts/probe-keychain.sh` need a person to
answer macOS. They print what to record in `docs/decisions/0001-stack.md`, and
`scripts/verify-probes.sh` checks that it was. With `--check` they only build.
