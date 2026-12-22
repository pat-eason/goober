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
prints each median beside its limit. For `extreme-colors` it prints the worst
run instead. While it runs, plug the computer in, close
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
| `extreme-colors` | `parked300` with any of 16 million colours. Then the streams stop, and every pane must still be right |

All but the last print text in 512 fixed colours. Speed is judged on that.
`extreme-colors` has no speed limit, but has to survive every single time: no
exception, the engine's text in every cell (colours may differ), 99% of the
characters really drawn, smooth frames again within 10 seconds, and a footprint
that grows by no more than 10% in the second half of the load. `run.ts` exits 1
if one of these fails.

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
| `electron_footprint_mb` | `footprint` for the same processes at the end, what Activity Monitor shows. `bench:all` prints it beside the other, without a limit |
| `characters_not_drawn_pct` | Share of the bright characters on screen without a single lit pixel in their cell, read back from the WebGL canvas |
| `recovery_s` | Seconds after the streams were told to stop until the p95 frame of every later second is 18 ms or less |
| `memory_growth_pct` | Last `footprint` of the load against the one half-way, from `footprint_timeline_mb` |
| `guard_activations`, `guard_most_styles` | How often the colour guard stepped in, and the most colour combinations a pane used within a second |
| `guard_ms_per_mb` | Time the guard took on the main thread for each megabyte of output |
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

- `{"no_guard": true}`: give xterm.js all output as it is.
- `{"font_size": 13}`: characters of a size one would read, with panes cut off.
- `{"dom": true}`: the DOM renderer instead of WebGL.

## The colour guard

xterm.js keeps a picture of every character in every combination of colours and
never throws one away. Output that keeps inventing 24-bit colours makes it draw
thousands of new pictures for each frame, take gigabytes of graphics memory, and
then throw. `app/src/renderer/terminal/emulator/color-guard.ts` sits in front of
it, in the app and here.

It passes output on unchanged until a pane has printed in more than 1,024
combinations of text, background and underline colour within a second. From
then on it rounds each component of a 24-bit colour to 8 steps, and to 4 and
then 2 if pairs of colours are still too many. It stops when a second has no
more than 512 combinations, or after a second without output. Only digits inside
`CSI … m` change and their number stays the same, so text, attributes and layout
cannot. Palette colours are never touched.

1,024 is twice the load that speed is judged on and four times the 256-colour
palette. A higher limit brings nothing: four times as much gave the same result,
because runaway output passes any such limit within milliseconds.

What it does not do:

- Text that was rounded stays so until it is printed again or the pane attaches
  again. The engine has the exact colours.
- The snapshot of an attach is not rounded, because only its last screen is
  ever drawn.
- New colours that come slowly, fewer than 1,024 a second for hours, still fill
  the cache in the end. That needs a fix in xterm.js, or a cache that forgets.

## Two defects in xterm.js

Both are in `@xterm/addon-webgl` 0.19.0. Since the app has a pane of its own they
are patched, here too: see `patches/` and
[0001-stack.md](../../docs/decisions/0001-stack.md). The results in this
directory without `prod-` in their name are from before that.

**It throws.** `TextureAtlas.ts` line 1057, `this._glyphs.push(...p.glyphs)`,
passes every picture of four cache pages as arguments of one call when it merges
them. In Electron 45.7.0 that fails at 123,000 (`[].push(...new Array(123000))`
alone throws the same `RangeError: Maximum call stack size exceeded`). From then
on each drawing throws and the pane stands still. Smaller characters get there
sooner, because more of them fit a page. One terminal is enough; this throws
after about 1.4 million colours:

```js
const term = new Terminal({ cols: 120, rows: 40, fontSize: 5 });
term.open(document.body);
term.loadAddon(new WebglAddon());
let c = 0;
const next = () => {
  let screen = "\x1b[H";
  for (let i = 0; i < 4800; i++, c++)
    screen += `\x1b[38;2;${c >> 16};${(c >> 8) & 255};${c & 255}mM`;
  term.write(screen, () =>
    requestAnimationFrame(() => requestAnimationFrame(next)),
  );
};
next();
```

**It loses characters.** A merged page always starts at version 1
(`TextureAtlas.ts` line 184) and often lands in the same place as the one
before. `GlyphRenderer.ts` line 361 uploads a page only if the version in that
place changed, so the old picture stays and characters are missing. It takes 16
pages, which 512 colours fill at a normal size but not at the small one used
here. In two runs of 8 panes with `font_size` 13, 60 and 268 of about 38,000
characters were missing; giving every page a version of its own made it 0 in
both. `{"font_size": 13}` shows it as `characters_not_drawn` in `parked300`.

A third one is not patched, because the app can make up for it. Pages are merged
in the middle of a frame, and what was placed before that is looked for on the
old ones. xterm.js puts that right in the next frame, but there is none when the
output has just stopped: in a program with 512 colours, letters were missing
after every fourth or fifth full screen, until something was drawn again. So
`app/src/renderer/terminal/emulator/view.ts` asks for one more frame after each
merge. `characters_not_drawn` cannot show this, because it has everything drawn
again before it looks; `printed` in `app/bench/renderer/picture.ts` can.

## The pane of the app

What is above decided how to build the terminal pane. This measures what was
built: the pane of the app, behind the app's own main process and preload, with
the real engine.

```sh
pnpm -C app bench:prod                    # every scenario
pnpm -C app bench:prod flood latency      # these two
pnpm -C app bench:prod extreme-colors --variant '{"no_guard":true}'
```

The page is `app/bench/prod/stage.ts`. It has nothing but terminals on it, and
the tests in `app/e2e/terminal-pane.spec.ts` use it too. The window is as large
as the display and in front, and does not take the keyboard. Reports go to
`bench/results/prod-<scenario>.json`, and the command fails when a number is over
its limit.

| Scenario | |
|---|---|
| `flood` | As above: 100 MB into one pane, seven quiet ones beside it, 300 terminals |
| `latency` | As above, and round trips to the engine meanwhile: `control_rtt_*` on a connection of its own, `page_rtt_*` from the busy page |
| `extreme-colors` | As above |
| `colour-slow-drip` | Eight hours of 900 new colours a second in each of 8 panes, just under what the colour guard looks for, played as fast as they can be drawn |
| `paste` | A megabyte into a program that prints it back |
| `restart` | As above. The steps of each start are in `steps_ms` |

Most keys mean what they mean above. `glyph_pixels` is the size of all pictures
of characters at the end, and `glyph_renewals` how often they were given up.

## The picture of the home screen

What the picture costs while it moves: the processor time of the page and of the
GPU process, in percent of one core, over a minute, and the same after the
setting has stopped it. It is the built app, with a few sessions in the list.

```sh
pnpm -C app bench:home            # in a hidden window
pnpm -C app bench:home --shown    # in front of everything, on the display
```

A hidden window is drawn like any other, but no display shows it, so only
`--shown` has what the display costs. The report says which of the two it was,
and goes to `bench/results/home-picture.json`. The limits are 3 percent while it
moves and 0.5 percent at rest. What is left at rest is the caret, which blinks in
the message box.

## The search of the app

How long it takes from a key to the frame with the list about it, while somebody
types into the search of the built app with 200,000 made-up documents behind it,
and how long the frames take meanwhile.

```sh
pnpm -C app bench:search                       # in a hidden window
pnpm -C app bench:search --shown               # on the display
pnpm -C app bench:search --documents 20000     # with fewer of them
```

It fills a new data directory first, with the words of `search_latency` in
`crates/goober-search/tests/latency.rs`, which takes a while. The engine is a
release build that never asks for the Keychain. `key_to_list` begins with the
event of the key and ends after the frame with everything there is for it. A key
whose list never came, because the next key was faster, counts until the list for
that one. `key_to_first_list` ends earlier where the engine is late: after 200 ms
the app shows what it finds by itself and says that it is still looking.

All of it is typed twice. The first time the engine reads the index from the
drive, and other programs that use the drive make that slower. The second time,
in the numbers with `again`, most of it is in memory. `engine_alone` has the same
searches after that, without the app. The report goes to
`bench/results/search-app.json`. The limits are 150 ms for 19 of 20 keys, both
times, and 18 ms for 19 of 20 frames.

## Dragging a tab

How well a dragged tab follows the pointer in the built app, in a session with 48
tabs in six panes, 12 of them terminals with a full screen.

```sh
pnpm -C app bench:workarea-drag               # in a hidden window
pnpm -C app bench:workarea-drag --shown       # on the display
pnpm -C app bench:workarea-drag --times 50    # more often than 20 times
```

Each time a tab goes over all the panes and their sides, lands along the right
side, and goes back with Command Z. `frame` is the time between two pictures while
it is on its way, and `follow` goes from a move of the pointer to the end of the
picture with it. `drop_to_drawn` goes from letting go to the picture with the new
panes, and `drop_to_stored` to when the app says that the engine has them. The
report goes to `bench/results/workarea-drag.json`. There are no limits, but the
command fails when one of these has no value.

## Probes

`scripts/probe-notification.sh` and `scripts/probe-keychain.sh` need a person to
answer macOS. They print what to record in `docs/decisions/0001-stack.md`, and
`scripts/verify-probes.sh` checks that it was. With `--check` they only build.
