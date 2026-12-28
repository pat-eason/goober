// Colours for code. This is all of it that others need: give a text and its
// language, and get where each kind of thing in it begins and ends. It has no
// elements and no markup in it: whoever draws the text makes text of each piece.
//
//   languageOfFile("src/pay.ts")          the language of a file, or undefined
//   languageOf("ts title=\"pay.ts\"")     the same for the fence of a block
//   highlight(text, language)             all of a text at once
//   goOn(text, language, open)            a text that comes in pieces
//   highlightRows(rows, language)         a file or a change, line by line
//   pieces(text, spans)                   what to draw
//
// An editor can use the same: it has lines, and what is open before each.

import { parts } from "../shell/hidden.ts";
import { BLOCK, type Language } from "./languages.ts";
import { type Kind, type Open, type Scanned, type Span, scan } from "./scan.ts";

export { languageOf, languageOfFile } from "./languages.ts";
export type { Kind, Language, Open, Scanned, Span };

/** Characters. A longer text is shown without colours. */
export const LONGEST_TEXT = 200 * 1024;

const NONE: readonly Span[] = [];

/** A piece of a text, which begins in `open` and has whole lines. */
export function goOn(
  text: string,
  language: Language,
  open: Open | undefined,
): Scanned {
  const spans: Span[] = [];
  let now = open;
  for (let from = 0; from < text.length; ) {
    const end = text.indexOf("\n", from);
    const to = end < 0 ? text.length : end;
    const line = scan(text.slice(from, to), language, now);
    for (const { start, end, kind } of line.spans)
      spans.push({ start: from + start, end: from + end, kind });
    now = line.open;
    from = to + 1;
  }
  return { spans, open: now };
}

export const highlight = (text: string, language: Language): readonly Span[] =>
  text.length > LONGEST_TEXT ? NONE : goOn(text, language, undefined).spans;

/** What is looked at of the row of a file or a change. */
interface Row {
  kind: "line" | "added" | "removed" | "part";
  text: string;
}

/** What a part of a change begins in: often it is the middle of a comment. */
const isInComment = (row: Row | undefined, language: Language): boolean =>
  row !== undefined &&
  /^\s{0,200}\*(?:[\s/]|$)/.test(row.text) &&
  language.quotes.get("/")?.includes(BLOCK) === true;

/**
 * For each row what is in it. In a change there are two texts, the one before and
 * the one now, and a comment can begin in only one of them.
 */
export function highlightRows(
  rows: readonly Row[],
  language: Language | undefined,
): readonly (readonly Span[])[] {
  let left = LONGEST_TEXT;
  for (const { text } of rows) left -= text.length + 1;
  if (language === undefined || left < 0) return [];
  let before: Open | undefined;
  let now: Open | undefined;
  return rows.map(({ kind, text }, at) => {
    if (kind === "part") {
      const comment: Open = {
        what: "quote",
        quote: BLOCK,
        depth: 0,
        under: undefined,
      };
      now = isInComment(rows[at + 1], language) ? comment : undefined;
      before = now;
      return NONE;
    }
    if (kind === "removed") {
      const found = scan(text, language, before);
      before = found.open;
      return found.spans;
    }
    const isBoth = before === now;
    const found = scan(text, language, now);
    if (kind === "line")
      before = isBoth ? found.open : scan(text, language, before).open;
    now = found.open;
    return found.spans;
  });
}

export interface Piece {
  text: string;
  /** Undefined for whatever has no colour. */
  kind: Kind | undefined;
  /** A character that nobody can see, by its name: `U+202E`. */
  isHidden: boolean;
}

/** The text in pieces of one colour each. `keep` is for `parts`. */
export function pieces(
  text: string,
  spans: readonly Span[],
  keep?: string,
): Piece[] {
  const found: Piece[] = [];
  let at = 0;
  let next = 0;
  for (const part of parts(text, keep)) {
    if (typeof part !== "string") {
      found.push({ text: part.hidden, kind: undefined, isHidden: true });
      at += part.length;
      continue;
    }
    const end = at + part.length;
    while (at < end) {
      while ((spans[next]?.end ?? Number.POSITIVE_INFINITY) <= at) next++;
      const span = spans[next];
      const isIn = span !== undefined && span.start <= at;
      const to = Math.min(end, isIn ? span.end : (span?.start ?? end));
      found.push({
        text: text.slice(at, to),
        kind: isIn ? span.kind : undefined,
        isHidden: false,
      });
      at = to;
    }
  }
  return found;
}
