// What is said about the two colours that the user picks for a palette.

import type { LowContrast, PaletteCheck } from "@goober/protocol";
import { difference } from "./tokens/contrast.ts";

/** By the fields of `PaletteColors`. A newer engine may look at more of them. */
const FRONTS: Record<string, string> = {
  ink: "Text is hard to read",
  ink_soft: "Softer text is hard to read",
  track: "Tracks are hard to see",
  waiting: 'The color for "waiting on you" is hard to see',
};
const BACKS: Record<string, string> = {
  ground: "the window's background",
  panel: "panels",
  card: "cards",
};

/** Closer than this, two colours are easy to take for each other. */
const ALIKE = 0.08;

const all = new Intl.ListFormat("en");

/** A sentence for each thing that is hard to make out. Empty when nothing is. */
export function hardToRead({ colors, too_low }: PaletteCheck): string[] {
  const byFront = Map.groupBy(too_low, ({ front }) => front);
  const sentences = [...byFront].map(([front, pairs]) => says(front, pairs));
  if (difference(colors.track, colors.waiting) < ALIKE)
    sentences.push(
      'Tracks look much like the color for "waiting on you", so the two are easy to mix up.',
    );
  return sentences;
}

function says(front: string, pairs: readonly LowContrast[]): string {
  const what = FRONTS[front] ?? `The color called ${front} is hard to see`;
  const grounds = pairs.map(({ back }) => BACKS[back] ?? back);
  const lowest = Math.min(...pairs.map(({ ratio }) => ratio));
  const needed = Math.max(...pairs.map(({ needed }) => needed));
  return `${what} on ${all.format(grounds)}. The contrast is ${lowest} to 1, and it takes ${needed} to 1.`;
}
