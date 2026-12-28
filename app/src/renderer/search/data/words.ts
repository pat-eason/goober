// Finding words in the texts that the page has itself, such as the names of the
// settings. Everything else is found by the engine, and this is as close to how
// it does that as a user can notice: docs/PROTOCOL.md, "What to type".

import type { Mark, MarkedText } from "@goober/protocol";

/** Of what is typed, the rest is ignored. The same numbers as the engine's. */
export const MOST_WORDS = 8;
const MOST_CHARACTERS = 256;

/** Letters and digits, with the accents on them. The rest separates words. */
const WORD = /[\p{L}\p{N}][\p{L}\p{N}\p{M}]*/gu;

/** Written without spaces, so a word can begin anywhere. */
const SPACELESS =
  /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}\p{Script=Lao}\p{Script=Khmer}\p{Script=Myanmar}]/u;

/** Case and accents make no difference. */
const fold = (text: string): string =>
  text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** The words that somebody types, ready to be looked for. */
export const typedWords = (text: string): string[] =>
  (text.slice(0, MOST_CHARACTERS).match(WORD) ?? [])
    .slice(0, MOST_WORDS)
    .map(fold);

/** Whether there are words that nobody looks for. */
export const hasTooManyWords = (text: string): boolean =>
  text.length > MOST_CHARACTERS || (text.match(WORD) ?? []).length > MOST_WORDS;

interface Word {
  /** Where it is in the text. */
  start: number;
  written: string;
  folded: string;
}

/** A text that is looked through again and again. */
export class Searchable {
  readonly text: string;
  readonly #words: readonly Word[];

  constructor(text: string) {
    this.text = text;
    this.#words = [...text.matchAll(WORD)].map(({ 0: written, index }) => ({
      start: index,
      written,
      folded: fold(written),
    }));
  }

  /** Whether it is these words and nothing else. */
  is(words: readonly string[]): boolean {
    return (
      words.length > 0 &&
      words.length === this.#words.length &&
      words.every((word, at) => this.#words[at]?.folded === word)
    );
  }

  /** Whether whoever types these words can be on the way to all of it. */
  begins(words: readonly string[]): boolean {
    const last = words.length - 1;
    const isThere = (word: string, at: number): boolean => {
      const folded = this.#words[at]?.folded ?? "";
      return at < last ? folded === word : folded.startsWith(word);
    };
    return words.length > 0 && words.every(isThere);
  }

  /** Whether one of its words begins like this one. */
  has(word: string): boolean {
    return this.#words.some(({ folded }) => placeIn(folded, word) >= 0);
  }

  hasAll(words: readonly string[]): boolean {
    return words.length > 0 && words.every((word) => this.has(word));
  }

  /** What somebody meant whose finger slipped once, if it is one of its words. */
  meantBy(word: string): string | undefined {
    if (word.length < LONG) return undefined;
    for (const { folded } of this.#words) {
      const meant = withoutSlip(folded, word);
      if (meant !== undefined) return meant;
    }
    return undefined;
  }

  /** The letters that match any of the words. */
  marked(words: readonly string[]): MarkedText {
    const found: Mark[] = [];
    for (const { start, written, folded } of this.#words)
      for (const word of words) {
        const place = placeIn(folded, word);
        if (place < 0) continue;
        const from = lengthOf(written, place);
        const to = lengthOf(written, place + word.length);
        found.push({ start: start + from, end: start + to });
      }
    return { text: this.text, marks: joined(found) };
  }
}

/** Where a word has the letters that were typed, or -1. */
function placeIn(folded: string, typed: string): number {
  if (SPACELESS.test(typed)) return folded.indexOf(typed);
  return folded.startsWith(typed) ? 0 : -1;
}

/** With fewer letters, one wrong letter makes it any other word. */
const LONG = 5;

/**
 * The beginning of `folded` that `typed` is, but for one letter that is wrong,
 * missing, too many, or has changed places with the next one.
 */
function withoutSlip(folded: string, typed: string): string | undefined {
  let same = 0;
  while (same < typed.length && typed[same] === folded[same]) same++;
  const begun = folded.slice(0, same);
  const [slip = "", next = ""] = typed.slice(same);
  const rest = typed.slice(same + 1);
  const right = folded[same] ?? "";
  // The longest first, which has the most of what was typed.
  return [
    begun + right + slip + rest,
    begun + right + rest,
    begun + next + slip + rest.slice(1),
    begun + rest,
  ].find((meant) => meant.length >= LONG - 1 && folded.startsWith(meant));
}

const characters = new Intl.Segmenter();

/** How much of a word as it is written has so many letters once it is folded. */
function lengthOf(written: string, folded: number): number {
  if (folded === 0) return 0;
  let length = 0;
  // Whole characters, with the accents that belong to them.
  for (const { segment } of characters.segment(written)) {
    length += segment.length;
    if (fold(written.slice(0, length)).length >= folded) break;
  }
  return length;
}

/** In order and without overlaps. */
function joined(marks: Mark[]): Mark[] {
  const all: Mark[] = [];
  for (const mark of marks.toSorted((a, b) => a.start - b.start)) {
    const last = all.at(-1);
    if (last && mark.start <= last.end) last.end = Math.max(last.end, mark.end);
    else all.push({ ...mark });
  }
  return all;
}

/**
 * A file with the number of a line, as programs print it: `src/pay.ts:12`. The
 * engine looks for the file, and the line is for when it opens.
 */
export function lineIn(text: string): { text: string; line?: number } {
  const [, file, line] =
    /^\s*(\S*[^\s:\d.]\S*?):(\d{1,7})(?::\d+)?:?\s*$/.exec(text) ?? [];
  if (file === undefined || !/[./]/.test(file)) return { text };
  return { text: file, line: Number(line) };
}
