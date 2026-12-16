// One terminal: an xterm.js view fed through a message port, with credit.

import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { ColorGuard } from "../../src/renderer/terminal/emulator/color-guard.ts";
import {
  type BenchApi,
  type Cell,
  ENDED,
  type FromPane,
  type ScreenCells,
  sleep,
  type ToPane,
  type Variant,
} from "../shared.ts";
import { cellsOf, checkPicture, nextPaint } from "./picture.ts";

declare global {
  interface Window {
    bench: BenchApi;
  }
}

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

  nextPaint(row?: number): Promise<number> {
    return nextPaint(this.term, row);
  }

  checkPicture(): Promise<{ visible: number; missing: number }> {
    return checkPicture(this.term);
  }

  cells(): Cell[][] {
    return cellsOf(this.term);
  }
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
