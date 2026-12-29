// Looks for a text in all lines of a file, or of a change. Only few of them are in the
// page, so it is found in the rows, and marked in those that are drawn.

import { beside, Finding } from "../find/finder.ts";
import { bringInto, Marks } from "../find/marks.ts";
import { placesOf } from "../find/text.ts";
import { lineOf, type Row } from "./data/lines.ts";

/** What there is to look through, as it is drawn now. */
export interface InView {
  body: HTMLElement;
  rows: readonly Row[];
  /** The first row on display. */
  first: () => number;
  /** Bring a row there, with what is above it. */
  goTo: (row: number) => void;
}

interface At {
  row: number;
  /** The so-manieth in that row, from 0. */
  nth: number;
}

/** As it is drawn. */
const shownOf = ({ kind, text }: Row): string =>
  kind === "part"
    ? ""
    : lineOf(text)[0]
        .map(({ text }) => text)
        .join("");

export class RowsFinder extends Finding {
  readonly way = 1;
  #view: InView | undefined;
  #marks: Marks | undefined;
  #all: At[] = [];
  /** Which one is in front. */
  #at: number | undefined;
  /** What they were found in, to look again when that is another. */
  #of: { rows: readonly Row[]; text: string } | undefined;

  /** After each drawing, also while nobody looks for anything. */
  draw(view: InView): void {
    this.#view = view;
    if (this.text === "" || this.#of?.rows === view.rows) return;
    const front = this.#at === undefined ? undefined : this.#all[this.#at];
    const wasEmpty = this.#of?.rows.length === 0;
    this.#look();
    // The same one, as far as anybody can tell after the file has changed. Or the
    // first one, when none was there before.
    this.#at = this.#from(front?.row ?? view.first());
    // The text was typed before there were any lines, so nobody reads them yet.
    if (wasEmpty) this.#bring();
    this.#show();
  }

  focus(): void {
    this.#view?.body.focus({ preventScroll: true });
  }

  go(text: string, by: 1 | -1 | 0): void {
    if (text === "") {
      this.end();
      return;
    }
    const front = this.#at === undefined ? undefined : this.#all[this.#at];
    this.text = text;
    this.#look();
    const { length: count } = this.#all;
    if (count === 0) this.#at = undefined;
    else if (by === 0 || this.#at === undefined)
      this.#at = this.#from(front?.row ?? this.#view?.first() ?? 0);
    else this.#at = beside(this.#at, by, count);
    this.#show();
    this.#bring();
  }

  override end(): void {
    this.#marks?.end();
    this.#marks = undefined;
    this.#all = [];
    this.#at = undefined;
    this.#of = undefined;
    super.end();
  }

  #look(): void {
    const rows = this.#view?.rows ?? [];
    if (this.#of?.rows === rows && this.#of.text === this.text) return;
    this.#of = { rows, text: this.text };
    this.#all = rows.flatMap((it, row) =>
      placesOf(shownOf(it), this.text).map((_, nth) => ({ row, nth })),
    );
  }

  /** The first one from this row on, and else the first of all. */
  #from(row: number): number | undefined {
    if (this.#all.length === 0) return undefined;
    return Math.max(
      0,
      this.#all.findIndex((it) => it.row >= row),
    );
  }

  #show(): Range | undefined {
    const { body } = this.#view ?? {};
    if (!body) return undefined;
    this.#marks ??= new Marks(body, ".view-text");
    const front = this.#at === undefined ? undefined : this.#all[this.#at];
    this.tell({ count: this.#all.length, at: this.#at, is: "all" });
    return this.#marks.show(
      this.text,
      front && { in: `[data-row="${front.row}"]`, at: front.nth },
    );
  }

  /** It can be far away, and then it is drawn only after its row was gone to. */
  #bring(): void {
    const view = this.#view;
    const front = this.#at === undefined ? undefined : this.#all[this.#at];
    if (!view || !front) return;
    const range = this.#show();
    if (range && view.body.querySelector(`[data-row="${front.row}"]`)) {
      bringInto(range, view.body);
      return;
    }
    view.goTo(front.row);
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        const range = this.#show();
        if (range) bringInto(range, view.body);
      }),
    );
  }
}
