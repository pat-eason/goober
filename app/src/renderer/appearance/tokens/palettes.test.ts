import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { type PaletteColors, SETTINGS } from "@goober/protocol";
import { describe, expect, test } from "vitest";
import {
  COLORS,
  type ColorToken,
  type Palette,
} from "../../shell/tokens/palette.ts";
import { contrast, difference, mix, SHAPE, TEXT } from "./contrast.ts";
import { ownPalette, PALETTE_NAMES, PALETTES } from "./palettes.ts";

/**
 * The formula of the engine, so that there are palettes of the user's own to
 * try here. Which of them it finds nothing wrong with is written down below.
 */
function made(base: string, track: string): PaletteColors {
  const dark = contrast(base, "#000000") < 5;
  const ink = dark ? "#f3f3f5" : "#1b1d22";
  return {
    ground: mix(base, dark ? "#000000" : "#ffffff", 0.35),
    panel: base,
    card: mix(base, ink, 0.05),
    raised: mix(base, ink, 0.14),
    edge: mix(base, ink, 0.16),
    ink,
    ink_soft: mix(base, ink, 0.66),
    track,
    waiting: dark ? "#ffc65c" : "#a85800",
  };
}

const ALL: Record<string, Palette> = {
  ...PALETTES,
  "own, to start from": ownPalette(made("#1c1a22", "#9ad0c2")),
  "own, light": ownPalette(made("#fbfbfc", "#2a63c4")),
  "own, light, with a tint": ownPalette(made("#f4e9d8", "#7a4a9c")),
  // Just enough of a contrast for the engine.
  "own, in the middle": ownPalette(made("#3c3c44", "#8d8d9c")),
  "own, light, with a pale track": ownPalette(made("#ffffff", "#8c8c8c")),
};

const GROUNDS = [
  "ground",
  "panel",
  "card",
  "control",
  "raised",
  "well",
  "own",
] as const;

test("palette_contrast: the numbers are those of WCAG", () => {
  // Published for these pairs. The engine tests its own formula with them too.
  for (const [a, b, ratio] of [
    ["#000000", "#ffffff", 21],
    ["#ffffff", "#ffffff", 1],
    ["#777777", "#ffffff", 4.478],
    ["#ff0000", "#ffffff", 3.998],
    ["#0000ff", "#ffffff", 8.592],
  ] as const) {
    expect(contrast(a, b)).toBeCloseTo(ratio, 2);
    expect(contrast(b, a)).toBe(contrast(a, b));
  }
});

test("there is a palette and a name for each that the engine knows", () => {
  const { names } = SETTINGS["look.palette"];
  expect([...Object.keys(PALETTES), "own"]).toEqual([...names]);
  expect(Object.keys(PALETTE_NAMES)).toEqual([...names]);
  for (const [name, palette] of Object.entries(PALETTES))
    expect(palette.name).toBe(name);
});

describe.each(Object.entries(ALL))("%s", (_name, { colors }) => {
  /** Named with what it is about, so a failure says which pair it was. */
  const at = (fronts: readonly ColorToken[], backs: readonly ColorToken[]) =>
    backs.flatMap((back) =>
      fronts.map(
        (front) =>
          [
            `${front} on ${back}`,
            contrast(colors[front], colors[back]),
          ] as const,
      ),
    );
  const expectAll = (
    pairs: readonly (readonly [string, number])[],
    needed: number,
  ) => expect(pairs.filter(([, ratio]) => ratio < needed)).toEqual([]);

  test("it has a value for every colour and nothing else", () => {
    expect(Object.keys(colors).sort()).toEqual([...COLORS].sort());
    for (const value of Object.values(colors))
      expect(value).toMatch(/^#[0-9a-f]{6}$/);
  });

  test("palette_contrast: text can be read on everything it is put on", () => {
    const text = ["ink", "ink-soft", "error", "link", "added", "removed"];
    expectAll(at(text as ColorToken[], GROUNDS), TEXT);
    expectAll(at(["action-ink"], ["action"]), TEXT);
  });

  test("palette_contrast: what was found can be read where it is marked", () => {
    expectAll(at(["panel"], ["focus"]), SHAPE);
  });

  test("palette_contrast: tracks and what waits can be seen", () => {
    expectAll(at(["track", "waiting"], ["panel"]), SHAPE);
    expectAll(at(["focus"], GROUNDS), SHAPE);
  });

  test("palette_contrast: threads and marks can be seen", () => {
    expectAll(at(["branch"], ["panel", "card", "raised"]), SHAPE);
    const identities = COLORS.filter(
      (token) => token.startsWith("identity-") && token !== "identity-ink",
    );
    expect(identities).toHaveLength(8);
    expectAll(at(identities, ["panel", "card", "raised"]), SHAPE);
    // The first letter of an agent's name is on one of these.
    expectAll(at(["identity-ink"], identities), TEXT);
  });

  test("palette_contrast: code can be read, also where it has changed", () => {
    const code = COLORS.filter((token) => token.startsWith("code-"));
    expectAll(at(code, ["well", "added-line", "removed-line"]), TEXT);
    const words = code.filter((token) => token !== "code-comment");
    expectAll(at(words, ["added-word", "removed-word"]), TEXT);
  });
});

test("the words that have changed stand out from the rest of their line", () => {
  for (const [name, { colors }] of Object.entries(PALETTES))
    for (const of of ["added", "removed"] as const)
      expect(
        difference(colors[`${of}-word`], colors[`${of}-line`]),
        `${of} in ${name}`,
      ).toBeGreaterThan(0.05);
});

test("what has the focus can be seen when the user's tracks can't", () => {
  for (const [base, track] of [
    ["#ffffff", "#ffffff"],
    ["#000000", "#000000"],
    ["#6d6d4a", "#77704f"],
  ] as const) {
    const { colors } = ownPalette(made(base, track));
    expect(contrast(colors.track, colors.panel)).toBeLessThan(SHAPE);
    for (const ground of GROUNDS)
      expect(
        contrast(colors.focus, colors[ground]),
        `${track} on ${ground} of ${base}`,
      ).toBeGreaterThanOrEqual(SHAPE);
  }
});

test("waiting_colour_only: no palette has anything else like it", () => {
  for (const [name, { colors }] of Object.entries(PALETTES)) {
    const alike = COLORS.filter(
      (token) => difference(colors[token], colors.waiting) < 0.05,
    );
    expect(alike, name).toEqual(["waiting"]);
  }
});

test("waiting_colour_only: only what waits on the user can have it", async () => {
  const dir = join(import.meta.dirname, "../..");
  const files = await readdir(dir, { recursive: true });
  let rules = 0;
  for (const file of files) {
    if (!/\.(css|tsx?)$/.test(file) || /(^|\/)tokens\//.test(file)) continue;
    const text = await readFile(join(dir, file), "utf8");
    if (!text.includes("--color-waiting")) continue;
    // Whatever draws with it says so in the page, where a test can look too.
    for (const [, selector = "", body = ""] of text.matchAll(
      /([^{}]*)\{([^{}]*)\}/g,
    )) {
      if (!body.includes("var(--color-waiting)")) continue;
      rules += 1;
      expect(selector, file).toContain("[data-waiting]");
    }
  }
  expect(rules).toBeGreaterThan(0);
});
