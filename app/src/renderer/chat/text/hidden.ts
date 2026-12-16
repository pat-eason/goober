// Characters that nobody can see, or that show what is around them in another
// order. In a text from an agent they can hide an instruction or make an address
// look like another one, so each is shown as what it is.

/**
 * Controls other than a tab and a line break, marks that set the direction,
 * halves of a character, and what is blank without being a space.
 */
const HIDDEN =
  /[\p{Cc}\p{Cf}\p{Co}\p{Cs}\p{Zl}\p{Zp}\u{115f}\u{1160}\u{2800}\u{3164}\u{ffa0}]|\p{Variation_Selector}|\u{34f}|\u{17b4}|\u{17b5}/gu;

const JOINER = "\u{200d}";
const NON_JOINER = "\u{200c}";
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

function belongs(text: string, each: string, at: number): boolean {
  if (each === "\n" || each === "\t") return true;
  if (at === 0) return false;
  const last = before(text, at);
  if (STYLES.includes(each)) return /\p{Emoji}/u.test(last);
  if (each !== JOINER && each !== NON_JOINER) return false;
  if (JOINING.test(last)) return true;
  const next = text.codePointAt(at + 1);
  return (
    each === JOINER &&
    next !== undefined &&
    PICTURE.test(last) &&
    PICTURE.test(String.fromCodePoint(next))
  );
}

/** A text in parts: what can be shown as it is, and what has to be named. */
export type Part = string | { hidden: string };

export function parts(text: string): Part[] {
  const found: Part[] = [];
  let from = 0;
  for (const { 0: each, index } of text.matchAll(HIDDEN)) {
    if (belongs(text, each, index)) continue;
    if (index > from) found.push(text.slice(from, index));
    found.push({ hidden: nameOf(each) });
    from = index + each.length;
  }
  if (from < text.length) found.push(text.slice(from));
  return found;
}

/** Such as `U+202E`. */
const nameOf = (each: string): string =>
  `U+${(each.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}`;

/** The same as one text, for places that take nothing else. */
export const unhidden = (text: string): string =>
  parts(text)
    .map((part) => (typeof part === "string" ? part : `[${part.hidden}]`))
    .join("");
