// Which place the pointer means while something is dragged, and what would come of
// letting go there. It knows nothing of the page: whoever drags says where the
// panes and their tabs are.
//
// What a place leads to is decided by `planDrop` alone, here as for the menu and
// the keys. So what is shown before somebody lets go is what happens then.

import type { LayoutNode } from "@goober/protocol";
import { LINE, placePanes, type Rect, type Side } from "../layout/panes.ts";
import {
  type Move,
  type Moved,
  type Plan,
  planDrop,
  type Spot,
} from "../layout/plan-drop.ts";
import type { ShownPane } from "../layout/shown.ts";
import { stacksOf, stackWith } from "../layout/tree.ts";

/** In pixels, from the start and the top of the area. */
export interface Point {
  x: number;
  y: number;
}

/** A tab where it is in its row. Those that have no room are in none. */
export interface TabMark {
  id: string;
  start: number;
  width: number;
}

export interface GroundPane {
  id: string;
  rect: Rect;
  tabs: readonly TabMark[];
}

/** Everything on the page that a place can depend on. */
export interface Ground {
  room: Rect;
  /** The window, as seen from the area. Outside of it there is no place. */
  window: Rect;
  panes: readonly GroundPane[];
  /** The height of a row of tabs. */
  row: number;
  /** One pane fills the area, and the others are behind it. */
  isFilled: boolean;
}

/** So far a pointer moves before it is a drag. Less is a click. */
export const STARTS_AFTER = 5;
/**
 * So far it goes past a border before the place on the other side is meant. A row
 * of tabs is thin, and so is the side above it, and more than this would make them
 * hard to reach.
 */
const STAYS_FOR = { usual: 8, thin: 4 };
/** Beyond the area this much still means its side, for a hand that is quick. */
const OVER = 16;
/** The top side is thin, because the tabs are there. */
const TOP = 12;

const between = (least: number, value: number, most: number): number =>
  Math.min(most, Math.max(least, value));

const isIn = ({ x, y, width, height }: Rect, at: Point, over = 0): boolean =>
  at.x >= x - over &&
  at.y >= y - over &&
  at.x < x + width + over &&
  at.y < y + height + over;

/** The place at this point, whether or not anything would be different there. */
export function spotAt(
  ground: Ground,
  what: Moved,
  at: Point,
): Spot | undefined {
  const { room, panes, row, isFilled } = ground;
  if (!isIn(ground.window, at) || !isIn(room, at, OVER)) return undefined;
  // Beside a single pane is the same as beside the area.
  const hasSides = panes.length > 1;
  if (hasSides && at.y < room.y + TOP) return { at: "outside", side: "top" };

  const inside: Point = {
    x: between(room.x, at.x, room.x + room.width - 1),
    y: between(room.y, at.y, room.y + room.height - 1),
  };
  // There is a line between two panes. It belongs to the one before it.
  const pane = panes.find(({ rect }) => isIn(rect, inside, LINE));
  const side = hasSides ? sideOf(room, at) : undefined;
  // The first tab is at the very side of the area, so its row goes before that.
  // No tab is at the other end, and the row of a lower pane can be at the middle
  // of the side, which is where most hands go.
  const isRow = !hasSides || (isIn(room, at) && side !== "right");
  if (pane && isRow && inside.y < pane.rect.y + row)
    return { at: "tab", stack: pane.id, before: tabAfter(pane, what, at) };
  if (isFilled) return undefined;
  if (side) return { at: "outside", side };
  if (pane === undefined) return undefined;
  const edge = edgeOf(pane.rect, row, inside);
  return edge
    ? { at: "edge", stack: pane.id, side: edge }
    : { at: "middle", stack: pane.id };
}

/** The tab that it would stand in front of, or null at the end of the row. */
function tabAfter({ tabs }: GroundPane, what: Moved, at: Point): string | null {
  const next = tabs.find(
    ({ id, start, width }) =>
      !("tab" in what && what.tab === id) && at.x < start + width / 2,
  );
  return next?.id ?? null;
}

function sideOf(room: Rect, at: Point): Side | undefined {
  const band = between(14, room.width * 0.03, 26);
  if (at.x < room.x + band) return "left";
  if (at.x >= room.x + room.width - band) return "right";
  if (at.y >= room.y + room.height - band) return "bottom";
  return undefined;
}

/** The nearest edge of what is below the tabs. In the middle it is none. */
function edgeOf(rect: Rect, row: number, at: Point): Side | undefined {
  const height = rect.height - row;
  const across = between(44, rect.width * 0.28, 150);
  const down = between(44, height * 0.28, 150);
  const away: [Side, number][] = [
    ["left", (at.x - rect.x) / across],
    ["right", (rect.x + rect.width - at.x) / across],
    ["top", (at.y - rect.y - row) / down],
    ["bottom", (rect.y + rect.height - at.y) / down],
  ];
  const [side, distance] = away.reduce((a, b) => (b[1] < a[1] ? b : a));
  return distance < 1 ? side : undefined;
}

export const isSameSpot = (
  one: Spot | undefined,
  other: Spot | undefined,
): boolean => JSON.stringify(one) === JSON.stringify(other);

const isThin = (spot: Spot | undefined): boolean =>
  spot?.at === "tab" || (spot?.at === "outside" && spot.side === "top");

/**
 * The same, but the place before this one stays until the pointer is well past
 * its border. Otherwise a hand that rests on a border would make both flicker.
 */
export function nextSpot(
  ground: Ground,
  what: Moved,
  at: Point,
  before: Spot | undefined,
): Spot | undefined {
  const now = spotAt(ground, what, at);
  if (before === undefined || isSameSpot(now, before)) return now;
  if (!isIn(ground.window, at)) return undefined;
  const by = isThin(before) || isThin(now) ? STAYS_FOR.thin : STAYS_FOR.usual;
  // Three of them can meet in a corner, so what lies between counts too.
  const away = [-by, -by / 2, 0, by / 2, by];
  const isNear = away.some((x) =>
    away.some((y) => {
      const near = { x: at.x + x, y: at.y + y };
      return isSameSpot(spotAt(ground, what, near), before);
    }),
  );
  return isNear ? before : now;
}

// What comes of it -----------------------------------------------------------------

/** With less than this nobody can read what is in a pane. */
const LEAST = { width: 140, height: 110 };

/** Why there is nothing to show. */
export type NoPlan = "no_change" | "too_deep" | "too_small";

/**
 * What letting go would do. For the drag, for the choice of places by the keys,
 * and for what is stored in the end.
 */
export function planFor(
  layout: LayoutNode,
  move: Move,
  room: Rect,
): Plan | NoPlan {
  const plan = planDrop(layout, move, room);
  if (plan === undefined) return "no_change";
  if ("refused" in plan) return "too_deep";
  const { panes: before } = placePanes(layout, room);
  for (const [id, now] of plan.panes) {
    const was = before.get(id);
    // One that is that small already is no reason.
    for (const side of ["width", "height"] as const)
      if (now[side] < LEAST[side] && now[side] < (was?.[side] ?? LEAST[side]))
        return "too_small";
  }
  return plan;
}

/** Whether it only changes its place among the tabs that it is with. */
export const staysInRow = (
  layout: LayoutNode,
  { what, to }: Pick<Move, "what" | "to">,
): boolean =>
  "tab" in what &&
  to.at === "tab" &&
  stackWith(layout, what.tab)?.id === to.stack;

/** What is on display after a move, from the left and from the top. */
export function panesAfter(
  {
    layout,
    room,
    isFilled,
  }: { layout: LayoutNode } & Pick<Ground, "room" | "isFilled">,
  move: Pick<Move, "what" | "to">,
  plan: Plan,
): ShownPane[] {
  // A pane that fills the area goes on doing so only for a move in its own row.
  const isAlone = isFilled && staysInRow(layout, move);
  return stacksOf(plan.layout).flatMap((stack) => {
    if (!isAlone) return { stack, rect: plan.panes.get(stack.id) ?? room };
    return "stack" in move.to && move.to.stack === stack.id
      ? { stack, rect: room }
      : [];
  });
}

/** The sides of the area that something can go to. */
export function sidesFor(
  layout: LayoutNode,
  { what, ids }: Pick<Move, "what" | "ids">,
  room: Rect,
): Side[] {
  if (stacksOf(layout).length < 2) return [];
  const all: Side[] = ["left", "right", "top", "bottom"];
  return all.filter((side) => {
    const to: Spot = { at: "outside", side };
    return typeof planFor(layout, { what, to, ids }, room) !== "string";
  });
}
