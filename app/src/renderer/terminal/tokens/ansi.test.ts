import { expect, test } from "vitest";
import { charcoal } from "../../shell/tokens/charcoal.ts";
import { ANSI, terminalTheme } from "./ansi.ts";

/** Relative luminance and contrast, as WCAG 2 defines them. */
function luminance(hex: string): number {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((at) => {
    const value = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(one: string, other: string): number {
  const [a = 0, b = 0] = [one, other].map(luminance).sort((x, y) => y - x);
  return (a + 0.05) / (b + 0.05);
}

const theme = terminalTheme((token) => charcoal.colors[token]);

test("a program's text can be read, in every colour but black", () => {
  const { black, ...others } = ANSI;
  for (const [name, color] of Object.entries(others)) {
    expect(contrast(color, theme.background as string), name).toBeGreaterThan(
      4.5,
    );
    expect(contrast(black, color), `black on ${name}`).toBeGreaterThan(4.5);
  }
});

test("selected text can still be read", () => {
  expect(
    contrast(theme.foreground as string, theme.selectionBackground as string),
  ).toBeGreaterThan(4);
});

test("xterm.js understands every colour", () => {
  for (const color of Object.values(theme))
    expect(color).toMatch(/^#[0-9a-f]{6}$/);
});
