// Where a tab goes that is opened. See ../open-tab.ts, which is what the rest of
// the app calls.

import {
  LAYOUT_LIMITS,
  type LayoutNode,
  type LayoutStack,
  type LayoutTab,
} from "@goober/protocol";
import { paneTowards, placePanes } from "./panes.ts";
import { ANY_AREA, type NewIds, type Refused, splitPane } from "./plan-drop.ts";
import {
  changeStacks,
  depthOf,
  showTab,
  stackOf,
  stackWith,
  tabFor,
  topStack,
} from "./tree.ts";

export type Where =
  /** The last tab of this pane. */
  | { in: "pane"; stack: string }
  /** Instead of a tab that has nothing more to show. */
  | { in: "place_of"; tab: string }
  /** To the right of the pane with this tab, and never over what is seen. */
  | { in: "beside"; tab: string }
  /** A new pane beside this one. */
  | { in: "split"; stack: string; side: "right" | "bottom" };

export interface Opened {
  layout: LayoutNode;
  tab: LayoutTab;
  /** The pane that it is in now. */
  stack: string;
}

/**
 * The layout with this tab. One that shows the same already is brought to the
 * front, wherever it is, because everything has one tab at most.
 */
export function openIn(
  layout: LayoutNode,
  tab: LayoutTab,
  where: Where,
  ids: NewIds,
): Opened | Refused {
  const there = tabFor(layout, tab);
  if (there !== undefined) return done(showTab(layout, there.id), there);
  // Something was closed meanwhile. It should still go somewhere.
  const top = topStack(layout).id;
  switch (where.in) {
    case "pane": {
      const { id } = stackOf(layout, where.stack) ?? topStack(layout);
      return done(add(layout, id, tab, true), tab);
    }
    case "place_of": {
      const stack = stackWith(layout, where.tab);
      if (stack === undefined) return done(add(layout, top, tab, true), tab);
      const next = changeStacks(layout, (each) =>
        each.id === stack.id ? replace(each, where.tab, tab) : each,
      );
      return done(next, tab);
    }
    case "beside": {
      const stack = stackWith(layout, where.tab)?.id ?? top;
      const { panes } = placePanes(layout, ANY_AREA);
      const neighbour = paneTowards(panes, stack, "right");
      if (neighbour !== undefined)
        return done(add(layout, neighbour, tab, false), tab);
      const next = split(layout, stack, tab, "right", ids);
      return "refused" in next
        ? done(add(layout, stack, tab, false), tab)
        : next;
    }
    case "split": {
      const stack = stackOf(layout, where.stack) ?? topStack(layout);
      // Nothing is there that it could stand beside.
      if (stack.tabs.length === 0)
        return done(add(layout, stack.id, tab, true), tab);
      return split(layout, stack.id, tab, where.side, ids);
    }
  }
}

const done = (layout: LayoutNode, tab: LayoutTab): Opened => ({
  layout,
  tab,
  stack: stackWith(layout, tab.id)?.id ?? topStack(layout).id,
});

const add = (
  layout: LayoutNode,
  into: string,
  tab: LayoutTab,
  show: boolean,
): LayoutNode =>
  changeStacks(layout, (stack) =>
    stack.id === into
      ? {
          ...stack,
          tabs: [...stack.tabs, tab],
          active: show ? tab.id : (stack.active ?? tab.id),
        }
      : stack,
  );

const replace = (
  stack: LayoutStack,
  old: string,
  tab: LayoutTab,
): LayoutStack => ({
  ...stack,
  tabs: stack.tabs.map((each) => (each.id === old ? tab : each)),
  active: stack.active === old ? tab.id : stack.active,
});

function split(
  layout: LayoutNode,
  at: string,
  tab: LayoutTab,
  side: "right" | "bottom",
  ids: NewIds,
): Opened | Refused {
  const pane = { id: ids.stack, tabs: [tab], active: tab.id };
  const next = splitPane(layout, at, pane, side, ids.split);
  return depthOf(next) > LAYOUT_LIMITS.depth
    ? { refused: "layout_too_deep" }
    : done(next, tab);
}
