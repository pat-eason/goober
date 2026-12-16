// One terminal: an xterm.js view fed through a message port, with credit.

import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { ColorGuard } from "../../src/renderer/terminal/emulator/color-guard.ts";
import {
  type Cell,
  ENDED,
  type FromPane,
  type ScreenCells,
  sleep,
  type ToPane,
  type Variant,
} from "../shared.ts";

/** Bytes the engine may send ahead of what xterm.js has parsed. */
const CREDIT_WINDOW = 512 * 1024;
/** Parsed bytes are handed back as credit in pieces of at least this size. */
const CREDIT_STEP = 64 * 1024;

/** History the engine replays on attach (D26). */
const SCROLLBACK = 2000;

/**
 * What a program asks and only the engine may answer. `CSI > c` is missing on
 * purpose: these are printed by `echo`, which also prints the engine's answer,
 * and that answer is itself such a question, so it would go round forever.
 */
export const QUERIES =
  "\x1b[c\x1b[5n\x1b[6n\x1b[?6n\x1b[4$p\x1b[?2026$p\x1bP$qm\x1b\\";
export const QUERY_COUNT = 7;

/** Called after a piece of live output was parsed. */
type ParsedListener = (bytes: number, at: number) => void;

export class Pane {
  readonly term: Terminal;
  readonly id: number;
  /** Resolves with the time its first content was on screen. */
  readonly firstPaint: Promise<number>;
  readonly ended: Promise<void>;
  /** Queries in live output that xterm.js was kept from answering. */
  swallowed = 0;
  onParsed: ParsedListener = () => {};
  readonly guard: ColorGuard | undefined;
  /** Time spent in the guard, and the output it looked at. */
  guardMs = 0;
  guardedBytes = 0;

  readonly #port: MessagePort;
  #snapshotLeft = -1;
  #ended = false;
  #unacknowledged = 0;
  #pending = 0;
  readonly #resolvePaint: (at: number) => void;
  readonly #resolveEnded: () => void;
  readonly #creditDelay: number;

  constructor(
    id: number,
    port: MessagePort,
    place: HTMLElement,
    fontSize: number,
    creditDelay: number,
    variant: Variant,
  ) {
    this.id = id;
    this.#port = port;
    this.#creditDelay = creditDelay;
    this.guard = variant.no_guard ? undefined : new ColorGuard();
    const paint = Promise.withResolvers<number>();
    const ended = Promise.withResolvers<void>();
    this.firstPaint = paint.promise;
    this.#resolvePaint = paint.resolve;
    this.ended = ended.promise;
    this.#resolveEnded = ended.resolve;

    this.term = new Terminal({
      cols: 120,
      rows: 40,
      fontSize,
      fontFamily: "Menlo, monospace",
      scrollback: SCROLLBACK,
    });
    this.#silence();
    this.term.open(place);
    if (!variant.dom) this.term.loadAddon(new WebglAddon());
    this.term.onData((input) => this.#send({ input }));
    this.term.onBinary((input) => this.#send({ input }));
    port.onmessage = ({ data }) => this.#receive(data as ToPane);
  }

  #send(message: FromPane): void {
    this.#port.postMessage(message);
  }

  /** The engine is the only one that answers queries. */
  #silence(): void {
    const swallow = () => {
      this.swallowed += 1;
      return true;
    };
    const { parser } = this.term;
    parser.registerCsiHandler({ final: "c" }, swallow);
    parser.registerCsiHandler({ prefix: ">", final: "c" }, swallow);
    parser.registerCsiHandler({ final: "n" }, swallow);
    parser.registerCsiHandler({ prefix: "?", final: "n" }, swallow);
    parser.registerCsiHandler({ intermediates: "$", final: "p" }, swallow);
    parser.registerCsiHandler(
      { prefix: "?", intermediates: "$", final: "p" },
      swallow,
    );
    parser.registerDcsHandler({ intermediates: "$", final: "q" }, swallow);
    // These also set colours, so only the question is swallowed.
    for (const code of [4, 10, 11, 12])
      parser.registerOscHandler(code, (data) =>
        data.split(";").includes("?") ? swallow() : false,
      );
  }

  #receive(message: ToPane): void {
    if (message === ENDED) {
      this.#ended = true;
      this.#write(this.guard?.flush() ?? new Uint8Array(0), () => {});
      return;
    }
    if (!(message instanceof Uint8Array)) {
      this.#snapshotLeft = message.snapshot_bytes;
      this.term.resize(message.cols, message.rows);
      this.#send({ credit: CREDIT_WINDOW });
      return;
    }
    const snapshot = Math.min(this.#snapshotLeft, message.length);
    if (snapshot > 0) {
      this.#snapshotLeft -= snapshot;
      const completes = this.#snapshotLeft === 0;
      // Not guarded: however long it is, only its last screen gets drawn.
      this.#write(message.subarray(0, snapshot), () => {
        if (completes) void this.nextPaint().then(this.#resolvePaint);
      });
    }
    const live = message.length - snapshot;
    if (live === 0) return;
    const start = performance.now();
    const output = message.subarray(snapshot);
    const bytes = this.guard?.filter(output, start) ?? output;
    this.guardMs += performance.now() - start;
    this.guardedBytes += live;
    this.#write(bytes, () => {
      this.#acknowledge(live);
      this.onParsed(live, performance.now());
    });
  }

  /** `parsed` runs when xterm.js has parsed these bytes, not before. */
  #write(bytes: Uint8Array, parsed: () => void): void {
    this.#pending += 1;
    this.term.write(bytes, () => {
      this.#pending -= 1;
      parsed();
      if (this.#ended && this.#pending === 0) this.#resolveEnded();
    });
  }

  #acknowledge(bytes: number): void {
    this.#unacknowledged += bytes;
    if (this.#unacknowledged < CREDIT_STEP) return;
    const credit = this.#unacknowledged;
    this.#unacknowledged = 0;
    if (this.#creditDelay > 0)
      setTimeout(() => this.#send({ credit }), this.#creditDelay);
    else this.#send({ credit });
  }

  /**
   * When the next drawing of `row` (any row if left out) is on screen.
   *
   * xterm.js draws inside an animation frame and reports it right after the
   * draw calls. That frame is shown at the earliest when the next one begins,
   * so the start of the next frame is the time returned.
   */
  nextPaint(row?: number): Promise<number> {
    return new Promise((resolve) => {
      const rendered = this.term.onRender(({ start, end }) => {
        if (row !== undefined && (row < start || row > end)) return;
        rendered.dispose();
        requestAnimationFrame(() => resolve(performance.now()));
      });
    });
  }

  /**
   * Draw everything again and look at the picture: how many characters should
   * be visible, and how many of those are not there. Cells that were parsed
   * prove nothing about that. A pane that does not draw misses all of them.
   */
  async checkPicture(): Promise<{ visible: number; missing: number }> {
    const picture = await this.#picture();
    const { cols, rows } = this.term;
    let visible = 0;
    let missing = 0;
    for (const [y, row] of this.cells().entries())
      for (const [x, [text, color]] of row.entries()) {
        if (text.trim() === "" || !isBright(color)) continue;
        visible += 1;
        if (!picture || !hasInk(picture, x / cols, y / rows, cols, rows))
          missing += 1;
      }
    return { visible, missing };
  }

  #picture(): Promise<ImageData | undefined> {
    const canvases = this.term.element?.querySelectorAll("canvas") ?? [];
    // The one that is not 2D is drawn with WebGL.
    const canvas = [...canvases].find((c) => c.getContext("2d") === null);
    return new Promise((resolve) => {
      if (!canvas) return resolve(undefined);
      const { width, height } = canvas;
      const timer = setTimeout(() => {
        rendered.dispose();
        resolve(undefined);
      }, 2000);
      const last = this.term.rows - 1;
      const rendered = this.term.onRender(({ start, end }) => {
        if (start > 0 || end < last) return;
        rendered.dispose();
        clearTimeout(timer);
        // The picture is only there until this frame ends.
        const copy = new OffscreenCanvas(width, height).getContext("2d");
        copy?.drawImage(canvas, 0, 0);
        resolve(copy?.getImageData(0, 0, width, height));
      });
      this.term.refresh(0, last);
    });
  }

  /** The visible screen, in the form the engine uses. */
  cells(): Cell[][] {
    const buffer = this.term.buffer.active;
    const rows: Cell[][] = [];
    for (let y = 0; y < this.term.rows; y++) {
      const line = buffer.getLine(buffer.baseY + y);
      if (!line) throw new Error(`no line ${y}`);
      const row: Cell[] = [];
      for (let x = 0; x < this.term.cols; x++) {
        const cell = line.getCell(x);
        if (!cell) throw new Error(`no cell ${x}`);
        const color = (isDefault: boolean, isRgb: boolean, value: number) => {
          if (isDefault) return null;
          return isRgb ? `#${value.toString(16).padStart(6, "0")}` : value;
        };
        const set = [
          cell.isBold(),
          cell.isDim(),
          cell.isItalic(),
          cell.isUnderline(),
          cell.isInverse(),
          cell.isInvisible(),
          cell.isStrikethrough(),
        ];
        row.push([
          cell.getChars() || (cell.getWidth() === 0 ? "" : " "),
          color(cell.isFgDefault(), cell.isFgRGB(), cell.getFgColor()),
          color(cell.isBgDefault(), cell.isBgRGB(), cell.getBgColor()),
          set.reduce((bits, on, bit) => bits | ((on ? 1 : 0) << bit), 0),
        ]);
      }
      rows.push(row);
    }
    return rows;
  }
}

/** Bright enough on black to be found in the picture. */
function isBright(color: Cell[1]): boolean {
  if (typeof color !== "string") return color === null;
  const value = Number.parseInt(color.slice(1), 16);
  return Math.max(value >> 16, (value >> 8) & 0xff, value & 0xff) >= 96;
}

/** Whether any pixel of one cell is not black. `left` and `top` are shares. */
function hasInk(
  { data, width, height }: ImageData,
  left: number,
  top: number,
  cols: number,
  rows: number,
): boolean {
  const x0 = Math.round(left * width);
  const y0 = Math.round(top * height);
  const x1 = Math.round(left * width + width / cols);
  const y1 = Math.round(top * height + height / rows);
  for (let y = y0; y < y1; y++)
    for (let x = x0; x < x1; x++) {
      const at = 4 * (y * width + x);
      const [red = 0, green = 0, blue = 0] = data.subarray(at, at + 3);
      if (Math.max(red, green, blue) > 12) return true;
    }
  return false;
}

/**
 * Cells that differ, plus one if the cursor is somewhere else. Without colours
 * it compares the text and the attributes, which the colour guard must keep.
 */
export function countDifferences(
  pane: Pane,
  engine: ScreenCells,
  withColors = true,
): number {
  const ours = pane.cells();
  if (engine.rows !== ours.length || engine.cols !== ours[0]?.length)
    return engine.rows * engine.cols;
  const key = (cell: Cell | undefined) =>
    JSON.stringify(withColors ? cell : [cell?.[0], cell?.[3]]);
  let count = 0;
  for (const [y, row] of engine.cells.entries())
    for (const [x, cell] of row.entries())
      if (key(cell) !== key(ours[y]?.[x])) count += 1;
  const { cursorX, cursorY } = pane.term.buffer.active;
  const moved = engine.cursor.row !== cursorY || engine.cursor.col !== cursorX;
  return count + (moved ? 1 : 0);
}

/**
 * Compare a pane with the engine. A program that repaints once a second can
 * do so between the two readings. The first row says which picture it is, so a
 * difference counts once it is seen twice with that row equal on both sides.
 */
export async function difference(pane: Pane): Promise<number> {
  let seen = 0;
  for (let attempt = 0; ; attempt++) {
    const engine = await window.bench.screen(pane.id);
    const count = countDifferences(pane, engine);
    const samePicture =
      JSON.stringify(engine.cells[0]) === JSON.stringify(pane.cells()[0]);
    if (samePicture) seen += 1;
    if (count === 0 || seen === 2 || attempt === 9) return count;
    await sleep(50);
  }
}
