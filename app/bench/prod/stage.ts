// A page with nothing but terminals, for tests and the benchmark of the pane.
//
// It is the app with another page in it: the same main process and preload, the
// same content policy, the real engine, and the pane as the app has it. The app
// itself shows one terminal at a time and lets nobody look inside. Here there
// can be many, and `window.stage` says what is in them.

import type { Method, Outcome } from "@goober/protocol";
import type { GooberApi } from "../../src/preload/api.ts";
import { charcoal } from "../../src/renderer/shell/tokens/charcoal.ts";
import { addFonts } from "../../src/renderer/shell/tokens/fonts.ts";
import { applyPalette } from "../../src/renderer/shell/tokens/palette.ts";
import { ColorGuard } from "../../src/renderer/terminal/emulator/color-guard.ts";
import { graphics } from "../../src/renderer/terminal/emulator/graphics.ts";
import {
  TerminalView,
  type ViewState,
} from "../../src/renderer/terminal/emulator/view.ts";
import type { Link } from "../../src/renderer/terminal/input/links.ts";
import type { Paste } from "../../src/renderer/terminal/input/paste.ts";
import { readLook } from "../../src/renderer/terminal/look.ts";
import "../../src/renderer/shell/tokens/tokens.css";
import {
  ContextCounter,
  FrameRecorder,
  idleFrameRate,
  recovery,
} from "../renderer/measure.ts";
import {
  cellsOf,
  checkPicture,
  nextPaint,
  printed,
} from "../renderer/picture.ts";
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
addFonts();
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
  await until(() => view.state.is !== "opening", "no screen");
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
    const painted = Promise.withResolvers<number>();
    const view = new TerminalView(
      id,
      readLook(options.fontSize),
      {
        state: (state) => {
          seen.states.push(state);
          // What is drawn next has the screen in it. Later would be too late.
          if (state.is !== "opening")
            void nextPaint(view.term).then((time) =>
              painted.resolve(time + performance.timeOrigin),
            );
        },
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
    all.push({ view, place, seen, painted: painted.promise });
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

  /**
   * Print one text after the other. Returns the first after which characters
   * stay away from the screen, and how many.
   */
  async printEach(index: number, texts: string[]) {
    const { term } = at(index).view;
    for (const [text, printing] of texts.entries()) {
      const missing = await printed(term, printing, background());
      if (missing > 0) return { text, missing };
    }
    return undefined;
  },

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

  /** The size at which `cols` by `rows` fit a pane, with eight of them. */
  sizeFor(cols: number, rows: number): number {
    const { clientWidth, clientHeight } = byId("panes");
    // JetBrains Mono is 0.6 em wide, and its lines are 1.32 em high.
    const size = Math.min(
      (clientWidth / 4 - 20) / (cols * 0.6),
      (clientHeight / 2 - 8) / (rows * 1.32),
    );
    return Math.max(4, Math.floor(size * 2) / 2);
  },

  /** Give a pane room for exactly so many cells. */
  async shape(index: number, cols: number, rows: number): Promise<void> {
    const { view, place } = at(index);
    const screen = view.term.element?.querySelector(".xterm-screen");
    const box = screen?.getBoundingClientRect();
    if (!box) throw new Error(`pane ${index} is not open`);
    // Half a cell more than needed, and the room for the scroll bar.
    const width = (box.width / view.term.cols) * (cols + 0.5) + 14;
    const height = (box.height / view.term.rows) * (rows + 0.5);
    place.style.width = `${width}px`;
    place.style.height = `${height}px`;
    await until(
      () => view.term.cols === cols && view.term.rows === rows,
      `${view.term.cols} by ${view.term.rows} cells`,
    );
  },

  /** Let a program go and wait for its end. Counts what was parsed. */
  async flood(index: number): Promise<Record<string, number>> {
    const before = stage.feed(index).parsed;
    const start = performance.now();
    stage.type(index, "\r");
    await until(() => stage.state(index).is === "finished", "a flood");
    const seconds = (performance.now() - start) / 1000;
    const bytes = stage.feed(index).parsed - before;
    return {
      throughput_mb_s: round(bytes / 1e6 / seconds, 2),
      flood_parsed_bytes: bytes,
      flood_s: round(seconds),
    };
  },

  /** Paste a text of this many bytes, and wait until it has been echoed. */
  async pasteLarge(index: number, bytes: number): Promise<number> {
    const before = stage.feed(index).parsed;
    const start = performance.now();
    const text = "a line of pasted text that is as long as most of them\n";
    const clipboardData = new DataTransfer();
    clipboardData.setData(
      "text/plain",
      text.repeat(Math.ceil(bytes / text.length)),
    );
    stage.focus(index);
    document.activeElement?.dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData,
        bubbles: true,
        cancelable: true,
      }),
    );
    const paste = stage.seen(index).pastes.at(-1);
    if (!paste) throw new Error("nobody was asked about the paste");
    stage.insert(index, paste);
    await until(
      () => stage.feed(index).parsed - before >= bytes,
      "the paste was not echoed",
    );
    return round(performance.now() - start);
  },

  /**
   * Give a pane a minute of new colours, under the limit of the colour guard in
   * each second, as fast as they can be drawn.
   */
  async drip(index: number, minute: number, perSecond: number) {
    const { view } = at(index);
    const guard = new ColorGuard();
    const encoder = new TextEncoder();
    let color = index * 2 ** 20 + minute * 60 * perSecond;
    let most = 0;
    for (let second = 0; second < 60; second++) {
      let text = "";
      for (let i = 0; i < perSecond; i++, color++)
        text += `\x1b[38;2;${color & 255};${(color >> 8) & 255};${(color >> 16) & 255}mword `;
      const bytes = guard.filter(encoder.encode(text), second * 1000);
      await new Promise<void>((resolve) => view.term.write(bytes, resolve));
      most = Math.max(most, graphics.pixels);
      // All of it fits on the screen and is drawn, or nothing would be kept.
      await nextPaint(view.term);
    }
    return { most_pixels: most, activations: guard.activations };
  },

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
      page_rtt_p50_ms: percentile(times, 50),
      page_rtt_p95_ms: percentile(times, 95),
      page_rtt_p99_ms: percentile(times, 99),
      page_rtt_samples: times.length,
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

/**
 * What to do without being told, for starts that are timed: nobody can look
 * into an app then without slowing it down. It is in the user's own words about
 * themselves, which is the one text that a page can read before anything else.
 */
export interface Plan {
  /** Terminals to show, and how many of them print nothing any more. */
  show: string[];
  quiet: number;
  fontSize: number;
  /** A terminal that writes down what is typed into it. */
  report: string;
}

export interface Started {
  /** Wall-clock times. */
  page_at: number;
  script_at: number;
  connected_at: number;
  planned_at: number;
  attached_at: number[];
  painted_at: number[];
  screens: Cell[][][];
  contexts: number;
  errors: string[];
}

async function followPlan(): Promise<void> {
  await new Promise<void>((resolve) =>
    window.goober.onStatus(({ state }) => state === "connected" && resolve()),
  );
  const connected_at = epoch();
  const profile = (await stage.call("profile.get")) as {
    value: { about: { text: string } | null };
  };
  const about = profile.value.about?.text ?? "";
  if (!about.startsWith("{")) return;
  // A window that is covered draws nothing, and its times mean nothing.
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) errors.push("the window was hidden");
  });
  const plan = JSON.parse(about) as Plan;
  const planned_at = epoch();
  const { fontSize } = plan;
  const panes = plan.show.map((id) => stage.mount(id, { fontSize }));
  const attached_at = await Promise.all(
    panes.map(async (pane) => {
      await until(() => stage.state(pane).is !== "opening", "no screen");
      return epoch();
    }),
  );
  const painted_at = await Promise.all(
    panes.map((pane) => stage.painted(pane)),
  );
  const report: Started = {
    page_at: performance.timeOrigin,
    script_at: started,
    connected_at,
    planned_at,
    attached_at,
    painted_at,
    screens: panes.slice(0, plan.quiet).map((pane) => stage.cells(pane)),
    contexts: contexts.max,
    errors,
  };
  const data = `${JSON.stringify(report)}\n`;
  for (let at = 0; at < data.length; at += 100_000)
    await stage.call("terminal.input", {
      id: plan.report,
      data: data.slice(at, at + 100_000),
    });
}

followPlan().catch((error) => errors.push(String(error)));
