// Which of the places the user has chosen first. The first agent gets its model
// from there. It is kept in memory only, because it matters for one agent in one
// sitting. After that the places count in the order that they are shown in.

import type { PlaceId } from "./places.ts";

let first: PlaceId | undefined;

export const noteChosen = (id: PlaceId): void => {
  first ??= id;
};

export const firstOf = (used: readonly PlaceId[]): PlaceId | undefined =>
  first !== undefined && used.includes(first) ? first : used[0];
