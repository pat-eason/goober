// Which panes are on display, and where. A window can have too little room for
// the arrangement, or the user can let one pane fill the area. The arrangement
// itself stays as it is.

import type { LayoutNode, LayoutStack } from "@goober/protocol";
import { type Divider, placePanes, type Rect } from "./panes.ts";
import { stackOf, stacksOf, tabsOf, topStack } from "./tree.ts";

export interface ShownPane {
  stack: LayoutStack;
  rect: Rect;
}

export interface Shown {
  /** From the left and from the top. */
  panes: readonly ShownPane[];
  dividers: readonly Divider[];
}

export function shownPanes(
  layout: LayoutNode,
  {
    inUse,
    filled,
    isNarrow,
  }: { inUse: string; filled: string | undefined; isNarrow: boolean },
  area: Rect,
): Shown {
  const one = stackOf(layout, inUse) ?? topStack(layout);
  if (isNarrow) {
    // One row with the tabs of all panes, and in front what was in use.
    const stack = { ...one, tabs: tabsOf(layout) };
    return { panes: [{ stack, rect: area }], dividers: [] };
  }
  if (filled !== undefined)
    return { panes: [{ stack: one, rect: area }], dividers: [] };
  const { panes, dividers } = placePanes(layout, area);
  return {
    panes: stacksOf(layout).map((stack) => ({
      stack,
      rect: panes.get(stack.id) ?? area,
    })),
    dividers,
  };
}
