import { expect, test } from "vitest";
import { blocksOf, headsOf, linesOfBlocks, placeOfLine } from "./outline.ts";

const TEXT = `# Goal

One error,
in two lines.

## Steps
1. Queue

2. Error

\`\`\`ts
const a = 1;

const b = 2;
\`\`\`
> A quote
> of two lines

| a | b |
|---|---|
| 1 | 2 |

---
The end`;

test("each part that is read begins at a line of what is written", () => {
  const lines = TEXT.split("\n");
  const begins = linesOfBlocks(TEXT);
  expect(begins).toHaveLength(blocksOf(TEXT).length);
  expect(begins.map((at) => lines[at])).toEqual([
    "# Goal",
    "One error,",
    "## Steps",
    "1. Queue",
    "```ts",
    "> A quote",
    "| a | b |",
    "---",
    "The end",
  ]);
});

test("a line that is still open changes nothing about where the others begin", () => {
  expect(linesOfBlocks("")).toEqual([]);
  expect(linesOfBlocks("\n\nOne")).toEqual([2]);
  expect(linesOfBlocks("One\n\n```\nTwo")).toEqual([0, 2]);
});

test("the place of a line is in characters, and never behind the end", () => {
  expect(placeOfLine("one\ntwo\nthree", 0)).toBe(0);
  expect(placeOfLine("one\ntwo\nthree", 2)).toBe(8);
  expect(placeOfLine("one\ntwo", 9)).toBe(7);
});

test("a long text has a list of its headings, and a short one has none", () => {
  const some = ["## Goal", "### Why", "## Steps", "## Open"];
  expect(headsOf(blocksOf(some.slice(1).join("\n\n")))).toEqual([]);
  expect(headsOf(blocksOf(some.join("\n\n")))).toEqual([
    { at: 0, depth: 0, words: "Goal" },
    { at: 1, depth: 1, words: "Why" },
    { at: 2, depth: 0, words: "Steps" },
    { at: 3, depth: 0, words: "Open" },
  ]);
});

test("a heading says its words only, also with a link or code in it", () => {
  const text = "# A\n# `b` **c**\n# [d](https://example.com)\n# \n# E";
  expect(headsOf(blocksOf(text)).map(({ words }) => words)).toEqual([
    "A",
    "b c",
    expect.stringContaining("d"),
    "E",
  ]);
});
