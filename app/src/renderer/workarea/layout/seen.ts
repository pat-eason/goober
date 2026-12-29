// What was on display at one moment, for the way back to it: which tabs were in
// front, and which one the user was in. Coming back brings those to the front
// that are still there. It opens none, closes none and moves none.

import type { LayoutNode, LayoutTab } from "@goober/protocol";
import type { Opened } from "../plan/view.ts";
import {
  changeStacks,
  frontOf,
  showTab,
  stackOf,
  stacksOf,
  tabFor,
  tabsOf,
  thingOf,
} from "./tree.ts";

type SeenTab = Pick<LayoutTab, "id" | "kind" | "ref">;

export interface Seen {
  /** In front in the panes that were on display. */
  tabs: readonly SeenTab[];
  /** The one of them that the user was in. */
  use: SeenTab;
  /** What was opened in the plan, if one of them was the plan. */
  opened?: Opened | undefined;
}

const plain = ({ id, kind, ref }: LayoutTab): SeenTab => ({ id, kind, ref });

/** Undefined while nothing is open. */
export function seenIn({
  layout,
  inUse,
  filled,
  isNarrow,
}: {
  layout: LayoutNode | undefined;
  inUse: string;
  filled: string | undefined;
  isNarrow: boolean;
}): Seen | undefined {
  const use = layout && frontOf(stackOf(layout, inUse));
  if (layout === undefined || use === undefined) return undefined;
  const isAlone = isNarrow || filled !== undefined;
  const fronts = isAlone
    ? [use]
    : stacksOf(layout).flatMap((stack) => frontOf(stack) ?? []);
  return { tabs: fronts.map(plain), use: plain(use) };
}

/** Whether the same tabs are on display, wherever they are, with the same in them. */
export function isSameSight(one: Seen, other: Seen): boolean {
  const things = new Set(one.tabs.map(thingOf));
  return (
    one.opened === other.opened &&
    one.tabs.length === other.tabs.length &&
    other.tabs.every((tab) => things.has(thingOf(tab)))
  );
}

/**
 * What was shown there is shown in this tab. It stays the same tab, in the same
 * place. If something else has a tab for it already, that one comes to the front.
 */
export function showInTab(
  layout: LayoutNode,
  id: string,
  { kind, ref }: Pick<LayoutTab, "kind" | "ref">,
): LayoutNode {
  const there = tabFor(layout, { kind, ref });
  if (there !== undefined) return showTab(layout, there.id);
  return changeStacks(layout, (stack) =>
    stack.tabs.some((tab) => tab.id === id)
      ? {
          ...stack,
          active: id,
          tabs: stack.tabs.map((tab) =>
            tab.id === id ? { ...tab, kind, ref } : tab,
          ),
        }
      : stack,
  );
}

/**
 * With those in front that were, as far as they are there. Undefined when the
 * one that the user was in is not: then nothing of it comes back.
 */
export function bringBack(
  layout: LayoutNode,
  { tabs, use }: Seen,
): LayoutNode | undefined {
  // A thread tab can show another thread since, and it still is that tab.
  const canShow = ({ id, kind, ref }: SeenTab): boolean =>
    tabFor(layout, { kind, ref }) !== undefined ||
    (kind === "thread" &&
      tabsOf(layout).some((tab) => tab.id === id && tab.kind === kind));
  if (!canShow(use)) return undefined;
  // The one that they were in comes last, so that no other one is over it.
  return [...tabs.filter(({ id }) => id !== use.id), use]
    .filter(canShow)
    .reduce((now, tab) => showInTab(now, tab.id, tab), layout);
}
