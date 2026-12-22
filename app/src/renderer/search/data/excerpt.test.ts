import { expect, test } from "vitest";
import { withoutSigns } from "./excerpt.ts";

/** With [ and ] around what is marked. */
const shown = (written: string): string => {
  const marks: { start: number; end: number }[] = [];
  let text = "";
  for (const part of written.split(/(\[[^\]]*\])/)) {
    const isMarked = part.startsWith("[");
    const start = text.length;
    text += isMarked ? part.slice(1, -1) : part;
    if (isMarked) marks.push({ start, end: text.length });
  }
  const now = withoutSigns({ text, marks });
  let result = "";
  let from = 0;
  for (const { start, end } of now.marks) {
    result += `${now.text.slice(from, start)}[${now.text.slice(start, end)}]`;
    from = end;
  }
  return result + now.text.slice(from);
};

test("signs that only say how something looks are left out", () => {
  expect(shown("Store the **[token]** and **never** the [card].")).toBe(
    "Store the [token] and never the [card].",
  );
  expect(shown("# Refunds ## How [long] ### Why")).toBe(
    "Refunds How [long] Why",
  );
  expect(shown("Run ``` pnpm [test] ``` first")).toBe(
    "Run  pnpm [test]  first",
  );
  expect(shown("| Plan | [Price] | |---|:---:| | Small | $5 |")).toBe(
    "| Plan | [Price] |  | Small | $5 |",
  );
});

test("everything that can mean something stays", () => {
  for (const text of [
    "2**8 is [256]",
    "a ** b",
    "--[dry]-run",
    "fix issue # 5 and #[7]",
    "`npm` and __init__",
    "\u202e[gpj].exe \u001b[31m",
    "",
  ])
    expect(shown(text)).toBe(text);
});
