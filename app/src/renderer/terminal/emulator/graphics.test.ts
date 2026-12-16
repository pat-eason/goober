import { beforeEach, expect, test, vi } from "vitest";
import { type Drawer, Graphics, MOST_CONTEXTS } from "./graphics.ts";

beforeEach(() => {
  vi.useFakeTimers();
});

/** Panes that count the contexts which are alive. */
function panes(count: number, available = true) {
  const seen = { live: 0, most: 0 };
  const all = Array.from(
    { length: count },
    (): Drawer => ({
      startWebgl: () => {
        if (!available) return false;
        seen.live += 1;
        seen.most = Math.max(seen.most, seen.live);
        return true;
      },
      stopWebgl: () => {
        seen.live -= 1;
      },
      renewGlyphs: () => {},
    }),
  );
  return { all, seen };
}

test("twelve panes on display have eight contexts, those used last", () => {
  const graphics = new Graphics();
  const { all, seen } = panes(12);
  for (const pane of all) graphics.use(pane);
  expect(seen).toEqual({ live: MOST_CONTEXTS, most: MOST_CONTEXTS });
  const without = () =>
    all.flatMap((pane, at) => (graphics.isDrawing(pane) ? [] : [at]));
  expect(without()).toEqual([0, 1, 2, 3]);
  // Turning to one that has none takes it from the one left alone for longest.
  graphics.use(all[0] as Drawer);
  expect(without()).toEqual([1, 2, 3, 4]);
  expect(seen.most).toBe(MOST_CONTEXTS);
});

test("a pane that is hidden has none, and another one gets it", () => {
  const graphics = new Graphics();
  const { all, seen } = panes(9);
  for (const pane of all) graphics.use(pane);
  graphics.hide(all[8] as Drawer);
  expect(graphics.isDrawing(all[8] as Drawer)).toBe(false);
  expect(graphics.isDrawing(all[0] as Drawer)).toBe(true);
  for (const pane of all) graphics.hide(pane);
  expect(seen.live).toBe(0);
});

test("a lost context comes back, but not for ever", () => {
  const graphics = new Graphics();
  const { all } = panes(1);
  const [pane] = all as [Drawer];
  graphics.use(pane);
  for (let loss = 1; loss <= 3; loss++) {
    expect(graphics.isDrawing(pane)).toBe(true);
    graphics.lost(pane);
    graphics.lost(pane);
    expect(graphics.isDrawing(pane)).toBe(false);
    vi.runAllTimers();
  }
  expect(graphics.isDrawing(pane)).toBe(false);
  // Until it is shown again.
  graphics.hide(pane);
  graphics.use(pane);
  expect(graphics.isDrawing(pane)).toBe(true);
});

test("without WebGL every pane draws the other way", () => {
  const graphics = new Graphics();
  const { all } = panes(2, false);
  for (const pane of all) graphics.use(pane);
  expect(all.some((pane) => graphics.isDrawing(pane))).toBe(false);
});
