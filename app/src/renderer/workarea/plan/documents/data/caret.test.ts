import { expect, test } from "vitest";
import { movedWith } from "./caret.ts";

/** Where the bar is in the first text, and where it is in the second one. */
function moves(before: string, now: string): void {
  const at = before.indexOf("|");
  const text = before.replace("|", "");
  const then = now.replace("|", "");
  expect(movedWith(text, then, at)).toBe(now.indexOf("|"));
}

test("the caret stays with the words around it", () => {
  // What is new is below it, above it, or gone.
  moves("one\ntwo|\nthree", "one\ntwo|\nthree\nfour");
  moves("one\ntwo|\nthree", "zero\none\ntwo|\nthree");
  moves("one\ntwo|\nthree", "two|\nthree");
  moves("|one", "|zero");
});

test("in words that are others now, it is not behind them", () => {
  expect(movedWith("one two three", "one 2 three", 6)).toBeLessThanOrEqual(6);
  expect(movedWith("one two three", "", 6)).toBe(0);
});
