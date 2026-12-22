// What the page of a plan says about itself: how much is in it, and how much the
// project has elsewhere, so that nobody takes the plan of one session for all
// that there is to do.

import type { Covers, PlanPart } from "./parts.ts";

export interface Counted {
  nouns: PlanPart["nouns"];
  covers: Covers;
}

export const counted = (
  count: number,
  [one, many]: PlanPart["nouns"],
): string => `${count.toLocaleString("en")} ${count === 1 ? one : many}`;

/** "4 tasks and 1 decision", without what there is none of. */
function several(
  parts: readonly Counted[],
  of: keyof Covers,
): string | undefined {
  const some = parts.filter(({ covers }) => covers[of] > 0);
  const words = some.map(({ nouns, covers }) => counted(covers[of], nouns));
  if (words.length < 2) return words[0];
  return `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`;
}

/** The first sentence. Undefined for a plan with nothing in it. */
export function coversHere(parts: readonly Counted[]): string | undefined {
  const here = several(parts, "here");
  return here && `This session's plan: ${here}.`;
}

/** The second one. Undefined when the rest of the project has nothing. */
export function coversElsewhere(parts: readonly Counted[]): string | undefined {
  const others = several(parts, "others");
  const none = several(parts, "none");
  const places = [
    others && `${others} in other sessions`,
    none && `${none} in no session`,
  ].filter((it) => it !== undefined);
  if (places.length === 0) return undefined;
  const also = coversHere(parts) === undefined ? "has" : "also has";
  return `The project ${also} ${places.join(", and ")}.`;
}
