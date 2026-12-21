// What is said about the two colours that the user picks for a palette.

import type { LowContrast, PaletteCheck } from "@goober/protocol";
import { difference } from "./tokens/contrast.ts";

/**
 * By the fields of `PaletteColors`. A newer engine may look at more of them.
 * Whoever reads this can't do anything with a ratio, so none is named.
 */
const TEXTS: Record<string, string> = { ink: "text", ink_soft: "softer text" };
const MARKS: Record<string, string> = {
  track: "tracks",
  waiting: 'the color for "waiting on you"',
};
const BACKS: Record<string, string> = {
  ground: "the window's background",
  panel: "panels",
  card: "cards",
};

/** Closer than this, two colours are easy to take for each other. */
const ALIKE = 0.08;

const all = new Intl.ListFormat("en");

/** What is hard to make out, and what helps. Empty when nothing is. */
export function hardToRead({ colors, too_low }: PaletteCheck): string[] {
  const isAlike = difference(colors.track, colors.waiting) < ALIKE;
  if (too_low.length === 0 && !isAlike) return [];
  const [texts = [], marks = []] = [true, false].map((isText) =>
    too_low.filter(({ front }) => front in TEXTS === isText),
  );
  // Everything but the tracks follows from the background.
  const isGround = too_low.some(({ front }) => front !== "track");
  return [
    ...says(texts, "read"),
    ...says(marks, "see"),
    ...(isAlike
      ? [
          'Tracks look much like the color for "waiting on you", so the two are easy to mix up.',
        ]
      : []),
    isGround
      ? "A darker or a lighter background helps."
      : "Another color for tracks helps.",
  ];
}

function says(pairs: readonly LowContrast[], to: "read" | "see"): string[] {
  if (pairs.length === 0) return [];
  const fronts = [...new Set(pairs.map(({ front }) => front))];
  const backs = new Set(pairs.map(({ back }) => BACKS[back] ?? back));
  const names = all.format(
    fronts.map(
      (front) => TEXTS[front] ?? MARKS[front] ?? `the color called ${front}`,
    ),
  );
  const isMany = fronts.length > 1 || fronts[0] === "track";
  const what = names.charAt(0).toUpperCase() + names.slice(1);
  return [
    `${what} ${isMany ? "are" : "is"} hard to ${to} on ${all.format(backs)}.`,
  ];
}
