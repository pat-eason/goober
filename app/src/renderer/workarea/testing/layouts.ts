// Layouts and moves for tests. The same seed always gives the same ones, so what
// failed once can be looked at again.

import {
  LAYOUT_LIMITS,
  type LayoutNode,
  type LayoutTab,
} from "@goober/protocol";
import type { Side } from "../layout/panes.ts";
import type { Move, NewIds, Spot } from "../layout/plan-drop.ts";
import { stacksOf } from "../layout/tree.ts";

/** Numbers from 0 up to 1. Mulberry32, which is in the public domain. */
export function seeded(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let it = Math.imul(state ^ (state >>> 15), 1 | state);
    it = (it + Math.imul(it ^ (it >>> 7), 61 | it)) ^ it;
    return ((it ^ (it >>> 14)) >>> 0) / 4_294_967_296;
  };
}

/** Ids that say in which order they were made. */
export function counted(prefix = "0"): () => string {
  let count = 0;
  return () => prefix + String(++count).padStart(26 - prefix.length, "0");
}

export const countedIds = (id: () => string): NewIds => ({
  split: id(),
  stack: id(),
});

/** Put all of these tabs into stacks and splits, as many as fit. */
export function anyLayout(
  tabs: readonly LayoutTab[],
  random: () => number,
  id: () => string,
): LayoutNode {
  const make = (tabs: readonly LayoutTab[], depth: number): LayoutNode => {
    const isDone =
      tabs.length < 2 || depth === LAYOUT_LIMITS.depth || random() < 0.2;
    if (isDone) {
      const front = tabs[Math.floor(random() * tabs.length)];
      return {
        stack: { id: id(), tabs: [...tabs], active: front?.id ?? null },
      };
    }
    const at = 1 + Math.floor(random() * (tabs.length - 1));
    const [least, most] = LAYOUT_LIMITS.ratio;
    return {
      split: {
        id: id(),
        direction: random() < 0.5 ? "row" : "column",
        ratio:
          Math.round((least + random() * (most - least)) * 10_000) / 10_000,
        a: make(tabs.slice(0, at), depth + 1),
        b: make(tabs.slice(at), depth + 1),
      },
    };
  };
  return make(tabs, 1);
}

export const SIDES: readonly Side[] = ["left", "right", "top", "bottom"];

/** Every place that there is in a layout, whether or not it makes a difference. */
export function everySpot(layout: LayoutNode): Spot[] {
  const spots = stacksOf(layout).flatMap(({ id: stack, tabs }): Spot[] => [
    { at: "middle", stack },
    ...SIDES.map((side): Spot => ({ at: "edge", stack, side })),
    ...tabs.map(({ id }): Spot => ({ at: "tab", stack, before: id })),
    { at: "tab", stack, before: null },
  ]);
  return [...spots, ...SIDES.map((side): Spot => ({ at: "outside", side }))];
}

/** Every tab and every pane to every place. */
export function* everyMove(layout: LayoutNode, ids: NewIds): Generator<Move> {
  const spots = everySpot(layout);
  for (const { id: stack, tabs } of stacksOf(layout)) {
    for (const to of spots) yield { what: { stack }, to, ids };
    for (const { id: tab } of tabs)
      for (const to of spots) yield { what: { tab }, to, ids };
  }
}
