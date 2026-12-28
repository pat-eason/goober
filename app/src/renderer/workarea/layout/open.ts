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
  tabsOf,
  topStack,
} from "./tree.ts";

export type Where =
  /** The last tab of this pane, and `behind` the one that is shown. */
  | { in: "pane"; stack: string; behind?: boolean }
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
 * front, wherever it is, because everything has one tab at most. A file takes the
 * place of the one that was only looked at. So does one to keep: the first half
 * of a double click may or may not have shown it already.
 */
export function openIn(
  layout: LayoutNode,
  tab: LayoutTab,
  where: Where,
  ids: NewIds,
): Opened | Refused {
  const there = tabFor(layout, tab);
  if (there !== undefined) return put(layout, there, asAsked(there, tab));
  const before = tab.kind === "file" ? previewIn(layout) : undefined;
  if (before) return put(layout, before, { ...tab, id: before.id });
  // Something was closed meanwhile. It should still go somewhere.
  const top = topStack(layout).id;
  switch (where.in) {
    case "pane": {
      const { id } = stackOf(layout, where.stack) ?? topStack(layout);
      return done(add(layout, id, tab, !where.behind), tab);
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

/** The file that is only looked at. There is one at most. */
export const previewIn = (layout: LayoutNode): LayoutTab | undefined =>
  tabsOf(layout).find(({ flags }) => flags?.preview);

/** The layout in which this file is kept, so that the next one gets its own tab. */
export function keepFile(layout: LayoutNode, file: LayoutTab): LayoutNode {
  // By what it shows. Another file can have taken its place in the meantime.
  const tab = tabFor(layout, file);
  if (!tab?.flags?.preview) return layout;
  const flags = { ...tab.flags, preview: false };
  return changeStacks(layout, (stack) =>
    stack.tabs.includes(tab)
      ? replace(stack, tab.id, { ...tab, flags })
      : stack,
  );
}

/**
 * The tab of a file shows it in the way that was asked for last. It stays a
 * preview only as long as nobody wants to keep it.
 */
function asAsked(there: LayoutTab, { flags }: LayoutTab): LayoutTab {
  const now = there.flags;
  if (now === null || flags === null) return there;
  const preview = now.preview && flags.preview;
  return now.preview === preview && now.view === flags.view
    ? there
    : { ...there, flags: { ...now, preview, view: flags.view } };
}

/** `now` in the place of `old`, which has the same id, and in front. */
function put(layout: LayoutNode, old: LayoutTab, now: LayoutTab): Opened {
  const next =
    old === now
      ? layout
      : changeStacks(layout, (stack) =>
          stack.tabs.includes(old) ? replace(stack, old.id, now) : stack,
        );
  return done(showTab(next, now.id), now);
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
