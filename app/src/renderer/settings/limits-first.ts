// Nothing is asked of a model before the user has chosen both limits that count
// for it. The engine refuses as well; this takes the user to where they can
// choose, and back.

import { useEffect, useMemo } from "react";
import {
  areChosen,
  isUntouched,
  type Limits,
  type Unit,
  unitsOf,
} from "../nav/data/limits.ts";
import { useAll, useLimits } from "../nav/data/workspace.ts";
import { goTo, here, placeOf } from "../nav/places.ts";
import { addressOf } from "../shell/routes.ts";

/** In the address of the limits: somebody was sent there, and from where. */
export const FIRST = "first";
/** Both screens where they are chosen have it as the second part. */
const LIMITS = "limits";

/**
 * Where to choose. The address of this screen goes along, for the way back.
 * Whoever has chosen neither of a pair gets two amounts to begin with: see
 * setup/limits.tsx.
 */
function theLimits(limits: Limits | undefined, units: readonly Unit[]): string {
  const missing = units.filter((unit) => !areChosen(limits, [unit]));
  return limits !== undefined && isUntouched(limits, missing)
    ? placeOf.firstLimits(here())
    : addressOf("settings", LIMITS, FIRST, ...here());
}

/** What the replies of these agents are counted in. */
export function useUnits(ids: readonly string[]): Unit[] {
  const agents = useAll("agents");
  const units = unitsOf(ids.flatMap((id) => agents.get(id)?.provider ?? []));
  const wanted = units.join(" ");
  return useMemo(
    () => wanted.split(" ").filter((unit): unit is Unit => unit !== ""),
    [wanted],
  );
}

/** For a button. False when the user has to choose first, and is on the way. */
export function limitsChosen(
  limits: Limits | undefined,
  units: readonly Unit[],
): boolean {
  if (areChosen(limits, units)) return true;
  goTo(theLimits(limits, units));
  return false;
}

/** The same when the engine was the one that said so. */
export const chooseLimits = (): void => goTo(theLimits(undefined, []));

/**
 * For a screen that is of no use before. Going back does not lead here. `units`
 * is what those who answer there are counted in.
 */
export function useLimitsFirst(units: readonly Unit[]): void {
  const limits = useLimits();
  const missing = units.filter((unit) => !areChosen(limits, [unit])).join(" ");
  useEffect(() => {
    if (missing === "" || limits === undefined) return;
    // Several tabs can ask for it, and the way back is not to the limits.
    if (here()[1] !== LIMITS)
      location.replace(theLimits(limits, missing.split(" ") as Unit[]));
  }, [missing, limits]);
}
