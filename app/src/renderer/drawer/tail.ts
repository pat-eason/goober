/** Characters at the end of a name that always stay. */
const TAIL = 12;
/** One that is no longer than this is shown whole, or cut at its end. */
const SHORT = 18;

const letters = new Intl.Segmenter("en", { granularity: "grapheme" });

/** A name up to its end, and its end. No character is taken apart. */
export function tailOf(text: string, tail: number = TAIL): [string, string] {
  if (text.length <= Math.max(SHORT, tail)) return [text, ""];
  let at = 0;
  for (const { index } of letters.segment(text)) {
    at = index;
    if (text.length - index <= tail) break;
  }
  return [text.slice(0, at), text.slice(at)];
}
