// The colours of code that is still being written. It comes in pieces, of which
// only the last one can change, so only that one is looked at again.

import {
  goOn,
  type Language,
  LONGEST_TEXT,
  type Scanned,
  type Span,
} from "./highlight.ts";

export class Painter {
  #language: Language | undefined;
  readonly #painted: (Scanned & { text: string })[] = [];

  /** What is in each of the pieces. The same as last time where it can be. */
  paint(
    pieces: readonly string[],
    language: Language | undefined,
  ): readonly (readonly Span[])[] {
    let length = 0;
    for (const piece of pieces) length += piece.length;
    if (language === undefined || length > LONGEST_TEXT) return [];
    if (language !== this.#language) this.#painted.length = 0;
    this.#language = language;
    for (const [at, text] of pieces.entries()) {
      if (this.#painted[at]?.text === text) continue;
      // What comes after it can begin in something else now.
      this.#painted.length = at;
      const { open } = this.#painted[at - 1] ?? {};
      this.#painted.push({ text, ...goOn(text, language, open) });
    }
    this.#painted.length = pieces.length;
    return this.#painted.map(({ spans }) => spans);
  }
}
