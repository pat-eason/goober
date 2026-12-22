// Where each pane of a layout is. All numbers are whole pixels, so the panes and
// the lines between them fill the area exactly, whatever its size.

import {
  LAYOUT_LIMITS,
  type LayoutNode,
  type SplitDirection,
} from "@goober/protocol";
import { along, changeSplit } from "./tree.ts";

export interface Rect {
  /** From the start of the line. */
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The line between the two parts of a split. */
export interface Divider {
  /** The id of the split. */
  id: string;
  direction: SplitDirection;
  ratio: number;
  line: Rect;
  /** What the split has to give to its two parts. */
  within: Rect;
}

export interface Placed {
  /** By the id of the stack. */
  panes: ReadonlyMap<string, Rect>;
  dividers: readonly Divider[];
}

export const LINE = 1;

export function placePanes(layout: LayoutNode, area: Rect): Placed {
  const panes = new Map<string, Rect>();
  const dividers: Divider[] = [];
  const place = (node: LayoutNode, within: Rect): void => {
    if ("stack" in node) {
      panes.set(node.stack.id, within);
      return;
    }
    const { id, direction, ratio, a, b } = node.split;
    const isRow = direction === "row";
    const length = isRow ? within.width : within.height;
    const line = Math.min(LINE, length);
    const first = Math.round((length - line) * ratio);
    const part = (from: number, size: number): Rect =>
      isRow
        ? { ...within, x: within.x + from, width: size }
        : { ...within, y: within.y + from, height: size };
    place(a, part(0, first));
    place(b, part(first + line, length - line - first));
    dividers.push({ id, direction, ratio, line: part(first, line), within });
  };
  place(layout, area);
  return { panes, dividers };
}

const [LEAST, MOST] = LAYOUT_LIMITS.ratio;

/** As the engine rounds it, so that what comes back is what was sent. */
const asRatio = (ratio: number): number =>
  Math.round(Math.min(MOST, Math.max(LEAST, ratio)) * 10_000) / 10_000;

export const withRatio = (
  layout: LayoutNode,
  split: string,
  ratio: number,
): LayoutNode =>
  changeSplit(layout, split, (now) =>
    now.ratio === asRatio(ratio) ? now : { ...now, ratio: asRatio(ratio) },
  );

/**
 * Give all panes that stand in one line with this divider the same size. Two of
 * three columns belong to one split and the third to another, and nobody can
 * see which.
 */
export function equalise(layout: LayoutNode, split: string): LayoutNode {
  if ("stack" in layout) return layout;
  const { direction, a, b } = layout.split;
  const isHere = (node: LayoutNode): boolean =>
    "split" in node &&
    node.split.direction === direction &&
    (node.split.id === split || isHere(node.split.a) || isHere(node.split.b));
  if (isHere(layout)) return shareOut(layout, direction);
  const now = { a: equalise(a, split), b: equalise(b, split) };
  return now.a === a && now.b === b
    ? layout
    : { split: { ...layout.split, ...now } };
}

function shareOut(node: LayoutNode, direction: SplitDirection): LayoutNode {
  if ("stack" in node || node.split.direction !== direction) return node;
  const { split } = node;
  const a = shareOut(split.a, direction);
  const b = shareOut(split.b, direction);
  const count = (part: LayoutNode) => along(part, direction).length;
  const ratio = asRatio(count(a) / (count(a) + count(b)));
  return a === split.a && b === split.b && ratio === split.ratio
    ? node
    : { split: { ...split, ratio, a, b } };
}

export type Side = "left" | "right" | "top" | "bottom";

/** The pane that lies next to this one on that side, if there is one. */
export function paneTowards(
  panes: ReadonlyMap<string, Rect>,
  from: string,
  side: Side,
): string | undefined {
  const start = panes.get(from);
  if (start === undefined) return undefined;
  const across = side === "left" || side === "right";
  const [near, far] = across
    ? (["x", "width"] as const)
    : (["y", "height"] as const);
  const [low, size] = across
    ? (["y", "height"] as const)
    : (["x", "width"] as const);
  const isBefore = side === "left" || side === "top";
  let best: { id: string; gap: number; shared: number } | undefined;
  for (const [id, pane] of panes) {
    const gap = isBefore
      ? start[near] - (pane[near] + pane[far])
      : pane[near] - (start[near] + start[far]);
    const shared =
      Math.min(start[low] + start[size], pane[low] + pane[size]) -
      Math.max(start[low], pane[low]);
    if (id === from || gap < 0 || shared <= 0) continue;
    const isBetter =
      best === undefined ||
      gap < best.gap ||
      (gap === best.gap && shared > best.shared);
    if (isBetter) best = { id, gap, shared };
  }
  return best?.id;
}
