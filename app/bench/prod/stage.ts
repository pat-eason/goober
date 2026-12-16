// A page with nothing but terminals, for tests and the benchmark of the pane.
//
// It is the app with another page in it: the same main process and preload, the
// same content policy, the real engine, and the pane as the app has it. The app
// itself shows one terminal at a time and lets nobody look inside. Here there
// can be many, and `window.stage` says what is in them.

import type { Method, Outcome } from "@goober/protocol";
import type { GooberApi } from "../../src/preload/api.ts";
import { charcoal } from "../../src/renderer/shell/tokens/charcoal.ts";
import { applyPalette } from "../../src/renderer/shell/tokens/palette.ts";
import { graphics } from "../../src/renderer/terminal/emulator/graphics.ts";
import {
  TerminalView,
  type ViewState,
} from "../../src/renderer/terminal/emulator/view.ts";
import type { Link } from "../../src/renderer/terminal/input/links.ts";
import type { Paste } from "../../src/renderer/terminal/input/paste.ts";
import { readLook } from "../../src/renderer/terminal/look.ts";
import "../../src/renderer/shell/tokens/fonts.css";
import "../../src/renderer/shell/tokens/tokens.css";
import {
  ContextCounter,
  FrameRecorder,
  idleFrameRate,
  recovery,
} from "../renderer/measure.ts";
import { cellsOf, checkPicture, nextPaint } from "../renderer/picture.ts";
import { type Cell, epoch, percentile, round, sleep } from "../shared.ts";

declare global {
  interface Window {
    readonly goober: GooberApi;
    stage: typeof stage;
  }
}

export interface MountOptions {
  /** Give all output to xterm.js as it is, however many colours it has. */
  noGuard?: boolean;
  fontSize?: number;
  /** Open it without showing it. */
  hidden?: boolean;
}

interface Seen {
  /** What xterm.js wanted to send, whether a user did it or not. */
  sent: string[];
  states: ViewState[];
  titles: string[];
  bells: number;
  pastes: Paste[];
  links: Link[];
  untyped: string[];
}

interface Mounted {
  view: TerminalView;
  place: HTMLElement;
  seen: Seen;
  /** Wall-clock time of its first content. */
  painted: Promise<number>;
}

const contexts = new ContextCounter();
const errors: string[] = [];
window.addEventListener("error", ({ message }) => errors.push(message));
window.addEventListener("unhandledrejection", ({ reason }) =>
  errors.push(String(reason)),
);

const started = epoch();
applyPalette(charcoal);
const byId = (id: string) => document.getElementById(id) as HTMLElement;
const marker = byId("marker");
const all: Mounted[] = [];

const at = (index: number): Mounted => {
  const mounted = all[index];
  if (!mounted) throw new Error(`there is no pane ${index}`);
  return mounted;
};
const background = () =>
  Number.parseInt(String(readLook().theme.background).slice(1), 16);

async function until(done: () => boolean, what: string): Promise<void> {
  for (let waited = 0; !done(); waited += 5) {
    if (waited > 60_000) throw new Error(`still waiting: ${what}`);
    await sleep(5);
  }
}

/** Everything that was printed until now is in the emulator. */
async function quiet(index: number): Promise<void> {
  const { view } = at(index);
  let last = -1;
  await until(() => {
    const { received = 0, parsed = 0 } = view.feed ?? {};
    const same = received === last && received === parsed;
    last = received;
    return same && performance.now() - view.movedAt > 300;
  }, "output goes on");
}

/** Cells whose text, look or colour is another one. */
function differences(one: Cell[][], other: Cell[][], colors: boolean): number {
  const key = (cell: Cell | undefined) =>
    JSON.stringify(colors ? cell : [cell?.[0], cell?.[3]]);
  let count = Math.abs(one.length - other.length) * (one[0]?.length ?? 0);
  for (const [y, row] of one.entries())
    for (const [x, cell] of row.entries())
      if (key(cell) !== key(other[y]?.[x])) count += 1;
  return count;
}

const stage = {
  contexts,
  errors,
  graphics,
  started,

  async call(method: Method, params: object = {}): Promise<unknown> {
    const outcome: Outcome = await window.goober.invoke(method, params);
    if ("error" in outcome) throw new Error(`${method}: ${outcome.error.code}`);
    return outcome.result;
  },

  /** Show a terminal. Returns its index, before it is there. */
  mount(id: string, options: MountOptions = {}): number {
    const place = document.createElement("div");
    byId("panes").append(place);
    const seen: Seen = {
      sent: [],
      states: [],
      titles: [],
      bells: 0,
      pastes: [],
      links: [],
      untyped: [],
    };
    const view = new TerminalView(
      id,
      readLook(options.fontSize),
      {
        state: (state) => seen.states.push(state),
        title: (title) => seen.titles.push(title),
        bell: () => {
          seen.bells += 1;
        },
        paste: (paste) => seen.pastes.push(paste),
        link: (link) => seen.links.push(link),
        untyped: (code) => seen.untyped.push(code),
      },
      !options.noGuard,
    );
    view.term.onData((data) => seen.sent.push(data));
    view.term.onBinary((data) => seen.sent.push(data));
    const painted = until(
      () => seen.states.some(({ is }) => is !== "opening"),
      "no screen",
    )
      .then(() => nextPaint(view.term))
      .then((time) => time + performance.timeOrigin);
    all.push({ view, place, seen, painted });
    stage.show(all.length - 1, options.hidden !== true);
    void view.open(place);
    return all.length - 1;
  },

  show(index: number, shown: boolean): void {
    const { view, place } = at(index);
    place.className = shown ? "" : "hidden";
    view.show(shown);
  },

  unmount(index: number): void {
    const { view, place } = at(index);
    view.dispose();
    place.remove();
  },

  focus: (index: number) => at(index).view.focus(),
  seen: (index: number): Seen => at(index).seen,
  state: (index: number): ViewState => at(index).view.state,
  painted: (index: number): Promise<number> => at(index).painted,
  connect: (index: number) => void at(index).view.connect(),
  insert: (index: number, paste: Paste) => at(index).view.insert(paste),
  type: (index: number, data: string) => at(index).view.type(data),
  links: (index: number): Link[] => at(index).view.links(),
  quiet,

  size(index: number): { cols: number; rows: number } {
    const { cols, rows } = at(index).view.term;
    return { cols, rows };
  },

  /** The text on the screen, without the blanks at the end of each row. */
  text: (index: number): string =>
    cellsOf(at(index).view.term)
      .map((row) =>
        row
          .map(([text]) => text)
          .join("")
          .trimEnd(),
      )
      .join("\n")
      .trimEnd(),

  cells: (index: number): Cell[][] => cellsOf(at(index).view.term),

  /** Cells and cursor that another view of the same terminal has otherwise. */
  async compare(index: number, colors = true): Promise<number> {
    const { view } = at(index);
    const other = stage.mount(view.id, { hidden: true });
    await until(() => stage.state(other).is !== "opening", "another view");
    const one = at(other).view.term;
    const count = differences(cellsOf(view.term), cellsOf(one), colors);
    const { cursorX, cursorY } = view.term.buffer.active;
    const moved =
      one.buffer.active.cursorX !== cursorX ||
      one.buffer.active.cursorY !== cursorY;
    stage.unmount(other);
    return count + (moved ? 1 : 0);
  },

  picture: (index: number) => checkPicture(at(index).view.term, background()),

  /** What goes through the feed of a pane. */
  feed(index: number) {
    const { feed } = at(index).view;
    return {
      received: feed?.received ?? 0,
      parsed: feed?.parsed ?? 0,
      mostWaiting: feed?.mostWaiting ?? 0,
      guardMs: feed?.guardMs ?? 0,
      activations: feed?.guard?.activations ?? 0,
      mostStyles: feed?.guard?.mostStyles ?? 0,
    };
  },

  /** The system takes the context of a pane away. */
  loseContext(index: number): void {
    for (const canvas of at(index).place.querySelectorAll("canvas"))
      canvas
        .getContext("webgl2")
        ?.getExtension("WEBGL_lose_context")
        ?.loseContext();
  },

  // For the benchmark --------------------------------------------------------------

  idleFrameRate,

  /** Frames for as long as `job` takes. */
  async frames<T>(job: () => Promise<T>) {
    const frames = new FrameRecorder(marker);
    const result = await job();
    return { result, ...frames.stop() };
  },

  recovery: (seconds: number) => recovery(marker, seconds),

  /** Round trips of a small request, for as long as `seconds`. */
  async roundTrips(seconds: number): Promise<Record<string, number>> {
    const times: number[] = [];
    const end = performance.now() + seconds * 1000;
    while (performance.now() < end) {
      const start = performance.now();
      await stage.call("terminal.list", { limit: 1 });
      times.push(performance.now() - start);
      await sleep(20);
    }
    return {
      control_rtt_p50_ms: percentile(times, 50),
      control_rtt_p95_ms: percentile(times, 95),
      control_rtt_p99_ms: percentile(times, 99),
      control_rtt_samples: times.length,
    };
  },

  /**
   * From the time stamp of a key that the main process makes to the start of
   * the frame after the one with its character. `press` is called from outside.
   */
  async awaitKey(index: number, char: string) {
    const { term } = at(index).view;
    const pressed = new Promise<number>((resolve) =>
      window.addEventListener("keydown", (event) => resolve(event.timeStamp), {
        capture: true,
        once: true,
      }),
    );
    const drawn = new Promise<number>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("no echo")), 5000);
      const parsed = term.onWriteParsed(() => {
        const { active } = term.buffer;
        const line = active.getLine(active.baseY + active.cursorY);
        if (line?.getCell(active.cursorX - 1)?.getChars() !== char) return;
        parsed.dispose();
        clearTimeout(timer);
        void nextPaint(term, active.cursorY).then(resolve);
      });
    });
    const start = await pressed;
    return round((await drawn) - start);
  },
};

window.stage = stage;
