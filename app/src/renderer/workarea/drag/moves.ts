// Moving a tab or a pane, and taking that back. The mouse, the choice of places
// and the keys all come here, and `planDrop` says what becomes of the layout, as it
// does for what is shown before. So nothing else is ever stored than was shown.

import type { LayoutNode } from "@goober/protocol";
import { Refusal } from "../../nav/data/problems.ts";
import type { Area } from "../data/area.ts";
import { layoutOf, type Move, planDrop } from "../layout/plan-drop.ts";
import { staysInRow } from "./places.ts";
import { takeBack } from "./take-back.ts";

/** A move that was made, with everything that it changed. */
export interface Made {
  before: LayoutNode;
  after: LayoutNode;
  /** The pane that was in use, and whether it filled the area. */
  inUse: string;
  wasFilled: boolean;
  /** By the clock of the page. */
  at: number;
}

/** More than anybody takes back one after the other. */
const MOST = 20;
/** Those of an arrangement, the last one at the end. This window's alone. */
const made = new WeakMap<Area, Made[]>();

/**
 * Show it at once and have it stored. What changes nothing is not sent, and can't
 * be taken back. `stored` rejects when the engine did not take it, and then
 * everything is as before. Undefined while the panes are not known yet.
 */
export function makeMove(
  area: Area,
  move: Move,
  /** The pane filled the area when this began. */
  wasFilled = area.state().filled !== undefined,
): { made: Made; stored: Promise<void> } | undefined {
  const { layout: before, inUse } = area.state();
  if (before === undefined) return undefined;
  // Where it has gone can only be seen with the others.
  const isFar = !staysInRow(before, move);
  const stored = area.change((now) => layoutOf(planDrop(now, move)));
  const { layout: after = before } = area.state();
  const it: Made = { before, after, inUse, wasFilled, at: performance.now() };
  if (after === before) return { made: it, stored };
  if (isFar) area.fill(false);
  const list = [...(made.get(area) ?? []), it].slice(-MOST);
  made.set(area, list);
  return {
    made: it,
    stored: stored.catch((error) => {
      forget(area, it);
      throw error;
    }),
  };
}

const forget = (area: Area, it: Made): void => {
  const left = made.get(area)?.filter((other) => other !== it);
  if (left) made.set(area, left);
};

/** It has changed something, and nobody has taken it back yet. */
export const canUndo = (area: Area, it: Made): boolean =>
  made.get(area)?.includes(it) ?? false;

/** The last one, if it is no older than that. */
export function lastMove(area: Area, within: number): Made | undefined {
  const last = made.get(area)?.at(-1);
  return last && performance.now() - last.at <= within ? last : undefined;
}

const CANT_UNDO =
  "The panes were arranged differently since, so this can't be undone.";

/**
 * Take it back, and what was moved after it. It shows at once, and what comes back
 * settles when it is stored. Refused when the panes were arranged in another way
 * since: then nothing changes, because nobody could say what the user wants.
 */
export function undoMove(area: Area, it: Made): Promise<void> {
  const list = made.get(area) ?? [];
  const at = list.indexOf(it);
  // It was taken back already, by a key or in the message about it.
  if (at < 0) return Promise.resolve();
  const those = list.slice(at).reverse();
  let isRefused = false;
  const apply = (now: LayoutNode) => {
    const back = those.reduce<LayoutNode | undefined>(
      (layout, each) => layout && takeBack(layout, each),
      now,
    );
    isRefused = back === undefined;
    return back;
  };
  const { layout } = area.state();
  if (layout === undefined || apply(layout) === undefined) {
    // Nothing older can be undone either.
    made.delete(area);
    return Promise.reject(new Refusal(CANT_UNDO));
  }
  made.set(area, list.slice(0, at));
  return area.together(async () => {
    const stored = area.change(apply, { again: true });
    area.use(it.inUse);
    if (it.wasFilled) area.fill(true);
    await stored;
    // Another window was faster, and it was done again on top of that.
    if (isRefused) throw new Refusal(CANT_UNDO);
  });
}
