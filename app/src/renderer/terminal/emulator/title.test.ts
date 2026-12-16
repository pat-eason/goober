import { expect, test } from "vitest";
import { cleanTitle } from "./title.ts";

test.each([
  ["vim README.md", "vim README.md"],
  ["漢字 ✅", "漢字 ✅"],
  ["  a \t b  ", "a b"],
  ["line\nbreak\u{2028}s", "line break s"],
  ["a\u{202e}b\u{200b}c\u{0}d\u{feff}", "a b c d"],
  ["\u{202e}", ""],
])("%j is shown as %j", (title, shown) => {
  expect(cleanTitle(title)).toBe(shown);
});

test("a long one is cut, between characters", () => {
  const shown = cleanTitle("\u{1f600}".repeat(1_000_000));
  expect([...shown]).toHaveLength(80);
  expect(shown.endsWith("\u{1f600}…")).toBe(true);
});
