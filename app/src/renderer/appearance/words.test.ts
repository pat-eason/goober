import type { PaletteCheck } from "@goober/protocol";
import { expect, test } from "vitest";
import { hardToRead } from "./words.ts";

const COLORS = {
  ground: "#0c0f14",
  panel: "#10141b",
  card: "#151a23",
  raised: "#1c222d",
  edge: "#2a3140",
  ink: "#eef0f4",
  ink_soft: "#a2a9b6",
  track: "#5b9cff",
  waiting: "#f0b429",
};
const check = (
  too_low: PaletteCheck["too_low"],
  colors: Partial<typeof COLORS> = {},
): PaletteCheck => ({ colors: { ...COLORS, ...colors }, too_low });

test("palette_contrast: the warning names both colors of the pair", () => {
  expect(hardToRead(check([]))).toEqual([]);
  expect(
    hardToRead(
      check([
        { front: "track", back: "ground", ratio: 1.12, needed: 3 },
        { front: "track", back: "panel", ratio: 1.09, needed: 3 },
        { front: "track", back: "card", ratio: 1.04, needed: 3 },
      ]),
    ),
  ).toEqual([
    "Tracks are hard to see on the window's background, panels, and cards. The contrast is 1.04 to 1, and it takes 3 to 1.",
  ]);
});

test("each colour that is hard to make out has a sentence of its own", () => {
  const sentences = hardToRead(
    check([
      { front: "ink", back: "card", ratio: 4.1, needed: 4.5 },
      { front: "ink_soft", back: "card", ratio: 2.7, needed: 4.5 },
      { front: "waiting", back: "panel", ratio: 2.9, needed: 3 },
    ]),
  );
  expect(sentences.map((each) => each.split(". ")[0])).toEqual([
    "Text is hard to read on cards",
    "Softer text is hard to read on cards",
    'The color for "waiting on you" is hard to see on panels',
  ]);
});

test("a pair from a newer engine is still named", () => {
  expect(
    hardToRead(
      check([{ front: "halo", back: "well", ratio: 1, needed: 3 }]),
    )[0],
  ).toMatch(/^The color called halo is hard to see on well\./);
});

test("tracks that look like the color for waiting are named too", () => {
  for (const track of [COLORS.waiting, "#eab12f"])
    expect(hardToRead(check([], { track }))).toEqual([
      expect.stringContaining("easy to mix up"),
    ]);
});
