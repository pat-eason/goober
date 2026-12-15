// One terminal: an xterm.js view fed through a message port, with credit.

import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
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
      if (this.#pending === 0) this.#resolveEnded();
      return;
    }
    if (!(message instanceof Uint8Array)) {
      this.#snapshotLeft = message.snapshot_bytes;
      this.term.resize(message.cols, message.rows);
      this.#send({ credit: CREDIT_WINDOW });
      return;
    }
    const snapshot = Math.min(this.#snapshotLeft, message.length);
    this.#snapshotLeft -= snapshot;
    const completes = snapshot > 0 && this.#snapshotLeft === 0;
    const live = message.length - snapshot;
    this.#pending += 1;
    // The callback runs when xterm.js has parsed these bytes, not before.
    this.term.write(message, () => {
      this.#pending -= 1;
      if (completes) void this.nextPaint().then(this.#resolvePaint);
      if (live > 0) {
        this.#acknowledge(live);
        this.onParsed(live, performance.now());
      }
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

/** Cells that differ, plus one if the cursor is somewhere else. */
export function countDifferences(pane: Pane, engine: ScreenCells): number {
  const ours = pane.cells();
  if (engine.rows !== ours.length || engine.cols !== ours[0]?.length)
    return engine.rows * engine.cols;
  let count = 0;
  for (const [y, row] of engine.cells.entries())
    for (const [x, cell] of row.entries())
      if (JSON.stringify(cell) !== JSON.stringify(ours[y]?.[x])) count += 1;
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
