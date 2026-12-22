// Nothing that costs money starts before the user has chosen both limits. Off
// is a choice, and never having chosen is not. The engine refuses as well; this
// takes the user to where they can choose, and back.

import type { SpendLimits } from "@goober/protocol";
import { useEffect } from "react";
import { useLimits } from "../nav/data/workspace.ts";
import { goTo, here, placeOf } from "../nav/places.ts";
import { addressOf } from "../shell/routes.ts";

/** In the address of the limits: somebody was sent there, and from where. */
export const FIRST = "first";
/** Both screens where they are chosen have it as the second part. */
const LIMITS = "limits";

export const bothChosen = (limits: SpendLimits | undefined): boolean =>
  limits !== undefined &&
  limits.burst_ask !== null &&
  limits.daily_stop !== null;

/**
 * Where to choose. The address of this screen goes along, for the way back.
 * Whoever has chosen neither of them gets two amounts to begin with: see
 * setup/limits.tsx.
 */
const theLimits = (limits: SpendLimits | undefined): string =>
  limits?.burst_ask === null && limits.daily_stop === null
    ? placeOf.firstLimits(here())
    : addressOf("settings", LIMITS, FIRST, ...here());

/** For a button. False when the user has to choose first, and is on the way. */
export function limitsChosen(limits: SpendLimits | undefined): boolean {
  if (bothChosen(limits)) return true;
  goTo(theLimits(limits));
  return false;
}

/** The same when the engine was the one that said so. */
export const chooseLimits = (): void => goTo(theLimits(undefined));

/** For a screen that is of no use before. Going back does not lead here. */
export function useLimitsFirst(needed = true): void {
  const limits = useLimits();
  useEffect(() => {
    if (!needed || limits === undefined || bothChosen(limits)) return;
    // Several tabs can ask for it, and the way back is not to the limits.
    if (here()[1] !== LIMITS) location.replace(theLimits(limits));
  }, [needed, limits]);
}
