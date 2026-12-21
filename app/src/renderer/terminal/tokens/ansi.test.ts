import { describe, expect, test } from "vitest";
import { contrast } from "../../appearance/tokens/contrast.ts";
import { PALETTES } from "../../appearance/tokens/palettes.ts";
import { ANSI, terminalTheme } from "./ansi.ts";

describe.each(Object.entries(PALETTES))("%s", (_name, palette) => {
  const theme = terminalTheme(palette.scheme, (token) => palette.colors[token]);

  test("a program's text can be read, in every colour but black on a dark one", () => {
    const { black, ...others } = ANSI[palette.scheme];
    const ground = theme.background as string;
    for (const [name, color] of Object.entries(others))
      expect(contrast(color, ground), name).toBeGreaterThan(4.5);
    if (palette.scheme === "light")
      expect(contrast(black, ground)).toBeGreaterThan(4.5);
    // Programs print it on top of the others.
    else
      for (const [name, color] of Object.entries(others))
        expect(contrast(black, color), `on ${name}`).toBeGreaterThan(4.5);
  });

  test("selected text can still be read", () => {
    const { foreground, selectionBackground, selectionInactiveBackground } =
      theme;
    for (const ground of [selectionBackground, selectionInactiveBackground])
      expect(contrast(foreground as string, ground as string)).toBeGreaterThan(
        4,
      );
  });

  test("xterm.js understands every colour", () => {
    for (const color of Object.values(theme))
      expect(color).toMatch(/^#[0-9a-f]{6}$/);
  });
});

test("where a program's colours do not fit the ground they give way", () => {
  // It chose them for a dark terminal, and this one is light or has to be read
  // more easily than others.
  expect(PALETTES.paper.leastContrast).toBeGreaterThanOrEqual(4.5);
  expect(PALETTES.high_contrast.leastContrast).toBeGreaterThanOrEqual(4.5);
  // xterm.js leaves them alone.
  expect(PALETTES.charcoal.leastContrast).toBe(1);
});
