// Looks for a text in what a terminal has printed, as far as it can be scrolled back
// to. The one in front is selected, so it can be copied, and the others are marked.

import type {
  IBufferRange,
  IDecoration,
  IDisposable,
  Terminal,
} from "@xterm/xterm";
import { beside, Finding } from "../../find/finder.ts";
import { placesOf } from "../../find/text.ts";
import { lineFrom } from "../input/links.ts";

/** Those above the first row on display and below the last one, to be marked too. */
const MARKED = 200;
/** Output can come all the time, and then it is looked through this often. */
const AGAIN_MS = 300;
/** Rows at the upper edge that the field for it can lie over. */
const COVERED = 2;

/** What they are marked with. `front` is one that a text can be read on. */
export interface Marking {
  others: string;
  front: string;
  inFront: string;
}

export class TerminalFinder extends Finding {
  readonly way = -1;
  readonly #term: Terminal;
  readonly #colours: () => Marking;
  readonly #toKeyboard: () => void;
  #all: IBufferRange[] = [];
  #marks: IDecoration[] = [];
  #hears: IDisposable[] = [];
  #timer: ReturnType<typeof setTimeout> | undefined;

  constructor(term: Terminal, colours: () => Marking, toKeyboard: () => void) {
    super();
    this.#term = term;
    this.#colours = colours;
    this.#toKeyboard = toKeyboard;
  }

  override selected(): string {
    return this.#term.getSelection();
  }

  focus(): void {
    this.#toKeyboard();
  }

  go(text: string, by: 1 | -1 | 0): void {
    if (text === "") {
      this.end();
      return;
    }
    this.text = text;
    this.#listen();
    this.#look();
    const { length: count } = this.#all;
    if (count === 0) {
      this.#term.clearSelection();
      this.#draw();
      return;
    }
    const now = this.#front();
    const at =
      now === undefined
        ? this.#nearest()
        : by === 0
          ? now
          : beside(now, by, count);
    this.#select(this.#all[at] as IBufferRange);
    this.#draw();
  }

  override end(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    for (const it of this.#hears.splice(0)) it.dispose();
    this.#all = [];
    this.#unmark();
    super.end();
  }

  /** For as long as somebody looks for something, so that nothing else costs. */
  #listen(): void {
    if (this.#hears.length > 0) return;
    const term = this.#term;
    const again = () => {
      this.#timer ??= setTimeout(() => {
        this.#timer = undefined;
        this.#look();
        this.#draw();
      }, AGAIN_MS);
    };
    this.#hears = [
      term.onWriteParsed(again),
      term.onScroll(again),
      term.onResize(again),
      term.onSelectionChange(again),
      term.buffer.onBufferChange(again),
    ];
  }

  #look(): void {
    const { active } = this.#term.buffer;
    this.#all = [];
    for (let row = 0; row < active.length; ) {
      const line = lineFrom(this.#term, row, active.length);
      for (const at of placesOf(line.text, this.text)) {
        const range = line.rangeOf(at, this.text.length);
        if (range) this.#all.push(range);
      }
      row += Math.max(1, line.rows);
    }
  }

  /** The one that is selected. A shorter text can have begun there. */
  #front(): number | undefined {
    const start = this.#term.getSelectionPosition()?.start;
    if (start === undefined) return undefined;
    // This is counted from 0, and a range from 1.
    const at = this.#all.findIndex(
      (it) => it.start.x === start.x + 1 && it.start.y === start.y + 1,
    );
    return at < 0 ? undefined : at;
  }

  /**
   * The last one that isn't below where the user is: what is selected, or the end of
   * what is on display. Without any it is the first of all.
   */
  #nearest(): number {
    const { viewportY } = this.#term.buffer.active;
    const start = this.#term.getSelectionPosition()?.start;
    const last = start ? start.y + 1 : viewportY + this.#term.rows;
    return Math.max(
      0,
      this.#all.findLastIndex(({ start }) => start.y <= last),
    );
  }

  #select({ start, end }: IBufferRange): void {
    const { cols, rows, buffer } = this.#term;
    const length = (end.y - start.y) * cols + end.x - start.x + 1;
    this.#term.select(start.x - 1, start.y - 1, length);
    const { viewportY } = buffer.active;
    const row = start.y - 1 - viewportY;
    const isCovered = row < COVERED && viewportY > 0;
    if (isCovered || row >= rows)
      this.#term.scrollToLine(Math.max(0, start.y - 1 - Math.floor(rows / 3)));
  }

  #unmark(): void {
    for (const mark of this.#marks.splice(0)) {
      mark.marker.dispose();
      mark.dispose();
    }
  }

  #draw(): void {
    this.#unmark();
    const { active } = this.#term.buffer;
    const { cols, rows } = this.#term;
    const from = active.viewportY - MARKED;
    const to = active.viewportY + rows + MARKED;
    const cursor = active.baseY + active.cursorY;
    const { others, front, inFront } = this.#colours();
    const at = this.#front();
    for (const [index, { start, end }] of this.#all.entries()) {
      if (end.y < from || start.y > to) continue;
      for (let y = start.y; y <= end.y; y++) {
        const x = y === start.y ? start.x - 1 : 0;
        const width = (y === end.y ? end.x : cols) - x;
        // A program that draws the whole screen itself has no room for these.
        const marker = this.#term.registerMarker(y - 1 - cursor);
        const mark =
          marker &&
          this.#term.registerDecoration({
            ...{ marker, x, width },
            ...(index === at
              ? {
                  backgroundColor: front,
                  foregroundColor: inFront,
                  // Above the colour of what is selected.
                  layer: "top",
                }
              : { backgroundColor: others }),
          });
        if (mark) this.#marks.push(mark);
      }
    }
    this.tell({ count: this.#all.length, at, is: "all" });
  }
}
