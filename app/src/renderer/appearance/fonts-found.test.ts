import { expect, test } from "vitest";
import { nameOnMac } from "../shell/tokens/fonts.ts";
import { familiesIn } from "../shell/tokens/mac-fonts.ts";
import { matching } from "./fonts-found.ts";

const named = (...names: string[]) => names.map((name) => ({ name }));
const found = (text: string, ...names: string[]) =>
  matching(named(...names), text).map(({ name }) => name);

test("a font is found by the words of its name", () => {
  const all = ["Avenir Next", "Helvetica Neue", "New York", "SF Pro", "Séréna"];
  expect(found("", ...all)).toEqual(all);
  expect(found("  ", ...all)).toEqual(all);
  // Those that begin with it come first.
  expect(found("ne", ...all)).toEqual([
    "New York",
    "Avenir Next",
    "Helvetica Neue",
  ]);
  expect(found("neue helv", ...all)).toEqual(["Helvetica Neue"]);
  expect(found("serena", ...all)).toEqual(["Séréna"]);
  expect(found("comic", ...all)).toEqual([]);
});

test("each family is there once, and only when it has letters", () => {
  expect(
    familiesIn([
      "Menlo",
      "Menlo",
      "charter",
      ".SF NS",
      "",
      "Zapf Dingbats",
      "Wingdings 2",
      "Apple Color Emoji",
      'Bad"Name',
      "Avenir Next",
      "x".repeat(101),
    ]),
  ).toEqual(["Avenir Next", "charter", "Menlo"]);
});

test("a font of the Mac is told from one of ours", () => {
  expect(nameOnMac("mac:Avenir Next")).toBe("Avenir Next");
  expect(nameOnMac("figtree")).toBeUndefined();
});
