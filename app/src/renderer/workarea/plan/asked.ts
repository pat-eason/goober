// The way from the tab of a build to what it was asked for, which is a page of the
// plan that it was started from. One that the user has started themselves in its
// terminal has none.

import type { CodingRun } from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import { goTo, placeOf } from "../../nav/places.ts";
import { readRuns } from "../data/runs.ts";
import { useRegistered, type Watched } from "./parts.ts";

export const WHAT_IT_WAS_ASKED = "What it was asked for";

const NO: Watched<boolean> = { watch: () => () => {}, now: () => false };

const planOf = (run: CodingRun | undefined): string | undefined =>
  run?.session_id ?? undefined;

/** Undefined when there is nothing to read, and until that is known. */
export function useWayToAsked(id: string | null): (() => void) | undefined {
  const { step } = useRegistered();
  const has = planOf(readRuns().get(id ?? "")) !== undefined;
  const { watch, now } = useMemo(
    () => (id !== null && has && step?.wasAsked?.(id)) || NO,
    [id, has, step],
  );
  const wasAsked = useSyncExternalStore(watch, now);
  if (!wasAsked || id === null) return undefined;
  return () => {
    const session = planOf(readRuns().get(id));
    if (session !== undefined) goTo(placeOf.askedFor(session, id));
  };
}
