// What a layout becomes when a move is taken back. When nothing else has happened
// it is the layout of before, exactly. Otherwise what has happened since is kept:
// a tab that was closed stays closed, one that is new stays there, and a line that
// was dragged stays where it is. It knows nothing of the page or the engine.

import type { LayoutNode, LayoutStack, LayoutTab } from "@goober/protocol";
import {
  changeSplit,
  changeStacks,
  shapeOf,
  splitOf,
  stackOf,
  stackWith,
  tabsOf,
  withoutTab,
} from "../layout/tree.ts";

/** Undefined when the panes were arranged in another way since. */
export function takeBack(
  now: LayoutNode,
  { before, after }: { before: LayoutNode; after: LayoutNode },
): LayoutNode | undefined {
  const there = new Map(tabsOf(now).map((tab) => [tab.id, tab]));
  const known = new Set(tabsOf(after).map(({ id }) => id));
  const gone = [...known].filter((id) => !there.has(id));
  const added = [...there.values()].filter(({ id }) => !known.has(id));
  const without = (layout: LayoutNode, ids: readonly string[]) =>
    ids.reduce(withoutTab, layout);
  const rest = without(
    now,
    added.map(({ id }) => id),
  );
  if (shapeOf(rest) !== shapeOf(without(after, gone))) return undefined;

  let back = without(before, gone);
  for (const tab of added) {
    const beside = stackWith(now, tab.id) as LayoutStack;
    const home =
      stackOf(back, beside.id) ??
      beside.tabs
        .map(({ id }) => stackWith(back, id))
        .find((stack) => stack !== undefined);
    // It has a pane of its own, which would have to go somewhere.
    if (home === undefined) return undefined;
    back = changeStacks(back, (stack) =>
      stack.id === home.id ? put(stack, tab, beside) : stack,
    );
  }
  // Something about a tab can have changed, such as how a file is shown.
  back = changeStacks(back, (stack) => ({
    ...stack,
    tabs: stack.tabs.map((tab) => there.get(tab.id) ?? tab),
  }));
  return withSizes(back, now, after);
}

/** After the one that it stands after now. It stays in front if it is. */
function put(
  stack: LayoutStack,
  tab: LayoutTab,
  { tabs, active }: LayoutStack,
): LayoutStack {
  const last = tabs[tabs.findIndex(({ id }) => id === tab.id) - 1];
  const at = stack.tabs.findIndex(({ id }) => id === last?.id);
  return {
    ...stack,
    tabs: stack.tabs.toSpliced(at < 0 ? stack.tabs.length : at + 1, 0, tab),
    active: active === tab.id ? active : stack.active,
  };
}

/** With every size that was changed since. */
function withSizes(
  back: LayoutNode,
  now: LayoutNode,
  after: LayoutNode,
): LayoutNode {
  const splits = (node: LayoutNode): string[] =>
    "stack" in node
      ? []
      : [node.split.id, ...splits(node.split.a), ...splits(node.split.b)];
  return splits(after).reduce((layout, id) => {
    const ratio = splitOf(now, id)?.ratio;
    if (ratio === undefined || ratio === splitOf(after, id)?.ratio)
      return layout;
    return changeSplit(layout, id, (split) => ({ ...split, ratio }));
  }, back);
}
