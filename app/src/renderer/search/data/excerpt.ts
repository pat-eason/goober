// Agents write Markdown, and one line of it is hard to read: the rule below the
// head of a table alone can fill it. In the list the signs that only say how
// something looks are left out. The preview has the message as it is.

import type { MarkedText } from "@goober/protocol";

const SIGNS = new RegExp(
  [
    // Below the head of a table.
    String.raw`\|?(?:\s*:?-{3,}:?\s*\|)+(?:\s*:?-{3,}:?)?`,
    // Bold, and not a power: that has a number on both sides.
    String.raw`(?<![\p{L}\p{N}])\*\*(?=\S)|(?<=\S)\*\*(?![\p{L}\p{N}])`,
    // Before a heading. A single one can be something else in the middle.
    String.raw`^#\s+|(?<=^|\s)#{2,6}\s+`,
    // Around code of more than a line.
    "`{3,}",
  ].join("|"),
  "gu",
);

/** The same text without them, with the same letters marked. */
export function withoutSigns({ text, marks }: MarkedText): MarkedText {
  const gone = [...text.matchAll(SIGNS)].map(({ 0: { length }, index }) => ({
    start: index,
    end: index + length,
  }));
  if (gone.length === 0) return { text, marks };
  let rest = "";
  let from = 0;
  for (const { start, end } of gone) {
    rest += text.slice(from, start);
    from = end;
  }
  /** Where that place is once they are gone. */
  const place = (at: number): number =>
    gone.reduce(
      (now, { start, end }) => now - Math.max(0, Math.min(at, end) - start),
      at,
    );
  return {
    text: rest + text.slice(from),
    marks: marks
      .map(({ start, end }) => ({ start: place(start), end: place(end) }))
      .filter(({ start, end }) => start < end),
  };
}
