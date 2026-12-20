import { Terminal } from "@xterm/xterm";
import { expect, test } from "vitest";
import { setWidths } from "./widths.ts";

/** Cells from the start of the row to the cursor. */
async function cells(text: string): Promise<number> {
  const term = new Terminal({ allowProposedApi: true });
  setWidths(term);
  await new Promise<void>((resolve) => term.write(text, resolve));
  return term.buffer.active.cursorX;
}

test.each([
  ["a", 1],
  ["é", 1],
  ["e\u{301}", 1],
  ["漢", 2],
  ["✅", 2],
  ["😀", 2],
  // Since Unicode 12, 13, 14 and 15.
  ["🥱", 2],
  ["🪄", 2],
  ["🫠", 2],
  ["🫨", 2],
  // Symbols that programs draw with.
  ["⏺", 1],
  ["✓", 1],
  ["─", 1],
  ["█", 1],
  ["⠋", 1],
])("%s takes as many cells as in the engine", async (text, width) => {
  expect(await cells(text)).toBe(width);
  expect(await cells(text.repeat(3))).toBe(3 * width);
});
