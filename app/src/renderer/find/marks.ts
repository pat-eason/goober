// Marks every place of a text in a part of the page, and one of them as the one in
// front. The browser draws them over the text, so nothing in the page changes: no
// element comes in between, and what is selected or read out stays as it is.

import { placesOf } from "./text.ts";

/** Which one is in front: the so-manieth in the first element of this kind. */
export interface Front {
  in: string;
  at: number;
}

// One for the whole window, and everybody who marks something puts it in there.
function named(name: string, priority: number): Highlight {
  const known = CSS.highlights.get(name);
  if (known) return known;
  const made = new Highlight();
  made.priority = priority;
  CSS.highlights.set(name, made);
  return made;
}

/** Looking again takes no more of the time than one part in this many. */
const RARELY = 10;

export class Marks {
  readonly #root: HTMLElement;
  readonly #pieces: string;
  readonly #marks = named("found", 0);
  readonly #fronts = named("found-front", 1);
  readonly #changes = new MutationObserver(() => this.#soon());
  #text = "";
  #front: Front | undefined;
  #drawn: Range[] = [];
  #range: Range | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #took = 0;

  /** `pieces` are the elements that a text is not longer than. */
  constructor(root: HTMLElement, pieces: string) {
    this.#root = root;
    this.#pieces = pieces;
    this.#changes.observe(root, {
      childList: true,
      subtree: true,
      characterData: true,
    });
  }

  /**
   * Mark these now, and whatever comes into the page later. Gives the one in front,
   * if it is there.
   */
  show(text: string, front: Front | undefined): Range | undefined {
    this.#text = text;
    this.#front = front;
    this.#draw();
    return this.#range;
  }

  end(): void {
    this.#changes.disconnect();
    clearTimeout(this.#timer);
    this.#clear();
  }

  #soon(): void {
    this.#timer ??= setTimeout(() => {
      this.#timer = undefined;
      this.#draw();
    }, this.#took * RARELY);
  }

  #clear(): void {
    for (const range of this.#drawn) this.#marks.delete(range);
    if (this.#range) this.#fronts.delete(this.#range);
    this.#drawn = [];
    this.#range = undefined;
  }

  #draw(): void {
    const began = performance.now();
    this.#clear();
    if (this.#text !== "")
      for (const piece of this.#root.querySelectorAll(this.#pieces))
        this.#drawn.push(...rangesIn(piece, this.#pieces, this.#text));
    for (const range of this.#drawn) this.#marks.add(range);
    if (this.#front) {
      const inside = this.#root.querySelector(this.#front.in);
      const its = this.#drawn.filter((it) =>
        inside?.contains(it.startContainer),
      );
      // What is on the page can be a little less than what was counted.
      this.#range = its[this.#front.at] ?? its.at(-1);
      if (this.#range) this.#fronts.add(this.#range);
    }
    this.#took = performance.now() - began;
  }
}

/** A piece can have others in it, and each has only what is in none of those. */
export function rangesIn(
  piece: Element,
  pieces: string,
  wanted: string,
): Range[] {
  const nodes: Text[] = [];
  const walker = document.createTreeWalker(piece, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode())
    if (node.parentElement?.closest(pieces) === piece) nodes.push(node as Text);
  const text = nodes.map(({ data }) => data).join("");
  /** Where the character at `at` is. Those asked for come one after the other. */
  let [index, before] = [0, 0];
  const place = (at: number, isEnd: boolean): [Text, number] => {
    for (;;) {
      const node = nodes[index] as Text;
      const { length } = node.data;
      const isIn = at - before < length || (isEnd && at - before === length);
      if (isIn || index === nodes.length - 1) return [node, at - before];
      before += length;
      index += 1;
    }
  };
  return placesOf(text, wanted).map((at) => {
    const range = new Range();
    range.setStart(...place(at, false));
    range.setEnd(...place(at + wanted.length, true));
    return range;
  });
}

/** Room for the field above it, and for what comes after it below. */
const EDGE = 72;

/**
 * Move what scrolls so far that this can be seen. Whoever sees it already keeps
 * their place.
 */
export function bringInto(range: Range, scroller: HTMLElement): void {
  const it = range.getBoundingClientRect();
  const box = scroller.getBoundingClientRect();
  const isHigh = it.top < box.top + EDGE;
  if (isHigh || it.bottom > box.bottom - EDGE / 2)
    scroller.scrollTop += it.top - box.top - box.height / 3;
  if (it.left < box.left || it.right > box.right)
    scroller.scrollLeft += it.left - box.left - box.width / 3;
}
