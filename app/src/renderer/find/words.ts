import type { Found } from "./finder.ts";

export const FIND_HERE = {
  name: "Find",
  up: "The one above",
  down: "The one below",
  close: "Close",
};

const number = (it: number): string => it.toLocaleString("en");

/** For whoever sees it, in as little room as there is. */
export function countOf({ count, at, is }: Found): string {
  const more = is === "all" ? "" : "+";
  if (count === 0) return is === "looking" ? "Looking…" : "Not found";
  if (at === undefined) return `${number(count)}${more}`;
  return `${number(at + 1)} of ${number(count)}${more}`;
}

/** Why there can be more than that. */
export const reasonOf = ({ is }: Found): string | undefined =>
  is === "looking"
    ? "Still looking through what is further up"
    : is === "some"
      ? "Only what is nearest was looked through"
      : undefined;
