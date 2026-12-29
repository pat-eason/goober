// Characters that nobody can see, or that show what is around them in another
// order. They can hide an instruction in a text, make an address look like
// another one, or put something into a command that nobody typed. So each is
// shown as what it is.
//
// Which ones these are is the engine's to say: there is one list, and
// scripts/check-hidden-characters.sh finds another.

import { HIDDEN_CHARACTERS, JOINERS } from "@goober/protocol";

const codePoint = (it: number): string => `\\u{${it.toString(16)}}`;

/** All of them, for the inside of a character class in a pattern. */
export const HIDDEN_CLASS = HIDDEN_CHARACTERS.map(
  ([first, last]) => `${codePoint(first)}-${codePoint(last)}`,
).join("");

/** With controls, halves of a character, and what only some fonts have. */
const HIDDEN = new RegExp(`[\\p{Cc}\\p{Co}\\p{Cs}${HIDDEN_CLASS}]`, "gu");

const [[NON_JOINER, JOINER] = []] = JOINERS;

/** Say whether an emoji is shown as text or as a picture. */
const STYLES = ["\u{fe0e}", "\u{fe0f}"];

/** Scripts in which the two joiners are part of how a word is written. */
const JOINING =
  /[\p{Script=Arabic}\p{Script=Syriac}\p{Script=Mongolian}\p{Script=Devanagari}\p{Script=Bengali}\p{Script=Gurmukhi}\p{Script=Gujarati}\p{Script=Oriya}\p{Script=Tamil}\p{Script=Telugu}\p{Script=Kannada}\p{Script=Malayalam}\p{Script=Sinhala}\p{Script=Khmer}\p{Script=Myanmar}\p{Script=Tibetan}]/u;

/** What a joiner connects in an emoji, with what may stand in between. */
const PICTURE = /\p{Extended_Pictographic}|\p{Emoji_Modifier}|\u{fe0f}/u;

/** The character that ends at `at`, also one that is made of two halves. */
const before = (text: string, at: number): string => {
  const isHalf = (text.charCodeAt(at - 1) & 0xfc00) === 0xdc00;
  return text.slice(isHalf ? at - 2 : at - 1, at);
};

/**
 * Whether one is there for what it is meant for. Stricter than the engine is
 * with names: that has to let everything pass that anybody may need, and here
 * nothing is lost when one too many is shown.
 */
function belongs(text: string, each: string, at: number): boolean {
  if (at === 0) return false;
  const last = before(text, at);
  if (STYLES.includes(each)) return /\p{Emoji}/u.test(last);
  const code = each.codePointAt(0);
  if (code !== JOINER && code !== NON_JOINER) return false;
  if (JOINING.test(last)) return true;
  const next = text.codePointAt(at + 1);
  return (
    code === JOINER &&
    next !== undefined &&
    PICTURE.test(last) &&
    PICTURE.test(String.fromCodePoint(next))
  );
}

/** A text in parts: what can be shown as it is, and what has to be named. */
export type Part =
  | string
  | {
      hidden: string;
      /** How much of the text it is. */
      length: number;
    };

/** `keep` are the ones that the place knows how to show. */
export function parts(text: string, keep = "\n\t"): Part[] {
  const found: Part[] = [];
  let from = 0;
  for (const { 0: each, index } of text.matchAll(HIDDEN)) {
    if (keep.includes(each) || belongs(text, each, index)) continue;
    if (index > from) found.push(text.slice(from, index));
    found.push({ hidden: nameOf(each), length: each.length });
    from = index + each.length;
  }
  if (from < text.length) found.push(text.slice(from));
  return found;
}

/** Such as `U+202E`. */
export const nameOf = (each: string): string =>
  `U+${(each.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}`;

/** The same as one text, for places that take nothing else. */
export const unhidden = (text: string, keep?: string): string =>
  parts(text, keep)
    .map((part) => (typeof part === "string" ? part : `<${part.hidden}>`))
    .join("");
