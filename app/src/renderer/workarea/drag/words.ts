// What a place is called, for whoever sees where something would land and for
// whoever hears it. The choice of places by the keys has the same words.

import type { LayoutNode, LayoutStack, LayoutTab } from "@goober/protocol";
import type { Moved, Spot } from "../layout/plan-drop.ts";
import { frontOf, stackOf, stacksOf, stackWith } from "../layout/tree.ts";
import { besideWords, countOf, outsideWords, paneWords } from "../words.ts";
import type { NoPlan } from "./places.ts";

type NameOf = (tab: LayoutTab) => string;

const homeOf = (layout: LayoutNode, what: Moved): LayoutStack | undefined =>
  "stack" in what ? stackOf(layout, what.stack) : stackWith(layout, what.tab);

/** After "Moved", such as "to the left of Terminal 2". */
export function spotWords(
  layout: LayoutNode,
  what: Moved,
  to: Spot,
  nameOf: NameOf,
): string {
  if (to.at === "outside") return outsideWords(to.side);
  const stacks = stacksOf(layout);
  const names = stacks.map((stack) => {
    const front = frontOf(stack);
    return front && nameOf(front);
  });
  const at = stacks.findIndex(({ id }) => id === to.stack);
  const isOwn = homeOf(layout, what)?.id === to.stack;
  const which = [names[at], paneWords(names)[at]].filter(Boolean).join(" ");
  const pane = isOwn ? "this pane" : which;
  if (to.at === "middle") return `into the pane with ${pane}`;
  if (to.at === "edge") return besideWords(to.side, pane);
  const next = stacks[at]?.tabs.find(({ id }) => id === to.before);
  if (next) return `in front of ${nameOf(next)}`;
  return isOwn ? "to the end of its row" : `to the end of the row with ${pane}`;
}

/**
 * The same once it is done, for somebody who no longer has a pane in view as
 * "this" one: beside its own pane is then beside what is still in that.
 */
export const landedWords = (
  { before, after }: { before: LayoutNode; after: LayoutNode },
  what: Moved,
  to: Spot,
  nameOf: NameOf,
): string => spotWords(to.at === "edge" ? after : before, what, to, nameOf);

/**
 * A name in the middle of a sentence, which it can't turn around. Names come from
 * programs and from people who write from right to left.
 */
export const isolated =
  (nameOf: NameOf): NameOf =>
  (tab) =>
    `\u2068${nameOf(tab)}\u2069`;

/** What is on its way. A pane is called by the tab that it shows. */
export function movedWords(
  layout: LayoutNode,
  what: Moved,
  nameOf: NameOf,
): string {
  const home = homeOf(layout, what);
  const front =
    "tab" in what
      ? home?.tabs.find(({ id }) => id === what.tab)
      : frontOf(home);
  const name = front ? nameOf(front) : "";
  const more = "stack" in what ? (home?.tabs.length ?? 1) - 1 : 0;
  return more > 0 ? `${name} and ${countOf(more, "other", "others")}` : name;
}

/** Why nothing is shown at a place. */
export const NO_PLAN: Readonly<Record<NoPlan, string>> = {
  no_change: "It is here already",
  too_small: "No room for another pane here",
  too_deep: "This pane can't be split any further",
};

export const capital = (text: string): string =>
  text.charAt(0).toUpperCase() + text.slice(1);
