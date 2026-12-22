// Nothing that costs money starts before the user has chosen both limits. Off
// is a choice, and never having chosen is not. The engine refuses as well; this
// takes the user to where they can choose, and back.

import type { SpendLimits } from "@goober/protocol";
import { useEffect } from "react";
import { useLimits } from "../nav/data/workspace.ts";
import { here, placeOf } from "../nav/places.ts";
import { addressOf } from "../shell/routes.ts";

/** In the address of the limits: somebody was sent there, and from where. */
export const FIRST = "first";

export const bothChosen = (limits: SpendLimits | undefined): boolean =>
  limits !== undefined &&
  limits.burst_ask !== null &&
  limits.daily_stop !== null;

/** Where to choose. The address of this screen goes along, for the way back. */
const theLimits = (): string =>
  addressOf("settings", "limits", FIRST, ...here());

const toLimits = (): void => {
  location.hash = theLimits();
};

/** For a button. False when the user has to choose first, and is on the way. */
export function limitsChosen(limits: SpendLimits | undefined): boolean {
  if (bothChosen(limits)) return true;
  toLimits();
  return false;
}

/** The same when the engine was the one that said so. */
export const chooseLimits = toLimits;

/**
 * For a screen that is of no use before. Going back does not lead here. Whoever
 * has chosen neither of them gets two amounts to begin with: see
 * setup/limits.tsx.
 */
export function useLimitsFirst(needed = true): void {
  const limits = useLimits();
  const missing = needed && limits !== undefined && !bothChosen(limits);
  const none = limits?.burst_ask === null && limits.daily_stop === null;
  useEffect(() => {
    if (missing)
      location.replace(none ? placeOf.firstLimits(here()) : theLimits());
  }, [missing, none]);
}
