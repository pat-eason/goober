// New colours that come more slowly than the colour guard looks for, for hours.
// Without a bound of its own, xterm.js would keep a picture of every one.

import { beforeEach, expect, test, vi } from "vitest";
import { LIMIT } from "./color-guard.ts";
import { type Drawer, Graphics, MOST_PIXELS, type Sheet } from "./graphics.ts";

beforeEach(() => {
  vi.useFakeTimers();
});

/**
 * Panes of xterm.js as it keeps its pictures: sheets of 512 by 512, four of
 * which become one of four times the size when there are sixteen. All panes
 * share them, and they are gone when the last pane has let go.
 */
function drawers(graphics: Graphics, count: number) {
  const users = new Set<Drawer>();
  let sheets: Sheet[] = [];
  let left = 0;
  /** Every sheet that was ever made. One without a size takes no memory. */
  const made = new Set<Sheet>();
  const make = (size: number): Sheet => {
    const sheet = { width: size, height: size };
    made.add(sheet);
    sheets.push(sheet);
    return sheet;
  };
  const tellAll = (what: "sheetAdded" | "sheetRemoved", sheet: Sheet) => {
    for (const pane of users) graphics[what](pane, sheet);
  };
  for (let i = 0; i < count; i++) {
    const pane: Drawer = {
      startWebgl: () => {
        if (users.size === 0) {
          sheets = [];
          make(512);
          left = 512 * 512;
        }
        users.add(pane);
        graphics.atlasChanged(pane, sheets[0] as Sheet);
        return true;
      },
      stopWebgl: () => {
        users.delete(pane);
      },
    };
    graphics.use(pane);
  }
  const merge = () => {
    const bySize = sheets
      .filter(({ width }) => width < 4096)
      .sort((a, b) => b.width - a.width);
    const at = bySize.findIndex(
      ({ width }, i) => bySize[i + 3]?.width === width,
    );
    // Where xterm.js throws.
    if (at < 0) throw new Error("no sheets can be merged");
    const four = bySize.slice(at, at + 4);
    sheets = sheets.filter((each) => !four.includes(each));
    for (const sheet of four) tellAll("sheetRemoved", sheet);
    tellAll("sheetAdded", make(2 * (four[0]?.width ?? 0)));
  };
  return {
    /** Draw so many pixels of characters that nobody has drawn before. */
    draw(pixels: number) {
      left -= pixels;
      while (left < 0) {
        if (sheets.length >= 16) merge();
        left += 512 * 512;
        tellAll("sheetAdded", make(512));
      }
    },
    /**
     * Pixels that take memory, also of sheets that nobody uses any more. Small
     * ones are left to the collector, because they may still be drawn on.
     */
    held() {
      let sum = 0;
      for (const sheet of made) {
        const isCollected = sheet.width <= 512 && !sheets.includes(sheet);
        if (sheet.width === 0 || isCollected) made.delete(sheet);
        else sum += sheet.width * sheet.height;
      }
      return sum;
    },
  };
}

/** A character at 13 pixels on a display with two pixels for each. */
const CHARACTER = 16 * 34;
const PANES = 8;
const COLORS_PER_SECOND = 900;

// The time is for a computer that is busy with something else.
test("eight hours of new colours stay within the limit", {
  timeout: 120_000,
}, () => {
  expect(COLORS_PER_SECOND).toBeLessThan(LIMIT);
  const graphics = new Graphics();
  const { draw, held } = drawers(graphics, PANES);
  // Four different characters in every new colour, in every pane.
  const perSecond = PANES * COLORS_PER_SECOND * 4 * CHARACTER;
  let most = 0;
  let mostHeld = 0;
  for (let second = 0; second < 8 * 60 * 60; second++) {
    draw(perSecond);
    most = Math.max(most, graphics.pixels);
    vi.runAllTimers();
    mostHeld = Math.max(mostHeld, held());
  }
  // Over it only by what was drawn until the panes could start over.
  expect(most).toBeLessThanOrEqual(MOST_PIXELS + perSecond + 512 * 512);
  // And what was given up takes no memory, whenever it is collected.
  expect(mostHeld).toBeLessThanOrEqual(MOST_PIXELS);
  expect(graphics.renewals).toBeGreaterThan(1_000);
});

test("512 colours of every letter need no new pictures", () => {
  const graphics = new Graphics();
  const { draw } = drawers(graphics, PANES);
  // As much of a cell as a letter fills, with the gaps between them.
  draw(512 * 62 * CHARACTER * 0.6);
  vi.runAllTimers();
  expect(graphics.renewals).toBe(0);
});

test("pictures that panes share count once", () => {
  const graphics = new Graphics();
  drawers(graphics, 3);
  expect(graphics.pixels).toBe(512 * 512);
});
