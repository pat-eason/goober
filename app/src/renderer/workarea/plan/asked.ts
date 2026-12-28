// The way from the tab of a build to what it was asked for, which is a page of the
// plan that it was handed. One that the user has only told something in its terminal
// has none.

import { useMemo, useSyncExternalStore } from "react";
import { goTo, placeOf } from "../../nav/places.ts";
import { useRegistered, type Watched } from "./parts.ts";

export const WHAT_IT_WAS_ASKED = "What it was asked for";

const NO: Watched<string | null> = { watch: () => () => {}, now: () => null };

/** Undefined when there is nothing to read, and until that is known. */
export function useWayToAsked(id: string | null): (() => void) | undefined {
  const { step } = useRegistered();
  const { watch, now } = useMemo(
    () => (id !== null && step?.askedIn?.(id)) || NO,
    [id, step],
  );
  const session = useSyncExternalStore(watch, now);
  if (!session || id === null) return undefined;
  return () => goTo(placeOf.askedFor(session, id));
}
