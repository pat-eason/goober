// Which place a new agent gets its model from before the user says anything. A plan
// comes before a key, because a key costs money for every reply. Among more of a
// kind it is the one that the user has set up last. That is kept in memory only:
// after a restart the places count in the order that they are shown in.

import { isPlan } from "../settings/providers.ts";
import type { PlaceId } from "./places.ts";

let last: PlaceId | undefined;

export const noteChosen = (id: PlaceId): void => {
  last = id;
};

export function usualOf(used: readonly PlaceId[]): PlaceId | undefined {
  const plans = used.filter(isPlan);
  const all = plans.length > 0 ? plans : used;
  return last !== undefined && all.includes(last) ? last : all[0];
}
