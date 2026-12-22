// What a move makes of a layout. This is the one place that decides it: the menu
// and the keys go through it, and so does whatever shows beforehand where a tab
// would land. So what is shown is what happens.
//
// It knows nothing of the window, the engine or the time. The same layout and the
// same move always give the same answer.

import {
  LAYOUT_LIMITS,
  type LayoutNode,
  type LayoutSplit,
  type LayoutStack,
  type LayoutTab,
} from "@goober/protocol";
import { type Placed, placePanes, type Rect, type Side } from "./panes.ts";
import {
  along,
  changeStacks,
  depthOf,
  shapeOf,
  stackOf,
  stacksOf,
  stackWith,
  withoutEmpty,
  withoutTabIn,
} from "./tree.ts";

/** Where something can go. */
export type Spot =
  /** Into a pane, as its last tab. */
  | { at: "middle"; stack: string }
  /** Into a row of tabs, in front of this one, or at the end of it. */
  | { at: "tab"; stack: string; before: string | null }
  /** Beside a pane, which gives up half of its room. */
  | { at: "edge"; stack: string; side: Side }
  /** Along a whole side of the area. */
  | { at: "outside"; side: Side };

/** One tab, or a pane with all its tabs. */
export type Moved = { tab: string } | { stack: string };

/** For the split and the pane that a move can need. See data/ids.ts. */
export interface NewIds {
  split: string;
  stack: string;
}

export interface Move {
  what: Moved;
  to: Spot;
  ids: NewIds;
}

/** What comes of it, with the place of every pane. */
export interface Plan extends Placed {
  layout: LayoutNode;
}

/** The engine would not take it. The code is the engine's for the same thing. */
export interface Refused {
  refused: "layout_too_deep";
}

/** For whoever needs only the layout of what comes of something. */
export const layoutOf = (
  made: { layout: LayoutNode } | Refused | undefined,
): LayoutNode | Refused | undefined =>
  made === undefined || "refused" in made ? made : made.layout;

/** Fine enough to compare panes with, where nobody has said how large it is. */
export const ANY_AREA: Rect = { x: 0, y: 0, width: 10_000, height: 10_000 };

/**
 * Undefined when nothing would be different afterwards, or when the move is
 * about something that is not there.
 */
export function planDrop(
  layout: LayoutNode,
  move: Move,
  area: Rect = ANY_AREA,
): Plan | Refused | undefined {
  const next = carryOut(layout, move);
  if (next === undefined || shapeOf(next) === shapeOf(layout)) return undefined;
  if (depthOf(next) > LAYOUT_LIMITS.depth)
    return { refused: "layout_too_deep" };
  return { layout: next, ...placePanes(next, area) };
}

function carryOut(
  layout: LayoutNode,
  { what, to, ids }: Move,
): LayoutNode | undefined {
  const from =
    "stack" in what ? stackOf(layout, what.stack) : stackWith(layout, what.tab);
  if (from === undefined || from.tabs.length === 0) return undefined;
  if ("stack" in to && stackOf(layout, to.stack) === undefined)
    return undefined;
  const moved =
    "stack" in what ? from.tabs : from.tabs.filter(({ id }) => id === what.tab);
  const front = "stack" in what ? from.active : what.tab;
  // A pane that moves as a whole stays the same pane, also when it is only one
  // tab that moves and there is no other in it.
  const isWhole = moved.length === from.tabs.length;

  if (to.at === "middle" || to.at === "tab") {
    const before = to.at === "tab" ? to.before : null;
    if (moved.some(({ id }) => id === before)) return undefined;
    if (to.stack === from.id) {
      if (isWhole || to.at === "middle") return undefined;
      return changeStacks(layout, (stack) =>
        stack.id === from.id
          ? put(without(stack, moved), moved, before, front)
          : stack,
      );
    }
    const left = takeOut(layout, from.id, moved);
    return (
      left &&
      changeStacks(left, (stack) =>
        stack.id === to.stack ? put(stack, moved, before, front) : stack,
      )
    );
  }

  if (isWhole && to.at === "edge" && to.stack === from.id) return undefined;
  const left = takeOut(layout, from.id, moved);
  if (left === undefined) return undefined;
  const pane: LayoutStack = {
    id: isWhole ? from.id : ids.stack,
    tabs: moved,
    active: front,
  };
  if (to.at === "outside") {
    // As much as each of those that it joins gets on average.
    const others = along(left, directionOf(to.side)).length;
    return beside(left, pane, to.side, ids.split, 1 / (others + 1));
  }
  return splitPane(left, to.stack, pane, to.side, ids.split);
}

/** Put a pane beside one of the others, which gives up half of its room. */
export function splitPane(
  node: LayoutNode,
  at: string,
  pane: LayoutStack,
  side: Side,
  split: string,
): LayoutNode {
  if ("stack" in node)
    return node.stack.id === at ? beside(node, pane, side, split, 0.5) : node;
  const a = splitPane(node.split.a, at, pane, side, split);
  const b = splitPane(node.split.b, at, pane, side, split);
  return a === node.split.a && b === node.split.b
    ? node
    : { split: { ...node.split, a, b } };
}

const directionOf = (side: Side): LayoutSplit["direction"] =>
  side === "left" || side === "right" ? "row" : "column";

function beside(
  node: LayoutNode,
  pane: LayoutStack,
  side: Side,
  id: string,
  share: number,
): LayoutNode {
  const isFirst = side === "left" || side === "top";
  const ratio = Math.round((isFirst ? share : 1 - share) * 10_000) / 10_000;
  const [a, b] = isFirst ? [{ stack: pane }, node] : [node, { stack: pane }];
  return { split: { id, direction: directionOf(side), ratio, a, b } };
}

/** Undefined when nothing else is there. */
function takeOut(
  layout: LayoutNode,
  from: string,
  moved: readonly LayoutTab[],
): LayoutNode | undefined {
  return withoutEmpty(
    changeStacks(layout, (stack) =>
      stack.id === from ? without(stack, moved) : stack,
    ),
  );
}

const without = (stack: LayoutStack, gone: readonly LayoutTab[]): LayoutStack =>
  gone.reduce((left, { id }) => withoutTabIn(left, id), stack);

/** At the end, also when what they should go in front of was closed. */
function put(
  stack: LayoutStack,
  tabs: readonly LayoutTab[],
  before: string | null,
  active: string | null,
): LayoutStack {
  const at = stack.tabs.findIndex(({ id }) => id === before);
  const all = stack.tabs.toSpliced(at < 0 ? stack.tabs.length : at, 0, ...tabs);
  return { ...stack, tabs: all, active };
}

/**
 * Every spot that this could go to and that would make a difference. `why` says
 * what stands in the way of the others, if anything does.
 */
export function spotsFor(
  layout: LayoutNode,
  what: Moved,
  ids: NewIds,
): { spots: Spot[]; refused: Refused["refused"] | undefined } {
  const sides: readonly Side[] = ["left", "right", "top", "bottom"];
  const all: Spot[] = stacksOf(layout).flatMap(({ id: stack }): Spot[] => [
    { at: "middle", stack },
    ...sides.map((side): Spot => ({ at: "edge", stack, side })),
  ]);
  all.push(...sides.map((side): Spot => ({ at: "outside", side })));
  let refused: Refused["refused"] | undefined;
  const spots = all.filter((to) => {
    const plan = planDrop(layout, { what, to, ids });
    if (plan !== undefined && "refused" in plan) refused = plan.refused;
    return plan !== undefined && "layout" in plan;
  });
  return { spots, refused };
}

/** One place further in its row, if there is one. */
export function stepInRow(
  layout: LayoutNode,
  tab: string,
  step: -1 | 1,
): Spot | undefined {
  const stack = stackWith(layout, tab);
  if (stack === undefined) return undefined;
  const at = stack.tabs.findIndex(({ id }) => id === tab);
  const other = stack.tabs[at + step];
  if (other === undefined) return undefined;
  const before = step < 0 ? other : stack.tabs[at + 2];
  return { at: "tab", stack: stack.id, before: before?.id ?? null };
}

/**
 * Close a pane and nothing that is in it: its tabs go to the pane beside it,
 * which goes on showing what it shows. Undefined for the last one.
 */
export function closePane(
  layout: LayoutNode,
  id: string,
): { layout: LayoutNode; into: string } | undefined {
  const into = nextTo(layout, id);
  const front = into && stackOf(layout, into)?.active;
  if (into === undefined || !front) return undefined;
  const none = { split: "", stack: "" };
  const to: Spot = { at: "middle", stack: into };
  const plan = planDrop(layout, { what: { stack: id }, to, ids: none });
  if (plan === undefined || "refused" in plan) return undefined;
  const next = changeStacks(plan.layout, (stack) =>
    stack.id === into ? { ...stack, active: front } : stack,
  );
  return { layout: next, into };
}

/** The pane that gets the room when this one goes. */
function nextTo(node: LayoutNode, id: string): string | undefined {
  if ("stack" in node) return undefined;
  const { a, b } = node.split;
  const isIn = (part: LayoutNode) => "stack" in part && part.stack.id === id;
  if (isIn(a)) return stacksOf(b)[0]?.id;
  if (isIn(b)) return stacksOf(a).at(-1)?.id;
  return nextTo(a, id) ?? nextTo(b, id);
}
