// Nothing that costs money starts before the user has chosen both limits. Off
// is a choice, and never having chosen is not. The engine refuses as well; this
// takes the user to where they can choose, and back.

import type { SpendLimits } from "@goober/protocol";
import { useEffect } from "react";
import { useLimits } from "../nav/data/workspace.ts";
import { addressOf, parseRoute } from "../shell/routes.ts";

/** In the address of the limits: somebody was sent there, and from where. */
export const FIRST = "first";

export const bothChosen = (limits: SpendLimits | undefined): boolean =>
  limits !== undefined &&
  limits.burst_ask !== null &&
  limits.daily_stop !== null;

/** Go and choose. The address of this screen goes along, for the way back. */
function toLimits(replace: boolean): void {
  const { screen, rest } = parseRoute(location.hash);
  // The app opens without an address, and then it shows its first screen.
  const from = [screen || "home", ...rest];
  const address = addressOf("settings", "limits", FIRST, ...from);
  if (replace) location.replace(address);
  else location.hash = address;
}

/** For a button. False when the user has to choose first, and is on the way. */
export function limitsChosen(limits: SpendLimits | undefined): boolean {
  if (bothChosen(limits)) return true;
  toLimits(false);
  return false;
}

/** The same when the engine was the one that said so. */
export const chooseLimits = (): void => toLimits(false);

/** For a screen that is of no use before. Going back does not lead here. */
export function useLimitsFirst(needed = true): void {
  const limits = useLimits();
  const missing = needed && limits !== undefined && !bothChosen(limits);
  useEffect(() => {
    if (missing) toLimits(true);
  }, [missing]);
}
