import { TASK_LIMITS } from "@goober/protocol";
import { expect, test } from "vitest";
import { compare, type Piece } from "./changes.ts";

/** With what is different in brackets. */
const marked = (pieces: readonly Piece[]): string =>
  pieces.map(({ text, isOther }) => (isOther ? `[${text}]` : text)).join("");

const both = (one: string, other: string) => {
  const { before, after } = compare(one, other);
  return [marked(before), marked(after)];
};

test("what is different is marked in both texts", () => {
  expect(both("Plant the beans", "Plant the peas")).toEqual([
    "Plant the [beans]",
    "Plant the [peas]",
  ]);
  expect(both("They grow.", "They grow and bear fruit.")).toEqual([
    "They grow.",
    "They grow [and bear fruit].",
  ]);
  // One mark, and not one for each word.
  expect(both("in two rows", "at the wall")).toEqual([
    "[in two rows]",
    "[at the wall]",
  ]);
});

test("texts that say the same, or nothing", () => {
  expect(both("Plant", "Plant")).toEqual(["Plant", "Plant"]);
  expect(both("", "")).toEqual(["", ""]);
  expect(both("", "Plant")).toEqual(["", "[Plant]"]);
  expect(both("Plant", "")).toEqual(["[Plant]", ""]);
});

test("nothing of a text is left out, whatever is in it", () => {
  const texts = [
    "a  b\n\nc",
    "日本語のテキスト",
    "日本語の文章",
    "🌱🌿 a",
    "<U+202E> javascript:alert(1) <b>",
    " ",
  ];
  const all = (pieces: readonly Piece[]) =>
    pieces.map(({ text }) => text).join("");
  for (const one of texts)
    for (const other of texts) {
      const { before, after } = compare(one, other);
      expect([all(before), all(after)]).toEqual([one, other]);
    }
});

test("the longest texts with every word another are compared too", () => {
  const longest = (letter: string) =>
    `${letter} `.repeat(TASK_LIMITS.details / 2);
  const { before, after } = compare(longest("a"), `b ${longest("c")}a`);
  expect(before.length).toBeGreaterThan(1);
  expect(after.at(-1)).toEqual({ text: " a", isOther: false });
});
