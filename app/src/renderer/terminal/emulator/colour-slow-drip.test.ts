// New colours that come more slowly than the colour guard looks for, for hours.
// Without a bound of its own, xterm.js would keep a picture of every one.

import { beforeEach, expect, test, vi } from "vitest";
import { LIMIT } from "./color-guard.ts";
import { type Drawer, Graphics, MOST_PIXELS, type Sheet } from "./graphics.ts";

beforeEach(() => {
  vi.useFakeTimers();
});

/**
 * Panes of xterm.js as it keeps its pictures: pages of 512 by 512, four of
 * which become one of four times the size when there are sixteen. Panes that
 * were renewed equally often share them.
 */
function drawers(graphics: Graphics, count: number) {
  const atlases = new Map<number, { sheets: Sheet[]; left: number }>();
  const users = new Map<number, Set<Drawer>>();
  const join = (pane: Drawer, generation: number) => {
    for (const [each, panes] of users)
      if (panes.delete(pane) && panes.size === 0) {
        users.delete(each);
        atlases.delete(each);
      }
    if (!atlases.has(generation))
      atlases.set(generation, {
        sheets: [{ width: 512, height: 512 }],
        left: 512 * 512,
      });
    const panes = users.get(generation) ?? new Set();
    users.set(generation, panes.add(pane));
    graphics.atlasChanged(pane, atlases.get(generation)?.sheets[0] as Sheet);
  };
  const all = Array.from({ length: count }, (): Drawer => {
    const pane: Drawer = {
      startWebgl: () => {
        join(pane, graphics.generation);
        return true;
      },
      stopWebgl: () => {},
      renewGlyphs: (generation) => join(pane, generation),
    };
    return pane;
  });
  for (const pane of all) graphics.use(pane);
  const tellAll = (what: "sheetAdded" | "sheetRemoved", sheet: Sheet) => {
    for (const pane of users.get(graphics.generation) ?? [])
      graphics[what](pane, sheet);
  };
  return {
    /** Draw so many pixels of characters that nobody has drawn before. */
    draw(pixels: number) {
      const atlas = atlases.get(graphics.generation);
      if (!atlas) throw new Error("the panes use another atlas");
      atlas.left -= pixels;
      while (atlas.left < 0) {
        if (atlas.sheets.length >= 16) {
          const bySize = atlas.sheets
            .filter(({ width }) => width < 4096)
            .sort((a, b) => b.width - a.width);
          const at = bySize.findIndex(
            ({ width }, i) => bySize[i + 3]?.width === width,
          );
          // Where xterm.js throws.
          if (at < 0) throw new Error("no pages can be merged");
          const four = bySize.slice(at, at + 4);
          const size = 2 * (four[0]?.width ?? 0);
          atlas.sheets = atlas.sheets.filter((each) => !four.includes(each));
          for (const sheet of four) tellAll("sheetRemoved", sheet);
          const merged = { width: size, height: size };
          atlas.sheets.push(merged);
          tellAll("sheetAdded", merged);
        }
        const fresh = { width: 512, height: 512 };
        atlas.sheets.push(fresh);
        atlas.left += 512 * 512;
        tellAll("sheetAdded", fresh);
      }
    },
  };
}

/** A character at 13 pixels on a display with two pixels for each. */
const CHARACTER = 16 * 34;
const PANES = 8;
const COLORS_PER_SECOND = 900;

test("eight hours of new colours stay within the limit", () => {
  expect(COLORS_PER_SECOND).toBeLessThan(LIMIT);
  const graphics = new Graphics();
  const { draw } = drawers(graphics, PANES);
  // Four different characters in every new colour, in every pane.
  const perSecond = PANES * COLORS_PER_SECOND * 4 * CHARACTER;
  let most = 0;
  for (let second = 0; second < 8 * 60 * 60; second++) {
    draw(perSecond);
    most = Math.max(most, graphics.pixels);
    vi.runAllTimers();
  }
  // Over it only by what was drawn until the panes could be renewed.
  expect(most).toBeLessThanOrEqual(MOST_PIXELS + perSecond + 512 * 512);
  expect(graphics.generation).toBeGreaterThan(1_000);
});

test("512 colours of every letter need no new pictures", () => {
  const graphics = new Graphics();
  const { draw } = drawers(graphics, PANES);
  // As much of a cell as a letter fills, with the gaps between them.
  draw(512 * 62 * CHARACTER * 0.6);
  vi.runAllTimers();
  expect(graphics.generation).toBe(0);
});

test("pictures that panes share count once", () => {
  const graphics = new Graphics();
  drawers(graphics, 3);
  expect(graphics.pixels).toBe(512 * 512);
});
